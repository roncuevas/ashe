#!/usr/bin/env python3
"""Compare manifest results from two package revisions on the same inputs."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


PROBE_SOURCE = r'''
use std::io::Read;

fn main() {
    let mut source = String::new();
    std::io::stdin().read_to_string(&mut source).unwrap();
    println!("{:?}", ashe_package::parse_manifest(&source));
}
'''


def dependencies(count: int) -> str:
    return " ".join(
        f'package "Dep{index}" path "dep-{index}"' for index in range(count)
    )


def fixtures() -> list[tuple[str, str, str]]:
    cases = []
    for count in (31, 32, 33, 128):
        cases.append(
            (
                f"unique-{count}",
                f'package "Root" {{ version "1" dependencies {{ {dependencies(count)} }} }}',
                "Ok(",
            )
        )
        duplicate = dependencies(count) + ' package "Dep7" path "duplicate"'
        cases.append(
            (
                f"duplicate-{count}",
                f'package "Root" {{ version "1" dependencies {{ {duplicate} }} }}',
                "Err(",
            )
        )
    cases.extend(
        [
            (
                "invalid-identifier",
                'package "Root" { version "1" dependencies { package "not-valid" path "x" } }',
                "Err(",
            ),
            (
                "control-character-path",
                'package "Root" { version "1" dependencies { package "Dep" path "bad\\npath" } }',
                "Err(",
            ),
            ("missing-delimiter", 'package "Root" { version "1"', "Err("),
            ("unknown-escape", 'package "Root" { version "bad\\q" }', "Err("),
            ("empty-source", "", "Err("),
        ]
    )
    return cases


def build(tree: Path, root: Path, name: str) -> Path:
    project = root / name
    (project / "src").mkdir(parents=True)
    (project / "src/main.rs").write_text(PROBE_SOURCE, encoding="utf-8")
    package_path = json.dumps((tree / "crates/ashe-package").as_posix())
    (project / "Cargo.toml").write_text(
        "[package]\nname = \"manifest-differential\"\nversion = \"0.0.0\"\n"
        "edition = \"2024\"\n\n[dependencies]\n"
        f"ashe-package = {{ path = {package_path} }}\n",
        encoding="utf-8",
    )
    env = os.environ | {"CARGO_TARGET_DIR": str(root / f"target-{name}")}
    subprocess.run(
        ["cargo", "generate-lockfile", "--offline", "--manifest-path", str(project / "Cargo.toml")],
        cwd=tree,
        env=env,
        check=True,
    )
    subprocess.run(
        ["cargo", "build", "--release", "--offline", "--locked", "--manifest-path", str(project / "Cargo.toml")],
        cwd=tree,
        env=env,
        check=True,
    )
    return Path(env["CARGO_TARGET_DIR"]) / "release/manifest-differential"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="ashe-manifest-differential-") as temporary:
        root = Path(temporary)
        baseline = build(args.baseline.resolve(), root, "baseline")
        candidate = build(args.candidate.resolve(), root, "candidate")
        records = []
        for name, source, expected in fixtures():
            runs = [
                subprocess.run(
                    [str(binary)], input=source, text=True, capture_output=True, check=False
                )
                for binary in (baseline, candidate)
            ]
            observed = [
                (run.returncode, run.stdout, run.stderr) for run in runs
            ]
            if observed[0] != observed[1]:
                raise RuntimeError(f"baseline/candidate parse differs for {name}: {observed!r}")
            if not runs[0].stdout.startswith(expected) or runs[0].stderr:
                raise RuntimeError(f"unexpected parse result for {name}: {runs[0]!r}")
            records.append(
                {
                    "case": name,
                    "expected": expected,
                    "result_sha256": hashlib.sha256(runs[0].stdout.encode()).hexdigest(),
                }
            )
        report = {
            "baseline": subprocess.check_output(
                ["git", "-C", str(args.baseline), "rev-parse", "HEAD"], text=True
            ).strip(),
            "candidate": subprocess.check_output(
                ["git", "-C", str(args.candidate), "rev-parse", "HEAD"], text=True
            ).strip(),
            "binary_sha256": {
                "baseline": hashlib.sha256(baseline.read_bytes()).hexdigest(),
                "candidate": hashlib.sha256(candidate.read_bytes()).hexdigest(),
            },
            "cases": records,
        }
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
