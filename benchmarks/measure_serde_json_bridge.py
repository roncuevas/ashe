#!/usr/bin/env python3
"""Measure generated Ashe -> serde_json calls against direct serde_json."""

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
ITERATIONS = 5000
PAYLOAD_SIZES = (4, 16, 1024, 65536)


def run(command: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[bytes]:
    result = subprocess.run(command, cwd=cwd, env=env, capture_output=True)
    if result.returncode:
        raise RuntimeError(
            f"command failed ({result.returncode}): {command!r}\n"
            f"stdout={result.stdout.decode(errors='replace')}\n"
            f"stderr={result.stderr.decode(errors='replace')}"
        )
    return result


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def version(command: list[str]) -> str:
    return run(command).stdout.decode(errors="replace").splitlines()[0]


def percentile(samples: list[float], fraction: float) -> float:
    return sorted(samples)[max(0, math.ceil(fraction * len(samples)) - 1)]


def rust_string(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def ashe_string(value: str) -> str:
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def run_sample(binary: Path, env: dict[str, str], expected: bytes) -> tuple[float, int, float]:
    import resource
    import signal
    import tempfile as tempfile_module

    with tempfile_module.TemporaryFile() as stdout_file, tempfile_module.TemporaryFile() as stderr_file:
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
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) or stderr:
        raise RuntimeError(f"invalid run of {binary}: status={status}, stderr={stderr[:512]!r}")
    lines = stdout.splitlines()
    if not lines or lines[0] != expected or len(lines) != 3 or not lines[1].isdigit() or not lines[2].isdigit():
        raise RuntimeError(f"unexpected benchmark output from {binary}: {stdout[:256]!r}")
    peak_rss = int(usage.ru_maxrss)
    if platform.system() == "Linux":
        peak_rss *= 1024
    elapsed_ns = int(lines[1])
    allocation_count = int(lines[2])
    return elapsed_ns / ITERATIONS, peak_rss, allocation_count / ITERATIONS


def recipe_text() -> str:
    return '''format = "ashe-bridge"
version = 1
module = "JSON"
max_payload_bytes = 16777216

[dependency]
crate = "serde_json"
version = "=1.0.157"
default_features = false
features = ["std"]

[operation]
recipe = "serde_json.value_compact.v1"
function = "normalize"
argument = "document"
argument_type = "String"
ownership = "borrow"
result_type = "String"
throws = "JsonError"

[errors]
invalid_argument = "invalidArgument"
invalid_utf8 = "invalidUtf8"
length_out_of_range = "lengthOutOfRange"
invalid_json = "invalidJson"
adapter_failure = "adapterFailure"
'''


def install_counting_allocator(source: str) -> str:
    allocator = r'''use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
struct CountingAllocator;
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) { ALLOCATIONS.fetch_add(1, Ordering::Relaxed); }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) { unsafe { System.dealloc(pointer, layout) } }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) { ALLOCATIONS.fetch_add(1, Ordering::Relaxed); }
        unsafe { System.realloc(pointer, layout, size) }
    }
}
#[global_allocator]
static BENCH_ALLOCATOR: CountingAllocator = CountingAllocator;
#[unsafe(no_mangle)]
pub extern "C" fn adapter_bench_allocations_start() {
    ALLOCATIONS.store(0, Ordering::Relaxed);
    COUNTING.store(true, Ordering::Relaxed);
}
#[unsafe(no_mangle)]
pub extern "C" fn adapter_bench_allocations_stop() -> u64 {
    COUNTING.store(false, Ordering::Relaxed);
    ALLOCATIONS.load(Ordering::Relaxed)
}
'''
    return source.replace("#![deny(unsafe_op_in_unsafe_fn)]", "#![deny(unsafe_op_in_unsafe_fn)]\n" + allocator, 1)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repeats", type=int, default=15)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.repeats < 5:
        parser.error("use at least five interleaved repeats")
    if platform.system() not in ("Darwin", "Linux"):
        raise RuntimeError("this benchmark supports macOS and Linux")

    with tempfile.TemporaryDirectory(prefix="ashe-serde-json-bench-") as temporary:
        root = Path(temporary)
        package = root / "package"
        sources = package / "Sources"
        sources.mkdir(parents=True)
        (package / "Package.ashe").write_text('package "SerdeBench" { version "0.1.0" }\n')
        (package / "AsheBridge.toml").write_text(recipe_text())
        (sources / "main.ashe").write_text("fn main() {}\n")
        cli_build_start = time.perf_counter_ns()
        run(["cargo", "build", "--locked", "--release", "-p", "ashe-cli"], cwd=ROOT)
        cli_build_ns = time.perf_counter_ns() - cli_build_start
        ashe = ROOT / "target/release/ashe"
        run([str(ashe), "bridge", "build", "AsheBridge.toml", "--release"], cwd=package)
        generated_text = run([str(ashe), "bridge", "plan", "AsheBridge.toml"], cwd=package).stdout.decode()
        generated_rel = next(line.split(": ", 1)[1] for line in generated_text.splitlines() if line.startswith("generated root:"))
        generated = package / generated_rel
        manifest = (generated / "Cargo.toml").read_text()
        crate_name = next(line.split('"')[1] for line in manifest.splitlines() if line.startswith("name = "))
        library_name = f"lib{crate_name}.{'dylib' if platform.system() == 'Darwin' else 'so'}"
        generated_library = generated / "target/release" / library_name

        clock_source = root / "benchclock.c"
        clock_source.write_text("#include <stdint.h>\n#include <time.h>\nint64_t bench_clock_ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec; }\n")
        clock_library = root / ("libbenchclock.dylib" if platform.system() == "Darwin" else "libbenchclock.so")
        clock_command = ["clang", "-O2"]
        if platform.system() == "Darwin":
            clock_command += ["-dynamiclib"]
        else:
            clock_command += ["-shared", "-fPIC"]
        run(clock_command + [str(clock_source), "-o", str(clock_library)])

        instrumented = root / "instrumented"
        (instrumented / "src").mkdir(parents=True)
        for name in ("Cargo.toml", "Cargo.lock"):
            (instrumented / name).write_bytes((generated / name).read_bytes())
        instrumented_source = install_counting_allocator((generated / "src/lib.rs").read_text())
        (instrumented / "src/lib.rs").write_text(instrumented_source)
        adapter_build_start = time.perf_counter_ns()
        run(["cargo", "build", "--locked", "--release", "--manifest-path", str(instrumented / "Cargo.toml"), "--target-dir", str(instrumented / "target")])
        adapter_build_ns = time.perf_counter_ns() - adapter_build_start
        measured_library = instrumented / "target/release" / library_name
        generated_library.write_bytes(measured_library.read_bytes())

        library_path = str(generated_library.parent)
        env = os.environ.copy()
        search_variable = "DYLD_LIBRARY_PATH" if platform.system() == "Darwin" else "LD_LIBRARY_PATH"
        env[search_variable] = os.pathsep.join([library_path, str(root), env.get(search_variable, "")])
        env["LIBRARY_PATH"] = os.pathsep.join([library_path, str(root), env.get("LIBRARY_PATH", "")])
        randomizer = random.Random(20261218)
        samples: dict[str, dict[str, list[dict[str, int | float]]]] = {}
        build_times: dict[str, dict[str, float]] = {}
        binary_hashes: dict[str, str] = {"generated_adapter": sha256(generated_library)}
        fixture_hashes: dict[str, str] = {
            "recipe": hashlib.sha256(recipe_text().encode()).hexdigest(),
            "benchmark_script": sha256(Path(__file__).resolve()),
            "generated_adapter_rust": sha256(generated / "src/lib.rs"),
            "generated_adapter_ashe": sha256(generated / "Sources/JSON.ashe"),
            "generated_adapter_metadata": sha256(generated / "Sources/JSON.asheffi"),
        }

        for size in PAYLOAD_SIZES:
            value = "null" if size == 4 else '"' + "x" * (size - 2) + '"'
            payload_bytes = value.encode("utf-8")
            expected = json.loads(value)
            normalized = json.dumps(expected, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode("utf-8")
            # serde_json serializes finite JSON scalar values compactly; this fixture uses a string or null.
            ashe_main = f'''import JSON
foreign "C" from "benchclock" {{
    fn bench_clock_ns() -> Int
}}
foreign "C" from "{crate_name}" {{
    fn adapter_bench_allocations_start()
    fn adapter_bench_allocations_stop() -> Int
}}
fn main() {{
    do {{
        const input = {ashe_string(value)}
        var result = ""
        result = try normalize(input)
        const start = unsafe {{ bench_clock_ns() }}
        unsafe {{ adapter_bench_allocations_start() }}
        for iteration in 0..<{ITERATIONS} {{ result = try normalize(input) }}
        const elapsed = unsafe {{ bench_clock_ns() }} - start
        const allocations = unsafe {{ adapter_bench_allocations_stop() }}
        print(result)
        print(elapsed)
        print(allocations)
    }} catch error {{ print(error) }}
}}
'''
            main_path = sources / "main.ashe"
            main_path.write_text(ashe_main)
            fixture_hashes[f"ashe-{size}"] = hashlib.sha256(ashe_main.encode()).hexdigest()
            ashe_binary = root / f"ashe-{size}"
            started = time.perf_counter_ns()
            run([str(ashe), "build", str(main_path), "--release", "-o", str(ashe_binary)], cwd=package, env=env)
            ashe_build_ns = time.perf_counter_ns() - started

            direct_project = root / f"direct-{size}"
            (direct_project / "src/bin").mkdir(parents=True)
            (direct_project / "Cargo.toml").write_bytes((generated / "Cargo.toml").read_bytes())
            (direct_project / "Cargo.lock").write_bytes((generated / "Cargo.lock").read_bytes())
            (direct_project / "src/lib.rs").write_bytes((generated / "src/lib.rs").read_bytes())
            direct_source = r'''use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;
static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
struct CountingAllocator;
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 { if COUNTING.load(Ordering::Relaxed) { ALLOCATIONS.fetch_add(1, Ordering::Relaxed); } unsafe { System.alloc(layout) } }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) { unsafe { System.dealloc(pointer, layout) } }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 { if COUNTING.load(Ordering::Relaxed) { ALLOCATIONS.fetch_add(1, Ordering::Relaxed); } unsafe { System.realloc(pointer, layout, size) } }
}
#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
fn main() {
    let input = INPUT;
    let warmup: serde_json::Value = serde_json::from_str(input).unwrap();
    let _ = serde_json::to_string(&warmup).unwrap();
    ALLOCATIONS.store(0, Ordering::Relaxed);
    COUNTING.store(true, Ordering::Relaxed);
    let start = Instant::now();
    let mut output = String::new();
    for _ in 0..ITERATIONS {
        let value: serde_json::Value = serde_json::from_str(black_box(input)).unwrap();
        output = serde_json::to_string(black_box(&value)).unwrap();
        black_box(&output);
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    COUNTING.store(false, Ordering::Relaxed);
    println!("{output}");
    println!("{elapsed}");
    println!("{}", ALLOCATIONS.load(Ordering::Relaxed));
}
'''.replace("INPUT", rust_string(value)).replace("ITERATIONS", str(ITERATIONS))
            direct_file = direct_project / "src/bin/direct.rs"
            direct_file.write_text(direct_source)
            fixture_hashes[f"rust-{size}"] = hashlib.sha256(direct_source.encode()).hexdigest()
            direct_build_start = time.perf_counter_ns()
            run(["cargo", "build", "--locked", "--offline", "--release", "--manifest-path", str(direct_project / "Cargo.toml"), "--bin", "direct", "--target-dir", str(direct_project / "target")])
            direct_build_ns = time.perf_counter_ns() - direct_build_start
            direct_binary = direct_project / "target/release/direct"
            samples[str(size)] = {"ashe_to_generated_serde_json": [], "rust_direct_serde_json": []}
            binary_hashes[f"ashe-{size}"] = sha256(ashe_binary)
            binary_hashes[f"rust-{size}"] = sha256(direct_binary)
            for _ in range(args.repeats):
                variants = ["ashe_to_generated_serde_json", "rust_direct_serde_json"]
                randomizer.shuffle(variants)
                for variant in variants:
                    binary = ashe_binary if variant == "ashe_to_generated_serde_json" else direct_binary
                    per_call, peak_rss, allocations = run_sample(binary, env, normalized)
                    # Ashe creates two managed allocations for each successful returned String.
                    if variant == "ashe_to_generated_serde_json":
                        allocations += 2
                    samples[str(size)][variant].append({
                        "ns_per_call": per_call,
                        "peak_rss_bytes": peak_rss,
                        "allocations_per_call": allocations,
                    })
            build_times[str(size)] = {
                "ashe_program_ms": ashe_build_ns / 1_000_000,
                "rust_direct_ms": direct_build_ns / 1_000_000,
            }

        summaries = {
            size: {
                variant: {
                    "p50_ns_per_call": statistics.median([float(item["ns_per_call"]) for item in values]),
                    "p95_ns_per_call": percentile([float(item["ns_per_call"]) for item in values], 0.95),
                    "peak_rss_max_bytes": max(int(item["peak_rss_bytes"]) for item in values),
                    "allocations_per_call_p50": statistics.median([float(item["allocations_per_call"]) for item in values]),
                    "allocations_per_call_p95": percentile([float(item["allocations_per_call"]) for item in values], 0.95),
                }
                for variant, values in variants.items()
            }
            for size, variants in samples.items()
        }
        report = {
            "schema_version": 1,
            "workload": {
                "operation": "parse JSON to serde_json::Value then compact serialization",
                "iterations_per_sample": ITERATIONS,
                "input_sizes_bytes": {str(size): size for size in PAYLOAD_SIZES},
                "output_sizes_bytes": {str(size): len(("null" if size == 4 else '"' + "x" * (size - 2) + '"').encode()) for size in PAYLOAD_SIZES},
                "repeats": args.repeats,
                "profile": "release",
                "process_startup_in_timed_region": False,
            },
            "host": {"platform": platform.platform(), "system": platform.system(), "architecture": platform.machine()},
            "toolchain": {"rustc": version(["rustc", "--version"]), "cargo": version(["cargo", "--version"]), "clang": version(["clang", "--version"]), "ashe": version([str(ashe), "--version"])},
            "build_elapsed_ms": {"ashe_cli_release": cli_build_ns / 1_000_000, "generated_sidecar_resolution_and_build": adapter_build_ns / 1_000_000, **build_times},
            "dependencies": {"serde_json": "=1.0.157", "features": ["std"], "default_features": False, "Cargo.lock_sha256": sha256(generated / "Cargo.lock")},
            "fixtures_sha256": fixture_hashes,
            "binaries_sha256": binary_hashes,
            "samples": samples,
            "summary": summaries,
            "allocations": {"rust": "Counted with benchmark-only GlobalAlloc in the generated sidecar and direct Rust executable.", "ashe": "Two successful Ashe String allocations per adapter return, measured in the v0.8-A allocation instrumentation; counted as two per call here."},
            "memory": "Maximum resident set size per child process via wait4; process startup is outside the per-call timer.",
            "limitations": ["Single macOS or Linux host and one bounded serde_json operation; no absolute budget or general crate-import claim.", "Benchmark sidecar is generated code with benchmark-only allocator instrumentation; its source is separate from the clean generated artifact.", "Release link and runtime values depend on the recorded toolchain and host allocator."],
        }
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(summaries, indent=2))


if __name__ == "__main__":
    main()
