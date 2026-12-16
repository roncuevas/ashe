#!/usr/bin/env python3
"""Measure Ashe check, build, and native run latency on fixed fixtures."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", str(ROOT / "target")))
if not DEFAULT_TARGET_DIR.is_absolute():
    DEFAULT_TARGET_DIR = ROOT / DEFAULT_TARGET_DIR
DEFAULT_BINARY = DEFAULT_TARGET_DIR / "debug" / "ashe"
DEFAULT_FIXTURES = sorted((ROOT / "benchmarks" / "fixtures" / "ashe").glob("*.ashe"))
MEASUREMENT_WORKER = r"""
import json
import resource
import subprocess
import sys
import time

command = json.loads(sys.argv[1])
started = time.perf_counter()
result = subprocess.run(command, capture_output=True, check=False)
elapsed = time.perf_counter() - started
usage = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
peak_rss_bytes = int(usage if sys.platform == "darwin" else usage * 1024)
print(json.dumps({
    "returncode": result.returncode,
    "elapsed_seconds": elapsed,
    "peak_rss_bytes": peak_rss_bytes,
    "stdout": result.stdout.decode(errors="replace"),
    "stderr": result.stderr.decode(errors="replace"),
}))
"""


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


def repository_revision(workspace: Path = ROOT) -> str | None:
    git = shutil.which("git")
    if git is None:
        return None
    result = subprocess.run(
        [git, "rev-parse", "HEAD"], cwd=workspace, capture_output=True, text=True, check=False
    )
    if result.returncode:
        return None
    return result.stdout.strip() or None


def measure_command(
    command: list[str], env: dict[str, str] | None = None
) -> dict[str, int | float | str]:
    """Measure one child in isolation so RUSAGE_CHILDREN is per sample."""
    worker = subprocess.run(
        [sys.executable, "-c", MEASUREMENT_WORKER, json.dumps(command)],
        capture_output=True,
        text=True,
        check=False,
        env=env,
    )
    if worker.returncode:
        raise RuntimeError(worker.stderr.strip() or "benchmark measurement worker failed")
    return json.loads(worker.stdout)


def require_success(measurement: dict[str, int | float | str], command: list[str]) -> None:
    if measurement["returncode"]:
        details = str(measurement["stderr"] or measurement["stdout"])
        raise SystemExit(f"command failed ({measurement['returncode']}): {command}\n{details}")


def cli_command(
    binary: Path,
    mode: str,
    fixture: Path,
    output: Path,
    release: bool,
) -> list[str]:
    if mode == "check":
        return [str(binary), "check", str(fixture)]
    command = [str(binary), "build", str(fixture), "-o", str(output)]
    if release:
        command.append("--release")
    return command


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--fixture", type=Path, action="append", dest="fixtures")
    parser.add_argument("--mode", choices=("check", "build", "run"), default="check")
    parser.add_argument("--release", action="store_true", help="use Clang -O2 for build/run")
    parser.add_argument("--host-label", help="additional host detail (for example, container/emulation)")
    parser.add_argument("--warmup", type=int, default=2)
    parser.add_argument("--repeats", type=int, default=15)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()

    if os.name != "posix":
        parser.error("peak RSS measurement currently requires POSIX wait/resource APIs")
    if args.mode == "check" and args.release:
        parser.error("--release applies only to build and run modes")
    if args.warmup < 0 or args.repeats < 1:
        parser.error("--warmup must be nonnegative and --repeats must be positive")
    if not args.binary.is_file():
        parser.error(f"compiler binary does not exist: {args.binary}")
    fixtures = [fixture.resolve() for fixture in (args.fixtures or DEFAULT_FIXTURES)]
    if not fixtures:
        parser.error("no Ashe benchmark fixtures were found")

    records = []
    for index, fixture in enumerate(fixtures):
        source = fixture.read_bytes()
        with tempfile.TemporaryDirectory(prefix="ashe-benchmark-") as temporary:
            executable = Path(temporary) / f"program-{index}"
            build_command = cli_command(args.binary.resolve(), "build", fixture, executable, args.release)
            setup = None

            if args.mode == "run":
                setup = measure_command(build_command)
                require_success(setup, build_command)
                if not executable.is_file():
                    raise SystemExit(f"build did not create an executable for {fixture}")
                command = [str(executable)]
            else:
                command = cli_command(
                    args.binary.resolve(), args.mode, fixture, executable, args.release
                )

            for _ in range(args.warmup):
                if args.mode == "build" and executable.exists():
                    executable.unlink()
                warmup = measure_command(command)
                require_success(warmup, command)

            timings = []
            peak_rss_samples = []
            binary_sizes = []
            for _ in range(args.repeats):
                if args.mode == "build" and executable.exists():
                    executable.unlink()
                measurement = measure_command(command)
                require_success(measurement, command)
                timings.append(float(measurement["elapsed_seconds"]))
                peak_rss_samples.append(int(measurement["peak_rss_bytes"]))
                if args.mode == "build":
                    if not executable.is_file():
                        raise SystemExit(f"build did not create an executable for {fixture}")
                    binary_sizes.append(executable.stat().st_size)

            record: dict[str, object] = {
                "fixture": (
                    fixture.relative_to(ROOT).as_posix()
                    if fixture.is_relative_to(ROOT)
                    else fixture.name
                ),
                "sha256": hashlib.sha256(source).hexdigest(),
                "source_bytes": len(source),
                "samples_seconds": timings,
                "p50_seconds": statistics.median(timings),
                "p95_seconds": percentile(timings, 0.95),
                "peak_rss_samples_bytes": peak_rss_samples,
                "p50_peak_rss_bytes": int(statistics.median(peak_rss_samples)),
                "p95_peak_rss_bytes": percentile(peak_rss_samples, 0.95),
            }
            if args.mode == "build":
                record["binary_size_samples_bytes"] = binary_sizes
                record["binary_size_bytes"] = int(statistics.median(binary_sizes))
            if setup is not None:
                record["build_setup"] = {
                    "seconds": setup["elapsed_seconds"],
                    "peak_rss_bytes": setup["peak_rss_bytes"],
                    "binary_size_bytes": executable.stat().st_size,
                }
            records.append(record)

    report = {
        "schema_version": 2,
        "benchmark": f"ashe {args.mode} process latency and peak RSS",
        "mode": args.mode,
        "profile": "release" if args.release else "debug",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "binary": (
            args.binary.resolve().relative_to(ROOT).as_posix()
            if args.binary.resolve().is_relative_to(ROOT)
            else args.binary.resolve().name
        ),
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "commit": repository_revision(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "host_label": args.host_label,
        "python_version": sys.version.split()[0],
        "rustc_version": command_version("rustc", "--version"),
        "clang_version": command_version("clang", "--version"),
        "warmup_runs": args.warmup,
        "measured_runs": args.repeats,
        "peak_rss_method": "POSIX RUSAGE_CHILDREN; bytes on macOS, KiB converted to bytes elsewhere",
        "records": records,
        "limitations": [
            "Includes target process startup; build also includes LLVM IR emission, Clang, and linking.",
            "Peak RSS is the maximum reported for the process/children, not summed simultaneous tree RSS.",
            "Run mode measures native executable startup and fixture runtime after one separately recorded build.",
            "Fixtures are small smoke workloads; compare only matching source hashes, profiles, and toolchains.",
            "Does not measure incremental builds, allocations, LLM tokens, or cross-language equivalents.",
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
