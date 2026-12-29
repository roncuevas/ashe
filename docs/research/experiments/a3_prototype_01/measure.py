#!/usr/bin/env python3
"""Compare the A3-PROTOTYPE-01 compiler variants on the A2 fixtures (Linux only).

Every build and measurement reuses `benchmarks/measure_cleanup_scaling.py`, so
limits, censoring, IR metrics and exact-output checks are the A2 ones. Phase 1
builds each (case, variant) once with instrumentation. Phase 2 times them in
shuffled rounds, so variants are interleaved. `runtime` cases are new (C8).

    measure.py --variant A=/path/ashe-a --variant B=/path/ashe-b ... --output r.jsonl
    measure.py --summarize r.jsonl
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import random
import re
import shutil
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT))
from benchmarks import cleanup_fixtures as fixtures  # noqa: E402
from benchmarks import measure_cleanup_scaling as a2  # noqa: E402
from benchmarks.measure_cli import percentile  # noqa: E402

RUNTIME_ITERATIONS = 2_000_000


def runtime_fixture(name: str) -> tuple[str, str]:
    """Long-running programs that keep owned values live across awaits."""
    body = {
        # Success path: live owned values across consumed awaits.
        "runtime_success": (
            "async fn step(_ i: copy Int) -> Array<Int> { return [i] }\n"
            "async fn work(_ i: copy Int) -> Int {\n"
            "    const kept = [1]\n"
            "    const a = await step(i)\n"
            "    const b = await step(i)\n"
            "    return kept[0] + a[0] - b[0]\n}\n",
            "total = total + await work(index)",
        ),
        # Error path: every iteration throws with owned values live.
        "runtime_error": (
            "enum E { case x }\n"
            "async fn fail(_ i: copy Int) throws E -> Int { throw E.x() }\n"
            "async fn work(_ i: copy Int) throws E -> Int {\n"
            "    const kept = [i]\n"
            "    const a = try await fail(i)\n"
            "    return a + kept[0]\n}\n",
            "do {\n            total = total + try await work(index)\n"
            "        } catch error {\n            total = total + 1\n        }",
        ),
        # Early exit: returns between awaits with owned values live.
        "runtime_early": (
            "async fn step(_ i: copy Int) -> Array<Int> { return [i] }\n"
            "async fn work(_ i: copy Int) -> Int {\n"
            "    const kept = [1]\n"
            "    const a = await step(i)\n"
            "    if a[0] >= 0 { return kept[0] }\n"
            "    const b = await step(i)\n"
            "    return b[0]\n}\n",
            "total = total + await work(index)",
        ),
    }[name]
    source = (
        body[0]
        + "fn main() {\n    var total = 0\n    var index = 0\n"
        + f"    while index < {RUNTIME_ITERATIONS} {{\n"
        + f"        taskgroup {{\n        {body[1]}\n        }}\n"
        + "        index = index + 1\n    }\n    print(total)\n}\n"
    )
    return source, f"{RUNTIME_ITERATIONS}\n"


def cases() -> list[dict]:
    out = []

    def add(workload, sizes, profiles, live=0):
        out.extend(
            {"workload": workload, "size": size, "live": live, "profile": profile}
            for size in sizes for profile in profiles)

    both = ("debug", "release")
    add("async_call_int", (10, 50, 100, 200), both)
    add("async_try_int", (100, 200), both)
    add("async_call_int", (400,), ("debug",))
    add("async_call_owned", (50, 100, 200), both)
    add("async_try_owned", (50, 100), both)
    add("async_try_owned", (200,), ("debug",))
    add("async_call_int", (50,), ("release",), live=50)
    add("sync_try_owned", (200,), ("release",))
    add("early_returns", (200,), ("release",))
    for workload in ("taskgroup_await_all", "owned_cleanup", "throws_cleanup"):
        add(workload, (100,), ("release",))
    for workload in ("runtime_success", "runtime_error", "runtime_early"):
        add(workload, (RUNTIME_ITERATIONS,), both)
    return out


def source_of(case: dict) -> tuple[str, str]:
    if case["workload"].startswith("runtime_"):
        return runtime_fixture(case["workload"])
    return fixtures.fixture(case["workload"], case["size"], case["live"])


def coroutine_shape(ir: str) -> dict:
    """Frame size and resume-function size of `h` (or `work`) after coroutine lowering."""
    out = {}
    for name in ("h", "work"):
        ramp = re.search(rf"(?ms)^define [^\n]*@ashe_{name}\(.*?^}}", ir)
        resume = re.search(rf"(?ms)^define [^\n]*@ashe_{name}\.resume\(.*?^}}", ir)
        if ramp and resume:
            sizes = re.findall(r"@malloc\(i64 (?:noundef )?(\d+)\)", ramp.group(0))
            out = {
                "frame_bytes": int(sizes[0]) if sizes else None,
                "resume_instructions": sum(
                    line.startswith("  ") for line in resume.group(0).splitlines()),
            }
    return out


def lowered_shape(args, case: dict, directory: Path) -> dict:
    ir = directory / "keep" / "build.ll"
    lowered = directory / "keep" / "lowered.ll"
    optimization = a2.PROFILES[case["profile"]][0]
    done = a2.limited_build(args, [
        "clang", optimization, "-Wno-override-module", "-S", "-emit-llvm",
        "-x", "ir", str(ir), "-o", str(lowered)], dict(os.environ))
    if done["status"] != "ok":
        return {"status": done["status"]}
    return coroutine_shape(lowered.read_text())


def ir_extras(ir: str) -> dict:
    """Registered owners and the largest number of drops in one cancellation tail."""
    tails = [0]
    inside = False
    for line in ir.splitlines():
        label = re.match(r"([A-Za-z][A-Za-z_.]*?)(?:\.\d+)?:", line)
        if label and not label.group(1).startswith("drop"):
            inside = label.group(1) == "await.cleanup"
            if inside:
                tails.append(0)
        elif inside and "call void @ashe_drop_" in line:
            tails[-1] += 1
    return {
        "flags_initialized": len(re.findall(r"^  store i1 false, ptr %v\d+(?:, !dbg !\d+)?$", ir, re.M)),
        "cancel_tails": len(tails) - 1,
        "max_drops_in_cancel_tail": max(tails),
    }


def measure(args) -> None:
    variants = {name: Path(path) for name, path in (v.split("=", 1) for v in args.variant)}
    with tempfile.TemporaryDirectory(prefix="ashe-a3p-") as temporary, args.output.open("x") as log:
        work = Path(temporary)

        def emit(kind: str, record: dict) -> None:
            log.write(json.dumps({"type": kind, **record}, separators=(",", ":")) + "\n")
            log.flush()

        emit("meta", {
            "source_commit": args.source_commit, "host_label": args.host_label,
            "seed": args.seed, "limits": {
                "process_address_space_gib": args.process_memory_gib,
                "time_seconds": args.time_limit},
            "variants": {n: a2.sha256(p.read_bytes()) for n, p in variants.items()},
            "clang": a2.first_line(["clang", "--version"]),
            "script_sha256": a2.sha256(Path(__file__).read_bytes()),
            "conditions": a2.conditions(),
        })
        completed = []
        censored = set()
        for index, case in enumerate(cases()):
            for variant, binary in variants.items():
                series = (case["workload"], case["live"], case["profile"], variant)
                identity = dict(case, case=index, variant=variant)
                if series in censored:
                    emit("diagnostic", dict(identity, status="not_attempted_after_censored_smaller_size"))
                    continue
                directory = work / f"{index}-{variant}"
                directory.mkdir()
                source, expected = source_of(case)
                (directory / "program.ashe").write_text(source)
                args.binary = binary
                record = a2.diagnose(args, dict(case, expected=expected), directory)
                # Clang can die on a signal, without an allocation message, when it
                # reaches the address-space limit. Label that case as inferred.
                near_limit = record.get("build_peak_rss_bytes", 0) >= 0.9 * args.process_memory_gib * 2**30
                if record["status"] == "failed" and near_limit:
                    record["status"] = "censored_process_memory_inferred"
                built = directory / "keep" / "build.ll"
                if built.exists():
                    record["extras"] = ir_extras(built.read_text())
                if record["status"] == "ok" and (case["size"] <= 100 or case["workload"].startswith("runtime_")):
                    record["coroutine"] = lowered_shape(args, case, directory)
                emit("diagnostic", dict(identity, source_sha256=a2.sha256(source.encode()), **record))
                print(f"diagnosed {case['workload']} n={case['size']} {case['profile']} {variant}: "
                      f"{record['status']} {record['build_seconds']:.1f}s", flush=True)
                if record["status"] == "ok":
                    seconds = record["build_seconds"]
                    repeats = 7 if seconds < 10 else 3 if seconds < 60 else 2
                    completed.append((index, case, variant, binary, directory, expected, repeats))
                    shutil.rmtree(directory / "keep")
                elif record["status"].startswith("censored"):
                    censored.add(series)
                else:
                    emit("end", {"aborted": record["status"]})
                    raise SystemExit(f"stopping: {record.get('diagnostics')}")

        generator = random.Random(args.seed)
        for round_index in range(max(entry[6] for entry in completed)):
            order = [entry for entry in completed if round_index < entry[6]]
            generator.shuffle(order)
            for position, (index, case, variant, binary, directory, expected, _) in enumerate(order):
                output = directory / "program"
                output.unlink(missing_ok=True)
                args.binary = binary
                record = a2.limited_build(
                    args,
                    [str(binary), "build", str(directory / "program.ashe"), "-o", str(output),
                     *a2.PROFILES[case["profile"]][1]],
                    dict(os.environ, ASHE_PROFILE_TIMINGS="1"))
                if record["status"] == "ok":
                    record.update(a2.run_exact(output, expected))
                emit("sample", dict(record, case=index, variant=variant, round=round_index, position=position))
            print(f"round {round_index + 1} done: {len(order)} builds, load {os.getloadavg()}", flush=True)
        emit("end", {"cgroup_memory_events": a2.memory_events(), "conditions": a2.conditions()})


def paired_verdict(base: list[dict], other: list[dict], metric: str, generator: random.Random):
    """Median of same-round ratios to A, its 95% bootstrap interval and the 10% gate verdict."""
    rounds = {s["round"]: s[metric] for s in base}
    ratios = [s[metric] / rounds[s["round"]] for s in other if rounds.get(s["round"])]
    if not ratios:
        return None
    medians = sorted(statistics.median(generator.choices(ratios, k=len(ratios))) for _ in range(10_000))
    low, high = medians[250], medians[9749]
    if len(ratios) < 3:
        verdict = "inconclusive"
    else:
        verdict = "within" if high <= 1.10 else "worse" if low > 1.10 else "inconclusive"
    return statistics.median(ratios), low, high, len(ratios), verdict


def summarize_pairs(records: list[dict], samples: dict) -> None:
    generator = random.Random(1)
    print("\n## Paired ratios to A\n")
    print("Median of same-round ratios, 95% bootstrap interval (10,000 resamples, seed 1). "
          "`within`: interval at or below 1.10; `worse`: entirely above; otherwise, or with fewer "
          "than 3 pairs, `inconclusive`. Run time and run RSS are listed only for the runtime "
          "workloads; the other programs finish in milliseconds.\n")
    print("| workload | n | profile | var | metric | ratio | 95% interval | pairs | verdict |")
    print("|" + "---|" * 9)
    for r in records:
        if r["type"] != "diagnostic" or r["variant"] == "A":
            continue
        metrics = ["build_seconds", "build_peak_rss_bytes"]
        if r["workload"].startswith("runtime_"):
            metrics += ["run_seconds", "run_peak_rss_bytes"]
        for metric in metrics:
            result = paired_verdict(samples.get((r["case"], "A"), []),
                                    samples.get((r["case"], r["variant"]), []), metric, generator)
            if result:
                ratio, low, high, count, verdict = result
                print(f"| {r['workload']}{' L=' + str(r['live']) if r['live'] else ''} | {r['size']} "
                      f"| {r['profile']} | {r['variant']} | {metric} | {ratio:.3f} "
                      f"| {low:.3f}-{high:.3f} | {count} | {verdict} |")


def summarize(path: Path) -> None:
    records = [json.loads(line) for line in path.read_text().splitlines()]
    samples: dict[tuple, list[dict]] = {}
    for r in records:
        if r["type"] == "sample" and r["status"] == "ok":
            samples.setdefault((r["case"], r["variant"]), []).append(r)

    def p(key, metric, scale=1.0):
        values = [s[metric] for s in samples.get(key, [])]
        if not values:
            return "-"
        return f"{statistics.median(values) / scale:.2f}/{percentile(values, 0.95) / scale:.2f}"

    print("| workload | n | profile | var | status | drop sites | IR KiB | blocks | max tail | frame B "
          "| build s p50/p95 | build MiB | run s | run MiB | exe KiB | samples |")
    print("|" + "---|" * 16)
    for r in records:
        if r["type"] != "diagnostic":
            continue
        key = (r["case"], r["variant"])
        llvm = r.get("llvm", {})
        print(f"| {r['workload']}{' L=' + str(r['live']) if r['live'] else ''} | {r['size']} | {r['profile']} "
              f"| {r['variant']} | {r['status']} | {llvm.get('drop_sites', '-')} "
              f"| {llvm.get('bytes', 0) // 1024} | {llvm.get('blocks', '-')} "
              f"| {r.get('extras', {}).get('max_drops_in_cancel_tail', '-')} "
              f"| {r.get('coroutine', {}).get('frame_bytes', '-')} "
              f"| {p(key, 'build_seconds')} | {p(key, 'build_peak_rss_bytes', 2**20)} "
              f"| {p(key, 'run_seconds')} | {p(key, 'run_peak_rss_bytes', 2**20)} "
              f"| {r.get('executable_bytes', 0) // 1024} | {len(samples.get(key, []))} |")
    summarize_pairs(records, samples)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summarize", type=Path)
    parser.add_argument("--variant", action="append", default=[], help="NAME=/path/to/ashe")
    parser.add_argument("--source-commit")
    parser.add_argument("--host-label")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--time-limit", type=int, default=600)
    parser.add_argument("--process-memory-gib", type=int, default=5)
    parser.add_argument("--seed", type=int, default=2)
    args = parser.parse_args()
    if args.summarize:
        summarize(args.summarize)
        return 0
    if not (args.variant and args.source_commit and args.host_label and args.output):
        parser.error("--variant, --source-commit, --host-label and --output are required")
    measure(args)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
