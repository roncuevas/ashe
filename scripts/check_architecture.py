#!/usr/bin/env python3
"""Check the architectural layering of the Cargo workspace.

Reads `cargo metadata` (resolved graph, all features, all target platforms) and
reports:

* a workspace crate that reaches another workspace crate outside its allowed
  closure, directly or through any chain of packages (external crates and
  non-member path crates included), in any dependency kind (normal, build, dev);
* a denied external crate (LLVM bindings, async runtimes, TLS, HTTP) reachable
  from any crate except `ashe-cli`, through any chain and dependency kind.

`ashe-cli` is the only crate allowed to reach providers and platform code. A
crate missing from LAYERS is an error, so new crates must be classified. An
empty workspace is an error, so a bad metadata file cannot pass silently.

The private I/O bridge that `ashe-cli/build.rs` builds from
`crates/ashe-cli/io-bridge/Cargo.toml.in` has its own manifest and lock, so it is
not in the workspace graph. It is audited separately, in two variants that
`build.rs` also builds: the plain archive (Tokio only) and the HTTP archive
(Tokio and reqwest). For each variant the manifest is generated from the same
template with the same source path, resolved with its own `Cargo.lock.in` and
`--locked`. The plain variant must not reach HTTP or TLS crates, so programs
that only use timers do not carry HTTP. Each variant may have only the direct
dependencies listed in BRIDGE_DIRECT, and no workspace crate may appear in it.

Usage:
    python3 scripts/check_architecture.py [--toolchain 1.100.1] [--metadata-file PATH]

Exit status: 0 when the layering and both bridge variants hold, 1 on
violations (including an empty workspace), 2 on usage or metadata errors.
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
# dependency that is listed here is a test-only edge toward a lower layer. A
# crate may reach, transitively, only the closure of its own entry here.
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
    # Read-only semantic query (AI-2, PR 78). Built on the loader and the analysis;
    # it must not reach IR lowering or code generation. Its dev dependency on the
    # parser is listed because the edge kind is not part of the rule.
    "ashe-query": frozenset(
        {
            "ashe-ast",
            "ashe-loader",
            "ashe-modules",
            "ashe-package",
            "ashe-parser",
            "ashe-semantics",
        }
    ),
    # Budgeted source context (AI-3). Optional: it consumes the query layer, and
    # nothing below the CLI may use it.
    "ashe-context": frozenset({"ashe-ast", "ashe-query"}),
    # The formatter (AI-4B). Frontend only, and nothing below the CLI may use it.
    "ashe-fmt": frozenset({"ashe-ast", "ashe-lexer", "ashe-parser"}),
    # The top layer: may use anything in the workspace, and nothing may use it.
    "ashe-cli": frozenset(
        {
            "ashe-ast",
            "ashe-codegen-llvm",
            "ashe-context",
            "ashe-fmt",
            "ashe-ir",
            "ashe-lexer",
            "ashe-loader",
            "ashe-modules",
            "ashe-package",
            "ashe-parser",
            "ashe-query",
            "ashe-semantics",
        }
    ),
}

TOP_LAYER = "ashe-cli"

# External crates that every crate except the top layer must never reach. A name
# matches exactly or as a prefix followed by "-" (for example tokio-util).
DENIED_EXTERNAL = (
    "tokio",
    "reqwest",
    "rustls",
    "native-tls",
    "openssl",
    "hyper",
    "h2",
    "mio",
    "async-std",
    "smol",
    "ureq",
    "isahc",
    "llvm-sys",
    "inkwell",
)


# The private I/O bridge (crates/ashe-cli/io-bridge). Its direct dependencies are
# classified here; a new direct dependency fails until it is added with a reason.
BRIDGE_ROOT = Path("crates/ashe-cli/io-bridge")
BRIDGE_SOURCE = Path("crates/ashe-cli/src/io_bridge.rs")
BRIDGE_PACKAGE = "ashe-io-bridge"
BRIDGE_DIRECT = frozenset({"tokio", "reqwest"})  # tokio: provider runtime; reqwest: HTTP variant only
# HTTP and TLS providers forbidden in the plain variant: every such name in DENIED_EXTERNAL.
BRIDGE_HTTP_TLS = ("reqwest", "hyper", "h2", "rustls", "native-tls", "openssl", "ureq", "isahc")


def _denied(name: str) -> bool:
    return any(name == root or name.startswith(root + "-") for root in DENIED_EXTERNAL)


def _allowed_closure(name: str) -> frozenset[str]:
    """Every workspace crate that `name` may reach, directly or through allowed crates."""
    seen: set[str] = set()
    stack = list(LAYERS.get(name, frozenset()))
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.add(current)
        stack.extend(LAYERS.get(current, frozenset()))
    return frozenset(seen)


def check_bridge(metadata: dict, variant: str) -> tuple[list[str], int]:
    """Audit one bridge variant from its own resolved metadata.

    `variant` is "plain" (no HTTP or TLS allowed) or "http" (reqwest allowed).
    Returns (violation messages, number of packages in the bridge graph).
    """
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    members = [names[member] for member in metadata["workspace_members"]]
    violations: list[str] = []
    if members != [BRIDGE_PACKAGE]:
        return [f"bridge[{variant}]: expected one member {BRIDGE_PACKAGE}, found {members}"], 0

    root = next(node for node in metadata["resolve"]["nodes"] if names[node["id"]] == BRIDGE_PACKAGE)
    for dependency in root["deps"]:
        kinds = {dep_kind["kind"] or "normal" for dep_kind in dependency["dep_kinds"]}
        name = names[dependency["pkg"]]
        if name not in BRIDGE_DIRECT:
            violations.append(
                f"bridge[{variant}] direct dependency {name} ({', '.join(sorted(kinds))}) "
                "is not classified in BRIDGE_DIRECT"
            )
        if kinds != {"normal"}:
            violations.append(
                f"bridge[{variant}] direct dependency {name} must be a normal dependency, "
                f"found {', '.join(sorted(kinds))}"
            )

    # The bridge is the provider layer, so its transitive dependencies of Tokio and
    # reqwest are expected. What it must never reach is workspace code or LLVM.
    closure = {names[node["id"]] for node in metadata["resolve"]["nodes"]}
    for name in sorted(closure):
        if name.startswith("ashe-") and name != BRIDGE_PACKAGE:
            violations.append(f"bridge[{variant}] reaches workspace crate {name}")
        if _denied(name) and name in ("llvm-sys", "inkwell"):
            violations.append(f"bridge[{variant}] reaches LLVM binding {name}")
    if variant == "plain":
        for name in sorted(closure):
            if any(name == root or name.startswith(root + "-") for root in BRIDGE_HTTP_TLS):
                violations.append(f"bridge[plain] reaches HTTP or TLS crate {name}")
    return violations, len(closure)


def bridge_metadata(variant: str, toolchain: str | None = None, source: Path | None = None) -> dict:
    """Resolve the bridge manifest that build.rs generates for `variant`, with its own lock."""
    import tempfile

    template = (REPO_ROOT / BRIDGE_ROOT / "Cargo.toml.in").read_text(encoding="utf-8")
    source_path = (source or (REPO_ROOT / BRIDGE_SOURCE)).resolve()
    manifest_text = template.replace("__ASHE_IO_BRIDGE_SOURCE__", str(source_path).replace("\\", "\\\\"))
    lock_text = (REPO_ROOT / BRIDGE_ROOT / "Cargo.lock.in").read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix=f"bridge-{variant}-") as directory:
        manifest = Path(directory) / "Cargo.toml"
        manifest.write_text(manifest_text, encoding="utf-8")
        (Path(directory) / "Cargo.lock").write_text(lock_text, encoding="utf-8")
        cargo = ["cargo"] if toolchain is None else ["cargo", f"+{toolchain}"]
        command = cargo + ["metadata", "--format-version", "1", "--locked", "--manifest-path", str(manifest)]
        if variant == "http":
            command.append("--all-features")
        try:
            completed = subprocess.run(command, capture_output=True, text=True, check=True)
        except (OSError, subprocess.CalledProcessError) as error:
            raise RuntimeError(f"bridge[{variant}] metadata failed: {error}") from error
    return json.loads(completed.stdout)


def load_metadata(path: Path | None, toolchain: str | None = None) -> dict:
    """Read metadata from a file, or run `cargo metadata`. Raises RuntimeError on failure."""
    if path is not None:
        return json.loads(path.read_text(encoding="utf-8"))
    cargo = ["cargo"] if toolchain is None else ["cargo", f"+{toolchain}"]
    command = cargo + ["metadata", "--format-version", "1", "--all-features", "--locked"]
    try:
        completed = subprocess.run(
            command, cwd=REPO_ROOT, check=True, capture_output=True, text=True
        )
    except (OSError, subprocess.CalledProcessError) as error:
        raise RuntimeError(f"cargo metadata failed: {error}") from error
    return json.loads(completed.stdout)


def _step(source: str, target: str, kind: str, platform: str) -> str:
    if kind == "normal" and platform == "all platforms":
        return f"{source} -> {target}"
    return f"{source} -> {target} ({kind}, {platform})"


def check(metadata: dict) -> tuple[list[str], dict[str, int]]:
    """Return (violation messages, edge counts by kind) for one metadata graph.

    Nodes are keyed by package id, so two versions of one crate stay distinct;
    names are used only for messages and for the layer rules.
    """
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    members = metadata["workspace_members"]
    violations: list[str] = []
    counts = {"normal": 0, "build": 0, "dev": 0}

    if not members:
        return ["workspace has no members; the metadata is not a workspace"], counts

    member_names = {member: names[member] for member in members}
    for member, name in sorted(member_names.items(), key=lambda item: item[1]):
        if name not in LAYERS:
            violations.append(f"{name}: no layer rule; classify it in LAYERS")

    outgoing: dict[str, list[tuple[str, str, str]]] = {}
    for node in metadata["resolve"]["nodes"]:
        for dependency in node["deps"]:
            # Cargo always reports at least one kind; an empty list must not drop the edge.
            for dep_kind in dependency["dep_kinds"] or [{"kind": None, "target": None}]:
                kind = dep_kind["kind"] or "normal"
                platform = dep_kind["target"] or "all platforms"
                counts[kind] = counts.get(kind, 0) + 1
                outgoing.setdefault(node["id"], []).append((dependency["pkg"], kind, platform))

    for member, source_name in sorted(member_names.items(), key=lambda item: item[1]):
        if source_name == TOP_LAYER or source_name not in LAYERS:
            continue
        allowed = _allowed_closure(source_name)
        reported: set[tuple[str, str]] = set()
        seen = {member}
        queue: deque[tuple[str, list[str]]] = deque([(member, [])])
        while queue:
            current, steps = queue.popleft()
            for target, kind, platform in outgoing.get(current, []):
                if target in seen:
                    continue
                seen.add(target)
                next_steps = steps + [_step(names[current], names[target], kind, platform)]
                target_name = names[target]
                if target in member_names and member_names[target] not in allowed:
                    if (source_name, target_name) in reported:
                        pass
                    elif len(next_steps) == 1:
                        violations.append(
                            f"{source_name} -> {target_name} [{kind}, {platform}]: "
                            "not an allowed workspace dependency"
                        )
                    else:
                        violations.append(
                            f"{source_name} reaches workspace crate {target_name}: "
                            + "; ".join(next_steps)
                        )
                if _denied(target_name) and (source_name, target_name) not in reported:
                    violations.append(
                        f"{source_name} reaches denied crate {target_name}: "
                        + "; ".join(next_steps)
                    )
                    reported.add((source_name, target_name))
                queue.append((target, next_steps))
    return violations, counts


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--metadata-file", type=Path, help="read cargo metadata JSON from this file")
    parser.add_argument("--toolchain", help="run cargo with this rustup toolchain, for example 1.100.1")
    arguments = parser.parse_args(argv)
    try:
        metadata = load_metadata(arguments.metadata_file, arguments.toolchain)
        violations, counts = check(metadata)
        bridge_sizes: dict[str, int] = {}
        if arguments.metadata_file is None:
            for variant in ("plain", "http"):
                found, size = check_bridge(
                    bridge_metadata(variant, arguments.toolchain), variant
                )
                violations.extend(found)
                bridge_sizes[variant] = size
    except (OSError, RuntimeError, json.JSONDecodeError, KeyError, TypeError) as error:
        print(f"cannot check metadata: {error!r}", file=sys.stderr)
        return 2
    if bridge_sizes:
        print(
            "Bridge packages: "
            + ", ".join(f"{variant}={size}" for variant, size in bridge_sizes.items())
        )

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
