#!/usr/bin/env python3
"""Measure the v0.5 package-test command with exact-output validation."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import platform
import statistics
import subprocess
import sys
from pathlib import Path

from measure_cli import compiler_source_hash, repository_revision


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BINARY = ROOT / "target" / "debug" / "ashe"
DEFAULT_PACKAGE = ROOT / "benchmarks" / "fixtures" / "packages" / "v0.5-foundation"
EXPECTED_STDOUT = (
    "PASS Tests/Arithmetic.ashe\n"
    "PASS Tests/Text.ashe\n"
    "All 2 Ashe tests passed\n"
)
WORKER = r"""
import json, os, resource, subprocess, sys, time
binary, package = sys.argv[1:]
started = time.perf_counter()
result = subprocess.run([binary, "test", "--locked"], cwd=package, capture_output=True)
elapsed = time.perf_counter() - started
usage = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
peak = int(usage if sys.platform == "darwin" else usage * 1024)
print(json.dumps({"returncode": result.returncode, "seconds": elapsed, "peak_child_rss_bytes": peak,
                  "stdout": result.stdout.decode(errors="replace"),
                  "stderr": result.stderr.decode(errors="replace")}))
"""


def percentile(samples: list[float], fraction: float) -> float:
    return sorted(samples)[max(0, math.ceil(fraction * len(samples)) - 1)]


def measure(binary: Path, package: Path) -> dict[str, object]:
    result = subprocess.run(
        [sys.executable, "-c", WORKER, str(binary), str(package)],
        capture_output=True,
        text=True,
        check=True,
    )
    record = json.loads(result.stdout)
    if record["returncode"] != 0 or record["stdout"] != EXPECTED_STDOUT or record["stderr"]:
        raise RuntimeError(f"test command output changed: {record}")
    return record


def version(command: list[str]) -> str | None:
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    return (result.stdout or result.stderr).splitlines()[0] if result.returncode == 0 else None


def tree_hash(directory: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(item for item in directory.rglob("*") if item.is_file()):
        relative = path.relative_to(directory).as_posix().encode()
        content = path.read_bytes()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(len(content).to_bytes(8, "big"))
        digest.update(content)
    return digest.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--package", type=Path, default=DEFAULT_PACKAGE)
    parser.add_argument("--warmup", type=int, default=2)
    parser.add_argument("--repeats", type=int, default=15)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.warmup < 0 or args.repeats < 1:
        parser.error("warmup must be nonnegative and repeats must be positive")
    binary, package = args.binary.resolve(), args.package.resolve()
    if not binary.is_file() or not (package / "Package.lock").is_file():
        parser.error("build the CLI and establish Package.lock before measuring")

    for _ in range(args.warmup):
        measure(binary, package)
    records = [measure(binary, package) for _ in range(args.repeats)]
    times = [float(record["seconds"]) for record in records]
    memory = [int(record["peak_child_rss_bytes"]) for record in records]
    report = {
        "schema_version": 1,
        "benchmark": "ashe test --locked package integration latency",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "host": {
            "system": platform.platform(),
            "machine": platform.machine(),
            "processor": platform.processor(),
        },
        "toolchain": {
            "rustc": version(["rustc", "--version"]),
            "cargo": version(["cargo", "--version"]),
            "clang": version(["clang", "--version"]),
            "python": platform.python_version(),
        },
        "binary": str(binary.relative_to(ROOT)) if binary.is_relative_to(ROOT) else binary.name,
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "repository_revision": repository_revision(),
        "compiler_source_sha256": compiler_source_hash(ROOT),
        "bundled_std_sha256": tree_hash(ROOT / "std"),
        "package_fixture_sha256": tree_hash(package),
        "package_fixture": str(package.relative_to(ROOT)) if package.is_relative_to(ROOT) else package.name,
        "repeats": args.repeats,
        "warmups": args.warmup,
        "stdout": EXPECTED_STDOUT,
        "samples_seconds": times,
        "p50_seconds": statistics.median(times),
        "p95_seconds": percentile(times, 0.95),
        "peak_child_rss_samples_bytes": memory,
        "p50_peak_child_rss_bytes": int(statistics.median(memory)),
        "p95_peak_child_rss_bytes": percentile(memory, 0.95),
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
