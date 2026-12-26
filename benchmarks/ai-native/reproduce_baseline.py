#!/usr/bin/env python3
"""Reproduce the existing Ashe tokenizer baseline with provenance (AI-1).

This orchestrator does not count tokens itself. It runs the existing
validator and counters, records the provenance needed to compare runs
(commit, binary hash, lock hashes, tool versions), and compares the fresh
counts with the committed reference snapshot record by record.

Exit status: 0 when every step succeeds and the counts match the snapshot;
1 when a step fails or any record differs; 2 on invalid arguments.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import platform
import subprocess
import sys
from pathlib import Path
from typing import Any, Iterable, Mapping

BENCHMARKS = Path(__file__).resolve().parents[1]
ROOT = BENCHMARKS.parent
REFERENCE_COUNTS = BENCHMARKS / "results/token-counts-v0.4-reference-baseline-20261217.json"
REFERENCE_ASYNC = BENCHMARKS / "results/token-counts-v0.4-async-20261217.json"
LOCK_FILE = BENCHMARKS / "tokenizer-lock.json"
REQUIREMENTS = BENCHMARKS / "requirements-tokenizers.txt"
PINNED_PACKAGES = ("tiktoken", "tokenizers")


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 16), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run(command: list[str], *, cwd: Path = ROOT) -> str:
    """Run a step, returning stdout; raise with the stderr tail on failure."""
    completed = subprocess.run(
        command, cwd=cwd, capture_output=True, text=True, check=False
    )
    if completed.returncode != 0:
        tail = completed.stderr.strip().splitlines()[-10:]
        raise RuntimeError(
            f"step failed ({completed.returncode}): {' '.join(command[:2])} ... "
            + " | ".join(tail)
        )
    return completed.stdout


def first_line(command: list[str]) -> str | None:
    try:
        return run(command).strip().splitlines()[0]
    except (RuntimeError, OSError, IndexError):
        return None


def installed_versions(python: str) -> dict[str, str | None]:
    script = (
        "import importlib.metadata as m, json, sys\n"
        f"names = {list(PINNED_PACKAGES)!r}\n"
        "out = {}\n"
        "for n in names:\n"
        "    try:\n"
        "        out[n] = m.version(n)\n"
        "    except m.PackageNotFoundError:\n"
        "        out[n] = None\n"
        "print(json.dumps(out))\n"
    )
    return json.loads(run([python, "-c", script]))


def git_state() -> dict[str, Any]:
    commit = run(["git", "rev-parse", "HEAD"]).strip()
    status = run(["git", "status", "--porcelain", "--untracked-files=no"]).strip()
    return {"commit": commit, "tracked_changes": bool(status)}


def provenance(ashe_binary: Path, python: str) -> dict[str, Any]:
    return {
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "git": git_state(),
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "ashe": {
            "binary_sha256": sha256_file(ashe_binary),
            "version": first_line([str(ashe_binary), "--version"]),
        },
        "clang": first_line(["clang", "--version"]),
        "python": {"version": platform.python_version(), "packages": installed_versions(python)},
        "lock_sha256": sha256_file(LOCK_FILE),
        "requirements_sha256": sha256_file(REQUIREMENTS),
    }


def _record_key(record: Mapping[str, Any]) -> tuple[str, ...]:
    if "task" in record:
        return (record["language"], record["task"], record["variant"], record["tokenizer_id"])
    return (record["fixture"], record["tokenizer_id"])


def _keyed(records: Iterable[Mapping[str, Any]], side: str) -> dict[tuple[Any, ...], Mapping[str, Any]]:
    """Index records by key. A duplicate key is an error, never a silent overwrite."""
    keyed: dict[tuple[Any, ...], Mapping[str, Any]] = {}
    for record in records:
        key = _record_key(record)
        if key in keyed:
            raise ValueError(f"duplicate {side} record for key {list(key)}")
        keyed[key] = record
    return keyed


def compare_records(
    current: Iterable[Mapping[str, Any]], reference: Iterable[Mapping[str, Any]]
) -> dict[str, Any]:
    """Compare token counts and source hashes by key; never ignore a gap."""
    current_map = _keyed(current, "current")
    reference_map = _keyed(reference, "reference")
    shared = sorted(set(current_map) & set(reference_map))
    mismatched = [
        {
            "key": list(key),
            "token_count": [reference_map[key]["token_count"], current_map[key]["token_count"]],
            "source_sha256_matches": current_map[key]["source_sha256"]
            == reference_map[key]["source_sha256"],
        }
        for key in shared
        if current_map[key]["token_count"] != reference_map[key]["token_count"]
        or current_map[key]["source_sha256"] != reference_map[key]["source_sha256"]
    ]
    return {
        "compared": len(shared),
        "matched": len(shared) - len(mismatched),
        "mismatched": mismatched,
        "only_in_current": sorted(map(list, set(current_map) - set(reference_map))),
        "only_in_reference": sorted(map(list, set(reference_map) - set(current_map))),
    }


def load_records(path: Path) -> list[Mapping[str, Any]]:
    return json.loads(path.read_text(encoding="utf-8"))["records"]


def reproduce(ashe_binary: Path, python: str, output_dir: Path) -> dict[str, Any]:
    output_dir.mkdir(parents=True, exist_ok=True)
    manifest: dict[str, Any] = {
        "schema_version": 1,
        "purpose": "AI-1 reproduction of the existing tokenizer baseline",
        "provenance": provenance(ashe_binary, python),
        "steps": {},
    }
    validation = output_dir / "tokenizer-validation.json"
    counts = output_dir / "token-counts.json"
    async_counts = output_dir / "token-counts-async.json"
    run([python, str(BENCHMARKS / "validate_tokenizer_fixtures.py"),
         "--ashe-binary", str(ashe_binary), "--output", str(validation)])
    manifest["steps"]["validate"] = "ok"
    run([python, str(BENCHMARKS / "count_tokens.py"), "--no-cache",
         "--output-json", str(counts), "--output-csv", str(output_dir / "token-counts.csv")])
    manifest["steps"]["count_tokens"] = "ok"
    run([python, str(BENCHMARKS / "count_async_tokens.py"), "--output", str(async_counts)])
    manifest["steps"]["count_async"] = "ok"

    manifest["comparison"] = {
        "counts": compare_records(load_records(counts), load_records(REFERENCE_COUNTS)),
        "async": compare_records(load_records(async_counts), load_records(REFERENCE_ASYNC)),
    }
    manifest["passed"] = all(
        not section["mismatched"] and not section["only_in_current"]
        and not section["only_in_reference"]
        for section in manifest["comparison"].values()
    )
    (output_dir / "manifest.json").write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return manifest


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ashe-binary", type=Path, required=True)
    parser.add_argument("--python", default=sys.executable,
                        help="interpreter of the pinned tokenizer venv")
    parser.add_argument("--output-dir", type=Path, required=True,
                        help="new directory for raw outputs; use outside the repository")
    args = parser.parse_args(argv)
    if not args.ashe_binary.is_file():
        parser.error(f"Ashe binary not found: {args.ashe_binary}")
    try:
        manifest = reproduce(args.ashe_binary.resolve(), args.python, args.output_dir.resolve())
    except (RuntimeError, OSError, KeyError, ValueError, json.JSONDecodeError) as error:
        print(f"reproduction failed: {error}", file=sys.stderr)
        return 1
    for name, section in manifest["comparison"].items():
        print(f"{name}: matched {section['matched']}/{section['compared']}, "
              f"mismatched {len(section['mismatched'])}")
    print("PASS" if manifest["passed"] else "FAIL")
    return 0 if manifest["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
