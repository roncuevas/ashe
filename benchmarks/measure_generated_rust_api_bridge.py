#!/usr/bin/env python3
"""Measure G3-generated Rust API calls against direct Rust on one fixture."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import platform
import random
import statistics
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
API_FIXTURE = ROOT / "crates/ashe-cli/tests/fixtures/rust_api_generation"
TOOLCHAIN = "nightly-2026-12-16"
ASHE_TOOLCHAIN = "1.100.1"
CARGO_VERSION = "cargo 1.102.0-nightly (7eba9fe95 2026-12-11)"
RUSTDOC_VERSION = "rustdoc 1.102.0-nightly (2c3183f9c 2026-12-15)"
ITERATIONS = 5_000
PAYLOAD_SIZES = (0, 16, 1_024, 65_536)


def run(command: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[bytes]:
    result = subprocess.run(command, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode:
        raise RuntimeError(
            f"command failed ({result.returncode}): {command!r}\n"
            f"stdout={result.stdout.decode(errors='replace')}\n"
            f"stderr={result.stderr.decode(errors='replace')}"
        )
    return result


def timed_run(command: list[str], *, cwd: Path, env: dict[str, str] | None = None) -> tuple[subprocess.CompletedProcess[bytes], float]:
    started = time.perf_counter_ns()
    result = run(command, cwd=cwd, env=env)
    return result, (time.perf_counter_ns() - started) / 1_000_000


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def tree_sha256(root: Path) -> dict[str, str]:
    return {
        path.relative_to(root).as_posix(): sha256(path)
        for path in sorted(root.rglob("*"))
        if path.is_file() and "target" not in path.relative_to(root).parts
    }


def percentile(samples: list[float], fraction: float) -> float:
    ordered = sorted(samples)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def copy_tree(source: Path, destination: Path) -> None:
    shutil.copytree(source, destination, ignore=shutil.ignore_patterns("target"))


def rust_command(*arguments: str) -> list[str]:
    return ["rustup", "run", TOOLCHAIN, *arguments]


def require_version(command: list[str], expected: str) -> str:
    actual = run(command).stdout.decode().strip().splitlines()[0]
    if actual != expected:
        raise RuntimeError(f"pinned tool version mismatch: expected {expected!r}, found {actual!r}")
    return actual


def recipe_text(target: str) -> str:
    return f'''format = "ashe-bridge"
version = 2
module = "GeneratedRust"
toolchain = {TOOLCHAIN!r}
cargo_version = {CARGO_VERSION!r}
rustdoc_version = {RUSTDOC_VERSION!r}
rustdoc_format_version = 61
target = {target!r}

[dependency]
crate = "ashe_c2_generation_fixture"
version = "=0.1.0"
path = "vendor/api"
default_features = false
features = []

[discovery]
kind = "rustdoc.functions.v1"

[[bindings]]
rust_item = "ashe_c2_generation_fixture::normalize"
ashe_name = "normalize"
string_abi = "ashe.string.v1"

[[bindings]]
rust_item = "ashe_c2_generation_fixture::add"
ashe_name = "add"
'''


def overlay_text() -> str:
    return '''format = "ashe-rust-bindings"
version = 1
discovery_recipe = "AsheBridge.toml"

[[functions]]
ashe_name = "normalize"
throws = "RustBridgeError"

[[functions]]
ashe_name = "add"
throws = "RustBridgeError"
'''


def ashe_source(payload: str) -> str:
    literal = json.dumps(payload, ensure_ascii=True)
    return f'''import GeneratedRust
foreign "C" from "benchclock" {{
    fn bench_clock_ns() -> Int
}}
fn main() {{
    do {{
        const input = {literal}
        var result = ""
        const start = unsafe {{ bench_clock_ns() }}
        for iteration in 0..<{ITERATIONS} {{
            result = try normalize(input)
        }}
        const elapsed = unsafe {{ bench_clock_ns() }} - start
        print(result)
        print(elapsed)
    }} catch error {{
        print(error)
    }}
}}
'''


def direct_manifest() -> str:
    return '''[package]
name = "ashe_generated_api_direct_bench"
version = "0.1.0"
edition = "2024"

[dependencies]
ashe_c2_generation_fixture = { path = "../package/vendor/api" }

[workspace]
'''


def direct_source(payload: str) -> str:
    literal = json.dumps(payload, ensure_ascii=True)
    return f'''use ashe_c2_generation_fixture::normalize;
use std::hint::black_box;
use std::time::Instant;

const ITERATIONS: usize = {ITERATIONS};
const INPUT: &str = {literal};

fn main() {{
    black_box(normalize(black_box(INPUT)));
    let started = Instant::now();
    let mut output = String::new();
    for _ in 0..ITERATIONS {{
        output = black_box(normalize(black_box(INPUT)));
    }}
    let elapsed = started.elapsed().as_nanos();
    println!("{{output}}");
    println!("{{elapsed}}");
}}
'''


def run_sample(binary: Path, env: dict[str, str], expected: bytes) -> tuple[float, int]:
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
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) or stderr:
        raise RuntimeError(f"invalid run of {binary}: wait_status={status}, stderr={stderr[:512]!r}")
    expected_prefix = expected + b"\n"
    if not stdout.startswith(expected_prefix):
        raise RuntimeError(f"unexpected normalized output from {binary}: {stdout[:256]!r}")
    timing = stdout[len(expected_prefix):].splitlines()
    if len(timing) != 1 or not timing[0].isdigit():
        raise RuntimeError(f"missing in-process timing from {binary}: {timing!r}")
    peak_rss = int(usage.ru_maxrss)
    if platform.system() == "Linux":
        peak_rss *= 1024
    return int(timing[0]) / ITERATIONS, peak_rss


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repeats", type=int, default=10)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.repeats < 5:
        parser.error("use at least five interleaved repeats")
    if platform.system() not in ("Darwin", "Linux"):
        raise RuntimeError("this benchmark supports macOS and Linux")

    versions = {
        "rustc": require_version(rust_command("rustc", "--version"), "rustc 1.102.0-nightly (2c3183f9c 2026-12-15)"),
        "cargo": require_version(rust_command("cargo", "--version"), CARGO_VERSION),
        "rustdoc": require_version(rust_command("rustdoc", "--version"), RUSTDOC_VERSION),
        "ashe_build_rustc": run(["rustup", "run", ASHE_TOOLCHAIN, "rustc", "--version"]).stdout.decode().strip(),
        "ashe_build_cargo": run(["rustup", "run", ASHE_TOOLCHAIN, "cargo", "--version"]).stdout.decode().strip(),
        "clang": run(["clang", "--version"]).stdout.decode(errors="replace").splitlines()[0],
    }
    with tempfile.TemporaryDirectory(prefix="ashe-c2-g3-bench-") as temporary:
        root = Path(temporary)
        package = root / "package"
        sources = package / "Sources"
        sources.mkdir(parents=True)
        copy_tree(API_FIXTURE, package / "vendor/api")
        (package / "Package.ashe").write_text('package "GeneratedRustBench" { version "0.1.0" }\n')
        (sources / "main.ashe").write_text("fn main() {}\n")
        recipe = recipe_text(run(rust_command("rustc", "-vV")).stdout.decode().split("host: ", 1)[1].splitlines()[0])
        (package / "AsheBridge.toml").write_text(recipe)
        (package / "AsheRustBindings.toml").write_text(overlay_text())
        env = os.environ.copy()
        env["CARGO_NET_OFFLINE"] = "true"
        env["CARGO_TERM_COLOR"] = "never"
        cargo_target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        if not cargo_target.is_absolute():
            cargo_target = ROOT / cargo_target
        ashe_cli = cargo_target / "release/ashe"
        _, cli_release_build_ms = timed_run(
            ["rustup", "run", ASHE_TOOLCHAIN, "cargo", "build", "--locked", "--offline", "--release", "-p", "ashe-cli"], cwd=ROOT, env=env
        )
        plan_output, plan_ms = timed_run(
            [str(ashe_cli), "bridge", "plan", "AsheBridge.toml", "--bindings", "AsheRustBindings.toml", "--offline"],
            cwd=package,
            env=env,
        )
        plan = json.loads(plan_output.stdout)
        generation_output, generate_ms = timed_run(
            [str(ashe_cli), "bridge", "generate", "AsheBridge.toml", "--bindings", "AsheRustBindings.toml", "--offline"],
            cwd=package,
            env=env,
        )
        generated = json.loads(generation_output.stdout)
        generated_root = package / generated["generation_root"]
        target_triple = plan["target"]
        manifest = (generated_root / "Cargo.toml").read_text()
        crate_name = next(line.split('"')[1] for line in manifest.splitlines() if line.startswith("name = "))
        library_extension = "dylib" if platform.system() == "Darwin" else "so"
        generated_library = generated_root / "target" / target_triple / "release" / f"lib{crate_name}.{library_extension}"
        _, sidecar_release_build_ms = timed_run(
            rust_command("cargo", "build", "--locked", "--offline", "--release", "--target", target_triple, "--target-dir", str(generated_root / "target"), "--manifest-path", str(generated_root / "Cargo.toml")),
            cwd=package,
            env=env,
        )

        clock_source = root / "benchclock.c"
        clock_source.write_text(
            "#include <stdint.h>\n#include <time.h>\n"
            "int64_t bench_clock_ns(void) { struct timespec t; "
            "clock_gettime(CLOCK_MONOTONIC, &t); "
            "return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec; }\n"
        )
        clock_library = root / ("libbenchclock.dylib" if platform.system() == "Darwin" else "libbenchclock.so")
        clock_command = ["clang", "-O2"]
        clock_command += ["-dynamiclib"] if platform.system() == "Darwin" else ["-shared", "-fPIC"]
        run(clock_command + [str(clock_source), "-o", str(clock_library)])

        direct = root / "direct"
        (direct / "src").mkdir(parents=True)
        (direct / "Cargo.toml").write_text(direct_manifest())
        (direct / "src/main.rs").write_text("fn main() {}\n")
        run(rust_command("cargo", "generate-lockfile", "--offline", "--manifest-path", str(direct / "Cargo.toml")), cwd=root, env=env)

        search_variable = "DYLD_LIBRARY_PATH" if platform.system() == "Darwin" else "LD_LIBRARY_PATH"
        env[search_variable] = os.pathsep.join([str(generated_library.parent), str(root), env.get(search_variable, "")])
        env["LIBRARY_PATH"] = os.pathsep.join([str(generated_library.parent), str(root), env.get("LIBRARY_PATH", "")])
        randomizer = random.Random(20261219)
        samples: dict[str, dict[str, dict[str, list[dict[str, int | float]]]]] = {}
        build_ms: dict[str, dict[str, float]] = {}
        binary_sizes: dict[str, dict[str, int]] = {}
        hashes: dict[str, str] = {
            "benchmark_script": sha256(Path(__file__).resolve()),
            "fixture_tree": hashlib.sha256(json.dumps(tree_sha256(API_FIXTURE), sort_keys=True).encode()).hexdigest(),
            "recipe": hashlib.sha256(recipe.encode()).hexdigest(),
            "overlay": hashlib.sha256(overlay_text().encode()).hexdigest(),
            "generated_sidecar_source": sha256(generated_root / "src/lib.rs"),
            "generated_ashe_source": sha256(generated_root / "Sources/GeneratedRust.ashe"),
            "generated_metadata": sha256(generated_root / "Sources/GeneratedRust.asheffi"),
        }
        for profile in ("debug", "release"):
            release_args = ["--release"] if profile == "release" else []
            direct_manifest_path = direct / "src/main.rs"
            for size in PAYLOAD_SIZES:
                payload = "x" * size
                expected = payload.encode()
                source = ashe_source(payload)
                (sources / "main.ashe").write_text(source)
                ashe_binary = root / f"ashe-{profile}-{size}"
                _, ashe_build_ms = timed_run(
                    [str(ashe_cli), "build", ".", *release_args, "-o", str(ashe_binary)], cwd=package, env=env
                )
                direct_manifest_path.write_text(direct_source(payload))
                direct_binary = direct / "target" / ("release" if profile == "release" else "debug") / "ashe_generated_api_direct_bench"
                cargo_args = ["build", "--locked", "--offline", "--manifest-path", str(direct / "Cargo.toml"), "--target-dir", str(direct / "target")]
                cargo_args.extend(["--release"] if profile == "release" else [])
                _, direct_build_ms = timed_run(rust_command("cargo", *cargo_args), cwd=root, env=env)
                samples.setdefault(profile, {})[str(size)] = {"ashe_generated": [], "rust_direct": []}
                build_ms.setdefault(profile, {})[str(size)] = {
                    "ashe_consumer_compile_link": ashe_build_ms,
                    "rust_direct_compile_link": direct_build_ms,
                }
                sidecar_profile = "release" if profile == "release" else "debug"
                sidecar_library = generated_root / "target" / target_triple / sidecar_profile / f"lib{crate_name}.{library_extension}"
                binary_sizes.setdefault(profile, {})[str(size)] = {
                    "ashe_consumer": ashe_binary.stat().st_size,
                    "rust_direct": direct_binary.stat().st_size,
                    "generated_sidecar": sidecar_library.stat().st_size,
                }
                hashes[f"ashe_source_{profile}_{size}"] = hashlib.sha256(source.encode()).hexdigest()
                hashes[f"rust_source_{profile}_{size}"] = sha256(direct_manifest_path)
                for index in range(args.repeats):
                    variants = ["ashe_generated", "rust_direct"]
                    randomizer.shuffle(variants)
                    for variant in variants:
                        executable = ashe_binary if variant == "ashe_generated" else direct_binary
                        ns_per_call, peak_rss = run_sample(executable, env, expected)
                        samples[profile][str(size)][variant].append(
                            {"ns_per_call": ns_per_call, "peak_rss_bytes": peak_rss}
                        )

        summary = {
            profile: {
                size: {
                    variant: {
                        "p50_ns_per_call": statistics.median(float(sample["ns_per_call"]) for sample in values),
                        "p95_ns_per_call": percentile([float(sample["ns_per_call"]) for sample in values], 0.95),
                        "peak_rss_max_bytes": max(int(sample["peak_rss_bytes"]) for sample in values),
                    }
                    for variant, values in by_variant.items()
                }
                for size, by_variant in by_size.items()
            }
            for profile, by_size in samples.items()
        }
        report = {
            "schema_version": 1,
            "benchmark": "v0.8-C2 G3-generated synchronous &str -> String adapter vs direct Rust normalize",
            "merge_base": "0adf9ddfa7e1e77802b5af1eb217e158a1ce4b72",
            "iterations_per_process": ITERATIONS,
            "warmup_calls": 1,
            "payload_sizes_utf8_bytes": list(PAYLOAD_SIZES),
            "repeats": args.repeats,
            "measurement": "Monotonic timer is inside each process around only the call loop; process startup and compilation are excluded. Each sample validates exact output, empty stderr and successful exit.",
            "host": {"platform": platform.platform(), "system": platform.system(), "architecture": platform.machine(), "cpu_count": os.cpu_count()},
            "toolchain": versions,
            "generator": {"recipe_id_v2": plan.get("recipe_id_v2"), "generation_fingerprint": generated.get("generation_fingerprint"), "generated_library": generated.get("artifact")},
            "setup_times_ms": {"ashe_cli_release_build": cli_release_build_ms, "discovery_plan": plan_ms, "generation_and_debug_sidecar_build": generate_ms, "generated_sidecar_release_build": sidecar_release_build_ms},
            "consumer_build_times_ms": build_ms,
            "binary_sizes_bytes": binary_sizes,
            "samples": samples,
            "summary": summary,
            "hashes": hashes,
            "limitations": [
                "One small fixture crate, one synchronous normalize function and four ASCII payload sizes; this does not represent general Rust imports.",
                "The G3 CLI build resolves profile-specific libraries, so both generated sidecar profiles are built; the benchmark does not use the v0.8-B serde_json path.",
                "Debug and Release values are separate. Ashe Release uses the existing Clang -O2 profile; Cargo Release uses rustc's optimized profile.",
                "Peak RSS is process-level and includes loader/runtime overhead; allocation counts were not collected and peak aggregate memory across compiler and child processes is not measured.",
                "Generation timing includes its discovery and debug sidecar compile; the standalone plan timing and manual release sidecar build are separately reported.",
            ],
        }
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
