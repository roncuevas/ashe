#!/usr/bin/env python3
"""Paired allocation and query-lifecycle measurements for semantic queries."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import tempfile

WORKER = r'''
import json, resource, subprocess, sys
child = subprocess.run(json.loads(sys.argv[1]), capture_output=True, text=True)
rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
rss_bytes = int(rss if sys.platform == "darwin" else rss * 1024)
print(json.dumps({"status": child.returncode, "stdout": child.stdout,
                  "stderr": child.stderr, "rss_max_bytes": rss_bytes}))
'''
METRICS = ("elapsed_ns", "allocations", "requested_bytes", "answer_drop_ns", "snapshot_drop_ns", "rss_max_bytes")


def digest_bytes(contents: bytes) -> str:
    return hashlib.sha256(contents).hexdigest()


def digest_file(path: Path) -> str:
    return digest_bytes(path.read_bytes())


def write_fixture(root: Path, files: int, declarations: int) -> str:
    root.mkdir(parents=True, exist_ok=True)
    (root / "Sources").mkdir()
    (root / "Package.ashe").write_text('package "Root" { version "0.1.0" }\n', encoding="utf-8")
    manifest_hash = hashlib.sha256()
    manifest = (root / "Package.ashe").read_bytes()
    manifest_hash.update(b"Package.ashe\0" + manifest)
    for file_index in range(files):
        name = f"file{file_index:05}.ashe"
        source = "".join(
            f"public fn symbol{file_index:05}_{item:02}() -> Int {{ return {item} }}\n"
            for item in range(declarations)
        ).encode()
        (root / "Sources" / name).write_bytes(source)
        manifest_hash.update(b"Sources/" + name.encode() + b"\0" + source)
    return manifest_hash.hexdigest()


def parse_probe(status: int, stdout: str, stderr: str, expected: dict[str, object]) -> dict[str, object]:
    if status != 0:
        raise RuntimeError(f"probe exited {status}: {stderr}")
    if stderr:
        raise RuntimeError(f"probe wrote stderr: {stderr}")
    result = json.loads(stdout)
    for key, value in expected.items():
        if result.get(key) != value:
            raise RuntimeError(f"probe {key} mismatch: got {result.get(key)!r}, expected {value!r}")
    if not all(isinstance(result.get(metric), int) for metric in METRICS[:-1]):
        raise RuntimeError("probe metrics are not integers")
    return result


def run_probe(binary: Path, root: Path, operation: str, expected_items: int) -> dict[str, object]:
    command = [str(binary), str(root), operation]
    worker = subprocess.run(
        [sys.executable, "-c", WORKER, json.dumps(command)], capture_output=True, text=True, check=False
    )
    if worker.returncode != 0 or worker.stderr:
        raise RuntimeError(f"RSS worker failed: {worker.stderr or worker.stdout}")
    envelope = json.loads(worker.stdout)
    result = parse_probe(
        envelope["status"],
        envelope["stdout"],
        envelope["stderr"],
        {"root_matches": True, "operation": operation, "items": expected_items},
    )
    result["rss_max_bytes"] = envelope["rss_max_bytes"]
    return result


def percentile(values: list[float], fraction: float) -> float:
    return sorted(values)[max(0, math.ceil(fraction * len(values)) - 1)]


def paired_deltas(samples: list[dict[str, object]]) -> dict[int, dict[str, float]]:
    by_pair: dict[int, dict[str, dict[str, object]]] = {}
    for sample in samples:
        by_pair.setdefault(int(sample["pair"]), {})[str(sample["variant"])] = sample
    if any(set(pair) != {"baseline", "candidate"} for pair in by_pair.values()):
        raise ValueError("each pair needs one baseline and one candidate sample")
    return {
        pair: {metric: float(values["candidate"][metric]) - float(values["baseline"][metric]) for metric in METRICS}
        for pair, values in by_pair.items()
    }


def summarize(samples: list[dict[str, object]], seed: int) -> dict[str, object]:
    deltas = paired_deltas(samples)
    summary: dict[str, object] = {}
    for metric in METRICS:
        variants = {
            variant: [float(sample[metric]) for sample in samples if sample["variant"] == variant]
            for variant in ("baseline", "candidate")
        }
        values = [delta[metric] for delta in deltas.values()]
        rng = random.Random(seed ^ sum(map(ord, metric)))
        bootstrapped = [statistics.median(rng.choices(values, k=len(values))) for _ in range(5000)]
        summary[metric] = {
            variant: {
                "p50": statistics.median(measurements),
                "p95": percentile(measurements, 0.95),
                "samples": measurements,
            }
            for variant, measurements in variants.items()
        }
        summary[metric]["paired_delta_candidate_minus_baseline"] = {
            "median": statistics.median(values),
            "bootstrap_95_median_interval": [percentile(bootstrapped, 0.025), percentile(bootstrapped, 0.975)],
            "samples": values,
        }
    return {"metrics": summary, "paired_deltas": deltas}


def compare(
    baseline: Path,
    candidate: Path,
    root: Path,
    operation: str,
    expected_items: int,
    pairs: int,
    warmups: int,
    seed: int,
) -> list[dict[str, object]]:
    rng = random.Random(seed)
    samples: list[dict[str, object]] = []
    binaries = {"baseline": baseline, "candidate": candidate}
    for _ in range(warmups):
        for variant in ("baseline", "candidate"):
            run_probe(binaries[variant], root, operation, expected_items)
    for pair in range(pairs):
        order = ["baseline", "candidate"]
        rng.shuffle(order)
        for variant in order:
            result = run_probe(binaries[variant], root, operation, expected_items)
            samples.append({"pair": pair, "variant": variant, **result})
    return samples


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-bin", type=Path, required=True)
    parser.add_argument("--candidate-bin", type=Path, required=True)
    parser.add_argument("--baseline-tree", type=Path, required=True)
    parser.add_argument("--candidate-tree", type=Path, required=True)
    parser.add_argument("--baseline-revision", required=True)
    parser.add_argument("--candidate-revision", required=True)
    parser.add_argument("--sizes", default="100,1000,10000")
    parser.add_argument("--declarations", type=int, default=10)
    parser.add_argument("--operations", default="symbols,references")
    parser.add_argument("--pairs", type=int, default=11)
    parser.add_argument("--warmups", type=int, default=2)
    parser.add_argument("--seed", type=int, default=10103)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    sizes = [int(value) for value in args.sizes.split(",")]
    operations = args.operations.split(",")
    if args.declarations <= 0 or args.pairs <= 0 or args.warmups < 0:
        parser.error("declarations and pairs must be positive; warmups must be non-negative")
    if not set(operations) <= {"symbols", "references", "package-symbols"}:
        parser.error("operations must contain symbols, references, and/or package-symbols")

    workloads: dict[str, object] = {}
    with tempfile.TemporaryDirectory(prefix="ashe-query-allocations-") as temporary:
        for files in sizes:
            root = Path(temporary) / f"files-{files}"
            fixture_hash = write_fixture(root, files, args.declarations)
            for operation_index, operation in enumerate(operations):
                expected_items = 1 if operation == "references" else files * args.declarations
                samples = compare(
                    args.baseline_bin,
                    args.candidate_bin,
                    root,
                    operation,
                    expected_items,
                    args.pairs,
                    args.warmups,
                    args.seed + files + operation_index,
                )
                fingerprints = {sample["fingerprint"] for sample in samples}
                if len(fingerprints) != 1:
                    raise RuntimeError(f"{operation} output changed across samples: {fingerprints}")
                key = f"{files}-files-{args.declarations}-declarations-{operation}"
                workloads[key] = {
                    "files": files,
                    "declarations_per_file": args.declarations,
                    "operation": operation,
                    "fixture_sha256": fixture_hash,
                    "fingerprint": next(iter(fingerprints)),
                    "summary": summarize(samples, args.seed + files + operation_index),
                    "samples": samples,
                }
    report = {
        "host": {"platform": platform.platform(), "machine": platform.machine(), "python": platform.python_version()},
        "toolchain": {
            "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
            "cargo": subprocess.check_output(["cargo", "--version"], text=True).strip(),
        },
        "parameters": {
            "pairs": args.pairs,
            "warmups": args.warmups,
            "seed": args.seed,
            "fixture_creation_measured": False,
            "allocator_scope_by_operation": {
                "symbols": "query operation only; snapshot load happens before counters start",
                "references": "query operation only; snapshot load happens before counters start",
                "package-symbols": "package_symbols call including load, resolution, and semantic analysis",
            },
            "rss_scope": "isolated child process maximum; includes project loading and query work, not retained snapshot memory",
        },
        "trees": {
            "baseline": {
                "revision": args.baseline_revision,
                "binary_sha256": digest_file(args.baseline_bin),
                "query_lib_sha256": digest_file(args.baseline_tree / "crates/ashe-query/src/lib.rs"),
                "loader_graph_sources_sha256": digest_file(args.baseline_tree / "crates/ashe-loader/src/graph_sources.rs"),
                "collect_sha256": digest_file(args.baseline_tree / "crates/ashe-query/src/collect.rs"),
                "references_sha256": digest_file(args.baseline_tree / "crates/ashe-query/src/references.rs"),
            },
            "candidate": {
                "revision": args.candidate_revision,
                "binary_sha256": digest_file(args.candidate_bin),
                "query_lib_sha256": digest_file(args.candidate_tree / "crates/ashe-query/src/lib.rs"),
                "loader_graph_sources_sha256": digest_file(args.candidate_tree / "crates/ashe-loader/src/graph_sources.rs"),
                "collect_sha256": digest_file(args.candidate_tree / "crates/ashe-query/src/collect.rs"),
                "references_sha256": digest_file(args.candidate_tree / "crates/ashe-query/src/references.rs"),
            },
        },
        "sources": {
            "probe_sha256": digest_file(Path(__file__).with_name("src") / "bin" / "allocation_probe.rs"),
            "runner_sha256": digest_file(Path(__file__)),
        },
        "workloads": workloads,
        "limitations": [
            "requested bytes are cumulative allocator requests, not live or retained memory",
            "RSS maximum includes fixture-independent process and project-load memory; it is not query-only RSS",
            "snapshot_drop_ns is zero for package-symbols because that API returns no snapshot",
            "p95 is descriptive for the recorded sample count and is not a statistical service guarantee",
        ],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(args.output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
