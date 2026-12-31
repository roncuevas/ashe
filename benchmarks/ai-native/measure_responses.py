#!/usr/bin/env python3
"""Measure the query formats and the response budget (AI-5.1).

Compares a candidate binary with the base binary on the budgets of
`docs/AI_NATIVE_AI5_1_DESIGN.md`, section 5. Every run must exit 0 with empty
stderr and print what the first run of the same command printed; the default
format must be byte-identical between the two binaries. That the other formats
carry the same data is the subject of the tests, not of this script.

Variants are interleaved within each round and their order rotates. Peak RSS is
per child (`wait4`). Allocations are counted on macOS by `malloc_count.c`,
interposed from outside the binary.

Usage:
  measure_responses.py --base BASE --binary BIN --output OUT.json
      [--rounds 30] [--asset-cache DIR]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent
sys.path.insert(0, str(BENCH))
sys.path.insert(0, str(HERE))
import measure_check_latency as mcl  # noqa: E402
from count_tokens import DEFAULT_CACHE_ROOT, load_encoders  # noqa: E402

FORMATS = ("json", "json-min", "text")
SCALES = {"1x": 20, "4x": 80, "16x": 320}
BUDGETED = ("symbols", "context")


def command(binary: Path, root: Path, name: str, arguments: list[str], fmt: str, limit: int | None) -> list[str]:
    extra = [] if limit is None else ["--max-response", str(limit)]
    return [str(binary), name, "--format", fmt, str(root), *arguments, *extra]


def run(argv: list[str], env: dict[str, str] | None = None) -> dict:
    """One process: wall time, peak RSS and exact output."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        child = subprocess.Popen(argv, stdout=out, stderr=err, env=env)
        _, status, usage = os.wait4(child.pid, 0)
        wall = time.perf_counter_ns() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        stdout, stderr = out.read(), err.read()
    if child.returncode != 0 or stderr:
        raise SystemExit(f"{argv}: exit {child.returncode}: {stderr.decode()[:500]}")
    scale = 1 if sys.platform == "darwin" else 1024
    return {"wall_ns": wall, "peak_rss": usage.ru_maxrss * scale, "stdout": stdout}


def workloads(work: Path) -> dict[str, dict]:
    basic = work / "basic"
    shutil.copytree(mcl.MEDIUM, basic, ignore=shutil.ignore_patterns(".ashe"))
    found = {"modules_basic": {"root": basic, "type": "ModulesBasic.Geometry.Point#struct:Point",
                               "main": "ModulesBasic.main#function:main"}}
    for label, modules in SCALES.items():
        root = mcl.write_files(work / label, mcl.generated_large_project(modules))
        found[f"generated-{label}"] = {"root": root, "type": "LargeGenerated.Gen.M000#function:f000_00",
                                       "main": "LargeGenerated.main#function:main"}
    return found


def queries(entry: dict) -> dict[str, list[str]]:
    return {
        "symbols": [],
        "context": ["--symbol", entry["main"], "--budget", "100000"],
        "references": ["--symbol", entry["type"]],
        "types": ["--file", "Sources/main.ashe"],
    }


def context_targets(binary: Path, root: Path) -> list[str]:
    """Twelve functions spread over the package."""
    listing = json.loads(run(command(binary, root, "symbols", [], "json", None))["stdout"])
    functions = [s["id"] for s in listing["symbols"] if s["kind"] == "function"]
    return functions[:: max(1, len(functions) // 12)][:12]


def tokens(args, loads: dict) -> dict:
    """Tokens per format of `symbols` and of the median `context`, `references` and `types`."""
    identities, encoders = load_encoders(args.asset_cache)
    result: dict = {}
    for label in ("modules_basic", "generated-4x"):
        entry = loads[label]
        asked = {name: [arguments] for name, arguments in queries(entry).items()}
        asked["context"] = [["--symbol", target, "--budget", "8000"]
                            for target in context_targets(args.binary, entry["root"])]
        for name, variants in asked.items():
            for fmt in FORMATS:
                outputs = [run(command(args.binary, entry["root"], name, a, fmt, None))["stdout"]
                           for a in variants]
                for asset in identities:
                    encode = encoders[asset["id"]]
                    result.setdefault(label, {}).setdefault(name, {}).setdefault(asset["id"], {})[fmt] = (
                        statistics.median(encode(o.decode()) for o in outputs))
                result[label][name].setdefault("bytes", {})[fmt] = statistics.median(map(len, outputs))
    return result


def identical_default(args, loads: dict) -> list[str]:
    """P1: the default format of the four commands against the base binary."""
    differing = []
    for label, entry in loads.items():
        asked = [(name, a) for name, a in queries(entry).items()]
        asked += [("context", ["--symbol", t, "--budget", "8000"])
                  for t in context_targets(args.binary, entry["root"])]
        for name, arguments in asked:
            pair = [run(command(b, entry["root"], name, arguments, "json", None))["stdout"]
                    for b in (args.base, args.binary)]
            if pair[0] != pair[1]:
                differing.append(f"{label} {name} {arguments}")
    return differing


def variants(args, entry: dict) -> dict[tuple[str, str], list[str]]:
    """(command, variant) -> argv. `-budget` asks for half the full response."""
    found = {}
    for name, arguments in queries(entry).items():
        found[name, "base"] = command(args.base, entry["root"], name, arguments, "json", None)
        for fmt in FORMATS:
            full = command(args.binary, entry["root"], name, arguments, fmt, None)
            found[name, fmt] = full
            if name in BUDGETED:
                limit = len(run(full)["stdout"]) // 2
                found[name, f"{fmt}-budget"] = command(
                    args.binary, entry["root"], name, arguments, fmt, limit)
    return found


def timings(args, loads: dict) -> dict:
    result = {}
    for label, entry in loads.items():
        planned = variants(args, entry)
        keys = list(planned)
        expected = {key: run(argv)["stdout"] for key, argv in planned.items()}
        samples = {key: [] for key in keys}
        for round_ in range(args.rounds):
            turn = round_ % len(keys)
            for key in keys[turn:] + keys[:turn]:
                measured = run(planned[key])
                if measured.pop("stdout") != expected[key]:
                    raise SystemExit(f"{label} {key}: the output changed between runs")
                samples[key].append(measured)
        result[label] = {
            f"{name} {variant}": {
                "stdout_bytes": len(expected[name, variant]),
                "stdout_sha256": hashlib.sha256(expected[name, variant]).hexdigest(),
                "samples": samples[name, variant],
            }
            for name, variant in keys
        }
        print(f"timed {label}", file=sys.stderr)
    return result


def allocations(args, loads: dict, work: Path) -> dict | None:
    if sys.platform != "darwin":
        return None
    library = work / "malloc_count.dylib"
    subprocess.run(["clang", "-O2", "-dynamiclib", "-o", str(library), str(HERE / "malloc_count.c")], check=True)
    out = work / "counts"
    env = dict(os.environ, DYLD_INSERT_LIBRARIES=str(library), MALLOC_COUNT_OUT=str(out))
    result = {}
    for label, entry in loads.items():
        for (name, variant), argv in variants(args, entry).items():
            run(argv, env)
            calls, requested = map(int, out.read_text().split())
            out.unlink()
            result.setdefault(label, {})[f"{name} {variant}"] = {"allocations": calls, "bytes": requested}
    return result


def ratio(timed: dict, key: str, of: str, field: str = "wall_ns") -> float:
    """Median of the ratios of one round."""
    return statistics.median(
        a[field] / b[field] for a, b in zip(timed[key]["samples"], timed[of]["samples"]))


def verdicts(report: dict) -> dict:
    """Each budget: whether it is met, and the worst value seen."""
    timed, counted = report["timings"], report["allocations"]
    worst: dict[str, tuple[float, str]] = {}

    def note(budget: str, value: float, where: str) -> None:
        if budget not in worst or value > worst[budget][0]:
            worst[budget] = (value, where)

    for label, rows in timed.items():
        for name in ("symbols", "context", "references", "types"):
            note("T1", ratio(rows, f"{name} json", f"{name} base"), f"{label} {name}")
            note("M1", ratio(rows, f"{name} json", f"{name} base", "peak_rss"), f"{label} {name}")
            for fmt in ("json-min", "text"):
                note("T2", ratio(rows, f"{name} {fmt}", f"{name} json"), f"{label} {name} {fmt}")
                note("M1", ratio(rows, f"{name} {fmt}", f"{name} json", "peak_rss"), f"{label} {name} {fmt}")
            if name in BUDGETED:
                for fmt in FORMATS:
                    note("T3", ratio(rows, f"{name} {fmt}-budget", f"{name} {fmt}"), f"{label} {name} {fmt}")
            if counted:
                for field in ("allocations", "bytes"):
                    note("M2", counted[label][f"{name} json"][field] / counted[label][f"{name} base"][field],
                         f"{label} {name} {field}")
    for key in timed["generated-1x"]:
        small, large = (statistics.median(s["wall_ns"] for s in timed[f"generated-{n}"][key]["samples"])
                        for n in ("1x", "16x"))
        note("T4", large / small, key)

    limits = {"T1": 1.05, "T2": 1.05, "T3": 1.5, "T4": 20.0, "M1": 1.05, "M2": 1.02}
    result = {budget: {"limit": limits[budget], "worst": value, "where": where, "met": value <= limits[budget]}
              for budget, (value, where) in sorted(worst.items())}
    for budget, fmt, limit in (("S1", "json-min", 0.25), ("S2", "text", 0.40)):
        savings = [
            (1 - counts[fmt] / counts["json"], f"{label} {name} {tokenizer}")
            for label, commands in report["tokens"].items()
            for name, per in commands.items() if name in BUDGETED
            for tokenizer, counts in per.items() if tokenizer != "bytes"
        ]
        value, where = min(savings)
        result[budget] = {"limit": limit, "worst": value, "where": where, "met": value >= limit}
    result["P1"] = {"met": not report["differing_default"], "differing": report["differing_default"]}
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=30)
    parser.add_argument("--asset-cache", type=Path, default=DEFAULT_CACHE_ROOT)
    args = parser.parse_args(argv)
    args.base, args.binary = args.base.resolve(), args.binary.resolve()
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        loads = workloads(work)
        report = {
            "schema_version": 1,
            "captured_at_utc": datetime.now(timezone.utc).isoformat(),
            "host": {"system": platform.system(), "release": platform.release(), "machine": platform.machine()},
            "binaries": {name: hashlib.sha256(path.read_bytes()).hexdigest()
                         for name, path in (("base", args.base), ("candidate", args.binary))},
            "rounds": args.rounds,
            "workloads": {label: mcl.tree_metrics(entry["root"]) for label, entry in loads.items()},
            "differing_default": identical_default(args, loads),
            "tokens": tokens(args, loads),
            "allocations": allocations(args, loads, work),
            "timings": timings(args, loads),
        }
    report["verdicts"] = verdicts(report)
    args.output.write_text(json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps(report["verdicts"], indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
