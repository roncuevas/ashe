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


def compiler_source_hash(workspace: Path = ROOT) -> str:
    """Hash Rust workspace inputs, including uncommitted and untracked crate files."""
    inputs = [workspace / "Cargo.toml", workspace / "Cargo.lock"]
    inputs.extend(path for path in (workspace / "crates").rglob("*") if path.is_file())
    digest = hashlib.sha256()
    for path in sorted(inputs):
        relative = path.relative_to(workspace).as_posix().encode()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        content = path.read_bytes()
        digest.update(len(content).to_bytes(8, "big"))
        digest.update(content)
    return digest.hexdigest()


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


def profile_environment() -> dict[str, str]:
    environment = os.environ.copy()
    environment["ASHE_PROFILE_TIMINGS"] = "1"
    return environment


def parse_profile_stages(stderr: str) -> dict[str, int]:
    stages: dict[str, int] = {}
    for line in stderr.splitlines():
        if not line.startswith("ASHE_PROFILE_STAGE\t"):
            continue
        _, name, elapsed = line.split("\t", maxsplit=2)
        if name in stages:
            raise RuntimeError(f"duplicate compiler profiling stage: {name}")
        stages[name] = int(elapsed)
    return stages


def validate_expected_output(
    binary: Path,
    fixture: Path,
    executable: Path,
    release: bool,
) -> tuple[str, str]:
    expected_path = fixture.with_suffix(".stdout")
    if not expected_path.is_file():
        raise SystemExit(
            f"missing expected-output file for benchmark fixture: {expected_path}"
        )
    expected = expected_path.read_text(encoding="utf-8")
    build = cli_command(binary, "build", fixture, executable, release)
    measurement = measure_command(build)
    require_success(measurement, build)
    if not executable.is_file():
        raise SystemExit(f"build did not create an executable for {fixture}")
    execution = measure_command([str(executable)])
    require_success(execution, [str(executable)])
    if execution["stdout"] != expected:
        raise SystemExit(
            f"benchmark fixture {fixture} produced unexpected stdout:\n"
            f"expected: {expected!r}\nactual:   {execution['stdout']!r}"
        )
    if execution["stderr"]:
        raise SystemExit(
            f"benchmark fixture {fixture} wrote to stderr:\n{execution['stderr']}"
        )
    return hashlib.sha256(expected.encode()).hexdigest(), hashlib.sha256(
        str(execution["stdout"]).encode()
    ).hexdigest()


def summarize_profile_stages(samples: list[dict[str, int]]) -> dict[str, object]:
    names = sorted({name for sample in samples for name in sample})
    summary: dict[str, object] = {}
    for name in names:
        values = [sample[name] for sample in samples if name in sample]
        summary[name] = {
            "sample_count": len(values),
            "samples_ns": values,
            "p50_ns": int(statistics.median(values)),
            "p95_ns": percentile(values, 0.95),
        }
    return summary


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
    parser.add_argument("--compiler-source-label")
    parser.add_argument("--compiler-source-commit")
    parser.add_argument("--compiler-source-sha256")
    parser.add_argument(
        "--profile-stages",
        action="store_true",
        help="collect internal compiler-stage durations from ASHE_PROFILE_TIMINGS",
    )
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
            profile_env = profile_environment() if args.profile_stages else None
            profile_samples = []

            if args.mode == "run":
                setup = measure_command(build_command, env=profile_env)
                require_success(setup, build_command)
                if not executable.is_file():
                    raise SystemExit(f"build did not create an executable for {fixture}")
                expected_path = fixture.with_suffix(".stdout")
                if not expected_path.is_file():
                    raise SystemExit(
                        f"missing expected-output file for benchmark fixture: {expected_path}"
                    )
                expected_stdout = expected_path.read_text(encoding="utf-8")
                profile_samples.append(parse_profile_stages(str(setup["stderr"])))
                command = [str(executable)]
            else:
                expected_stdout_hash, observed_stdout_hash = validate_expected_output(
                    args.binary.resolve(), fixture, executable, args.release
                )
                executable.unlink()
                command = cli_command(
                    args.binary.resolve(), args.mode, fixture, executable, args.release
                )
            if args.mode != "run":
                expected_stdout = fixture.with_suffix(".stdout").read_text(encoding="utf-8")

            for _ in range(args.warmup):
                if args.mode == "build" and executable.exists():
                    executable.unlink()
                warmup = measure_command(command, env=profile_env)
                require_success(warmup, command)
                if args.mode == "run" and (
                    warmup["stdout"] != expected_stdout or warmup["stderr"]
                ):
                    raise SystemExit(f"warmup run output mismatch for {fixture}")

            timings = []
            peak_rss_samples = []
            binary_sizes = []
            for _ in range(args.repeats):
                if args.mode == "build" and executable.exists():
                    executable.unlink()
                measurement = measure_command(command, env=profile_env)
                require_success(measurement, command)
                if args.mode == "run" and (
                    measurement["stdout"] != expected_stdout or measurement["stderr"]
                ):
                    raise SystemExit(f"measured run output mismatch for {fixture}")
                timings.append(float(measurement["elapsed_seconds"]))
                peak_rss_samples.append(int(measurement["peak_rss_bytes"]))
                if args.profile_stages and args.mode != "run":
                    stages = parse_profile_stages(str(measurement["stderr"]))
                    if not stages:
                        raise SystemExit(
                            f"no compiler profiling stages received for {fixture}"
                        )
                    profile_samples.append(stages)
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
                "expected_stdout_sha256": expected_stdout_hash
                if args.mode != "run"
                else hashlib.sha256(expected_stdout.encode()).hexdigest(),
                "observed_stdout_sha256": observed_stdout_hash
                if args.mode != "run"
                else hashlib.sha256(expected_stdout.encode()).hexdigest(),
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
            if args.profile_stages:
                if args.mode == "run" and not profile_samples[0]:
                    raise SystemExit(
                        f"no compiler profiling stages received for {fixture} build"
                    )
                record["compiler_stages"] = summarize_profile_stages(profile_samples)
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
        "commit": args.compiler_source_commit or repository_revision(),
        "harness_repository_commit": repository_revision(),
        "compiler_source_label": args.compiler_source_label
        or ("current worktree" if args.binary.resolve() == DEFAULT_BINARY.resolve() else None),
        "compiler_source_commit": args.compiler_source_commit
        or (repository_revision() if args.binary.resolve() == DEFAULT_BINARY.resolve() else None),
        "compiler_source_sha256": args.compiler_source_sha256
        or (
            compiler_source_hash()
            if args.binary.resolve() == DEFAULT_BINARY.resolve()
            else None
        ),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "host_label": args.host_label,
        "python_version": sys.version.split()[0],
        "rustc_version": command_version("rustc", "--version"),
        "clang_version": command_version("clang", "--version"),
        "warmup_runs": args.warmup,
        "measured_runs": args.repeats,
        "profile_stages": args.profile_stages,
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
