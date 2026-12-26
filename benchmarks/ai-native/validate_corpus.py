#!/usr/bin/env python3
"""Verify the AI-1 Ashe corpus against the current compiler.

Positive entries must produce exactly the expected stdout, empty stderr and
exit status 0. Negative entries must fail `ashe check --diagnostics json`
with exactly the expected diagnostic codes. Every run uses a fresh copy of
the entry, so package locks and build directories never touch the repository.

Exit status: 0 when every entry passes; 1 otherwise; 2 on invalid arguments.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform
import shlex
import shutil
import subprocess
import sys
import tempfile
from typing import Any, Mapping, Sequence

HARNESS = Path(__file__).resolve().parent
ROOT = HARNESS.parents[1]
MANIFEST = HARNESS / "corpus" / "manifest.json"
VALID_KINDS = ("single", "project", "negative")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load_manifest(path: Path = MANIFEST) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def manifest_problems(manifest: Mapping[str, Any], root: Path = ROOT) -> list[str]:
    """Static checks: unique ids, known kinds, existing paths and oracles."""
    problems: list[str] = []
    seen: set[str] = set()
    for entry in manifest["entries"]:
        identity = entry["id"]
        if identity in seen:
            problems.append(f"{identity}: duplicate id")
        seen.add(identity)
        if entry.get("kind") not in VALID_KINDS:
            problems.append(f"{identity}: unknown kind {entry.get('kind')!r}")
        if "path" not in entry or not (root / entry["path"]).exists():
            problems.append(f"{identity}: missing path {entry['path']}")
        if entry.get("kind") == "negative":
            if not entry.get("expected_codes"):
                problems.append(f"{identity}: negative entry without expected_codes")
        else:
            expected = entry.get("expected_stdout")
            if expected is None:
                problems.append(f"{identity}: missing expected_stdout field")
            elif not (root / expected).is_file():
                problems.append(f"{identity}: missing expected stdout {expected}")
    return problems


def evaluate_positive(
    stdout: bytes, stderr: bytes, returncode: int, expected: bytes
) -> list[str]:
    problems = []
    if returncode != 0:
        problems.append(f"exit status {returncode}")
    if stderr:
        problems.append(f"stderr not empty: {stderr[:200]!r}")
    if stdout != expected:
        problems.append(f"stdout mismatch: got {stdout[:200]!r}, expected {expected[:200]!r}")
    return problems


def diagnostic_codes(stderr: bytes) -> list[str]:
    """Parse the JSON envelope the compiler writes to stderr."""
    envelope = json.loads(stderr.decode("utf-8"))
    return [item["code"] for item in envelope["diagnostics"]]


def evaluate_negative(returncode: int, stderr: bytes, expected_codes: Sequence[str]) -> list[str]:
    problems = []
    if returncode != 1:
        problems.append(f"exit status {returncode}, expected 1")
    try:
        codes = diagnostic_codes(stderr)
    except (ValueError, KeyError, TypeError) as error:
        return problems + [f"diagnostic envelope unreadable: {error}"]
    if sorted(codes) != sorted(expected_codes):
        problems.append(f"codes {sorted(codes)} != expected {sorted(expected_codes)}")
    return problems


def prepare_working_copy(entry: Mapping[str, Any], work: Path, root: Path = ROOT) -> Path:
    """Copy a project or file into `work` and return the path to compile."""
    source = root / entry["path"]
    if source.is_file():
        destination = work / source.name
        shutil.copyfile(source, destination)
        return destination
    destination = work / entry["id"]
    shutil.copytree(source, destination, ignore=shutil.ignore_patterns(".ashe", "Generated"))
    return destination


def run_prepare_steps(entry: Mapping[str, Any], target: Path, binary: Path) -> None:
    for step in entry.get("prepare", []):
        arguments = shlex.split(step)
        if arguments[0] != "ashe":
            raise ValueError(f"unsupported prepare step: {step}")
        arguments[0] = str(binary)
        completed = subprocess.run(arguments, cwd=target, capture_output=True, check=False)
        if completed.returncode:
            raise RuntimeError(f"prepare failed: {step}: {completed.stderr.decode(errors='replace')[-400:]}")


def verify_entry(entry: Mapping[str, Any], binary: Path, work: Path, root: Path = ROOT) -> dict[str, Any]:
    target = prepare_working_copy(entry, work, root)
    run_prepare_steps(entry, target, binary)
    if entry["kind"] == "negative":
        completed = subprocess.run(
            [str(binary), "check", str(target), "--diagnostics", "json"],
            capture_output=True, check=False,
        )
        problems = evaluate_negative(completed.returncode, completed.stderr, entry["expected_codes"])
    else:
        completed = subprocess.run([str(binary), "run", str(target)], capture_output=True, check=False)
        expected = (root / entry["expected_stdout"]).read_bytes()
        problems = evaluate_positive(completed.stdout, completed.stderr, completed.returncode, expected)
    return {"id": entry["id"], "kind": entry["kind"], "passed": not problems, "problems": problems}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ashe-binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, help="write the JSON report here")
    args = parser.parse_args(argv)
    binary = args.ashe_binary.resolve()
    if not binary.is_file():
        parser.error(f"Ashe binary not found: {binary}")
    manifest = load_manifest()
    static = manifest_problems(manifest)
    if static:
        print("\n".join(static), file=sys.stderr)
        return 1
    results = []
    with tempfile.TemporaryDirectory(prefix="ashe-corpus-") as directory:
        for entry in manifest["entries"]:
            work = Path(directory) / entry["id"]
            work.mkdir()
            try:
                results.append(verify_entry(entry, binary, work))
            except (RuntimeError, ValueError, OSError, subprocess.SubprocessError) as error:
                results.append({"id": entry["id"], "kind": entry.get("kind"), "passed": False,
                                "problems": [f"could not verify: {error}"]})
    report = {
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "ashe_binary_sha256": sha256_bytes(binary.read_bytes()),
        "manifest_sha256": sha256_bytes(MANIFEST.read_bytes()),
        "passed": sum(1 for result in results if result["passed"]),
        "total": len(results),
        "results": results,
    }
    if args.output:
        args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for result in results:
        status = "PASS" if result["passed"] else "FAIL"
        print(f"{status} {result['id']}")
        for problem in result["problems"]:
            print(f"    {problem}")
    print(f"{report['passed']}/{report['total']} entries passed")
    return 0 if report["passed"] == report["total"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
