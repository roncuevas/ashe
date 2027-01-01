#!/usr/bin/env python3
"""Paired, output-checked scaling probe for semantic diagnostics."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import platform
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def bootstrap_median_interval(samples: list[float], seed: int) -> list[float]:
    rng = random.Random(seed)
    medians = [
        statistics.median(rng.choices(samples, k=len(samples))) for _ in range(10_000)
    ]
    return [percentile(medians, 0.025), percentile(medians, 0.975)]


def fixture(root: Path, count: int) -> str:
    sources = root / "Sources"
    sources.mkdir(parents=True)
    (root / "Package.ashe").write_text(
        'package "DiagBench" { version "1" }', encoding="utf-8"
    )
    for index in range(count):
        (sources / f"Module{index:05}.ashe").write_text(
            f"fn check_{index}() {{ missing_{index}() }}\n", encoding="utf-8"
        )
    (sources / "main.ashe").write_text("fn main() {}\n", encoding="utf-8")
    content = b"".join(path.read_bytes() for path in sorted(sources.glob("*.ashe")))
    return sha256(content)


def run(
    binary: Path, root: Path, expected_count: int, profile: bool = False
) -> tuple[float, bytes, dict[str, float]]:
    environment = os.environ.copy()
    if profile:
        environment["ASHE_PROFILE_TIMINGS"] = "1"
    started = time.perf_counter_ns()
    process = subprocess.run(
        [str(binary), "check", "--diagnostics", "json"],
        cwd=root,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
    phases = {}
    if profile:
        diagnostic_lines = []
        for line in process.stderr.splitlines(keepends=True):
            if line.startswith(b"ASHE_PROFILE_STAGE\t"):
                _, name, elapsed_ns = line.decode("ascii").rstrip("\n").split("\t")
                phases[name] = int(elapsed_ns) / 1_000_000
            else:
                diagnostic_lines.append(line)
        process.stderr = b"".join(diagnostic_lines)
    if process.returncode != 1 or process.stdout:
        raise RuntimeError(
            f"unexpected CLI result: exit={process.returncode}, stdout={process.stdout!r}"
        )
    response = json.loads(process.stderr)
    if response.get("success") is not False or len(response["diagnostics"]) != expected_count:
        raise RuntimeError("CLI returned an unexpected diagnostic envelope")
    return elapsed_ms, process.stderr, phases


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--sizes", default="100,250,500,1000")
    parser.add_argument("--warmups", type=int, default=2)
    parser.add_argument("--pairs", type=int, default=15)
    parser.add_argument("--phase-repeats", type=int, default=5)
    parser.add_argument("--seed", type=int, default=20270101)
    parser.add_argument("--toolchain", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    sizes = [int(value) for value in args.sizes.split(",")]
    if (
        not sizes
        or any(size < 1 for size in sizes)
        or args.pairs < 1
        or args.warmups < 0
        or args.phase_repeats < 0
    ):
        parser.error("sizes/pairs must be positive and warmups nonnegative")
    for binary in (args.baseline, args.candidate):
        if not binary.is_file():
            parser.error(f"binary does not exist: {binary}")

    rng = random.Random(args.seed)
    records = []
    with tempfile.TemporaryDirectory(prefix="ashe-diagnostic-scale-") as temporary:
        temporary_root = Path(temporary)
        for size in sizes:
            project = temporary_root / str(size)
            source_hash = fixture(project, size)
            baseline_samples: list[float] = []
            candidate_samples: list[float] = []
            response_hash = None
            for _ in range(args.warmups):
                baseline_output = run(args.baseline, project, size)[1]
                candidate_output = run(args.candidate, project, size)[1]
                if baseline_output != candidate_output:
                    raise RuntimeError("warmup diagnostics differ")
            order = []
            for _ in range(args.pairs):
                pair_order = ["baseline", "candidate"]
                rng.shuffle(pair_order)
                timings = {}
                outputs = {}
                for variant in pair_order:
                    binary = args.baseline if variant == "baseline" else args.candidate
                    timings[variant], outputs[variant], _ = run(binary, project, size)
                if outputs["baseline"] != outputs["candidate"]:
                    raise RuntimeError("diagnostic bytes differ between variants")
                response_hash = sha256(outputs["candidate"])
                baseline_samples.append(timings["baseline"])
                candidate_samples.append(timings["candidate"])
                order.append(pair_order)
            paired = [new - old for old, new in zip(baseline_samples, candidate_samples)]
            phase_samples = {"baseline": {}, "candidate": {}}
            phase_order = []
            for _ in range(args.phase_repeats):
                pair_order = ["baseline", "candidate"]
                rng.shuffle(pair_order)
                phase_order.append(pair_order)
                phase_outputs = {}
                for variant in pair_order:
                    binary = args.baseline if variant == "baseline" else args.candidate
                    _, phase_outputs[variant], phases = run(binary, project, size, profile=True)
                    for name, elapsed in phases.items():
                        phase_samples[variant].setdefault(name, []).append(elapsed)
                if phase_outputs["baseline"] != phase_outputs["candidate"]:
                    raise RuntimeError("profile diagnostics differ between variants")
            phase_summary = {
                variant: {
                    name: {"samples_ms": values, "p50_ms": statistics.median(values)}
                    for name, values in stages.items()
                }
                for variant, stages in phase_samples.items()
            }
            records.append(
                {
                    "source_files": size + 1,
                    "semantic_errors": size,
                    "fixture_sha256": source_hash,
                    "diagnostics_sha256": response_hash,
                    "baseline_ms": baseline_samples,
                    "candidate_ms": candidate_samples,
                    "paired_delta_ms": paired,
                    "baseline_p50_ms": statistics.median(baseline_samples),
                    "candidate_p50_ms": statistics.median(candidate_samples),
                    "baseline_p95_ms": percentile(baseline_samples, 0.95),
                    "candidate_p95_ms": percentile(candidate_samples, 0.95),
                    "paired_delta_p50_ms": statistics.median(paired),
                    "paired_delta_p50_bootstrap_95pct_ci_ms": bootstrap_median_interval(
                        paired, args.seed + size
                    ),
                    "order": order,
                    "phase_profile": phase_summary,
                    "phase_profile_order": phase_order,
                }
            )
    report = {
        "benchmark": "semantic diagnostic conversion scaling",
        "host": platform.platform(),
        "python": platform.python_version(),
        "toolchain": args.toolchain,
        "baseline_sha256": file_sha256(args.baseline),
        "candidate_sha256": file_sha256(args.candidate),
        "warmups_per_binary_per_size": args.warmups,
        "paired_runs": args.pairs,
        "phase_profile_runs": args.phase_repeats,
        "seed": args.seed,
        "fixture_creation_excluded": True,
        "exact_diagnostic_bytes_equal": True,
        "rss_measured": False,
        "phase_profile_note": "ASHE_PROFILE_TIMINGS is enabled only for separate phase samples; timings include instrumentation overhead.",
        "records": records,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
