#!/usr/bin/env python3
"""Interleave main and IO2-1a CLI/native consumer measurements."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import os
import json
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import measure_cargo_build
import measure_cli


ROOT = Path(__file__).resolve().parents[1]
BASELINE = "11f53bc9b94a22f2fd0dbec818a70a1ea278b37c"
CARGO_TOOLCHAIN = "1.100.1"
VARIANTS = ("baseline", "candidate")
FIXTURES = {
    "async": "async_taskgroup.ashe",
    "sync": "async_taskgroup_sync_baseline.ashe",
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def paired_summary(baseline: list[float], candidate: list[float], seed: int) -> dict[str, object]:
    if len(baseline) != len(candidate) or not baseline:
        raise ValueError("paired samples must have the same nonzero length")
    deltas = [(right - left) * 1_000 for left, right in zip(baseline, candidate, strict=True)]
    rng = random.Random(seed)
    medians = sorted(
        statistics.median(rng.choices(deltas, k=len(deltas))) for _ in range(20_000)
    )
    return {
        "paired_median_delta_ms": statistics.median(deltas),
        "bootstrap_95_percent_ci_ms": [medians[499], medians[19499]],
        "paired_deltas_ms": deltas,
        "bootstrap_replicates": len(medians),
        "bootstrap_seed": seed,
    }


def require_output(binary: Path, expected: str, label: str) -> None:
    result = subprocess.run([str(binary)], capture_output=True, text=True, check=False)
    if result.returncode or result.stdout != expected or result.stderr:
        raise RuntimeError(
            f"{label} output mismatch: exit={result.returncode}, "
            f"stdout={result.stdout!r}, stderr={result.stderr!r}, expected={expected!r}"
        )


def build_command(binary: Path, fixture: Path, output: Path) -> list[str]:
    return [str(binary), "build", str(fixture), "--release", "-o", str(output)]


def measure_native_pair(
    cli: dict[str, Path], fixture: Path, mode: str, repeats: int, warmups: int, seed: int
) -> dict[str, object]:
    expected = fixture.with_suffix(".stdout").read_text(encoding="utf-8")
    timings: dict[str, list[float]] = {name: [] for name in VARIANTS}
    rss: dict[str, list[int]] = {name: [] for name in VARIANTS}
    sizes: dict[str, list[int]] = {name: [] for name in VARIANTS}
    round_order: list[list[str]] = []
    fixture_hash = sha256(fixture)

    with tempfile.TemporaryDirectory(prefix="ashe-io2-bridge-paired-") as temporary:
        root = Path(temporary)
        executables = {name: root / f"{name}-consumer" for name in VARIANTS}

        def build(name: str, timed: bool) -> dict[str, int | float | str] | None:
            executable = executables[name]
            executable.unlink(missing_ok=True)
            command = build_command(cli[name], fixture, executable)
            result = measure_cli.measure_command(command)
            measure_cli.require_success(result, command)
            if result["stderr"] or not executable.is_file():
                raise RuntimeError(f"{name} native consumer build did not produce a clean executable")
            require_output(executable, expected, f"{name} consumer")
            if timed:
                sizes[name].append(executable.stat().st_size)
                return result
            return None

        if mode == "run":
            for name in VARIANTS:
                build(name, timed=False)
            sizes = {name: [executables[name].stat().st_size] for name in VARIANTS}

        for warmup in range(warmups):
            order = VARIANTS if warmup % 2 == 0 else tuple(reversed(VARIANTS))
            for name in order:
                if mode == "build":
                    build(name, timed=False)
                else:
                    require_output(executables[name], expected, f"{name} warmup")

        for round_index in range(repeats):
            order = VARIANTS if round_index % 2 == 0 else tuple(reversed(VARIANTS))
            round_order.append(list(order))
            for name in order:
                if mode == "build":
                    measured = build(name, timed=True)
                else:
                    measured = measure_cli.measure_command([str(executables[name])])
                    measure_cli.require_success(measured, [str(executables[name])])
                    if measured["stdout"] != expected or measured["stderr"]:
                        raise RuntimeError(f"{name} measured consumer output differs from fixture")
                timings[name].append(float(measured["elapsed_seconds"]))
                rss[name].append(int(measured["peak_rss_bytes"]))

    records: dict[str, object] = {}
    for name in VARIANTS:
        records[name] = {
            "samples_seconds": timings[name],
            "samples_peak_rss_bytes": rss[name],
            "p50_seconds": statistics.median(timings[name]),
            "p95_seconds": measure_cli.percentile(timings[name], 0.95),
            "p50_peak_rss_bytes": int(statistics.median(rss[name])),
            "binary_size_bytes": int(statistics.median(sizes[name])),
        }
    return {
        "fixture": fixture.relative_to(ROOT).as_posix(),
        "fixture_sha256": fixture_hash,
        "mode": mode,
        "profile": "Release (-O2)",
        "warmups_per_variant": warmups,
        "samples_per_variant": repeats,
        "order": "paired by round, alternating baseline-first and candidate-first",
        "round_order": round_order,
        "variants": records,
        "paired_compile_or_run_delta": paired_summary(
            timings["baseline"], timings["candidate"], seed
        ),
    }


def measure_cargo_pairs(repeats: int, seed: int, candidate_revision: str) -> dict[str, object]:
    with tempfile.TemporaryDirectory(prefix="ashe-io2-cargo-paired-") as temporary:
        root = Path(temporary)
        workspaces = {name: root / f"workspace-{name}" for name in VARIANTS}
        revisions = {"baseline": BASELINE, "candidate": candidate_revision}
        for name in VARIANTS:
            measure_cargo_build.copy_workspace(ROOT, workspaces[name], revisions[name])

        targets = {name: root / f"target-{name}" for name in VARIANTS}
        cold: dict[str, list[dict[str, int | float | str]]] = {name: [] for name in VARIANTS}
        cold_order: list[list[str]] = []
        last_cold_target: dict[str, Path] = {}
        for round_index in range(repeats):
            order = VARIANTS if round_index % 2 == 0 else tuple(reversed(VARIANTS))
            cold_order.append(list(order))
            for name in order:
                target = targets[name] / f"cold-{round_index}"
                command = [
                    "cargo", "build", "--manifest-path", str(workspaces[name] / "Cargo.toml"),
                    "--workspace", "--locked", "--offline",
                ]
                cold[name].append(measure_cargo_build.run_build(target, command))
                last_cold_target[name] = target

        warmups: dict[str, list[dict[str, int | float | str]]] = {name: [] for name in VARIANTS}
        for round_index in range(2):
            order = VARIANTS if round_index % 2 == 0 else tuple(reversed(VARIANTS))
            for name in order:
                command = [
                    "cargo", "build", "--manifest-path", str(workspaces[name] / "Cargo.toml"),
                    "--workspace", "--locked", "--offline",
                ]
                warmups[name].append(measure_cargo_build.run_build(last_cold_target[name], command))

        noop: dict[str, list[dict[str, int | float | str]]] = {name: [] for name in VARIANTS}
        noop_order: list[list[str]] = []
        incremental: dict[str, list[dict[str, int | float | str]]] = {name: [] for name in VARIANTS}
        incremental_order: list[list[str]] = []
        for round_index in range(repeats):
            order = VARIANTS if round_index % 2 == 0 else tuple(reversed(VARIANTS))
            noop_order.append(list(order))
            for name in order:
                command = [
                    "cargo", "build", "--manifest-path", str(workspaces[name] / "Cargo.toml"),
                    "--workspace", "--locked", "--offline",
                ]
                noop[name].append(measure_cargo_build.run_build(last_cold_target[name], command))

        invalidation = measure_cargo_build.INVALIDATION_SOURCE
        for round_index in range(repeats):
            time.sleep(1.05)
            for name in VARIANTS:
                (workspaces[name] / invalidation).touch()
            order = VARIANTS if round_index % 2 == 0 else tuple(reversed(VARIANTS))
            incremental_order.append(list(order))
            for name in order:
                command = [
                    "cargo", "build", "--manifest-path", str(workspaces[name] / "Cargo.toml"),
                    "--workspace", "--locked", "--offline",
                ]
                incremental[name].append(measure_cargo_build.run_build(last_cold_target[name], command))

        def summarize_pairs(
            samples: dict[str, list[dict[str, int | float | str]]],
            label_seed: int,
            order: list[list[str]],
        ) -> dict[str, object]:
            elapsed = {name: [float(item["elapsed_seconds"]) for item in samples[name]] for name in VARIANTS}
            rss = {name: [int(item["peak_rss_bytes"]) for item in samples[name]] for name in VARIANTS}
            return {
                "variants": {
                    name: {
                        "samples_seconds": elapsed[name],
                        "samples_peak_rss_bytes": rss[name],
                        "p50_seconds": statistics.median(elapsed[name]),
                        "p95_seconds": measure_cli.percentile(elapsed[name], 0.95),
                        "p50_peak_rss_bytes": int(statistics.median(rss[name])),
                    }
                    for name in VARIANTS
                },
                "paired_build_delta": paired_summary(elapsed["baseline"], elapsed["candidate"], label_seed),
                "round_order": order,
            }

        return {
            "samples_per_variant": repeats,
            "order": "paired by round, alternating baseline-first and candidate-first",
            "cold": summarize_pairs(cold, seed, cold_order),
            "no_op_warmups_per_variant": 2,
            "warm_noop": summarize_pairs(noop, seed + 1, noop_order),
            "incremental_invalidation_source": invalidation.as_posix(),
            "incremental": summarize_pairs(incremental, seed + 2, incremental_order),
        }


def measure_package_archives(candidate_revision: str) -> dict[str, object]:
    revisions = {"baseline": BASELINE, "candidate": candidate_revision}
    with tempfile.TemporaryDirectory(prefix="ashe-io2-package-paired-") as temporary:
        root = Path(temporary)
        variants = {}
        for name, revision in revisions.items():
            workspace = root / f"workspace-{name}"
            target = root / f"target-{name}"
            measure_cargo_build.copy_workspace(ROOT, workspace, revision)
            command = [
                "cargo",
                "package",
                "--manifest-path",
                str(workspace / "Cargo.toml"),
                "--workspace",
                "--no-verify",
                "--offline",
                "--allow-dirty",
            ]
            environment = os.environ.copy()
            environment["CARGO_TARGET_DIR"] = str(target)
            result = measure_cli.measure_command(command, env=environment)
            measure_cli.require_success(result, command)
            archive = target / "package" / "ashe-cli-0.1.0.crate"
            if not archive.is_file():
                raise RuntimeError(f"cargo package did not create {archive}")
            variants[name] = {
                "size_bytes": archive.stat().st_size,
                "sha256": sha256(archive),
            }
        return {
            "command": "cargo package --workspace --no-verify --offline --allow-dirty",
            "variants": variants,
        }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--cli-build-repeats", type=int, default=10)
    parser.add_argument("--cli-run-repeats", type=int, default=31)
    parser.add_argument("--cargo-repeats", type=int, default=5)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if min(args.cli_build_repeats, args.cli_run_repeats, args.cargo_repeats) < 3:
        parser.error("each paired measurement requires at least three samples")
    cli = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    if any(not path.is_file() for path in cli.values()):
        parser.error("both CLI binary paths must exist")
    os.environ["RUSTUP_TOOLCHAIN"] = CARGO_TOOLCHAIN
    candidate_revision = measure_cli.repository_revision(ROOT)
    if candidate_revision is None:
        parser.error("run the benchmark from a Git checkout")

    fixtures = ROOT / "benchmarks/fixtures/ashe"
    native = []
    for case, filename in FIXTURES.items():
        fixture = fixtures / filename
        native.append(measure_native_pair(cli, fixture, "build", args.cli_build_repeats, 2, 20261221))
        native.append(measure_native_pair(cli, fixture, "run", args.cli_run_repeats, 2, 20261222))

    report = {
        "schema_version": 1,
        "benchmark": "Interleaved Ashe CLI and consumer comparison for IO2-1a",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "host": measure_cli.platform.platform(),
        "machine": measure_cli.platform.machine(),
        "rustc_version": measure_cli.command_version("rustc", "--version"),
        "cargo_version": measure_cli.command_version("cargo", "--version"),
        "cargo_toolchain_pin": CARGO_TOOLCHAIN,
        "clang_version": measure_cli.command_version("clang", "--version"),
        "baseline_revision": BASELINE,
        "candidate_revision": candidate_revision,
        "binaries": {
            name: {"path": path.name, "size_bytes": path.stat().st_size, "sha256": sha256(path)}
            for name, path in cli.items()
        },
        "native_consumer_measurements": native,
        "cargo_workspace_measurements": measure_cargo_pairs(
            args.cargo_repeats, 20261223, candidate_revision
        ),
        "cargo_package_archives": measure_package_archives(candidate_revision),
        "limitations": [
            "All native results are one macOS ARM64 host and one Rust/Clang toolchain.",
            "RSS is per-child process high-water RSS, not allocation counts or total process-tree RSS.",
            "The Cargo cold target samples reuse warm Cargo registry and OS file caches.",
            "The bridge archive is not sanitizer-instrumented; sanitizers are separate correctness gates.",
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
