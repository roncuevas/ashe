#!/usr/bin/env python3
"""Measure how cleanup-related code generation scales (roadmap unit A2). Linux only.

Phase 1 builds every case once, ascending by size, with clang/ld instrumentation
and resource limits. Phase 2 times the completed cases in seeded shuffled rounds.
Records are appended to a JSON Lines file as they happen, so nothing is lost if
the run stops. `--summarize FILE` prints p50/p95 tables from that file.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import re
import shutil
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from benchmarks import cleanup_fixtures as fixtures  # noqa: E402
from benchmarks.measure_cli import (  # noqa: E402
    compiler_source_hash,
    measure_command,
    parse_profile_stages,
    percentile,
)

PROFILES = {"debug": ("-O0", []), "release": ("-O2", ["--release"])}
SIZES = (10, 25, 50, 100, 150, 200)
SYNC_EXTRA_SIZE = 400  # the historical maximum; synchronous cases only
GRID_AWAITS = (10, 50, 100)
GRID_LIVE = (0, 25, 50, 100)
CGROUP = Path("/sys/fs/cgroup")

CLANG_WRAPPER = """#!{python}
import shutil, subprocess, sys, time
args = sys.argv[1:]
for a in args:
    if a.endswith(".ll"):
        shutil.copy(a, {keep!r} + "/build.ll")
start = time.perf_counter()
done = subprocess.run([{clang!r}, "-ftime-report", "-B", {keep!r}] + args, capture_output=True)
open({keep!r} + "/clang.seconds", "w").write(str(time.perf_counter() - start))
open({keep!r} + "/clang.report", "wb").write(done.stderr)
if done.returncode:
    sys.stderr.buffer.write(done.stderr[-4000:])
sys.exit(done.returncode if done.returncode >= 0 else 1)
"""
LD_WRAPPER = """#!{python}
import subprocess, sys, time
start = time.perf_counter()
code = subprocess.run([{ld!r}] + sys.argv[1:]).returncode
open({keep!r} + "/ld.seconds", "w").write(str(time.perf_counter() - start))
sys.exit(code)
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def memory_events() -> dict[str, int]:
    path = CGROUP / "memory.events"
    if not path.exists():
        return {}
    return {k: int(v) for k, v in (line.split() for line in path.read_text().splitlines())}


def conditions() -> dict:
    available = re.search(r"MemAvailable:\s+(\d+)", Path("/proc/meminfo").read_text())
    current = CGROUP / "memory.current"
    return {
        "utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "loadavg": os.getloadavg(),
        "mem_available_kib": int(available.group(1)),
        "cgroup_memory_current": int(current.read_text()) if current.exists() else None,
    }


def classify(returncode: int, output: str, before: dict, after: dict) -> str:
    if returncode == 0:
        return "ok"
    if returncode in (124, 137) and after.get("oom_kill") == before.get("oom_kill"):
        return "censored_time"
    if after.get("oom_kill", 0) > before.get("oom_kill", 0):
        hit_limit = after.get("oom", 0) > before.get("oom", 0)
        return "censored_container_memory" if hit_limit else "vm_global_oom"
    if re.search(r"out of memory|Cannot allocate memory|bad_alloc|memory allocation", output, re.I):
        return "censored_process_memory"
    return "failed"


def limited_build(args, command: list[str], env: dict[str, str]) -> dict:
    """One build under a per-process address-space limit and a wall-time limit."""
    wrapped = [
        "prlimit", f"--as={args.process_memory_gib * 2**30}",
        "timeout", "-k", "5", str(args.time_limit), *command,
    ]
    before, state = memory_events(), conditions()
    result = measure_command(wrapped, env=env)
    after = memory_events()
    stderr = result["stderr"]
    diagnostics = [l for l in stderr.splitlines() if not l.startswith("ASHE_PROFILE_STAGE\t")]
    status = classify(result["returncode"], stderr + result["stdout"], before, after)
    record = {
        "status": status, "returncode": result["returncode"], "conditions": state,
        "build_seconds": result["elapsed_seconds"], "build_peak_rss_bytes": result["peak_rss_bytes"],
        "stages_ns": parse_profile_stages(stderr),
    }
    if status != "ok" or diagnostics:
        record["diagnostics"] = [l[:300] for l in diagnostics if l.strip()][-8:]
    return record


def run_exact(executable: Path, expected: str) -> dict:
    """Time one execution, then take its RSS with GNU time.

    The Python measurement worker's own footprint is a floor for RUSAGE_CHILDREN,
    which would hide the RSS of these small executables.
    """
    result = measure_command(["timeout", "60", str(executable)])
    if result["returncode"] or result["stdout"] != expected or result["stderr"]:
        raise SystemExit(f"{executable} produced wrong output: {result}")
    report = executable.with_suffix(".rss")
    again = subprocess.run(
        ["timeout", "60", "/usr/bin/time", "-o", str(report), "-f", "%M", str(executable)],
        capture_output=True,
    )
    if again.returncode or again.stdout != expected.encode() or again.stderr:
        raise SystemExit(f"{executable} produced wrong output under /usr/bin/time")
    return {"run_seconds": result["elapsed_seconds"], "run_peak_rss_bytes": int(report.read_text()) * 1024}


def time_report(text: str, top: int = 8) -> dict:
    """Top passes of the first compile job (the Ashe IR) in a -ftime-report dump."""
    job = text.split("Clang time report")[0]
    passes: dict[str, float] = {}
    for line in job.splitlines():
        row = re.match(r"\s*(?:[\d.]+ \(\s*[\d.]+%\)\s+)*([\d.]+) \(\s*[\d.]+%\)\s+(.+)$", line)
        if row and row.group(2).strip() != "Total":
            name = row.group(2).strip()
            passes[name] = passes.get(name, 0.0) + float(row.group(1))
    ranked = sorted(passes.items(), key=lambda item: -item[1])
    result = dict(ranked[:top])
    result.update({k: v for k, v in passes.items() if k.startswith("Coro")})
    return result


def diagnose(args, case: dict, directory: Path) -> dict:
    """Instrumented single build: IR shape, clang/ld split, passes, optimized IR."""
    keep = directory / "keep"
    keep.mkdir()
    for name, body in (("clang", CLANG_WRAPPER), ("ld", LD_WRAPPER)):
        (keep / name).write_text(body.format(
            python=sys.executable, keep=str(keep),
            clang=shutil.which("clang"), ld=shutil.which("ld"),
        ))
        (keep / name).chmod(0o755)
    env = dict(os.environ, PATH=f"{keep}{os.pathsep}{os.environ['PATH']}", ASHE_PROFILE_TIMINGS="1")
    optimization, flags = PROFILES[case["profile"]]
    output = directory / "program"
    record = limited_build(
        args, [str(args.binary), "build", str(directory / "program.ashe"), "-o", str(output), *flags], env)
    ir = keep / "build.ll"
    if ir.exists():
        record["llvm"] = fixtures.ir_metrics(ir.read_bytes())
        record["llvm_sha256"] = sha256(ir.read_bytes())
    if record["status"] != "ok":
        return record
    record["clang_seconds"] = float((keep / "clang.seconds").read_text())
    record["ld_seconds"] = float((keep / "ld.seconds").read_text())
    record["passes_seconds"] = time_report((keep / "clang.report").read_text(errors="replace"))
    record["executable_bytes"] = output.stat().st_size
    record.update(run_exact(output, case["expected"]))
    if case["profile"] == "release":
        optimized = keep / "optimized.ll"
        replay = limited_build(args, [
            "clang", optimization, "-Wno-override-module", "-S", "-emit-llvm",
            "-x", "ir", str(ir), "-o", str(optimized)], dict(os.environ))
        record["optimizer_only"] = {
            k: replay[k] for k in ("status", "build_seconds", "build_peak_rss_bytes")}
        if replay["status"] == "ok":
            record["optimized_llvm"] = fixtures.ir_metrics(optimized.read_bytes())
    return record


def specs() -> list[dict]:
    out = []
    for workload in (*fixtures.FACTORIAL, "early_returns", *fixtures.TASKGROUP):
        sync = workload.startswith("sync_") or workload == "early_returns"
        for size in (*SIZES, SYNC_EXTRA_SIZE) if sync else SIZES:
            out += [{"workload": workload, "size": size, "live": 0, "profile": p} for p in PROFILES]
    for workload in ("async_call_int", "async_try_int"):
        out += [
            {"workload": workload, "size": size, "live": live, "profile": "release"}
            for size in GRID_AWAITS for live in GRID_LIVE if live
        ]
    return out


def repeats_for(seconds: float) -> int:
    return 15 if seconds < 10 else 5 if seconds < 60 else 3


def first_line(command: list[str]) -> str:
    return subprocess.run(command, capture_output=True, text=True, check=True).stdout.splitlines()[0]


def metadata(args) -> dict:
    cgroup = {
        name: (CGROUP / name).read_text().strip()
        for name in ("memory.max", "memory.swap.max", "cpu.max") if (CGROUP / name).exists()
    }
    cpuinfo = Path("/proc/cpuinfo").read_text()
    return {
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "source_commit": args.source_commit,
        "host_label": args.host_label,
        "host": {
            "platform": platform.platform(), "machine": platform.machine(),
            "os_release": platform.freedesktop_os_release().get("PRETTY_NAME"),
            "cpus": os.cpu_count(), "cpu_implementer": sorted(set(re.findall(r"CPU implementer\s*:\s*(\S+)", cpuinfo))),
            "meminfo": Path("/proc/meminfo").read_text().splitlines()[:3], "cgroup": cgroup,
        },
        "toolchain": {
            "clang": first_line(["clang", "--version"]), "ld": first_line(["ld", "--version"]),
            "rustc": first_line(["rustc", "--version"]), "cargo": first_line(["cargo", "--version"]),
            "python": platform.python_version(),
        },
        "inputs": {
            "compiler_source_sha256": compiler_source_hash(ROOT),
            "compiler_binary_sha256": sha256(args.binary.read_bytes()),
            **{
                f"{path.stem}_sha256": sha256(path.read_bytes())
                for path in (Path(__file__), Path(fixtures.__file__),
                             Path(fixtures.cleanup_scaling.__file__))
            },
        },
        "limits": {"process_address_space_gib": args.process_memory_gib, "time_seconds": args.time_limit},
        "method": {"command": sys.argv, "seed": args.seed, "p50": "median", "p95": "nearest rank",
                   "repeats": "15 below 10 s, 5 below 60 s, else 3 (by diagnostic build time)"},
    }


def measure(args) -> None:
    with tempfile.TemporaryDirectory(prefix="ashe-a2-") as temporary, args.output.open("x") as log:
        work = Path(temporary)

        def emit(kind: str, record: dict) -> None:
            log.write(json.dumps({"type": kind, **record}, separators=(",", ":")) + "\n")
            log.flush()

        emit("meta", metadata(args))
        completed, censored = [], set()
        for index, case in enumerate(specs()):
            series = (case["workload"], case["live"], case["profile"])
            identity = dict(case, case=index)
            if series in censored:
                emit("diagnostic", dict(identity, status="not_attempted_after_censored_smaller_size"))
                continue
            directory = work / str(index)
            directory.mkdir()
            source, expected = fixtures.fixture(case["workload"], case["size"], case["live"])
            (directory / "program.ashe").write_text(source)
            (directory / "program.stdout").write_text(expected)
            case["expected"] = expected
            record = diagnose(args, case, directory)
            emit("diagnostic", dict(
                identity, source_sha256=sha256(source.encode()), source_bytes=len(source),
                stdout_sha256=sha256(expected.encode()), **record))
            print(f"diagnosed {case['workload']} n={case['size']} live={case['live']} {case['profile']}: "
                  f"{record['status']} {record['build_seconds']:.1f}s", flush=True)
            if record["status"] == "ok":
                repeats = repeats_for(record["build_seconds"])
                completed.append((index, case, directory, expected, sha256(source.encode()), repeats))
            elif record["status"].startswith("censored"):
                censored.add(series)
            else:
                emit("end", {"aborted": record["status"]})
                raise SystemExit(f"stopping on {record['status']}: {record.get('diagnostics')}")

        generator = random.Random(args.seed)
        for round_index in range(max(entry[5] for entry in completed)):
            order = [entry for entry in completed if round_index < entry[5]]
            generator.shuffle(order)
            for position, (index, case, directory, expected, digest, _) in enumerate(order):
                source = directory / "program.ashe"
                if sha256(source.read_bytes()) != digest:
                    raise SystemExit(f"source changed after verification: {source}")
                output = directory / "program"
                output.unlink(missing_ok=True)  # every build starts without a previous output
                record = limited_build(
                    args,
                    [str(args.binary), "build", str(source), "-o", str(output), *PROFILES[case["profile"]][1]],
                    dict(os.environ, ASHE_PROFILE_TIMINGS="1"))
                if record["status"] == "ok":
                    record.update(run_exact(output, expected))
                emit("sample", dict(record, case=index, round=round_index, position=position))
            print(f"round {round_index + 1} done: {len(order)} cases, load {os.getloadavg()}", flush=True)
        emit("end", {"cgroup_memory_events": memory_events(), "conditions": conditions()})


def summarize(records: list[dict]) -> dict[int, dict]:
    """Per case: successful-sample p50/p95 of each metric; failures are only counted."""
    cases: dict[int, list[dict]] = {}
    for record in records:
        if record["type"] == "sample":
            cases.setdefault(record["case"], []).append(record)
    out = {}
    for case, samples in cases.items():
        good = [s for s in samples if s["status"] == "ok"]
        flat = [
            {**{k: s[k] for k in ("build_seconds", "build_peak_rss_bytes", "run_seconds", "run_peak_rss_bytes")},
             **{f"{k}_ns": v for k, v in s["stages_ns"].items()}}
            for s in good
        ]
        out[case] = {"n": len(good), "not_ok": len(samples) - len(good)}
        for key in sorted(set().union(*flat)) if flat else ():
            values = [row[key] for row in flat if key in row]
            out[case][key] = (statistics.median(values), percentile(values, 0.95))
    return out


def report(path: Path) -> str:
    records = [json.loads(line) for line in path.read_text().splitlines()]
    timing = summarize(records)
    lines = [
        "| workload | n | live | profile | status | runs | build p50/p95 s | RSS MiB | clang+ld p50 s "
        "| emit p50 ms | IR KiB | blocks | instr | suspends | drop sites | CoroSplit s |",
        "|---|" + "---:|" * 15,
    ]
    for d in (r for r in records if r["type"] == "diagnostic"):
        t, llvm = timing.get(d["case"], {}), d.get("llvm", {})

        def pair(key, scale, digits):
            return "/".join(f"{v / scale:.{digits}f}" for v in t[key]) if key in t else "—"

        def one(key, scale, digits):
            return f"{t[key][0] / scale:.{digits}f}" if key in t else "—"

        split = d.get("passes_seconds", {}).get("CoroSplitPass")
        lines.append(
            f"| {d['workload']} | {d['size']} | {d['live']} | {d['profile']} | {d['status']} | {t.get('n', 0)} "
            f"| {pair('build_seconds', 1, 2)} | {one('build_peak_rss_bytes', 2**20, 0)} "
            f"| {one('clang_compile_link_ns', 1e9, 2)} | {one('llvm_emission_ns', 1e6, 1)} "
            f"| {llvm.get('bytes', 0) / 1024:.0f} | {llvm.get('blocks', '—')} | {llvm.get('instructions', '—')} "
            f"| {llvm.get('suspend_points', '—')} | {llvm.get('drop_sites', '—')} "
            f"| {'—' if split is None else f'{split:.3f}'} |")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summarize", type=Path, help="print tables from a results file and exit")
    parser.add_argument("--binary", type=Path, default=ROOT / "target" / "release" / "ashe")
    parser.add_argument("--time-limit", type=int, default=300, help="seconds per build")
    parser.add_argument("--process-memory-gib", type=int, default=5, help="address space per process")
    parser.add_argument("--seed", type=int, default=2)
    parser.add_argument("--source-commit")
    parser.add_argument("--host-label", help="hardware, virtualization, container and image")
    parser.add_argument("--output", type=Path, help="new .jsonl file")
    args = parser.parse_args()
    if args.summarize:
        print(report(args.summarize), end="")
        return 0
    if sys.platform != "linux":
        parser.error("this experiment characterizes Linux only")
    if not (args.output and args.source_commit and args.host_label):
        parser.error("--output, --source-commit and --host-label are required")
    limit = memory_events() and (CGROUP / "memory.max").read_text().strip()
    if not limit or limit == "max":
        parser.error("run inside a memory-limited cgroup, so an OOM cannot reach the whole machine")
    args.binary = args.binary.resolve()
    measure(args)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
