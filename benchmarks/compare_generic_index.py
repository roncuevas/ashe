#!/usr/bin/env python3
"""Interleave generic-instance lookup variants on matched source workloads."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import platform
import random
import statistics
import tempfile
from pathlib import Path

from measure_cli import (
    command_version,
    measure_command,
    parse_profile_stages,
    profile_environment,
    require_success,
    summarize_profile_stages,
    validate_expected_output,
)
from profile_scaling import generic_fixture, parse_sizes, parse_workloads


def parse_binary_spec(value: str) -> tuple[str, Path]:
    name, separator, path = value.partition("=")
    if not separator or not name or not path:
        raise argparse.ArgumentTypeError("binary must use NAME=PATH")
    return name, Path(path).expanduser().resolve()


def parse_source_hash(value: str) -> tuple[str, str]:
    name, separator, digest = value.partition("=")
    if not separator or not name or len(digest) != 64:
        raise argparse.ArgumentTypeError("source hash must use NAME=64_HEX_DIGITS")
    try:
        int(digest, 16)
    except ValueError as error:
        raise argparse.ArgumentTypeError("source hash must be hexadecimal") from error
    return name, digest.lower()


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def paired_median_interval(
    differences: list[float], rng: random.Random, resamples: int = 10_000
) -> tuple[float, float, float]:
    bootstrap = [
        statistics.median(rng.choices(differences, k=len(differences)))
        for _ in range(resamples)
    ]
    bootstrap.sort()
    return (
        statistics.median(differences),
        bootstrap[math.floor(0.025 * resamples)],
        bootstrap[math.floor(0.975 * resamples)],
    )


def paired_differences(
    rounds: list[dict[str, dict[str, float]]], left: str, right: str
) -> list[float]:
    """Compare variants from the same interleaved measurement round."""
    return [sample["seconds"][right] - sample["seconds"][left] for sample in rounds]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=parse_binary_spec,
        action="append",
        required=True,
        metavar="NAME=PATH",
    )
    parser.add_argument("--source-hash", type=parse_source_hash, action="append", default=[])
    parser.add_argument("--sizes", type=parse_sizes, default=(16, 64, 128, 256, 1024))
    parser.add_argument(
        "--workloads",
        type=parse_workloads,
        default=("generic_unique", "generic_reuse_one", "generic_reuse_ten_percent"),
    )
    parser.add_argument("--warmup", type=int, default=5)
    parser.add_argument("--repeats", type=int, default=30)
    parser.add_argument("--seed", type=int, default=0xA5E)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()

    binaries = dict(args.binary)
    if len(binaries) < 2 or len(binaries) != len(args.binary):
        parser.error("provide at least two binaries with unique names")
    if args.warmup < 0 or args.repeats < 2:
        parser.error("warmup must be nonnegative and repeats must be at least two")
    missing = [f"{name}={path}" for name, path in binaries.items() if not path.is_file()]
    if missing:
        parser.error("compiler binary does not exist: " + ", ".join(missing))
    source_hashes = dict(args.source_hash)
    if len(source_hashes) != len(args.source_hash) or set(source_hashes) - set(binaries):
        parser.error("source hashes must use unique names from --binary")

    rng = random.Random(args.seed)
    profile_env = profile_environment()
    records = []
    with tempfile.TemporaryDirectory(prefix="ashe-generic-index-") as temporary:
        root = Path(temporary)
        for workload in args.workloads:
            for size in args.sizes:
                source, expected = generic_fixture(size, workload)
                fixture = root / f"{workload}-{size}.ashe"
                fixture.write_text(source, encoding="utf-8")
                fixture.with_suffix(".stdout").write_text(expected, encoding="utf-8")
                source_digest = hashlib.sha256(source.encode()).hexdigest()
                variant_samples = {
                    name: {"seconds": [], "peak_rss_bytes": [], "stages": []}
                    for name in binaries
                }
                output_hashes = {}

                for name, binary in binaries.items():
                    executable = root / f"{workload}-{size}-{name}"
                    expected_hash, observed_hash = validate_expected_output(
                        binary, fixture, executable, release=False
                    )
                    if expected_hash != observed_hash:
                        raise RuntimeError(f"output mismatch for {name}, {workload}, {size}")
                    output_hashes[name] = observed_hash

                def check_one(name: str) -> dict[str, object]:
                    result = measure_command(
                        [str(binaries[name]), "check", str(fixture)], env=profile_env
                    )
                    command = [str(binaries[name]), "check", str(fixture)]
                    require_success(result, command)
                    if result["stdout"] != f"Checked {fixture}\n":
                        raise RuntimeError(f"unexpected check output from {name}: {result['stdout']!r}")
                    stages = parse_profile_stages(str(result["stderr"]))
                    if not stages:
                        raise RuntimeError(f"missing compiler stage profile from {name}")
                    return {
                        "seconds": float(result["elapsed_seconds"]),
                        "peak_rss_bytes": int(result["peak_rss_bytes"]),
                        "stages": stages,
                    }

                names = list(binaries)
                for _ in range(args.warmup):
                    rng.shuffle(names)
                    for name in names:
                        check_one(name)
                interleaved_rounds = []
                for _ in range(args.repeats):
                    rng.shuffle(names)
                    round_samples = {}
                    for name in names:
                        measurement = check_one(name)
                        round_samples[name] = measurement
                        sample = variant_samples[name]
                        sample["seconds"].append(measurement["seconds"])
                        sample["peak_rss_bytes"].append(measurement["peak_rss_bytes"])
                        sample["stages"].append(measurement["stages"])
                    interleaved_rounds.append(
                        {
                            "order": list(names),
                            "seconds": {
                                name: round_samples[name]["seconds"] for name in names
                            },
                            "peak_rss_bytes": {
                                name: round_samples[name]["peak_rss_bytes"] for name in names
                            },
                        }
                    )

                summaries = {}
                for name, sample in variant_samples.items():
                    seconds = sample["seconds"]
                    summaries[name] = {
                        "binary_sha256": hashlib.sha256(binaries[name].read_bytes()).hexdigest(),
                        "source_sha256": source_hashes.get(name),
                        "expected_stdout_sha256": output_hashes[name],
                        "samples_seconds": seconds,
                        "p50_seconds": statistics.median(seconds),
                        "p95_seconds": percentile(seconds, 0.95),
                        "peak_rss_samples_bytes": sample["peak_rss_bytes"],
                        "p50_peak_rss_bytes": int(statistics.median(sample["peak_rss_bytes"])),
                        "compiler_stages": summarize_profile_stages(sample["stages"]),
                    }

                comparisons = {}
                names = list(binaries)
                for left_index, left in enumerate(names):
                    for right in names[left_index + 1 :]:
                        differences = paired_differences(interleaved_rounds, left, right)
                        median, low, high = paired_median_interval(differences, rng)
                        comparisons[f"{right}_minus_{left}_seconds"] = {
                            "paired_median_delta": median,
                            "bootstrap_95_percent_ci": [low, high],
                        }

                records.append(
                    {
                        "workload": workload,
                        "calls": size,
                        "generic_specializations": (
                            size
                            if workload == "generic_unique"
                            else 1
                            if workload == "generic_reuse_one"
                            else max(1, size // 10)
                        ),
                        "source_bytes": len(source.encode()),
                        "source_lines": source.count("\n"),
                        "source_sha256": source_digest,
                        "expected_stdout_sha256": hashlib.sha256(expected.encode()).hexdigest(),
                        "interleaved_rounds": interleaved_rounds,
                        "variants": summaries,
                        "paired_comparisons": comparisons,
                    }
                )

    report = {
        "benchmark": "Interleaved generic specialization lookup comparison",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "schema_version": 1,
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python_version": platform.python_version(),
        "rust_version": command_version("rustc", "--version"),
        "clang_version": command_version("clang", "--version"),
        "warmup_runs_per_variant_fixture": args.warmup,
        "measured_runs_per_variant_fixture": args.repeats,
        "randomization_seed": args.seed,
        "source_hashes": source_hashes,
        "limitations": [
            "CLI latency includes process startup; per-stage timings are emitted within the compiler.",
            "Peak RSS is a process high-water measurement, not an allocation count.",
            "Fixtures isolate specialization count/reuse patterns but do not model every application.",
        ],
        "records": records,
    }
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8")
    else:
        print(rendered, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
