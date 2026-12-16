#!/usr/bin/env python3
"""Measure cold, no-op, and source-invalidated Cargo builds of the Ashe workspace."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import io
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path, PurePosixPath

from measure_cli import (
    command_version,
    measure_command,
    percentile,
    repository_revision,
    require_success,
)


ROOT = Path(__file__).resolve().parents[1]
INVALIDATION_SOURCE = Path("crates/ashe-parser/src/expressions.rs")
BUILD_COMMAND = ["cargo", "build", "--workspace", "--locked", "--offline"]


def source_hash(workspace: Path) -> str:
    """Hash Cargo manifests and crate files, excluding host-local Cargo config."""
    inputs = [workspace / "Cargo.toml", workspace / "Cargo.lock"]
    inputs.extend(path for path in (workspace / "crates").rglob("*") if path.is_file())

    digest = hashlib.sha256()
    for path in sorted(inputs):
        relative = path.relative_to(workspace).as_posix().encode()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        content = path.read_bytes()
        digest.update(len(content).to_bytes(8, "big"))
        digest.update(content)
    return digest.hexdigest()


def cargo_config_hash(workspace: Path) -> str | None:
    """Fingerprint workspace-local Cargo configuration separately from source."""
    config = workspace / ".cargo" / "config.toml"
    if not config.is_file():
        return None
    return hashlib.sha256(config.read_bytes()).hexdigest()


def resolve_revision(reference: str, workspace: Path = ROOT) -> str | None:
    result = subprocess.run(
        ["git", "rev-parse", "--verify", f"{reference}^{{commit}}"],
        cwd=workspace,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode:
        return None
    return result.stdout.strip() or None


def copy_workspace(source: Path, destination: Path, revision: str | None = None) -> None:
    if revision is not None:
        archive = subprocess.run(
            ["git", "archive", "--format=tar", revision],
            cwd=source,
            capture_output=True,
            check=False,
        )
        if archive.returncode:
            raise RuntimeError(archive.stderr.decode(errors="replace").strip())
        destination.mkdir(parents=True)
        root = destination.resolve()
        with tarfile.open(fileobj=io.BytesIO(archive.stdout), mode="r:") as bundle:
            for member in bundle.getmembers():
                member_path = PurePosixPath(member.name)
                if member_path.is_absolute() or ".." in member_path.parts:
                    raise RuntimeError(f"unsafe path in Git archive: {member.name}")
                target = destination.joinpath(*member_path.parts)
                if not target.resolve().is_relative_to(root):
                    raise RuntimeError(f"Git archive path escapes workspace: {member.name}")
                if member.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                elif member.isfile():
                    target.parent.mkdir(parents=True, exist_ok=True)
                    source_file = bundle.extractfile(member)
                    if source_file is None:
                        raise RuntimeError(f"cannot read Git archive file: {member.name}")
                    target.write_bytes(source_file.read())
                    target.chmod(member.mode & 0o777)
                else:
                    raise RuntimeError(f"unsupported Git archive entry: {member.name}")

        # Workspace-local settings affect build timings but are not compiler source.
        local_config = source / ".cargo" / "config.toml"
        if local_config.is_file():
            copied_config = destination / ".cargo" / "config.toml"
            copied_config.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(local_config, copied_config)
        return

    ignored_names = {".git", "target", ".venv", "__pycache__", ".pytest_cache"}

    def ignore(_directory: str, names: list[str]) -> set[str]:
        return {name for name in names if name in ignored_names or name.startswith("target-")}

    shutil.copytree(source, destination, ignore=ignore, symlinks=True)


def run_build(target: Path, command: list[str]) -> dict[str, int | float | str]:
    environment = os.environ.copy()
    environment["CARGO_TARGET_DIR"] = str(target)
    environment["CARGO_INCREMENTAL"] = "1"
    result = measure_command(command, env=environment)
    require_success(result, command)
    return result


def summarize(samples: list[dict[str, int | float | str]]) -> dict[str, object]:
    seconds = [float(sample["elapsed_seconds"]) for sample in samples]
    rss = [int(sample["peak_rss_bytes"]) for sample in samples]
    return {
        "samples_seconds": seconds,
        "p50_seconds": statistics.median(seconds),
        "p95_seconds": percentile(seconds, 0.95),
        "peak_rss_samples_bytes": rss,
        "p50_peak_rss_bytes": int(statistics.median(rss)),
        "p95_peak_rss_bytes": percentile(rss, 0.95),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--host-label", help="additional host detail")
    parser.add_argument(
        "--revision",
        help="Git commit or ref to measure (defaults to the current HEAD)",
    )
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    if os.name != "posix":
        parser.error("peak RSS measurement currently requires POSIX wait/resource APIs")

    requested_revision = args.revision or repository_revision(ROOT)
    if requested_revision is None:
        parser.error("run this benchmark from a Git checkout")
    revision = resolve_revision(requested_revision)
    if revision is None:
        parser.error(f"unable to resolve revision {requested_revision!r}")
    with tempfile.TemporaryDirectory(prefix="ashe-cargo-benchmark-") as temporary:
        root = Path(temporary)
        workspace = root / "workspace"
        copy_workspace(ROOT, workspace, revision)
        digest = source_hash(workspace)
        cargo_config_digest = cargo_config_hash(workspace)
        cargo_command = [
            "cargo",
            "build",
            "--manifest-path",
            str(workspace / "Cargo.toml"),
            "--workspace",
            "--locked",
            "--offline",
        ]
        cold_samples = []
        target = root / "target"
        for index in range(args.repeats):
            cold_target = root / f"cold-target-{index}"
            cold_samples.append(run_build(cold_target, cargo_command))
            if index == args.repeats - 1:
                target = cold_target
            else:
                shutil.rmtree(cold_target)
        warmup_samples = []
        for _ in range(2):
            warmup_samples.append(run_build(target, cargo_command))
        warm_samples = [run_build(target, cargo_command) for _ in range(args.repeats)]

        invalidation_path = workspace / INVALIDATION_SOURCE
        incremental_samples = []
        for index in range(args.repeats):
            # Cargo fingerprints use file mtimes; wait so this also works on filesystems
            # whose timestamp resolution is one second.
            time.sleep(1.05)
            invalidation_path.touch()
            incremental_samples.append(run_build(target, cargo_command))

    report = {
        "schema_version": 1,
        "benchmark": "Ashe workspace Cargo build latency and peak RSS",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "commit": revision,
        "source_sha256": digest,
        "workspace_cargo_config_sha256": cargo_config_digest,
        "command": BUILD_COMMAND + ["--manifest-path", "<temporary-workspace>/Cargo.toml"],
        "profile": "dev",
        "incremental_invalidation_source": INVALIDATION_SOURCE.as_posix(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "host_label": args.host_label,
        "python_version": sys.version.split()[0],
        "rustc_version": command_version("rustc", "--version"),
        "cargo_version": command_version("cargo", "--version"),
        "peak_rss_method": (
            "POSIX RUSAGE_CHILDREN from an isolated worker; excludes summed concurrent rustc RSS"
        ),
        "cold_build": summarize(cold_samples),
        "warmup_runs": len(warmup_samples),
        "warm_noop_build": summarize(warm_samples),
        "source_invalidated_incremental_build": summarize(incremental_samples),
        "limitations": [
            "Cold samples use empty Cargo target directories; Cargo registry and OS file caches are warm.",
            "Incremental samples touch one parser source file without changing its contents.",
            "Peak RSS is the largest child process RSS observed, not summed simultaneous process-tree RSS.",
            "This measures the Rust compiler workspace build, not Ashe program build latency.",
            "Compare only reports with matching source hashes, host class, and toolchain versions.",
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
