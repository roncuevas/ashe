#!/usr/bin/env python3
"""Run the existing Ashe scale harness in alternating baseline/candidate pairs."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import platform
from pathlib import Path
import subprocess
import sys
import tempfile


SIZES = (100, 250, 500, 1_000, 2_000, 5_000, 10_000)


def git(path: Path, *args: str) -> str:
    result = subprocess.run(["git", *args], cwd=path, capture_output=True, text=True, check=False)
    if result.returncode:
        raise RuntimeError(result.stderr)
    return result.stdout.strip()


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_one(worktree: Path, size: int, diagnostic: bool, output: Path) -> dict[str, object]:
    raw_path = output.with_name(f"{worktree.name}-{size}-{output.stem}.json")
    command = [
        sys.executable,
        str(worktree / "benchmarks/io2-tokio-scale/run_ashe_e2e.py"),
        "--output", str(raw_path), "--runs", "1", "--only", f"concurrent:{size}",
        "--bridge-profile", "release",
        "--bridge-metrics", "on" if diagnostic else "off",
        "--runtime-diagnostics", "on" if diagnostic else "off",
        "--allocation-tracking", "off",
    ]
    result = subprocess.run(command, cwd=worktree, capture_output=True, text=True, check=False)
    if result.returncode:
        raise RuntimeError(f"benchmark failed in {worktree} at {size}: {result.stderr}\n{result.stdout}")
    return json.loads(raw_path.read_text(encoding="utf-8"))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--sizes", type=int, nargs="+", default=SIZES)
    parser.add_argument("--diagnostic", action="store_true")
    args = parser.parse_args()
    if args.runs < 2 or any(size not in SIZES for size in args.sizes):
        parser.error("runs must be >= 2 and sizes must use the existing scale workload set")
    worktrees = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    metadata: dict[str, object] = {
        "schema_version": 1,
        "benchmark": "Ashe -> LLVM -> C executor -> real Rust bridge -> Tokio -> Ashe resume",
        "driver_sha256": sha256(Path(__file__).resolve()),
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "mode": "diagnostic" if args.diagnostic else "production-equivalent",
        "host": platform.platform(),
        "machine": platform.machine(),
        "toolchain": {
            name: subprocess.run([name, "--version"], capture_output=True, text=True, check=True)
            .stdout.splitlines()[0]
            for name in ("rustc", "cargo", "clang")
        },
        "runs_per_variant_and_size": args.runs,
        "sizes": args.sizes,
        "pair_order": "baseline-first on even rounds, candidate-first on odd rounds",
        "worktrees": {
            name: {
                "path": str(path),
                "commit": git(path, "rev-parse", "HEAD"),
                "dirty": bool(git(path, "status", "--porcelain")),
            }
            for name, path in worktrees.items()
        },
        "samples": [],
    }
    with tempfile.TemporaryDirectory(prefix="ashe-io25c-paired-") as temporary:
        output = Path(temporary) / "sample"
        for size in args.sizes:
            for round_index in range(args.runs):
                order = ("baseline", "candidate") if round_index % 2 == 0 else ("candidate", "baseline")
                for variant in order:
                    report = run_one(worktrees[variant], size, args.diagnostic, output)
                    sample = report["samples"][0]
                    metadata["samples"].append({
                        "operations": size,
                        "round": round_index,
                        "variant": variant,
                        "order": list(order),
                        "source_commit": report["source_commit"],
                        "source_sha256": report["source_sha256"],
                        "sample": sample,
                    })
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {len(metadata['samples'])} paired source samples to {args.output}")


if __name__ == "__main__":
    main()
