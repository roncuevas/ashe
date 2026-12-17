#!/usr/bin/env python3
"""Measure taskgroup polling with deterministic synthetic child suspensions."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
EMITTER = ROOT / "target" / "debug" / "examples" / "emit_llvm_fixture"
WORKER = r"""
import json, resource, subprocess, sys, time
started = time.perf_counter()
result = subprocess.run([sys.argv[1]], capture_output=True, check=False)
elapsed = time.perf_counter() - started
usage = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
rss = int(usage if sys.platform == "darwin" else usage * 1024)
print(json.dumps({"status": result.returncode, "seconds": elapsed,
                  "rss_bytes": rss, "stdout": result.stdout.decode(errors="replace"),
                  "stderr": result.stderr.decode(errors="replace")}))
"""


def generated_source(fanout: int, groups: int) -> str:
    children = "\n".join(
        f"            async const child_{index} = work()" for index in range(fanout)
    )
    return (
        "async fn work() {}\n"
        "fn main() {\n"
        "    var round = 0\n"
        f"    while round < {groups} {{\n"
        "        taskgroup {\n"
        f"{children}\n"
        "        }\n"
        "        round = round + 1\n"
        "    }\n"
        "    print(round)\n"
        "}\n"
    )


def inject_child_suspension(llvm_ir: str, function_name: str = "work") -> str:
    start = llvm_ir.find(f"define ptr @ashe_{function_name}(")
    if start < 0:
        raise ValueError(f"missing generated async function {function_name}")
    end = llvm_ir.find("\n}\n", start)
    if end < 0:
        raise ValueError(f"unterminated generated async function {function_name}")
    function_lines = llvm_ir[start:end].splitlines(keepends=True)
    resume_index = next(
        (
            index
            for index, line in enumerate(function_lines)
            if line.rstrip().endswith(":")
            and line.strip().startswith("async.initial.resume.")
        ),
        None,
    )
    if resume_index is None:
        raise ValueError("generated async function has no initial-resume block")

    def block_name(prefix: str) -> str:
        for line in function_lines:
            candidate = line.strip()
            if candidate.endswith(":") and candidate.startswith(prefix):
                return candidate[:-1]
        raise ValueError(f"generated async function has no {prefix} block")

    destroy = block_name("async.destroy.")
    end_block = block_name("async.end.")
    suspension = (
        "  %benchmark.suspend = call i8 @llvm.coro.suspend(token none, i1 false)\n"
        f"  switch i8 %benchmark.suspend, label %{end_block} [ "
        "i8 0, label %benchmark.continue i8 1, label %"
        f"{destroy} ]\n"
        "benchmark.continue:\n"
    )
    insertion = start + sum(len(line) for line in function_lines[: resume_index + 1])
    return llvm_ir[:insertion] + suspension + llvm_ir[insertion:]


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run_checked(executable: Path, expected_stdout: str) -> dict[str, object]:
    worker = subprocess.run(
        [sys.executable, "-c", WORKER, str(executable)],
        capture_output=True,
        text=True,
        check=False,
    )
    if worker.returncode:
        raise RuntimeError(worker.stderr.strip() or "benchmark worker failed")
    result = json.loads(worker.stdout)
    if result["status"] != 0:
        raise RuntimeError(f"fixture failed: {result['stderr'] or result['stdout']}")
    if result["stdout"] != expected_stdout:
        raise RuntimeError(
            f"wrong stdout: expected {expected_stdout!r}, got {result['stdout']!r}"
        )
    if result["stderr"]:
        raise RuntimeError(f"fixture wrote to stderr: {result['stderr']!r}")
    return result


def verify_suspension_and_resume() -> str:
    source = '''async fn work() { print("child") }
fn main() {
    taskgroup {
        async const first = work()
        async const second = work()
        print("body")
    }
    print("joined")
}
'''
    expected = "body\nchild\nchild\njoined\n"
    with tempfile.TemporaryDirectory(prefix="ashe-async-poll-probe-") as temporary:
        root = Path(temporary)
        source_path = root / "probe.ashe"
        executable = root / "probe"
        source_path.write_text(source, encoding="utf-8")
        emit = subprocess.run(
            [str(EMITTER), str(source_path)], capture_output=True, text=True, check=False
        )
        if emit.returncode:
            raise RuntimeError(emit.stderr.strip() or "suspension probe emission failed")
        suspended_ir = inject_child_suspension(emit.stdout)
        llvm_path = root / "probe.ll"
        llvm_path.write_text(suspended_ir, encoding="utf-8")
        compile_result = subprocess.run(
            ["clang", "-O0", "-Wno-override-module", "-x", "ir", str(llvm_path), "-o", str(executable)],
            capture_output=True,
            text=True,
            check=False,
        )
        if compile_result.returncode:
            raise RuntimeError(f"suspension probe clang failed:\n{compile_result.stderr}")
        run_checked(executable, expected)
    return sha256(expected.encode())


def version(command: list[str]) -> str | None:
    executable = shutil.which(command[0])
    if executable is None:
        return None
    result = subprocess.run(
        [executable, *command[1:]], capture_output=True, text=True, check=False
    )
    if result.returncode:
        return None
    return (result.stdout or result.stderr).splitlines()[0]


def benchmark_case(
    fanout: int, groups: int, profile: str, warmups: int, repeats: int
) -> dict[str, object]:
    source = generated_source(fanout, groups)
    expected = f"{groups}\n"
    optimization = "-O0" if profile == "debug" else "-O2"
    with tempfile.TemporaryDirectory(prefix="ashe-async-poll-") as temporary:
        root = Path(temporary)
        source_path = root / "fixture.ashe"
        llvm_path = root / "fixture.ll"
        executable = root / "fixture"
        source_path.write_text(source, encoding="utf-8")
        emit_started = time.perf_counter()
        emit = subprocess.run(
            [str(EMITTER), str(source_path)], capture_output=True, text=True, check=False
        )
        emitter_seconds = time.perf_counter() - emit_started
        if emit.returncode:
            raise RuntimeError(emit.stderr.strip() or "benchmark LLVM emission failed")
        suspended_ir = inject_child_suspension(emit.stdout)
        if suspended_ir.count(
            "%benchmark.suspend = call i8 @llvm.coro.suspend(token none, i1 false)"
        ) != 1:
            raise RuntimeError("generated LLVM IR lacks the single synthetic child suspension")
        if "call void @ashe_runtime_future_poll_once(ptr" not in suspended_ir:
            raise RuntimeError("generated LLVM IR does not use the Future polling boundary")
        llvm_path.write_text(suspended_ir, encoding="utf-8")

        started = time.perf_counter()
        compile_result = subprocess.run(
            [
                "clang",
                "-g",
                optimization,
                "-Wno-override-module",
                "-x",
                "ir",
                str(llvm_path),
                "-o",
                str(executable),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        compile_seconds = time.perf_counter() - started
        if compile_result.returncode:
            raise RuntimeError(f"clang failed:\n{compile_result.stderr}")

        for _ in range(warmups):
            run_checked(executable, expected)
        samples = [run_checked(executable, expected) for _ in range(repeats)]
        seconds = [float(sample["seconds"]) for sample in samples]
        rss_samples = [int(sample["rss_bytes"]) for sample in samples]
        total_completions = fanout * groups * repeats
        total_seconds = sum(seconds)
        return {
            "fanout": fanout,
            "groups_per_process": groups,
            "profile": profile,
            "warmups": warmups,
            "samples": repeats,
            "source_sha256": sha256(source.encode()),
            "suspended_llvm_sha256": sha256(suspended_ir.encode()),
            "expected_stdout": expected,
            "expected_stdout_sha256": sha256(expected.encode()),
            "observed_stdout_sha256": sha256(str(samples[0]["stdout"]).encode()),
            "ashe_frontend_and_llvm_emission_seconds": emitter_seconds,
            "clang_compile_seconds": compile_seconds,
            "binary_size_bytes": executable.stat().st_size,
            "binary_sha256": sha256(executable.read_bytes()),
            "p50_process_seconds": statistics.median(seconds),
            "p95_process_seconds": percentile(seconds, 0.95),
            "p50_peak_rss_bytes": int(statistics.median(rss_samples)),
            "p95_peak_rss_bytes": percentile(rss_samples, 0.95),
            "samples_peak_rss_bytes": rss_samples,
            "samples_seconds": seconds,
            "children_completed_per_second_including_process_startup": (
                total_completions / total_seconds if total_seconds else 0
            ),
            "limitations": [
                "A test-only llvm.coro.suspend is inserted before each child body; this is not a public yield or external wakeup.",
                "Process latency includes native executable startup; throughput is derived from that same end-to-end time.",
                "CPU-only single-thread polling; does not measure I/O wakeups, blocking work, or multicore scaling.",
            ],
        }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fanouts", type=int, nargs="+", default=[1, 8, 32])
    parser.add_argument("--groups", type=int, default=1000)
    parser.add_argument("--warmups", type=int, default=5)
    parser.add_argument("--repeats", type=int, default=30)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if min(args.fanouts) < 1 or args.groups < 1 or args.warmups < 0 or args.repeats < 1:
        parser.error("fanouts/groups must be positive; warmups nonnegative; repeats positive")

    cargo_started = time.perf_counter()
    build = subprocess.run(
        ["cargo", "build", "--locked", "-p", "ashe-cli", "--example", "emit_llvm_fixture"],
        cwd=ROOT,
        check=False,
    )
    cargo_build_seconds = time.perf_counter() - cargo_started
    if build.returncode:
        return build.returncode

    suspension_probe_output_sha256 = verify_suspension_and_resume()
    cases = [
        benchmark_case(fanout, args.groups, profile, args.warmups, args.repeats)
        for profile in ("debug", "release")
        for fanout in args.fanouts
    ]
    report = {
        "benchmark": "structured taskgroup polling with synthetic child suspension",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "host": platform.platform(),
        "machine": platform.machine(),
        "python_version": platform.python_version(),
        "rustc_version": version(["rustc", "--version"]),
        "clang_version": version(["clang", "--version"]),
        "commit": version(["git", "rev-parse", "HEAD"]),
        "cargo_emitter_build_seconds": cargo_build_seconds,
        "benchmark_tool_sha256": sha256(Path(__file__).read_bytes()),
        "emitter_binary_sha256": sha256(EMITTER.read_bytes()),
        "suspension_probe_output_sha256": suspension_probe_output_sha256,
        "fanouts": args.fanouts,
        "groups_per_process": args.groups,
        "cases": cases,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
