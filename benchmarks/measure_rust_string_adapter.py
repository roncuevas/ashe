#!/usr/bin/env python3
"""Measure in-process Ashe-to-Rust String calls against direct Rust."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import platform
import random
import tempfile
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "benchmarks/fixtures/rust_string_adapter"
ITERATIONS = 5000
PAYLOAD_SIZES = (0, 16, 1024, 65536)


def run(command: list[str], *, env: dict[str, str] | None = None, cwd: Path | None = None) -> subprocess.CompletedProcess[bytes]:
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, cwd=cwd)
    if result.returncode:
        raise RuntimeError(
            f"command failed ({result.returncode}): {command!r}\n"
            f"stdout={result.stdout.decode(errors='replace')}\n"
            f"stderr={result.stderr.decode(errors='replace')}"
        )
    return result


def version(command: list[str]) -> str:
    return run(command).stdout.decode("utf-8", errors="replace").splitlines()[0]


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def run_sample(binary: Path, env: dict[str, str], expected_sample: bytes) -> tuple[float, int, float]:
    with tempfile.TemporaryFile() as stdout_file, tempfile.TemporaryFile() as stderr_file:
        pid = os.fork()
        if pid == 0:
            try:
                os.dup2(stdout_file.fileno(), 1)
                os.dup2(stderr_file.fileno(), 2)
                os.execvpe(str(binary), [str(binary)], env)
            except BaseException:
                os._exit(127)
        _, status, usage = os.wait4(pid, 0)
        stdout_file.seek(0)
        stderr_file.seek(0)
        stdout, stderr = stdout_file.read(), stderr_file.read()
    peak_rss = int(usage.ru_maxrss)
    if platform.system() == "Linux":
        peak_rss *= 1024
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) or stderr or not stdout.startswith(expected_sample + b"\n"):
        raise RuntimeError(
            f"invalid benchmark output from {binary}: wait_status={status}, "
            f"stdout={stdout[:256]!r}, stderr={stderr!r}"
        )
    metrics = stdout[len(expected_sample) + 1 :].decode("ascii", errors="replace").splitlines()
    if len(metrics) != 2 or not all(metric.isdigit() for metric in metrics):
        raise RuntimeError(f"missing in-process timing/allocation metrics: {metrics!r}")
    return float(metrics[0]) / ITERATIONS, peak_rss, float(metrics[1]) / ITERATIONS


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repeats", type=int, default=30)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.repeats < 5:
        parser.error("use at least five repeats")
    if platform.system() not in ("Darwin", "Linux"):
        raise RuntimeError("this benchmark currently supports macOS and Linux")

    fixture_hashes = {path.name: sha256(path) for path in sorted(FIXTURE.iterdir()) if path.is_file()}
    with tempfile.TemporaryDirectory(prefix="ashe-string-adapter-bench-") as temporary:
        temp = Path(temporary)
        adapter_source = FIXTURE / "rust_adapter.rs"
        adapter_binary = temp / ("libadapter.dylib" if platform.system() == "Darwin" else "libadapter.so")
        run(["rustc", "--edition=2024", "--crate-type=cdylib", "--crate-name=adapter", "-C", "opt-level=2", str(adapter_source), "-o", str(adapter_binary)])
        cli_build_started = time.perf_counter_ns()
        run(["cargo", "build", "--locked", "--release", "-p", "ashe-cli"], cwd=ROOT)
        ashe_cli = ROOT / "target/release/ashe"
        cli_build_ns = time.perf_counter_ns() - cli_build_started

        env = os.environ.copy()
        library_variable = "DYLD_LIBRARY_PATH" if platform.system() == "Darwin" else "LD_LIBRARY_PATH"
        env[library_variable] = str(temp)
        env["LIBRARY_PATH"] = str(temp)
        report_samples: dict[str, dict[str, list[dict[str, int | float]]]] = {}
        build_times: dict[str, dict[str, float]] = {}
        binary_hashes: dict[str, str] = {"rust_adapter": sha256(adapter_binary)}
        randomizer = random.Random(20261218)

        for size in PAYLOAD_SIZES:
            payload = "x" * size
            payload_bytes = payload.encode()
            expected_sample = ("normalized:" + payload).encode()
            sources = temp / f"case-{size}" / "Sources"
            sources.mkdir(parents=True)
            for name in ("Bridge.ashe", "main.ashe", "main.asheffi"):
                source = (FIXTURE / name).read_text(encoding="utf-8").replace("BENCH_PAYLOAD", payload)
                (sources / name).write_text(source, encoding="utf-8")

            ashe_binary = temp / f"ashe-{size}"
            started = time.perf_counter_ns()
            run([str(ashe_cli), "build", str(sources / "main.ashe"), "--release", "-o", str(ashe_binary)], env=env)
            ashe_build_ns = time.perf_counter_ns() - started
            direct_binary = temp / f"direct-{size}"
            direct_source = temp / f"direct-{size}.rs"
            direct_source.write_text(
                (FIXTURE / "rust_direct.rs").read_text(encoding="utf-8").replace("BENCH_PAYLOAD", payload),
                encoding="utf-8",
            )
            started = time.perf_counter_ns()
            run(["rustc", "--edition=2024", "-C", "opt-level=2", str(direct_source), "-L", f"native={temp}", "-l", "dylib=adapter", "-o", str(direct_binary)])
            direct_build_ns = time.perf_counter_ns() - started
            report_samples[str(size)] = {"ashe_bridge": [], "rust_direct": []}
            binaries = {"ashe_bridge": ashe_binary, "rust_direct": direct_binary}
            binary_hashes[f"ashe_{size}"] = sha256(ashe_binary)
            binary_hashes[f"rust_direct_{size}"] = sha256(direct_binary)
            for index in range(args.repeats):
                variants = ["ashe_bridge", "rust_direct"]
                randomizer.shuffle(variants)
                for variant in variants:
                    per_call_ns, peak_rss, rust_allocations_per_call = run_sample(
                        binaries[variant], env, expected_sample
                    )
                    ashe_allocations_per_call = 2 if variant == "ashe_bridge" else 0
                    report_samples[str(size)][variant].append(
                        {
                            "ns_per_call": per_call_ns,
                            "peak_rss_bytes": peak_rss,
                            "rust_allocations_per_call": rust_allocations_per_call,
                            "ashe_allocations_per_call": ashe_allocations_per_call,
                            "allocations_per_call": rust_allocations_per_call + ashe_allocations_per_call,
                        }
                    )
            build_times[str(size)] = {"ashe_program_ms": ashe_build_ns / 1_000_000, "rust_direct_ms": direct_build_ns / 1_000_000}

        summaries = {
            size: {
                variant: {
                    "p50_ns_per_call": statistics.median([float(s["ns_per_call"]) for s in values]),
                    "p95_ns_per_call": percentile([float(s["ns_per_call"]) for s in values], 0.95),
                    "peak_rss_max_bytes": max(int(s["peak_rss_bytes"]) for s in values),
                    "allocations_per_call_p50": statistics.median(
                        [float(s["allocations_per_call"]) for s in values]
                    ),
                    "allocations_per_call_p95": percentile(
                        [float(s["allocations_per_call"]) for s in values], 0.95
                    ),
                }
                for variant, values in variants.items()
            }
            for size, variants in report_samples.items()
        }
        report = {
            "schema_version": 2,
            "workload": {"description": "5000 synchronous String -> String calls; per-call interval and allocations counted inside each process after startup; Ashe path copies and releases returned buffers", "iterations": ITERATIONS, "payload_sizes_utf8_bytes": list(PAYLOAD_SIZES), "warmup_calls": 1, "stdout": "normalized:<payload>, measured elapsed nanoseconds, and allocation operations", "stderr": ""},
            "host": {"platform": platform.platform(), "system": platform.system(), "architecture": platform.machine()},
            "toolchain": {"rustc": version(["rustc", "--version"]), "cargo": version(["cargo", "--version"]), "clang": version(["clang", "--version"]), "ashe": version([str(ashe_cli), "--version"])},
            "build_elapsed_ms": {"ashe_cli": cli_build_ns / 1_000_000, **build_times},
            "fixtures_sha256": fixture_hashes,
            "binaries_sha256": binary_hashes,
            "samples": report_samples,
            "summary": summaries,
            "allocation_measurement": {"rust": "Measured allocator operations (alloc and realloc) with a benchmark-only counting GlobalAlloc in the direct executable and sidecar.", "ashe": "Two successful Ashe malloc operations per returned String (byte copy and descriptor), counted by the ASan/UBSan allocation-injection test.", "scope": "Counts apply to the successful fixture path and exclude process startup and warmup."},
            "limitations": ["The measured interval excludes process startup and includes the clock reads at its boundaries.", "Each call is synchronous and single-threaded; results are specific to this adapter, compiler, target, allocator, and workload.", "Peak RSS is process-level; allocation counts are scoped to the measured success path and exclude loader/runtime setup.", "Compare only matching host, target, compiler, profile, and fixture hashes; this is not a general Rust crate import benchmark."],
        }
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(summaries, indent=2))


if __name__ == "__main__":
    main()
