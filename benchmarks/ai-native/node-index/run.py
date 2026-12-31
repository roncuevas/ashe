#!/usr/bin/env python3
"""Budgets B1, B3 and B5 of AI-4C: `parse` of a base tree against this one, and
the node index against `parse`.

The probe is built twice outside the workspace, once per tree; only this tree
has the index. Allocation counts and bytes do not depend on load. Times are
medians of ITERATIONS runs after one warm-up, each input and mode in its own
process.

Usage: run.py BASE_TREE OUTPUT.json
"""

from __future__ import annotations

import hashlib
import json
import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE.parent))  # `-I` leaves the script's directory out
import lexer_cost  # noqa: E402

ITERATIONS = 15
SIZES = {"size-20k": 20_000, "size-200k": 200_000, "size-2m": 2_000_000}


def build(tree: Path, work: Path, features: str) -> Path:
    crate = work / f"probe-{features or 'base'}"
    (crate / "src").mkdir(parents=True)
    (crate / "src" / "main.rs").write_text((HERE / "probe.rs").read_text())
    (crate / "Cargo.toml").write_text(
        '[package]\nname = "probe"\nversion = "0.0.0"\nedition = "2024"\n'
        f'[dependencies]\nashe-parser = {{ path = "{tree}/crates/ashe-parser" }}\n'
        "[features]\nindex = []\n[workspace]\n"
    )
    command = ["cargo", "build", "--release", "--quiet", "--manifest-path", str(crate / "Cargo.toml")]
    if features:
        command += ["--features", features]
    subprocess.run(command, check=True, env={**os.environ, "CARGO_TARGET_DIR": str(crate / "target")})
    return crate / "target" / "release" / "probe"


def generated(size: int) -> str:
    parts, total, index = [], 0, 0
    while total < size:
        parts.append(lexer_cost.unit(index))
        total += len(parts[-1].encode())
        index += 1
    return "".join(parts)


def probe(binary: Path, path: Path, mode: str) -> dict | None:
    result = subprocess.run([str(binary), str(path), mode, str(ITERATIONS)], capture_output=True, text=True)
    if result.returncode:
        if "parses" in result.stderr:
            return None
        raise RuntimeError(result.stderr)
    return json.loads(result.stdout)


def main() -> int:
    base_tree, output = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    listed = subprocess.run(["git", "ls-files", "*.ashe"], cwd=ROOT, check=True, capture_output=True, text=True)
    with tempfile.TemporaryDirectory(prefix="ashe-nodes-") as directory:
        work = Path(directory)
        base, new = build(base_tree, work, ""), build(ROOT, work, "index")
        inputs = {name: ROOT / name for name in listed.stdout.split()}
        for name, size in SIZES.items():
            path = work / f"{name}.ashe"
            path.write_text(generated(size))
            inputs[name] = path
        sizes = json.loads(subprocess.run([str(new), "sizes"], check=True, capture_output=True, text=True).stdout)
        rows = {}
        for name, path in inputs.items():
            before = probe(base, path, "parse")
            if before is None:
                continue  # Does not parse; neither tree may accept it.
            data = path.read_bytes()
            rows[name] = {
                "bytes": len(data),
                "sha256": hashlib.sha256(data).hexdigest(),
                "base_parse": before,
                "parse": probe(new, path, "parse"),
                "names": probe(new, path, "names"),
                "index": probe(new, path, "index"),
            }

    def revision(tree: Path) -> str:
        return subprocess.run(["git", "-C", str(tree), "rev-parse", "HEAD"], check=True,
                              capture_output=True, text=True).stdout.strip()

    output.write_text(json.dumps({
        "host": platform.platform(),
        "base": revision(base_tree),
        "candidate": revision(ROOT),
        "iterations": ITERATIONS,
        "load": os.getloadavg(),
        "sizes": sizes,
        "inputs": rows,
    }, indent=1) + "\n")

    failed = []
    for name, row in rows.items():
        before, parse, index = row["base_parse"], row["parse"], row["index"]
        if (before["allocations"], before["bytes"]) != (parse["allocations"], parse["bytes"]):
            failed.append(f"B1 {name}")
        if index["allocations"] > parse["allocations"] + 200:
            failed.append(f"B3 allocations {name}: {parse['allocations']} -> {index['allocations']}")
    for name in SIZES:
        parse, index = rows[name]["parse"], rows[name]["index"]
        time, peak = index["median_ns"] / parse["median_ns"], index["peak"] / parse["peak"]
        print(f"{name:10} parse {parse['median_ns'] / 1e6:8.2f} ms {parse['peak'] / 1e6:7.2f} MB "
              f"{parse['allocations']:7} allocs | index {index['median_ns'] / 1e6:8.2f} ms "
              f"{index['peak'] / 1e6:7.2f} MB {index['allocations']:7} allocs {index['nodes']:7} nodes "
              f"| x{time:.2f} time x{peak:.2f} peak {index['bytes'] / rows[name]['bytes']:.0f} B/B")
        if time > 4:
            failed.append(f"B3 time {name}: x{time:.2f}")
        if peak > 4:
            failed.append(f"B3 peak {name}: x{peak:.2f}")
    for name in SIZES:
        parse, names = rows[name]["parse"], rows[name]["names"]
        print(f"{name:10} names: +{names['allocations'] - parse['allocations']} allocs, "
              f"+{(names['bytes'] - parse['bytes']) / 1e6:.2f} MB requested, "
              f"peak x{names['peak'] / parse['peak']:.3f}, time x{names['median_ns'] / parse['median_ns']:.2f}")
    print(f"size in bytes: {sizes}")
    for small, large in (("size-20k", "size-200k"), ("size-200k", "size-2m")):
        first, second = rows[small]["index"], rows[large]["index"]
        ratios = {key: second[key] / first[key] for key in ("median_ns", "nodes", "bytes")}
        print(f"{small} -> {large}: " + " ".join(f"{key} x{value:.2f}" for key, value in ratios.items()))
        for key, limit in (("median_ns", 12), ("nodes", 11), ("bytes", 11)):
            if ratios[key] > limit:
                failed.append(f"B5 {key} {small} -> {large}: x{ratios[key]:.2f}")
    print(f"{len(rows)} inputs; over budget: {len(failed)}")
    for line in failed[:20]:
        print("  " + line)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
