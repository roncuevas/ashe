#!/usr/bin/env python3
"""Measure warm `ashe check` process latency on fixed source fixtures."""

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
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BINARY = ROOT / "target" / "debug" / "ashe"
DEFAULT_FIXTURES = sorted((ROOT / "benchmarks" / "fixtures" / "ashe").glob("*.ashe"))


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def command_version(name: str, argument: str) -> str | None:
    executable = shutil.which(name)
    if executable is None:
        return None
    result = subprocess.run(
        [executable, argument], capture_output=True, text=True, check=False, timeout=10
    )
    if result.returncode:
        return None
    return (result.stdout or result.stderr).splitlines()[0]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--fixture", type=Path, action="append", dest="fixtures")
    parser.add_argument("--warmup", type=int, default=2)
    parser.add_argument("--repeats", type=int, default=15)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()

    if args.warmup < 0 or args.repeats < 1:
        parser.error("--warmup must be nonnegative and --repeats must be positive")
    if not args.binary.is_file():
        parser.error(f"compiler binary does not exist: {args.binary}")
    fixtures = [fixture.resolve() for fixture in (args.fixtures or DEFAULT_FIXTURES)]
    if not fixtures:
        parser.error("no Ashe benchmark fixtures were found")

    records = []
    for fixture in fixtures:
        source = fixture.read_bytes()
        command = [str(args.binary), "check", str(fixture)]
        for _ in range(args.warmup):
            result = subprocess.run(command, capture_output=True, check=False)
            if result.returncode:
                raise SystemExit(result.stderr.decode(errors="replace"))

        samples = []
        for _ in range(args.repeats):
            started = time.perf_counter()
            result = subprocess.run(command, capture_output=True, check=False)
            elapsed = time.perf_counter() - started
            if result.returncode:
                raise SystemExit(result.stderr.decode(errors="replace"))
            samples.append(elapsed)

        records.append(
            {
                "fixture": (
                    fixture.relative_to(ROOT).as_posix()
                    if fixture.is_relative_to(ROOT)
                    else fixture.name
                ),
                "sha256": hashlib.sha256(source).hexdigest(),
                "source_bytes": len(source),
                "samples_seconds": samples,
                "p50_seconds": statistics.median(samples),
                "p95_seconds": percentile(samples, 0.95),
            }
        )

    report = {
        "schema_version": 1,
        "benchmark": "warm ashe check process latency",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "binary": (
            args.binary.resolve().relative_to(ROOT).as_posix()
            if args.binary.resolve().is_relative_to(ROOT)
            else args.binary.resolve().name
        ),
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python_version": sys.version.split()[0],
        "rustc_version": command_version("rustc", "--version"),
        "clang_version": command_version("clang", "--version"),
        "warmup_runs": args.warmup,
        "measured_runs": args.repeats,
        "records": records,
        "limitations": [
            "Includes process startup and full CLI check, not isolated lexer time.",
            "Does not measure allocations, peak memory, LLM tokens, or generated program runtime.",
            "Compare only runs with matching fixture hashes and toolchain metadata.",
        ],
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
