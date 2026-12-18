#!/usr/bin/env python3
"""Measure process-level Ashe-to-Rust String calls against direct Rust."""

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


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "benchmarks/fixtures/rust_string_adapter"
ITERATIONS = 5000
EXPECTED = (FIXTURE / "expected.stdout").read_bytes()


def run(
    command: list[str], *, env: dict[str, str] | None = None, cwd: Path | None = None
) -> subprocess.CompletedProcess[bytes]:
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, cwd=cwd)
    if result.returncode:
        raise RuntimeError(
            f"command failed ({result.returncode}): {command!r}\n"
            f"stdout={result.stdout.decode(errors='replace')}\n"
            f"stderr={result.stderr.decode(errors='replace')}"
        )
    return result


def version(command: list[str]) -> str:
    result = run(command)
    return result.stdout.decode("utf-8", errors="replace").splitlines()[0]


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def run_sample(binary: Path, env: dict[str, str], sample_dir: Path) -> tuple[float, int]:
    if platform.system() not in ("Darwin", "Linux"):
        raise RuntimeError("this benchmark currently supports macOS and Linux")
    stdout_path = sample_dir.with_suffix(".stdout")
    stderr_path = sample_dir.with_suffix(".stderr")
    stdout_fd = os.open(stdout_path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    stderr_fd = os.open(stderr_path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    started = time.perf_counter_ns()
    pid = os.fork()
    if pid == 0:
        try:
            os.dup2(stdout_fd, 1)
            os.dup2(stderr_fd, 2)
            os.close(stdout_fd)
            os.close(stderr_fd)
            os.execve(binary, [str(binary)], env)
        except BaseException:
            os._exit(127)
    os.close(stdout_fd)
    os.close(stderr_fd)
    _, wait_status, usage = os.wait4(pid, 0)
    elapsed_ns = time.perf_counter_ns() - started
    stdout = stdout_path.read_bytes()
    stderr = stderr_path.read_bytes()
    if not os.WIFEXITED(wait_status) or os.WEXITSTATUS(wait_status) != 0 or stdout != EXPECTED or stderr:
        raise RuntimeError(
            f"invalid benchmark output from {binary}: wait_status={wait_status}, "
            f"stdout={stdout!r}, stderr={stderr!r}"
        )
    peak_rss = int(usage.ru_maxrss)
    if platform.system() == "Linux":
        peak_rss *= 1024
    return elapsed_ns / 1_000_000, peak_rss


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repeats", type=int, default=30)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.repeats < 5:
        parser.error("use at least five repeats")

    fixture_hashes = {path.name: sha256(path) for path in sorted(FIXTURE.iterdir()) if path.is_file()}
    with tempfile.TemporaryDirectory(prefix="ashe-string-adapter-bench-") as temporary:
        temp = Path(temporary)
        sources = temp / "Sources"
        sources.mkdir()
        for name in ("Bridge.ashe", "main.ashe", "main.asheffi"):
            (sources / name).write_bytes((FIXTURE / name).read_bytes())

        adapter_source = FIXTURE / "rust_adapter.rs"
        direct_source = FIXTURE / "rust_direct.rs"
        ashe_binary = temp / "ashe_bench"
        direct_binary = temp / "rust_direct"
        library_path = temp / ("libadapter.dylib" if platform.system() == "Darwin" else "libadapter.so")

        started = time.perf_counter_ns()
        run(
            ["cargo", "build", "--locked", "--release", "-p", "ashe-cli"],
            env=os.environ.copy(),
            cwd=ROOT,
        )
        ashe_cli = ROOT / "target/release/ashe"
        rust_adapter = run([
            "rustc", "--edition=2024", "--crate-type=cdylib", "--crate-name=adapter",
            "-C", "opt-level=2", str(adapter_source), "--out-dir", str(temp),
        ])
        _ = rust_adapter
        adapter_build_ns = time.perf_counter_ns() - started

        build_env = os.environ.copy()
        build_env["LIBRARY_PATH"] = str(temp)
        started = time.perf_counter_ns()
        run([str(ashe_cli), "build", str(sources / "main.ashe"), "--release", "-o", str(ashe_binary)], env=build_env)
        ashe_build_ns = time.perf_counter_ns() - started

        started = time.perf_counter_ns()
        run(["rustc", "--edition=2024", "-C", "opt-level=2", str(direct_source), "-o", str(direct_binary)])
        direct_build_ns = time.perf_counter_ns() - started

        env = os.environ.copy()
        env["DYLD_LIBRARY_PATH" if platform.system() == "Darwin" else "LD_LIBRARY_PATH"] = str(temp)
        samples: dict[str, list[dict[str, int | float]]] = {"ashe_bridge": [], "rust_direct": []}
        order = ["ashe_bridge", "rust_direct"]
        randomizer = random.Random(20261218)
        for index in range(args.repeats):
            round_order = order.copy()
            randomizer.shuffle(round_order)
            for variant in round_order:
                binary = ashe_binary if variant == "ashe_bridge" else direct_binary
                elapsed_ms, peak_rss = run_sample(binary, env, temp / f"sample-{index}-{variant}")
                samples[variant].append({"elapsed_ms": elapsed_ms, "peak_rss_bytes": peak_rss})

        report = {
            "schema_version": 1,
            "workload": {
                "description": "5000 calls for a 12-byte prefix plus UTF-8 payload, result copied/released on Ashe path",
                "iterations": ITERATIONS,
                "payload_utf8_bytes": len("payload 🌎".encode()),
                "expected_stdout": EXPECTED.decode(),
                "stderr": "",
            },
            "host": {"platform": platform.platform(), "system": platform.system(), "architecture": platform.machine()},
            "toolchain": {
                "rustc": version(["rustc", "--version"]),
                "cargo": version(["cargo", "--version"]),
                "clang": version(["clang", "--version"]),
                "ashe": version([str(ashe_cli), "--version"]),
            },
            "build_elapsed_ms": {
                "adapter_and_cli": adapter_build_ns / 1_000_000,
                "ashe_program": ashe_build_ns / 1_000_000,
                "rust_direct": direct_build_ns / 1_000_000,
            },
            "fixtures_sha256": fixture_hashes,
            "binaries_sha256": {"ashe_program": sha256(ashe_binary), "rust_direct": sha256(direct_binary), "rust_adapter": sha256(library_path)},
            "samples": samples,
            "summary": {
                name: {
                    "p50_ms": statistics.median([float(sample["elapsed_ms"]) for sample in values]),
                    "p95_ms": percentile([float(sample["elapsed_ms"]) for sample in values], 0.95),
                    "peak_rss_max_bytes": max(int(sample["peak_rss_bytes"]) for sample in values),
                }
                for name, values in samples.items()
            },
            "limitations": [
                "Process-level timing includes executable startup and does not isolate per-call overhead.",
                "Rust cdylib is shared by the Ashe adapter and the fixture only; this is not a general crate-import benchmark.",
                "Peak RSS is process-level; allocation counts are not measured.",
                "Compare only matching host, target, compiler, profile, and fixture hashes.",
            ],
        }
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report["summary"], indent=2))


if __name__ == "__main__":
    main()
