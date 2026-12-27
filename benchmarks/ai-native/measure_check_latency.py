#!/usr/bin/env python3
"""Baseline p50/p95 latency and peak RSS of `ashe check` (AI-1).

Size classes: small (one file), medium (the committed multi-file corpus
project), large (a deterministic generated package with many modules).
Every class is verified before timing: `ashe check` must exit 0 with empty
stderr, and for the runnable classes `ashe run` must print the expected
stdout. Samples are interleaved across classes round by round, so slow
drift affects every class equally. Timing reuses `measure_cli.py`'s
isolated-child measurement and percentile function.

Latency is wall time of a whole process, including the Ashe frontend,
semantic analysis, and LLVM text emission that `check` performs. It is not
a lexer or analysis-only time.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

HARNESS = Path(__file__).resolve().parent
BENCHMARKS = HARNESS.parent
sys.path.insert(0, str(BENCHMARKS))

import measure_cli  # noqa: E402  (reuse isolated child measurement and percentile)

CORPUS = HARNESS / "corpus"
SMALL = CORPUS / "single" / "ownership_borrow_mutable.ashe"
MEDIUM = CORPUS / "project" / "modules_basic"
LARGE_MODULES = 80
LARGE_FUNCTIONS = 12


def generated_large_project(modules: int = LARGE_MODULES, functions: int = LARGE_FUNCTIONS) -> dict[str, str]:
    """Deterministic package: `modules` modules, `functions` public functions each."""
    files = {"Package.ashe": 'package "LargeGenerated" {\n    version "0.1.0"\n}\n'}
    imports, calls = [], []
    for module in range(modules):
        name = f"M{module:03d}"
        body = [
            f"public fn f{module:03d}_{index:02d}(value: Int) -> Int {{\n"
            f"    return value * {index + 1} + {module}\n}}\n"
            for index in range(functions)
        ]
        files[f"Sources/Gen/{name}.ashe"] = "\n".join(body)
        imports.append(f"import Gen.{name}")
        calls.append(f"    print(f{module:03d}_00(1))")
    files["Sources/main.ashe"] = "\n".join(imports) + "\n\nfn main() {\n" + "\n".join(calls) + "\n}\n"
    return files


def expected_large_stdout(modules: int = LARGE_MODULES) -> bytes:
    # f{m}_00(1) = 1 * 1 + m
    return "".join(f"{1 + module}\n" for module in range(modules)).encode()


def write_files(root: Path, files: dict[str, str]) -> Path:
    for relative, text in files.items():
        destination = root / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(text, encoding="utf-8")
    return root


def tree_metrics(root: Path) -> dict[str, int]:
    files = sorted(path for path in root.rglob("*.ashe") if ".ashe" not in path.relative_to(root).parts)
    code_lines = sum(
        1 for path in files
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    )
    return {"ashe_files": len(files), "bytes": sum(p.stat().st_size for p in files), "nonblank_lines": code_lines}


def tree_sha256(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_file() and ".ashe" not in path.relative_to(root).parts:
            digest.update(path.relative_to(root).as_posix().encode())
            digest.update(path.read_bytes())
    return digest.hexdigest()


def verify_class(binary: Path, target: Path, expected_run: bytes | None) -> None:
    check = subprocess.run([str(binary), "check", str(target)], capture_output=True, check=False)
    if check.returncode != 0 or check.stderr:
        raise RuntimeError(f"check failed for {target}: {check.stderr[-300:]!r}")
    if expected_run is not None:
        run = subprocess.run([str(binary), "run", str(target)], capture_output=True, check=False)
        if run.returncode != 0 or run.stdout != expected_run or run.stderr:
            raise RuntimeError(f"run output mismatch for {target}")


def require_exact(measurement: dict[str, Any], command: list[str], expected_stdout: str) -> None:
    """A sample counts only with exit 0, the exact expected stdout and an empty stderr."""
    measure_cli.require_success(measurement, command)
    if measurement["stdout"] != expected_stdout or measurement["stderr"]:
        raise RuntimeError(f"unexpected output from {command}: {measurement['stderr'][-300:]!r}")


def summarize(samples: list[dict[str, Any]]) -> dict[str, Any]:
    seconds = [sample["elapsed_seconds"] for sample in samples]
    rss = [sample["peak_rss_bytes"] for sample in samples]
    return {
        "samples": len(seconds),
        "p50_ms": measure_cli.percentile(seconds, 0.50) * 1000,
        "p95_ms": measure_cli.percentile(seconds, 0.95) * 1000,
        "median_ms": statistics.median(seconds) * 1000,
        "peak_rss_median_mib": statistics.median(rss) / (1024 * 1024),
        "peak_rss_max_mib": max(rss) / (1024 * 1024),
        # Every measured sample, in round order (warm-up rounds excluded), so the
        # summary can be audited for outliers and reused for paired analysis.
        "samples_ms": [round(value * 1000, 6) for value in seconds],
        "peak_rss_mib": [round(value / (1024 * 1024), 6) for value in rss],
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--repeats", type=int, default=30)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error(f"Ashe binary not found: {binary}")

    with tempfile.TemporaryDirectory(prefix="ashe-latency-") as directory:
        work = Path(directory)
        large_root = write_files(work / "large", generated_large_project())
        small_target = work / "small" / SMALL.name
        small_target.parent.mkdir()
        shutil.copyfile(SMALL, small_target)
        medium_root = work / "medium"
        shutil.copytree(MEDIUM, medium_root, ignore=shutil.ignore_patterns(".ashe"))

        classes = {
            "small": (small_target, (CORPUS / "single" / "ownership_borrow_mutable.stdout").read_bytes()),
            "medium": (medium_root, (MEDIUM / "expected.stdout").read_bytes()),
            "large": (large_root, expected_large_stdout()),
        }
        for name, (target, expected) in classes.items():
            verify_class(binary, target, expected)

        samples: dict[str, list[dict[str, Any]]] = {name: [] for name in classes}
        for round_index in range(args.warmup + args.repeats):
            for name, (target, _) in classes.items():
                measurement = measure_cli.measure_command([str(binary), "check", str(target)])
                require_exact(measurement, [str(binary), "check", str(target)], f"Checked {target}\n")
                if round_index >= args.warmup:
                    samples[name].append(measurement)

        report = {
            "schema_version": 1,
            "captured_at_utc": datetime.now(timezone.utc).isoformat(),
            "host": {"platform": platform.platform(), "machine": platform.machine()},
            "ashe_binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "command": "ashe check <target>",
            "warmup": args.warmup,
            "repeats": args.repeats,
            "classes": {
                name: {
                    "target_kind": "file" if target.is_file() else "package",
                    "input": tree_metrics(target if target.is_dir() else target.parent),
                    "input_tree_sha256": tree_sha256(target if target.is_dir() else target.parent),
                    **summarize(samples[name]),
                }
                for name, (target, _) in classes.items()
            },
            "limitations": [
                "wall-clock latency of whole processes; includes process startup",
                "no native compile or run is timed by this script",
                "one host and one debug build; compare only matching binary hashes",
            ],
        }
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for name, data in report["classes"].items():
        print(f"{name}: p50 {data['p50_ms']:.1f} ms, p95 {data['p95_ms']:.1f} ms, "
              f"RSS median {data['peak_rss_median_mib']:.1f} MiB, n={data['samples']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
