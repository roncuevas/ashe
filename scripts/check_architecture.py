#!/usr/bin/env python3
"""Check the architectural layering of the Cargo workspace.

Reads `cargo metadata` (resolved graph, all features, all target platforms) and
reports:

* a workspace crate depending on a workspace crate outside its allowed set,
  in any dependency kind (normal, build, dev);
* a denied external crate (LLVM bindings, async runtimes, TLS, HTTP) reachable
  from any crate except `ashe-cli`, transitively, through any dependency kind.

`ashe-cli` is the only crate allowed to reach providers and platform code. A
crate missing from LAYERS is an error, so new crates must be classified.

Known limit: the private I/O bridge that `ashe-cli/build.rs` builds from
`io-bridge/Cargo.toml.in` has its own manifest and lock, generated in OUT_DIR.
Its dependencies are not in this graph and are not checked here.

Usage:
    python3 scripts/check_architecture.py [--toolchain 1.100.1] [--metadata-file PATH]

Exit status: 0 when the layering holds, 1 on violations, 2 on usage or
metadata errors.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections import deque
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# Allowed workspace dependencies per crate, across all dependency kinds. A dev
# dependency that is listed here is a test-only edge toward a lower layer.
LAYERS: dict[str, frozenset[str]] = {
    "ashe-lexer": frozenset(),
    "ashe-ast": frozenset(),
    "ashe-package": frozenset({"ashe-lexer"}),
    "ashe-parser": frozenset({"ashe-ast", "ashe-lexer"}),
    "ashe-modules": frozenset({"ashe-ast", "ashe-lexer", "ashe-parser"}),
    "ashe-semantics": frozenset({"ashe-ast", "ashe-parser"}),
    "ashe-loader": frozenset({"ashe-modules", "ashe-package", "ashe-parser"}),
    "ashe-ir": frozenset({"ashe-ast", "ashe-semantics", "ashe-parser"}),
    "ashe-codegen-llvm": frozenset({"ashe-ir"}),
    # The top layer: may use anything in the workspace, and nothing may use it.
    "ashe-cli": frozenset(
        {
            "ashe-ast",
            "ashe-codegen-llvm",
            "ashe-ir",
            "ashe-lexer",
            "ashe-loader",
            "ashe-modules",
            "ashe-package",
            "ashe-parser",
            "ashe-semantics",
        }
    ),
}

TOP_LAYER = "ashe-cli"

# External crates that the frontend, IR, and backend must never reach. A name
# matches exactly or as a prefix followed by "-" (for example tokio-util).
DENIED_EXTERNAL = ("tokio", "reqwest", "rustls", "hyper", "h2", "mio", "llvm-sys", "inkwell")


def _denied(name: str) -> bool:
    return any(name == root or name.startswith(root + "-") for root in DENIED_EXTERNAL)


def load_metadata(path: Path | None, toolchain: str | None = None) -> dict:
    if path is not None:
        return json.loads(path.read_text(encoding="utf-8"))
    cargo = ["cargo"] if toolchain is None else ["cargo", f"+{toolchain}"]
    command = cargo + ["metadata", "--format-version", "1", "--all-features", "--locked"]
    try:
        completed = subprocess.run(
            command, cwd=REPO_ROOT, check=True, capture_output=True, text=True
        )
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"cargo metadata failed: {error}") from error
    return json.loads(completed.stdout)


def build_graph(metadata: dict) -> tuple[dict[str, str], set[str], list[tuple[str, str, str, str]]]:
    """Return (id->name, workspace names, edges (src, dst, kind, target))."""
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    workspace = {names[member] for member in metadata["workspace_members"]}
    edges: list[tuple[str, str, str, str]] = []
    for node in metadata["resolve"]["nodes"]:
        source = names[node["id"]]
        for dependency in node["deps"]:
            target = names[dependency["pkg"]]
            for dep_kind in dependency["dep_kinds"]:
                kind = dep_kind["kind"] or "normal"
                platform = dep_kind["target"] or "all platforms"
                edges.append((source, target, kind, platform))
    return names, workspace, edges


def check(metadata: dict) -> tuple[list[str], dict[str, int]]:
    """Return (violation messages, edge counts by kind) for one metadata graph."""
    _, workspace, edges = build_graph(metadata)
    violations: list[str] = []
    counts = {"normal": 0, "build": 0, "dev": 0}

    for crate in sorted(workspace):
        if crate not in LAYERS:
            violations.append(f"{crate}: no layer rule; classify it in LAYERS")

    outgoing: dict[str, list[tuple[str, str, str]]] = {}
    for source, target, kind, platform in edges:
        counts[kind] = counts.get(kind, 0) + 1
        outgoing.setdefault(source, []).append((target, kind, platform))
        if source in workspace and target in workspace:
            allowed = LAYERS.get(source)
            if allowed is None:
                continue
            if target not in allowed:
                violations.append(
                    f"{source} -> {target} [{kind}, {platform}]: not an allowed workspace dependency"
                )

    for crate in sorted(workspace):
        if crate == TOP_LAYER:
            continue
        for steps in _reach_denied(crate, outgoing):
            denied = steps[-1].split(" -> ")[1].split(" (")[0]
            violations.append(f"{crate} reaches denied crate {denied}: " + "; ".join(steps))
    return violations, counts


def _step(source: str, target: str, kind: str, platform: str) -> str:
    if kind == "normal" and platform == "all platforms":
        return f"{source} -> {target}"
    return f"{source} -> {target} ({kind}, {platform})"


def _reach_denied(start: str, outgoing: dict[str, list[tuple[str, str, str]]]):
    """Yield the path (as readable steps) to each denied crate reachable from start."""
    seen = {start}
    queue: deque[tuple[str, list[str]]] = deque([(start, [])])
    while queue:
        current, steps = queue.popleft()
        for target, kind, platform in outgoing.get(current, []):
            if target in seen:
                continue
            seen.add(target)
            next_steps = steps + [_step(current, target, kind, platform)]
            if _denied(target):
                yield next_steps
            else:
                queue.append((target, next_steps))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--metadata-file", type=Path, help="read cargo metadata JSON from this file")
    parser.add_argument("--toolchain", help="run cargo with this rustup toolchain, for example 1.100.1")
    arguments = parser.parse_args(argv)
    try:
        metadata = load_metadata(arguments.metadata_file, arguments.toolchain)
    except (OSError, json.JSONDecodeError) as error:
        print(f"cannot read metadata: {error}", file=sys.stderr)
        return 2

    violations, counts = check(metadata)
    print(
        "Edges checked: "
        + ", ".join(f"{kind}={counts.get(kind, 0)}" for kind in ("normal", "build", "dev"))
    )
    if violations:
        print("Architecture violations:")
        for violation in violations:
            print(f"  - {violation}")
        return 1
    print("Architecture layering holds.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
