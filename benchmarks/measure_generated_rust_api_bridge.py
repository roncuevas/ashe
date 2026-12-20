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

[[bindings]]
rust_item = "ashe_c2_generation_fixture::scale"
ashe_name = "scale"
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

[[functions]]
ashe_name = "scale"
throws = "RustBridgeError"
'''


def ashe_source(operation: str, payload: str = "") -> tuple[str, bytes]:
    if operation == "normalize":
        literal = json.dumps(payload, ensure_ascii=True)
        setup = f'''const input = {literal}
        var result = try normalize(input)'''
        call = "result = try normalize(input)"
        expected = payload.encode()
    elif operation == "add":
        setup = "var result = try add(20, 22)"
        call = "result = try add(20, 22)"
        expected = b"42"
    elif operation == "scale":
        setup = "var result = try scale(21.5, 2.0)"
        call = "result = try scale(21.5, 2.0)"
        expected = b"43"
    else:
        raise ValueError(f"unsupported benchmark operation: {operation}")
    return f'''import GeneratedRust
foreign "C" from "benchclock" {{
    fn bench_clock_ns() -> Int
}}
fn main() {{
    do {{
        {setup}
        const start = unsafe {{ bench_clock_ns() }}
        for iteration in 0..<{ITERATIONS} {{
            {call}
        }}
        const elapsed = unsafe {{ bench_clock_ns() }} - start
        print(result)
        print(elapsed)
    }} catch error {{
        print(error)
    }}
}}
''', expected


def direct_manifest() -> str:
    return '''[package]
name = "ashe_generated_api_direct_bench"
version = "0.1.0"
edition = "2024"

[dependencies]
ashe_c2_generation_fixture = { path = "../package/vendor/api" }

[workspace]
'''


def direct_source(operation: str, payload: str = "") -> tuple[str, bytes]:
    if operation == "normalize":
        literal = json.dumps(payload, ensure_ascii=True)
        setup = f"let mut output = black_box(normalize(black_box({literal})));"
        call = "output = black_box(normalize(black_box(INPUT)));"
        expected = payload.encode()
        import_line = "use ashe_c2_generation_fixture::normalize;"
        consts = f'const INPUT: &str = {literal};'
    elif operation == "add":
        setup = "let mut output = black_box(add(black_box(20), black_box(22)));"
        call = "output = black_box(add(black_box(20), black_box(22)));"
        expected = b"42"
        import_line = "use ashe_c2_generation_fixture::add;"
        consts = ""
    elif operation == "scale":
        setup = "let mut output = black_box(scale(black_box(21.5), black_box(2.0)));"
        call = "output = black_box(scale(black_box(21.5), black_box(2.0)));"
        expected = b"43"
        import_line = "use ashe_c2_generation_fixture::scale;"
        consts = ""
    else:
        raise ValueError(f"unsupported benchmark operation: {operation}")
    return f'''{import_line}
use std::hint::black_box;
use std::time::Instant;

const ITERATIONS: usize = {ITERATIONS};
{consts}

fn main() {{
    {setup}
    let started = Instant::now();
    for _ in 0..ITERATIONS {{
        {call}
    }}
    let elapsed = started.elapsed().as_nanos();
    println!("{{output}}");
    println!("{{elapsed}}");
}}
''', expected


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
        raise RuntimeError(f"unexpected benchmark output from {binary}: {stdout[:256]!r}")
    timing = stdout[len(expected_prefix):].splitlines()
    if len(timing) != 1 or not timing[0].isdigit():
        raise RuntimeError(f"missing in-process timing from {binary}: {timing!r}")
    peak_rss = int(usage.ru_maxrss)
    if platform.system() == "Linux":
        peak_rss *= 1024
    return int(timing[0]) / ITERATIONS, peak_rss


def trace_loaded_library(binary: Path, env: dict[str, str], expected: bytes, library: Path) -> str:
    trace_env = env.copy()
    variable = "DYLD_PRINT_LIBRARIES" if platform.system() == "Darwin" else "LD_DEBUG"
    trace_env[variable] = "1" if platform.system() == "Darwin" else "libs"
    result = subprocess.run(
        [str(binary)], env=trace_env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False
    )
    if result.returncode or not result.stdout.startswith(expected + b"\n"):
        raise RuntimeError(
            f"library-load probe failed for {binary}: status={result.returncode}, "
            f"stderr={result.stderr.decode(errors='replace')[:1024]}"
        )
    loaded_path = str(library.resolve())
    trace = result.stderr.decode(errors="replace")
    if loaded_path not in trace:
        raise RuntimeError(
            f"runtime loader did not confirm expected library {loaded_path}; "
            f"loader output was {trace[:1024]!r}"
        )
    return loaded_path


def linked_rlib(cargo_output: bytes, crate: str) -> Path:
    matches: list[Path] = []
    for line in cargo_output.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        target = message.get("target", {})
        if message.get("reason") != "compiler-artifact" or target.get("name") != crate:
            continue
        matches.extend(Path(filename) for filename in message.get("filenames", []) if filename.endswith(".rlib"))
    if len(matches) != 1:
        raise RuntimeError(f"Cargo did not identify exactly one linked {crate} rlib, found {len(matches)}")
    return matches[0]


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
        host_target = run(rust_command("rustc", "-vV")).stdout.decode().split("host: ", 1)[1].splitlines()[0]
        recipe = recipe_text(host_target)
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
        fixture_manifest = package / "vendor/api/Cargo.toml"
        run(
            rust_command("cargo", "generate-lockfile", "--offline", "--manifest-path", str(fixture_manifest)),
            cwd=package,
            env=env,
        )
        metadata_command = rust_command(
            "cargo", "metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform",
            host_target,
            "--manifest-path", str(fixture_manifest), "--no-default-features",
        )
        _, metadata_cold_ms = timed_run(metadata_command, cwd=package, env=env)
        _, metadata_warm_ms = timed_run(metadata_command, cwd=package, env=env)
        rustdoc_target = root / "rustdoc-target"
        rustdoc_command = rust_command(
            "cargo", "rustdoc", "--quiet", "--locked", "--offline", "--manifest-path", str(fixture_manifest),
            "--package", "ashe_c2_generation_fixture@0.1.0", "--lib", "--no-default-features",
            "--target", host_target, "--target-dir", str(rustdoc_target), "--",
            "-Z", "unstable-options", "--output-format", "json",
        )
        _, rustdoc_cold_ms = timed_run(rustdoc_command, cwd=package, env=env)
        _, rustdoc_warm_ms = timed_run(rustdoc_command, cwd=package, env=env)
        plan_command = [
            str(ashe_cli), "bridge", "plan", "AsheBridge.toml", "--bindings", "AsheRustBindings.toml", "--offline"
        ]
        plan_output, plan_cold_ms = timed_run(plan_command, cwd=package, env=env)
        plan_warm_output, plan_warm_ms = timed_run(plan_command, cwd=package, env=env)
        plan = json.loads(plan_output.stdout)
        if json.loads(plan_warm_output.stdout) != plan:
            raise RuntimeError("cold and warm discovery/normalization plans differ")

        generate_command = [
            str(ashe_cli), "bridge", "generate", "AsheBridge.toml", "--bindings", "AsheRustBindings.toml", "--offline"
        ]
        generation_output, generate_cold_ms = timed_run(generate_command, cwd=package, env=env)
        warm_generate_command = [*generate_command, "--locked"]
        warm_generation_output, generate_warm_ms = timed_run(warm_generate_command, cwd=package, env=env)
        generated = json.loads(generation_output.stdout)
        if json.loads(warm_generation_output.stdout) != generated:
            raise RuntimeError("cold and warm generation outputs differ")
        generated_root = package / generated["generation_root"]
        target_triple = plan["target"]
        manifest = (generated_root / "Cargo.toml").read_text()
        crate_name = next(line.split('"')[1] for line in manifest.splitlines() if line.startswith("name = "))
        library_extension = "dylib" if platform.system() == "Darwin" else "so"
        loaded_sidecar = generated_root / "target" / target_triple / "debug" / f"lib{crate_name}.{library_extension}"
        if not loaded_sidecar.is_file():
            raise RuntimeError(f"generated Debug sidecar missing: {loaded_sidecar}")

        cargo_manifest = generated_root / "Cargo.toml"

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
        env[search_variable] = os.pathsep.join([str(loaded_sidecar.parent), str(root), env.get(search_variable, "")])
        env["LIBRARY_PATH"] = os.pathsep.join([str(loaded_sidecar.parent), str(root), env.get("LIBRARY_PATH", "")])

        sidecar_builds: dict[str, dict[str, object]] = {}
        for sidecar_profile in ("debug", "release"):
            target_dir = root / f"sidecar-{sidecar_profile}-target"
            cargo_args = [
                "cargo", "build", "--locked", "--offline", "--target", target_triple,
                "--target-dir", str(target_dir), "--manifest-path", str(cargo_manifest),
            ]
            if sidecar_profile == "release":
                cargo_args.insert(3, "--release")
            _, cold_build_ms = timed_run(rust_command(*cargo_args), cwd=package, env=env)
            _, warm_build_ms = timed_run(rust_command(*cargo_args), cwd=package, env=env)
            profile_library = target_dir / target_triple / sidecar_profile / f"lib{crate_name}.{library_extension}"
            sidecar_builds[sidecar_profile] = {
                "cold_build_ms": cold_build_ms,
                "warm_build_ms": warm_build_ms,
                "path": str(profile_library),
                "sha256": sha256(profile_library),
                "size_bytes": profile_library.stat().st_size,
                "profile": sidecar_profile,
                "loaded_by_ashe_consumer": False,
            }
        randomizer = random.Random(20261219)
        samples: dict[str, dict[str, dict[str, dict[str, list[dict[str, int | float]]]]]] = {}
        build_ms: dict[str, dict[str, dict[str, dict[str, float]]]] = {}
        binary_sizes: dict[str, dict[str, dict[str, dict[str, int]]]] = {}
        artifacts: dict[str, dict[str, dict[str, dict[str, object]]]] = {}
        hashes: dict[str, str] = {
            "benchmark_script": sha256(Path(__file__).resolve()),
            "fixture_tree": hashlib.sha256(json.dumps(tree_sha256(API_FIXTURE), sort_keys=True).encode()).hexdigest(),
            "recipe": hashlib.sha256(recipe.encode()).hexdigest(),
            "overlay": hashlib.sha256(overlay_text().encode()).hexdigest(),
            "generated_sidecar_source": sha256(generated_root / "src/lib.rs"),
            "generated_ashe_source": sha256(generated_root / "Sources/GeneratedRust.ashe"),
            "generated_metadata": sha256(generated_root / "Sources/GeneratedRust.asheffi"),
        }
        cases = [("normalize", str(size), "x" * size) for size in PAYLOAD_SIZES]
        cases.extend([("add", "scalar", ""), ("scale", "scalar", "")])
        for profile in ("debug", "release"):
            release_args = ["--release"] if profile == "release" else []
            for operation, case_key, payload in cases:
                ashe_text, expected = ashe_source(operation, payload)
                (sources / "main.ashe").write_text(ashe_text)
                ashe_binary = root / f"ashe-{profile}-{operation}-{case_key}"
                ashe_command = [str(ashe_cli), "build", ".", *release_args, "-o", str(ashe_binary)]
                _, ashe_cold_build_ms = timed_run(ashe_command, cwd=package, env=env)
                _, ashe_warm_build_ms = timed_run(ashe_command, cwd=package, env=env)

                direct_source_text, direct_expected = direct_source(operation, payload)
                if direct_expected != expected:
                    raise RuntimeError(f"Rust and Ashe expected-output mismatch for {operation}/{case_key}")
                direct_manifest_path = direct / "src/main.rs"
                direct_manifest_path.write_text(direct_source_text)
                direct_binary = direct / "target" / profile / "ashe_generated_api_direct_bench"
                cargo_args = [
                    "cargo", "build", "--locked", "--offline", "--manifest-path", str(direct / "Cargo.toml"),
                    "--target-dir", str(direct / "target"), "--message-format=json", *release_args,
                ]
                rust_build_output, rust_cold_build_ms = timed_run(rust_command(*cargo_args), cwd=root, env=env)
                _, rust_warm_build_ms = timed_run(rust_command(*cargo_args), cwd=root, env=env)

                samples.setdefault(profile, {}).setdefault(operation, {})[case_key] = {
                    "ashe_generated": [], "rust_direct": []
                }
                build_ms.setdefault(profile, {}).setdefault(operation, {})[case_key] = {
                    "ashe_consumer_cold_compile_link": ashe_cold_build_ms,
                    "ashe_consumer_warm_compile_link": ashe_warm_build_ms,
                    "rust_direct_cold_compile_link": rust_cold_build_ms,
                    "rust_direct_warm_compile_link": rust_warm_build_ms,
                }
                rlib = linked_rlib(rust_build_output.stdout, "ashe_c2_generation_fixture")
                loaded_sidecar_path = trace_loaded_library(ashe_binary, env, expected, loaded_sidecar)
                loaded_clock_path = trace_loaded_library(ashe_binary, env, expected, clock_library)
                binary_sizes.setdefault(profile, {}).setdefault(operation, {})[case_key] = {
                    "ashe_consumer": ashe_binary.stat().st_size,
                    "rust_direct": direct_binary.stat().st_size,
                    "loaded_sidecar_debug": loaded_sidecar.stat().st_size,
                    "rust_direct_linked_rlib": rlib.stat().st_size,
                }
                artifacts.setdefault(profile, {}).setdefault(operation, {})[case_key] = {
                    "ashe_executable": {"path": str(ashe_binary), "profile": profile, "sha256": sha256(ashe_binary)},
                    "rust_direct_executable": {"path": str(direct_binary), "profile": profile, "sha256": sha256(direct_binary)},
                    "ashe_loaded_libraries": [
                        {"kind": "generated Rust sidecar", "path": loaded_sidecar_path, "profile": "debug", "sha256": sha256(loaded_sidecar)},
                        {"kind": "benchmark C clock", "path": loaded_clock_path, "profile": "O2", "sha256": sha256(clock_library)},
                    ],
                    "rust_direct_linked_library": {
                        "kind": "statically linked Rust rlib", "path": str(rlib), "profile": profile, "sha256": sha256(rlib)
                    },
                }
                source_key = f"{profile}_{operation}_{case_key}"
                hashes[f"ashe_source_{source_key}"] = hashlib.sha256(ashe_text.encode()).hexdigest()
                hashes[f"rust_source_{source_key}"] = sha256(direct_manifest_path)
                for _index in range(args.repeats):
                    variants = ["ashe_generated", "rust_direct"]
                    randomizer.shuffle(variants)
                    for variant in variants:
                        executable = ashe_binary if variant == "ashe_generated" else direct_binary
                        ns_per_call, peak_rss = run_sample(executable, env, expected)
                        samples[profile][operation][case_key][variant].append(
                            {"ns_per_call": ns_per_call, "peak_rss_bytes": peak_rss}
                        )

        summary = {
            profile: {
                operation: {
                    case_key: {
                        variant: {
                            "p50_ns_per_call": statistics.median(float(sample["ns_per_call"]) for sample in values),
                            "p95_ns_per_call": percentile([float(sample["ns_per_call"]) for sample in values], 0.95),
                            "peak_rss_max_bytes": max(int(sample["peak_rss_bytes"]) for sample in values),
                        }
                        for variant, values in by_variant.items()
                    }
                    for case_key, by_variant in by_case.items()
                }
                for operation, by_case in by_operation.items()
            }
            for profile, by_operation in samples.items()
        }
        report = {
            "schema_version": 1,
            "benchmark": "v0.8-C2 generated Rust scalar and synchronous &str -> String adapter calls vs direct Rust",
            "merge_base": "0adf9ddfa7e1e77802b5af1eb217e158a1ce4b72",
            "iterations_per_process": ITERATIONS,
            "warmup_calls": 1,
            "payload_sizes_utf8_bytes": list(PAYLOAD_SIZES),
            "scalar_operations": ["add(i64, i64) -> i64", "scale(f64, f64) -> f64"],
            "repeats": args.repeats,
            "measurement": "Monotonic timer is inside each process around only the call loop; process startup and compilation are excluded. Each sample validates exact output, empty stderr and successful exit.",
            "host": {"platform": platform.platform(), "system": platform.system(), "architecture": platform.machine(), "cpu_count": os.cpu_count()},
            "toolchain": versions,
            "generator": {"recipe_id_v2": plan.get("recipe_id_v2"), "generation_fingerprint": generated.get("generation_fingerprint"), "generated_library": generated.get("artifact")},
            "setup_times_ms": {
                "ashe_cli_release_build": cli_release_build_ms,
                "discovery_plan_and_normalization_first_invocation": plan_cold_ms,
                "discovery_plan_and_normalization_warm_invocation": plan_warm_ms,
                "generation_first_invocation": generate_cold_ms,
                "generation_warm_locked_invocation": generate_warm_ms,
                "cargo_metadata_cold_process_invocation": metadata_cold_ms,
                "cargo_metadata_warm_process_invocation": metadata_warm_ms,
                "rustdoc_json_cold_target_invocation": rustdoc_cold_ms,
                "rustdoc_json_warm_target_invocation": rustdoc_warm_ms,
                "sidecar_cold_warm_builds": sidecar_builds,
                "cache_state": "First invocation is cold only relative to this harness sequence; existing host Cargo registry/toolchain caches are reused. Warm is an immediate identical repeat. Rustdoc uses a new target directory for its first call and repeats in that directory.",
            },
            "consumer_build_times_ms": build_ms,
            "binary_sizes_bytes": binary_sizes,
            "measured_artifacts": artifacts,
            "samples": samples,
            "summary": summary,
            "hashes": hashes,
            "limitations": [
                "One fixture crate covers two scalar calls and one synchronous String call; the String payloads are ASCII and this does not represent general Rust imports.",
                "Runtime loader tracing confirms that both Ashe executable profiles load the generated Debug sidecar. The CLI currently hardcodes that profile; generated Release sidecar hashes/build times are recorded but those artifacts are not used by the consumer. No compiler behavior was changed for this benchmark.",
                "Rust direct consumers statically link the profile-matched fixture rlib; the artifact manifest records its path and hash. Ashe consumers dynamically load the generated sidecar and benchmark clock library, with actual paths verified via DYLD_PRINT_LIBRARIES/LD_DEBUG.",
                "Debug and Release executable values are separate. Ashe Release uses existing Clang -O2 but still loads the Debug Rust sidecar; Cargo Release uses rustc's optimized profile.",
                "Allocation counts are N/A for this bounded G4 and were formally accepted by the user. macOS xctrace Allocations could not connect to DTServiceHub, and neither Valgrind nor Heaptrack is installed. A Rust counting allocator would not observe allocations inside the generated cdylib; a custom shim would change the measured sidecar. Measuring allocations remains an independent follow-up.",
                "An isolated normalizer timing is N/A for this bounded G4 and was formally accepted by the user. The plan command includes discovery normalization; Cargo metadata and rustdoc are separate timings, and subtracting them would not isolate normalization. A suitable timing boundary remains an independent follow-up.",
                "Correct Release sidecar selection remains an independent follow-up. Both Ashe executable profiles load the generated Debug sidecar, so the Ashe Release result is not a fully optimized Release bridge measurement.",
                "Peak RSS is per process and includes loader/runtime overhead; peak aggregate compiler-plus-consumer memory is not measured.",
            ],
        }
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
