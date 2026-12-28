#!/usr/bin/env python3
"""Interleaved A/B of `ashe symbols` and `ashe check` for AI-2 phase 0b.

Cases run back to back per round, alternating which binary goes first:
  symbols small, medium, large  both binaries (the classes of measure_symbols.py)
  check v1, v2                  both binaries, on generated bridge packages
  symbols v1, v2                candidate only; the baseline refuses bridges

Every run, warmups included, must exit 0 with empty stderr and print exactly the
expected output, which is built from fixtures and generator inputs rather than
taken from the binary under test. The bridge packages are generated once with
the candidate binary, which needs Cargo and the pinned nightly toolchain.

Usage:
  ab_bridge_queries.py --baseline BIN --candidate BIN --output OUT.json
                       [--warmup 5] [--repeats 60]
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent
ROOT = BENCH.parent
TESTS = ROOT / "crates" / "ashe-cli" / "tests" / "fixtures"
sys.path.insert(0, str(BENCH))
sys.path.insert(0, str(HERE))
import ab_check_latency as ab  # noqa: E402
import measure_check_latency as mcl  # noqa: E402
import measure_cli  # noqa: E402
import measure_symbols as ms  # noqa: E402

V1_MAIN = "import JSON\nfn main() {}\n"
V2_MAIN = "import GeneratedRust\nfn main() {}\n"
TOOLCHAIN = "nightly-2026-12-16"


def record(package: str, module: str, kind: str, name: str, signature: str | None,
           file: str, source: str, *, public: bool) -> dict:
    """One expected symbol, located in `source` by its declaration keyword."""
    start = source.index(f"{'enum' if kind == 'enum' else 'fn'} {name}")
    end = source.index("}", start) + 1
    line_start = source.rfind("\n", 0, start) + 1
    return {
        "abi": None,
        "file": file,
        "id": f"{package}.{module}#{kind}:{name}",
        "kind": kind,
        "library": None,
        "location": {"column": start - line_start + 1, "line": source.count("\n", 0, start) + 1},
        "module": module,
        "name": name,
        "namespace": "type" if kind == "enum" else "value",
        "package": package,
        "range": {"end": end, "start": start},
        "signature": signature,
        "visibility": "public" if public else "private",
    }


def document(symbols: list[dict]) -> str:
    body = {"command": "symbols", "schemaVersion": 1, "success": True, "symbols": symbols}
    return json.dumps(body, indent=2, sort_keys=True) + "\n"


def main_record(source: str) -> dict:
    return record("Demo", "main", "function", "main", "fn main()", "Sources/main.ashe",
                  source, public=False)


def run_tool(binary: Path, root: Path, *arguments: str) -> None:
    run = subprocess.run([str(binary), *arguments], cwd=root, capture_output=True, text=True, check=False)
    if run.returncode:
        raise RuntimeError(f"{arguments} failed: {run.stderr[-600:]}")


def package(root: Path, main: str, recipe: str) -> Path:
    return mcl.write_files(root, {
        "Package.ashe": 'package "Demo" {\n    version "0.1.0"\n}\n',
        "Sources/main.ashe": main,
        "AsheBridge.toml": recipe,
    })


def v1_package(binary: Path, root: Path) -> tuple[Path, str]:
    package(root, V1_MAIN, (TESTS / "bridge_v1.toml").read_text())
    run_tool(binary, root, "bridge", "build", "AsheBridge.toml")
    generated = json.loads((TESTS / "symbols_bridge_v1.json").read_text())
    return root, document(generated + [main_record(V1_MAIN)])


def v2_package(binary: Path, root: Path) -> tuple[Path, str]:
    host = next(
        line.removeprefix("host: ")
        for line in subprocess.run(["rustc", f"+{TOOLCHAIN}", "-vV"], capture_output=True,
                                   text=True, check=True).stdout.splitlines()
        if line.startswith("host: ")
    )
    recipe = "\n".join([
        'format = "ashe-bridge"', "version = 2", 'module = "GeneratedRust"',
        f'toolchain = "{TOOLCHAIN}"', 'cargo_version = "cargo 1.102.0-nightly (7eba9fe95 2026-12-11)"',
        'rustdoc_version = "rustdoc 1.102.0-nightly (2c3183f9c 2026-12-15)"',
        "rustdoc_format_version = 61", f'target = "{host}"', "", "[dependency]",
        'crate = "ashe_c2_generation_fixture"', 'version = "=0.1.0"', 'path = "vendor/api"',
        "default_features = false", "features = []", "", "[discovery]",
        'kind = "rustdoc.functions.v1"', "", "[[bindings]]",
        'rust_item = "ashe_c2_generation_fixture::add"', 'ashe_name = "add"', "",
    ])
    package(root, V2_MAIN, recipe)
    (root / "AsheRustBindings.toml").write_text(
        'format = "ashe-rust-bindings"\nversion = 1\ndiscovery_recipe = "AsheBridge.toml"\n\n'
        '[[functions]]\nashe_name = "add"\nthrows = "RustBridgeError"\n'
    )
    shutil.copytree(TESTS / "rust_api_generation", root / "vendor" / "api",
                    ignore=shutil.ignore_patterns("target"))
    run_tool(binary, root, "bridge", "generate", "AsheBridge.toml",
             "--bindings", "AsheRustBindings.toml", "--offline")
    (source_path,) = root.glob("Generated/AsheRust/GeneratedRust/*/wrappers/*/Sources/GeneratedRust.ashe")
    source = source_path.read_text()
    file = source_path.relative_to(root).as_posix()
    generated = [
        record("Demo", "GeneratedRust", "enum", "RustBridgeError", None, file, source, public=True),
        record("Demo", "GeneratedRust", "function", "add",
               "fn add(_ arg0: borrow Int, _ arg1: borrow Int) throws RustBridgeError -> Int",
               file, source, public=True),
    ]
    return root, document(generated + [main_record(V2_MAIN)])


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--baseline", type=Path, required=True)
    p.add_argument("--candidate", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--warmup", type=int, default=5)
    p.add_argument("--repeats", type=int, default=60)
    p.add_argument("--same-binary", action="store_true",
                   help="the two binaries are intentionally identical (A/A control)")
    a = p.parse_args(argv)
    if a.repeats < 1 or a.warmup < 0:
        p.error("--repeats must be at least 1 and --warmup at least 0")
    for flag, path in (("--baseline", a.baseline), ("--candidate", a.candidate)):
        if not path.is_file():
            p.error(f"{flag} is not a file: {path}")
    binaries = {"baseline": a.baseline.resolve(), "candidate": a.candidate.resolve()}
    try:
        hashes = ab.binary_hashes(binaries, a.same_binary)
    except ValueError as error:
        p.error(str(error))

    with tempfile.TemporaryDirectory(prefix="ashe-0b-") as d:
        work = Path(d).resolve()
        small = mcl.write_files(work / "small", {
            "Package.ashe": 'package "SmallSymbols" {\n    version "0.1.0"\n}\n',
            "Sources/main.ashe": mcl.SMALL.read_text(),
        })
        medium = work / "medium"
        shutil.copytree(mcl.MEDIUM, medium, ignore=shutil.ignore_patterns(".ashe"))
        large = mcl.write_files(work / "large", mcl.generated_large_project())
        v1, v1_symbols = v1_package(binaries["candidate"], work / "v1")
        v2, v2_symbols = v2_package(binaries["candidate"], work / "v2")

        both = ["baseline", "candidate"]
        expected = ms.expected_outputs()
        # name -> (arguments, expected stdout, labels)
        cases: dict[str, tuple[list[str], str, list[str]]] = {
            f"symbols-{name}": (["symbols", "--format", "json", str(root)], expected[name].decode(), both)
            for name, root in (("small", small), ("medium", medium), ("large", large))
        }
        for name, root, listing in (("v1", v1, v1_symbols), ("v2", v2, v2_symbols)):
            cases[f"check-{name}"] = (["check", str(root)], f"Checked {root}\n", both)
            cases[f"symbols-{name}"] = (["symbols", "--format", "json", str(root)], listing, ["candidate"])

        load_before = list(os.getloadavg())
        samples = {name: {label: [] for label in labels} for name, (_, _, labels) in cases.items()}
        for round_index in range(a.warmup + a.repeats):
            for name, (arguments, stdout, labels) in cases.items():
                for label in labels if round_index % 2 == 0 else list(reversed(labels)):
                    command = [str(binaries[label]), *arguments]
                    measurement = measure_cli.measure_command(command)
                    mcl.require_exact(measurement, command, stdout)
                    if round_index >= a.warmup:
                        samples[name][label].append(measurement)

        report: dict = {
            "loadavg_before_run": load_before,
            "loadavg_after_run": list(os.getloadavg()),
            "warmup": a.warmup,
            "repeats": a.repeats,
            "provenance": {
                "repository_revision": measure_cli.repository_revision(ROOT),
                "host": platform.platform(),
                "machine": platform.machine(),
                "binaries": hashes,
                "bridge_inputs": {
                    "v1_recipe": ab.sha256_file(v1 / "AsheBridge.toml"),
                    "v2_recipe": ab.sha256_file(v2 / "AsheBridge.toml"),
                },
            },
            "cases": {},
        }
        for name, (_, stdout, labels) in cases.items():
            row: dict = {"output_bytes": len(stdout.encode())}
            series = {}
            for label in labels:
                ms_values = [s["elapsed_seconds"] * 1000 for s in samples[name][label]]
                rss = [s["peak_rss_bytes"] / (1024 * 1024) for s in samples[name][label]]
                series[label] = (ms_values, rss)
                row[label] = {
                    "p50_ms": measure_cli.percentile(ms_values, 0.5),
                    "p95_ms": measure_cli.percentile(ms_values, 0.95),
                    "median_rss_mib": statistics.median(rss),
                    "all_ms": [round(x, 3) for x in ms_values],
                    "all_rss_mib": [round(x, 3) for x in rss],
                }
            if len(labels) == 2:
                for index, unit in ((0, "ms"), (1, "rss_mib")):
                    deltas = [c - b for b, c in zip(series["baseline"][index], series["candidate"][index])]
                    row[f"paired_median_delta_{unit}"] = statistics.median(deltas)
                    row[f"paired_median_delta_ci95_{unit}"] = list(ab.bootstrap_median_ci(deltas))
            report["cases"][name] = row

    a.output.write_text(json.dumps(report, indent=2) + "\n")
    for name, row in report["cases"].items():
        line = " ".join(f"{label}={row[label]['p50_ms']:.2f}ms/{row[label]['median_rss_mib']:.2f}MiB"
                        for label in ("baseline", "candidate") if label in row)
        if "paired_median_delta_ms" in row:
            low, high = row["paired_median_delta_ci95_ms"]
            line += f" delta={row['paired_median_delta_ms']:+.3f}ms [{low:+.3f},{high:+.3f}]"
            line += f" rss={row['paired_median_delta_rss_mib']:+.3f}"
        print(f"{name:16} {line}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
