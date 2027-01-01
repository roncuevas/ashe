#!/usr/bin/env python3
"""Interleave reference-query samples from baseline and candidate binaries."""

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
import resource
import subprocess
import tempfile


MEASUREMENTS = {
    "snapshot-load": re.compile(r"snapshot_load_ms p50=([0-9.]+) p95=([0-9.]+)"),
    "query-batch": re.compile(r"one_snapshot_10_queries_ms p50=([0-9.]+) p95=([0-9.]+)"),
    "type-batch": re.compile(r"one_snapshot_\d+_queries_ms p50=([0-9.]+) p95=([0-9.]+)"),
}


def percentile(values: list[float], fraction: float) -> float:
    ordered = sorted(values)
    return ordered[max(0, min(len(ordered) - 1, round((len(ordered) - 1) * fraction)))]


def paired_bootstrap_ci(values: list[float], seed: int, iterations: int = 20_000) -> list[float]:
    randomizer = random.Random(seed)
    medians = [
        percentile([randomizer.choice(values) for _ in values], 0.50)
        for _ in range(iterations)
    ]
    return [percentile(medians, 0.025), percentile(medians, 0.975)]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(command: str) -> str:
    result = subprocess.run([command, "--version"], capture_output=True, text=True, check=True)
    return result.stdout.strip().splitlines()[0]


def sample(
    binary: Path,
    files: int,
    mode: str,
    workload: str,
    metric: str,
    padding: int,
    questions: int,
) -> tuple[float, str, int]:
    environment = os.environ.copy()
    environment.update(
        {
            "ASHE_QUERY_BENCH_FILES": str(files),
            "ASHE_QUERY_BENCH_WARMUPS": "0",
            "ASHE_QUERY_BENCH_SAMPLES": "1",
            "ASHE_QUERY_BENCH_FRESH_REQUESTS": "0",
            "ASHE_QUERY_BENCH_MODE": mode,
            "ASHE_QUERY_BENCH_WORKLOAD": workload,
            "ASHE_QUERY_BENCH_SOURCE_PADDING_BYTES": str(padding),
            "ASHE_QUERY_BENCH_TYPE_QUERIES": str(questions),
        }
    )
    with tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as stdout_file, tempfile.TemporaryFile(
        mode="w+t", encoding="utf-8"
    ) as stderr_file:
        process = subprocess.Popen(
            [str(binary)], stdout=stdout_file, stderr=stderr_file, text=True, env=environment
        )
        _, status, usage = os.wait4(process.pid, 0)
        process.returncode = os.waitstatus_to_exitcode(status)
        stdout_file.seek(0)
        stderr_file.seek(0)
        stdout, stderr = stdout_file.read(), stderr_file.read()
    if process.returncode or stderr:
        raise RuntimeError(f"{binary} failed for {files} files: {stderr[-1000:]}")
    match = MEASUREMENTS[metric].search(stdout)
    if not match:
        raise RuntimeError(f"missing {metric} measurement in output from {binary}: {stdout!r}")
    rss_bytes = usage.ru_maxrss if platform.system() == "Darwin" else usage.ru_maxrss * 1024
    return float(match.group(1)), stdout, rss_bytes


def compare_size(
    baseline: Path,
    candidate: Path,
    files: int,
    mode: str,
    workload: str,
    metric: str,
    padding: int,
    questions: int,
    pairs: int,
    seed: int,
) -> dict:
    randomizer = random.Random(seed + files)
    baseline_ms, candidate_ms, baseline_rss, candidate_rss, raw = [], [], [], [], []
    for round_index in range(pairs):
        order = [("baseline", baseline), ("candidate", candidate)]
        randomizer.shuffle(order)
        results = {}
        for name, binary in order:
            elapsed, stdout, rss_bytes = sample(
                binary, files, mode, workload, metric, padding, questions
            )
            results[name] = elapsed
            if name == "baseline":
                baseline_rss.append(rss_bytes)
            else:
                candidate_rss.append(rss_bytes)
            raw.append(
                {
                    "round": round_index,
                    "variant": name,
                    "ms": elapsed,
                    "max_rss_bytes": rss_bytes,
                    "stdout": stdout,
                }
            )
        baseline_ms.append(results["baseline"])
        candidate_ms.append(results["candidate"])
    deltas = [after - before for before, after in zip(baseline_ms, candidate_ms)]
    return {
        "files": files,
        "mode": mode,
        "workload": workload,
        "metric": metric,
        "source_padding_bytes_per_file": padding,
        "questions_per_sample": (
            min(questions, (files + 2) // 3) if metric == "type-batch" else 10
        ),
        "type_queries_requested": questions if metric == "type-batch" else None,
        "pairs": pairs,
        "baseline_ms": {
            "p50": percentile(baseline_ms, 0.50),
            "p95": percentile(baseline_ms, 0.95),
            "samples": baseline_ms,
        },
        "candidate_ms": {
            "p50": percentile(candidate_ms, 0.50),
            "p95": percentile(candidate_ms, 0.95),
            "samples": candidate_ms,
        },
        "baseline_max_rss_bytes": {
            "p50": percentile(baseline_rss, 0.50),
            "p95": percentile(baseline_rss, 0.95),
            "samples": baseline_rss,
        },
        "candidate_max_rss_bytes": {
            "p50": percentile(candidate_rss, 0.50),
            "p95": percentile(candidate_rss, 0.95),
            "samples": candidate_rss,
        },
        "paired_delta_candidate_minus_baseline_ms": deltas,
        "paired_delta_median_ms": percentile(deltas, 0.50),
        "paired_delta_median_95pct_bootstrap_ci_ms": paired_bootstrap_ci(
            deltas, seed + files
        ),
        "bootstrap": {"iterations": 20_000, "seed": seed + files},
        "raw_runs": raw,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--baseline-revision", required=True)
    parser.add_argument("--candidate-revision", required=True)
    parser.add_argument("--sizes", default="100,1000,10000")
    parser.add_argument("--mode", choices=("permissive", "restrictive"), default="restrictive")
    parser.add_argument(
        "--workload", choices=("symbols", "references", "missing", "types", "mixed"), default="symbols"
    )
    parser.add_argument("--metric", choices=tuple(MEASUREMENTS), default="query-batch")
    parser.add_argument("--source-padding-bytes", type=int, default=0)
    parser.add_argument("--questions", type=int, default=100)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--seed", type=int, default=20261230)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    baseline, candidate = args.baseline.resolve(), args.candidate.resolve()
    source_root = Path(__file__).resolve().parents[2]
    benchmark_main = source_root / "benchmarks/query-infra/src/main.rs"
    benchmark_manifest = source_root / "benchmarks/query-infra/Cargo.toml"
    type_query_source = source_root / "crates/ashe-query/src/types.rs"
    snapshot_source = source_root / "crates/ashe-query/src/snapshot.rs"
    if (
        not baseline.is_file()
        or not candidate.is_file()
        or args.pairs < 1
        or args.questions < 1
    ):
        parser.error("binaries must exist; --pairs and --questions must be positive")
    sizes = [int(value) for value in args.sizes.split(",")]
    report = {
        "schema_version": 1,
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "toolchain": {
            "rustup_toolchain": os.environ.get("RUSTUP_TOOLCHAIN", "default"),
            "rustc": tool_version("rustc"),
            "cargo": tool_version("cargo"),
        },
        "warmups": 0,
        "filesystem_state": (
            "fixture recreated per child process before the measured snapshot load; OS cache state not cold"
            if args.metric == "snapshot-load"
            else "fixture recreated and snapshot loaded before each timed query batch; OS cache state not cold"
        ),
        "fixture": (
            "three-package graph with ten typed initializers per module for type queries"
            if args.workload == "types"
            else "three-package graph with ten typed initializers, shared calls, and interleaved type, reference, and full root symbol-list enumeration queries"
            if args.workload == "mixed"
            else "three-package transitive graph with one small function per source; three authorized roots"
            if args.workload != "references"
            else "three-package transitive graph; each package has ten shared declarations and source modules call them round-robin"
        ),
        "mode": args.mode,
        "workload": args.workload,
        "metric": args.metric,
        "source_padding_bytes_per_file": args.source_padding_bytes,
        "correctness": (
            "each binary independently checks exact type counts, shared-reference identities and use counts, and expected root symbol identities in the full symbol list"
            if args.workload == "mixed"
            else "each binary independently asserts UnknownSymbol for ten absent targets"
            if args.workload == "missing"
            else "each binary independently asserts requested file identity, a non-empty type result, and total/result count equality"
            if args.workload == "types"
            else "each binary independently asserts target identity, path, exact source text at spans, "
            "reference counts and file digests for ten queries"
        ),
        "baseline": {"revision": args.baseline_revision, "sha256": sha256(baseline)},
        "candidate": {"revision": args.candidate_revision, "sha256": sha256(candidate)},
        "source_hashes": {
            "comparison_script_sha256": sha256(Path(__file__).resolve()),
            "benchmark_main_sha256": sha256(benchmark_main),
            "benchmark_manifest_sha256": sha256(benchmark_manifest),
            "type_query_source_sha256": sha256(type_query_source),
            "snapshot_source_sha256": sha256(snapshot_source),
        },
        "seed": args.seed,
        "results": [
            compare_size(
                baseline,
                candidate,
                size,
                args.mode,
                args.workload,
                args.metric,
                args.source_padding_bytes,
                args.questions,
                args.pairs,
                args.seed,
            )
            for size in sizes
        ],
        "limitations": [
            (
                "snapshot-load includes package load, resolution, and semantic analysis, but excludes process startup and fixture creation"
                if args.metric == "snapshot-load"
                else "timings exclude process startup, fixture creation, loading, resolution, and analysis"
            ),
            "allocation counts and filesystem syscall counts are not collected",
            "single macOS ARM64 host; p95 is exploratory at this sample count",
            "maximum RSS is per child process and includes fixture generation and snapshot loading",
        ],
    }
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    for result in report["results"]:
        print(
            f"files={result['files']} baseline p50/p95="
            f"{result['baseline_ms']['p50']:.3f}/{result['baseline_ms']['p95']:.3f} ms; "
            f"candidate p50/p95={result['candidate_ms']['p50']:.3f}/"
            f"{result['candidate_ms']['p95']:.3f} ms; "
            f"paired median delta={result['paired_delta_median_ms']:.3f} ms"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
