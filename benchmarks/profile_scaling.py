#!/usr/bin/env python3
"""Profile frontend/compiler phases on deterministic, growing Ashe programs."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
MEASURE_CLI = ROOT / "benchmarks" / "measure_cli.py"
DEFAULT_BINARY = ROOT / "target" / "debug" / "ashe"
DEFAULT_SIZES = (16, 64, 256, 1024)
DEFAULT_WORKLOADS = (
    "assignments",
    "generic_unique",
    "generic_reuse_one",
    "generic_reuse_ten_percent",
)


def generic_fixture(size: int, workload: str) -> tuple[str, str]:
    if workload == "generic_unique":
        unique_types = size
    elif workload == "generic_reuse_one":
        unique_types = 1
    elif workload == "generic_reuse_ten_percent":
        unique_types = max(1, size // 10)
    else:
        raise ValueError(f"unknown generic workload: {workload}")

    declarations = "\n".join(
        f"struct Value_{index} {{ value: Int }}" for index in range(unique_types)
    )
    calls = "\n".join(
        f"    const result_{index} = identity(Value_{index % unique_types}(value: {index}))"
        for index in range(size)
    )
    source = (
        f"{declarations}\n\n"
        "fn identity<T>(value: T) -> T { return value }\n\n"
        f"fn main() {{\n{calls}\n    print(\"{workload}={size}\")\n}}\n"
    )
    return source, f"{workload}={size}\n"


def scaling_fixture(size: int, workload: str = "assignments") -> tuple[str, str]:
    if size < 1:
        raise ValueError("scaling fixture size must be positive")
    if workload in (
        "generic_specializations",
        "generic_unique",
        "generic_reuse_one",
        "generic_reuse_ten_percent",
    ):
        if workload == "generic_specializations":
            source, expected = generic_fixture(size, "generic_unique")
            return source.replace(
                f'print("generic_unique={size}")', f'print("generic={size}")'
            ), f"generic={size}\n"
        return generic_fixture(size, workload)
    if workload != "assignments":
        raise ValueError(f"unknown scaling workload: {workload}")
    bindings = "\n".join(f"    const value_{index} = {index}" for index in range(size))
    updates = "\n".join(
        f"    total = total + value_{index}" for index in range(size)
    )
    source = f"fn main() {{\n    var total = 0\n{bindings}\n{updates}\n    print(total)\n}}\n"
    return source, f"{size * (size - 1) // 2}\n"


def parse_sizes(value: str) -> tuple[int, ...]:
    try:
        sizes = tuple(int(item) for item in value.split(","))
    except ValueError as error:
        raise argparse.ArgumentTypeError("sizes must be comma-separated integers") from error
    if not sizes or any(size < 1 for size in sizes):
        raise argparse.ArgumentTypeError("sizes must be positive")
    if tuple(sorted(set(sizes))) != sizes:
        raise argparse.ArgumentTypeError("sizes must be unique and in increasing order")
    return sizes


def parse_workloads(value: str) -> tuple[str, ...]:
    workloads = tuple(value.split(","))
    unknown = sorted(set(workloads) - set(DEFAULT_WORKLOADS))
    if not workloads or len(set(workloads)) != len(workloads) or unknown:
        raise argparse.ArgumentTypeError(
            "workloads must be unique comma-separated names from: "
            + ", ".join(DEFAULT_WORKLOADS)
        )
    return workloads


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--compiler-source-label")
    parser.add_argument("--compiler-source-commit")
    parser.add_argument("--compiler-source-sha256")
    parser.add_argument("--sizes", type=parse_sizes, default=DEFAULT_SIZES)
    parser.add_argument(
        "--workloads", type=parse_workloads, default=DEFAULT_WORKLOADS
    )
    parser.add_argument("--warmup", type=int, default=2)
    parser.add_argument("--repeats", type=int, default=15)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()

    if not args.binary.is_file():
        parser.error(f"compiler binary does not exist: {args.binary}")
    if args.warmup < 0 or args.repeats < 1:
        parser.error("warmups must be nonnegative and repeats must be positive")

    with tempfile.TemporaryDirectory(prefix="ashe-scaling-") as temporary:
        fixture_paths = []
        metadata = {}
        for workload in args.workloads:
            for size in args.sizes:
                if workload == "assignments":
                    source, expected = scaling_fixture(size)
                else:
                    source, expected = generic_fixture(size, workload)
                fixture = Path(temporary) / f"{workload}-{size}.ashe"
                fixture.write_text(source, encoding="utf-8")
                fixture.with_suffix(".stdout").write_text(expected, encoding="utf-8")
                fixture_paths.append(fixture)
                metadata[fixture.name] = {
                    "workload": workload,
                    "bindings": size,
                    "assignments": size if workload == "assignments" else 0,
                    "generic_specializations": (
                        size
                        if workload == "generic_unique"
                        else 1
                        if workload == "generic_reuse_one"
                        else max(1, size // 10)
                        if workload == "generic_reuse_ten_percent"
                        else 0
                    ),
                    "generic_calls": size if workload != "assignments" else 0,
                    "generic_reuse_pattern": None
                    if workload == "assignments"
                    else workload,
                    "expected_stdout": expected.rstrip("\n"),
                }

        with tempfile.TemporaryDirectory(prefix="ashe-scaling-report-") as report_tmp:
            inner_report = Path(report_tmp) / "cli-profile.json"
            command = [
                sys.executable,
                str(MEASURE_CLI),
                "--binary",
                str(args.binary.resolve()),
                "--mode",
                "check",
                "--warmup",
                str(args.warmup),
                "--repeats",
                str(args.repeats),
                "--profile-stages",
                "--output",
                str(inner_report),
            ]
            for option, value in (
                ("--compiler-source-label", args.compiler_source_label),
                ("--compiler-source-commit", args.compiler_source_commit),
                ("--compiler-source-sha256", args.compiler_source_sha256),
            ):
                if value:
                    command.extend((option, value))
            for fixture in fixture_paths:
                command.extend(("--fixture", str(fixture)))
            result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
            if result.returncode:
                raise SystemExit(result.stderr or result.stdout)
            report = json.loads(inner_report.read_text(encoding="utf-8"))

    for record in report["records"]:
        record.update(metadata[Path(record["fixture"]).name])
    report.update(
        {
            "benchmark": "Ashe compiler stage scaling profile",
            "captured_at_utc": datetime.now(timezone.utc).isoformat(),
            "fixture_generator": "benchmarks/profile_scaling.py",
            "scale_sizes": list(args.sizes),
            "profiling_note": (
                "Per-stage timers run inside the compiler. CLI wall time includes process startup; "
                "Cargo build and native execution are separate measurements."
            ),
        }
    )
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8")
    else:
        print(rendered, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
