#!/usr/bin/env python3
"""Measure output-checked C ABI calls against equivalent native Ashe calls."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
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


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "benchmarks" / "fixtures" / "ffi"
DEFAULT_BINARY = ROOT / "target" / "debug" / "ashe"
VARIANTS = ("native_call", "foreign_call")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(command: list[str]) -> str | None:
    try:
        result = subprocess.run(command, capture_output=True, text=True, check=False)
    except OSError:
        return None
    if result.returncode != 0:
        return None
    return (result.stdout or result.stderr).splitlines()[0]


def require_success(result: subprocess.CompletedProcess[bytes], description: str) -> None:
    if result.returncode != 0:
        raise SystemExit(
            f"{description} failed (status {result.returncode}):\n"
            f"stdout: {result.stdout.decode(errors='replace')}\n"
            f"stderr: {result.stderr.decode(errors='replace')}"
        )


def percentile(samples: list[float], fraction: float) -> float:
    return sorted(samples)[math.ceil(fraction * len(samples)) - 1]


def run_checked(command: list[str], expected: bytes, env: dict[str, str], description: str) -> float:
    started = time.perf_counter_ns()
    result = subprocess.run(command, capture_output=True, check=False, env=env)
    elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
    require_success(result, description)
    if result.stdout != expected or result.stderr:
        raise SystemExit(
            f"{description} had unexpected output:\n"
            f"stdout: {result.stdout.decode(errors='replace')!r}\n"
            f"stderr: {result.stderr.decode(errors='replace')!r}"
        )
    return elapsed_ms


def add_search_path(environment: dict[str, str], variable: str, path: Path) -> None:
    existing = environment.get(variable)
    environment[variable] = str(path) if not existing else f"{path}{os.pathsep}{existing}"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--warmup", type=int, default=2)
    parser.add_argument("--repeats", type=int, default=30)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.warmup < 0 or args.repeats < 5:
        parser.error("--warmup must be non-negative and --repeats must be at least 5")
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error(f"Ashe CLI binary does not exist: {binary}; run cargo build -p ashe-cli")

    expected = {name: (FIXTURES / f"{name}.stdout").read_bytes() for name in VARIANTS}
    sources = {name: FIXTURES / f"{name}.ashe" for name in VARIANTS}
    clang = ["clang"]
    samples = {name: [] for name in VARIANTS}
    paired_deltas: list[float] = []
    paired_ratios: list[float] = []

    with tempfile.TemporaryDirectory(prefix="ashe-ffi-boundary-") as temporary:
        stage = Path(temporary)
        library = stage / ("libashe_ffi_bench.dylib" if platform.system() == "Darwin" else "libashe_ffi_bench.so")
        c_command = clang + ["-O0"]
        if platform.system() == "Darwin":
            c_command += ["-dynamiclib"]
        else:
            c_command += ["-fPIC", "-shared"]
        c_command += [str(FIXTURES / "fixture.c"), "-o", str(library)]
        c_build = subprocess.run(c_command, capture_output=True, check=False)
        require_success(c_build, "building the C ABI fixture")

        environment = os.environ.copy()
        add_search_path(environment, "LIBRARY_PATH", stage)
        add_search_path(
            environment,
            "DYLD_LIBRARY_PATH" if platform.system() == "Darwin" else "LD_LIBRARY_PATH",
            stage,
        )

        executables = {}
        for name in VARIANTS:
            executable = stage / name
            build = subprocess.run(
                [str(binary), "build", str(sources[name]), "-o", str(executable)],
                capture_output=True,
                check=False,
                env=environment,
            )
            require_success(build, f"building {name}")
            if not executable.is_file():
                raise SystemExit(f"build did not create {executable}")
            run_checked([str(executable)], expected[name], environment, f"validating {name}")
            executables[name] = executable

        for index in range(args.warmup):
            order = VARIANTS if index % 2 == 0 else tuple(reversed(VARIANTS))
            for name in order:
                run_checked(
                    [str(executables[name])], expected[name], environment, f"warming {name}"
                )

        for index in range(args.repeats):
            order = VARIANTS if index % 2 == 0 else tuple(reversed(VARIANTS))
            pair = {}
            for name in order:
                elapsed = run_checked(
                    [str(executables[name])], expected[name], environment, f"measuring {name}"
                )
                samples[name].append(elapsed)
                pair[name] = elapsed
            paired_deltas.append(pair["foreign_call"] - pair["native_call"])
            paired_ratios.append(pair["foreign_call"] / pair["native_call"])

        bootstrap_rng = random.Random(20261218)
        bootstrap_medians = [
            statistics.median(bootstrap_rng.choices(paired_deltas, k=len(paired_deltas)))
            for _ in range(20_000)
        ]
        bootstrap_medians.sort()
        report = {
            "benchmark": "C scalar boundary call versus native Ashe call",
            "timestamp_utc": datetime.now(timezone.utc).isoformat(),
            "platform": platform.platform(),
            "machine": platform.machine(),
            "rustc_version": tool_version(["rustc", "--version"]),
            "cargo_version": tool_version(["cargo", "--version"]),
            "clang_version": tool_version(["clang", "--version"]),
            "profile": "Debug (-O0)",
            "iterations": 5_000_000,
            "c_fixture_optimization": "-O0",
            "expected_stdout": "12499997500000\n",
            "stderr": "empty",
            "exit_status": 0,
            "warmups_per_variant": args.warmup,
            "samples_per_variant": args.repeats,
            "timing_scope": "process launch, loop/calls, and output; compilation excluded",
            "order": "interleaved by round, alternating native-first and foreign-first",
            "fixture_sha256": {
                f"{name}.ashe": sha256(sources[name]) for name in VARIANTS
            }
            | {"fixture.c": sha256(FIXTURES / "fixture.c")},
            "executable_sha256": {
                name: sha256(executables[name]) for name in VARIANTS
            },
            "library_sha256": sha256(library),
            "native_samples_ms": samples["native_call"],
            "foreign_samples_ms": samples["foreign_call"],
            "summary": {
                "native_p50_ms": statistics.median(samples["native_call"]),
                "native_p95_ms": percentile(samples["native_call"], 0.95),
                "foreign_p50_ms": statistics.median(samples["foreign_call"]),
                "foreign_p95_ms": percentile(samples["foreign_call"], 0.95),
                "paired_median_delta_ms": statistics.median(paired_deltas),
                "paired_median_delta_bootstrap_95_percent_interval_ms": [
                    bootstrap_medians[499], bootstrap_medians[19499]
                ],
                "paired_median_ratio_foreign_over_native": statistics.median(paired_ratios),
                "bootstrap_replicates": 20_000,
                "bootstrap_seed": 20261218,
            },
            "limitations": [
                "Debug process-level comparison only; it is not an isolated per-call cost or a Release guarantee.",
                "Includes executable startup and measures one workload on one host.",
                "Treat small differences as a baseline observation, not proof that one call convention is faster.",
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
