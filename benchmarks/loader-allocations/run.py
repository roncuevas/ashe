#!/usr/bin/env python3
"""Paired loader allocation, latency, and process RSS measurements."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import tempfile

PROBE = Path(__file__).with_name("probe.rs")
WORKER = r'''
import json, resource, subprocess, sys, time
started = time.perf_counter_ns()
result = subprocess.run(json.loads(sys.argv[1]), capture_output=True, text=True)
elapsed_ns = time.perf_counter_ns() - started
rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
rss_bytes = int(rss if sys.platform == "darwin" else rss * 1024)
print(json.dumps({"status": result.returncode, "stdout": result.stdout,
                  "stderr": result.stderr, "process_elapsed_ns": elapsed_ns,
                  "rss_max_bytes": rss_bytes}))
'''


def digest_bytes(contents: bytes) -> str:
    return hashlib.sha256(contents).hexdigest()


def digest(path: Path) -> str:
    return digest_bytes(path.read_bytes())


def percentile(values: list[float], fraction: float) -> float:
    return sorted(values)[max(0, math.ceil(fraction * len(values)) - 1)]


def bootstrap_median_interval(
    values: list[int], seed: int, repetitions: int = 5000
) -> dict[str, float | int]:
    rng = random.Random(seed)
    medians = sorted(
        statistics.median(rng.choices(values, k=len(values))) for _ in range(repetitions)
    )
    return {
        "confidence": 0.95,
        "low": percentile(medians, 0.025),
        "high": percentile(medians, 0.975),
        "repetitions": repetitions,
    }


def tool_version(command: list[str]) -> str | None:
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    return (result.stdout or result.stderr).splitlines()[0] if result.returncode == 0 else None


def tree_metadata(tree: Path) -> dict[str, object]:
    revision = subprocess.check_output(["git", "-C", str(tree), "rev-parse", "HEAD"], text=True).strip()
    status = subprocess.check_output(
        ["git", "-C", str(tree), "status", "--porcelain", "--untracked-files=all"], text=True
    ).splitlines()
    source = tree / "crates/ashe-loader/src/project.rs"
    return {
        "path": str(tree),
        "revision": revision,
        "working_tree_dirty": bool(status),
        "status": status,
        "project_rs_sha256": digest(source),
    }


def build(tree: Path, scratch: Path, variant: str) -> Path:
    project = scratch / f"probe-{variant}"
    (project / "src").mkdir(parents=True)
    (project / "src/main.rs").write_bytes(PROBE.read_bytes())
    package_path = (tree / "crates/ashe-loader").as_posix()
    (project / "Cargo.toml").write_text(
        "[package]\nname = \"ashe-loader-allocation-probe\"\nversion = \"0.0.0\"\n"
        "edition = \"2024\"\n\n[dependencies]\n"
        f"ashe-loader = {{ path = {json.dumps(package_path)} }}\n",
        encoding="utf-8",
    )
    env = os.environ | {"CARGO_TARGET_DIR": str(scratch / f"target-{variant}")}
    subprocess.run(
        ["cargo", "generate-lockfile", "--offline", "--manifest-path", str(project / "Cargo.toml")],
        cwd=tree, env=env, check=True,
    )
    subprocess.run(
        ["cargo", "build", "--release", "--offline", "--locked", "--manifest-path", str(project / "Cargo.toml")],
        cwd=tree, env=env, check=True,
    )
    return scratch / f"target-{variant}/release/ashe-loader-allocation-probe"


def write_fixture(
    root: Path, dependency_count: int, standard_import: bool = False
) -> dict[str, object]:
    root.mkdir()
    (root / "Sources").mkdir()
    dependencies = " ".join(
        f'package "Dep{index}" path "deps/p{index}"' for index in range(dependency_count)
    )
    (root / "Package.ashe").write_text(
        f'package "Root" {{ version "1" dependencies {{ {dependencies} }} }}', encoding="utf-8"
    )
    source = "import Std.Math\nfn main() {}\n" if standard_import else "fn main() {}\n"
    (root / "Sources/main.ashe").write_text(source, encoding="utf-8")
    for index in range(dependency_count):
        package = root / "deps" / f"p{index}"
        (package / "Sources").mkdir(parents=True)
        (package / "Package.ashe").write_text(
            f'package "Dep{index}" {{ version "1" }}', encoding="utf-8"
        )
        (package / "Sources/dep.ashe").write_text("fn helper() {}\n", encoding="utf-8")
    return {
        "root_matches": True,
        "modules": dependency_count + 1 + int(standard_import),
    }


def fixture_digest(root: Path) -> str:
    state = hashlib.sha256()
    for path in sorted(item for item in root.rglob("*") if item.is_file()):
        relative = path.relative_to(root).as_posix().encode()
        contents = path.read_bytes()
        state.update(len(relative).to_bytes(8, "big")); state.update(relative)
        state.update(len(contents).to_bytes(8, "big")); state.update(contents)
    return state.hexdigest()


def parse_probe_result(result: subprocess.CompletedProcess[str], expected: dict[str, object]) -> dict[str, object]:
    if result.returncode != 0:
        raise RuntimeError(f"probe failed ({result.returncode}): {result.stderr}")
    if result.stderr:
        raise RuntimeError(f"probe wrote to stderr: {result.stderr}")
    try:
        parsed = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError("probe did not print one JSON object") from error
    if {key: parsed.get(key) for key in expected} != expected:
        raise RuntimeError(f"probe result did not match fixture expectation: {parsed}")
    for key in ("elapsed_ns", "allocations", "requested_bytes"):
        if not isinstance(parsed.get(key), int) or parsed[key] < 0:
            raise RuntimeError(f"probe returned invalid {key}: {parsed.get(key)}")
    return parsed


def run_probe(binary: Path, root: Path, expected: dict[str, object]) -> dict[str, object]:
    command = json.dumps([str(binary), str(root)])
    wrapper = subprocess.run(
        [sys.executable, "-c", WORKER, command], capture_output=True, text=True, check=True
    )
    wrapped = json.loads(wrapper.stdout)
    result = subprocess.CompletedProcess(
        [str(binary), str(root)], wrapped["status"], wrapped["stdout"], wrapped["stderr"]
    )
    parsed = parse_probe_result(result, expected)
    return parsed | {
        "process_elapsed_ns": wrapped["process_elapsed_ns"],
        "rss_max_bytes": wrapped["rss_max_bytes"],
    }


def paired_deltas(samples: list[dict[str, object]], metrics: tuple[str, ...]) -> list[dict[str, int]]:
    by_pair: dict[int, dict[str, dict[str, object]]] = {}
    for sample in samples:
        pair = int(sample["pair"])
        variant = str(sample["variant"])
        by_pair.setdefault(pair, {})[variant] = sample
    deltas = []
    for pair in sorted(by_pair):
        variants = by_pair[pair]
        if set(variants) != {"baseline", "candidate"}:
            raise ValueError("each pair must have one sample from each variant")
        deltas.append({
            "pair": pair,
            **{metric: int(variants["candidate"][metric]) - int(variants["baseline"][metric]) for metric in metrics},
        })
    return deltas


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--sizes", default="10,100,1000,10000")
    parser.add_argument("--pairs", type=int, default=21)
    parser.add_argument("--warmups", type=int, default=1)
    parser.add_argument("--seed", type=int, default=9101)
    parser.add_argument("--standard-import", action="store_true")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.pairs < 2 or args.warmups < 0:
        parser.error("need at least two pairs and nonnegative warmups")
    baseline, candidate = args.baseline.resolve(), args.candidate.resolve()
    if not baseline.is_dir() or not candidate.is_dir():
        parser.error("baseline and candidate must be worktree directories")
    rng = random.Random(args.seed)
    parameters = {
        "sizes": [int(item) for item in args.sizes.split(",")],
        "pairs": args.pairs,
        "warmups": args.warmups,
        "seed": args.seed,
        "standard_import": args.standard_import,
        "fixture_creation_measured": False,
        "load_timing": "inside probe, around load_project_sources",
    }
    result: dict[str, object] = {
        "host": {"platform": platform.platform(), "machine": platform.machine(), "python": platform.python_version()},
        "toolchain": {"rustc": tool_version(["rustc", "--version"]), "cargo": tool_version(["cargo", "--version"])},
        "parameters": parameters,
        "probe_source_sha256": digest(PROBE),
        "run_script_sha256": digest(Path(__file__)),
        "sampling": {"bootstrap_repetitions": 5000, "median_interval_confidence": 0.95},
        "trees": {"baseline": tree_metadata(baseline), "candidate": tree_metadata(candidate)},
        "workloads": {},
    }
    metrics = ("allocations", "requested_bytes", "elapsed_ns", "process_elapsed_ns", "rss_max_bytes")
    with tempfile.TemporaryDirectory(prefix="ashe-loader-alloc-") as temporary:
        scratch = Path(temporary)
        baseline_binary = build(baseline, scratch, "baseline")
        candidate_binary = build(candidate, scratch, "candidate")
        result["binaries"] = {
            "baseline": {"sha256": digest(baseline_binary)},
            "candidate": {"sha256": digest(candidate_binary)},
        }
        for count in parameters["sizes"]:
            root = scratch / f"fixture-{count}"
            expected = write_fixture(root, count, args.standard_import)
            workload: dict[str, object] = {
                "fixture_sha256": fixture_digest(root),
                "expected": expected,
                "samples": [],
            }
            for binary in (baseline_binary, candidate_binary):
                for _ in range(args.warmups):
                    run_probe(binary, root, expected)
            for pair in range(args.pairs):
                order = ["baseline", "candidate"]
                if rng.randrange(2):
                    order.reverse()
                for variant in order:
                    binary = baseline_binary if variant == "baseline" else candidate_binary
                    sample = run_probe(binary, root, expected)
                    workload["samples"].append({"pair": pair, "variant": variant, **sample})
            workload["paired_deltas"] = paired_deltas(workload["samples"], metrics)
            summary: dict[str, object] = {}
            for metric in metrics:
                summary[metric] = {}
                for variant in ("baseline", "candidate"):
                    values = [int(sample[metric]) for sample in workload["samples"] if sample["variant"] == variant]
                    summary[metric][variant] = {
                        "p50": statistics.median(values),
                        "p95": percentile(values, .95),
                        "samples": values,
                    }
                deltas = [int(sample[metric]) for sample in workload["paired_deltas"]]
                summary[metric]["paired_delta"] = {
                    "median": statistics.median(deltas),
                    "p95": percentile(deltas, .95),
                    "samples": deltas,
                }
                if metric in ("elapsed_ns", "rss_max_bytes"):
                    summary[metric]["paired_delta"]["bootstrap_95_ci_median"] = (
                        bootstrap_median_interval(deltas, args.seed + int(count) + len(metric))
                    )
            workload["summary"] = summary
            result["workloads"][str(count)] = workload
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(args.output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
