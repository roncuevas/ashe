#!/usr/bin/env python3
"""Latency, peak RSS, and output size of `ashe symbols --format json`.

Workload classes are packages (the command accepts only packages):
  small  one-file package built from the single-file corpus entry
  medium the committed `modules_basic` package
  large  the generated 80-module package used by the `ashe check` harness

Every run, including each timed sample, must exit 0 with empty stderr and print
exactly the expected document. The expected output is not taken from the binary
under test: `expected/symbols-*.json` for small and medium, and a document built
from the generator's definition for large. Latency and peak RSS are per process (RUSAGE_CHILDREN
per sample, as in `ashe check`). Output bytes and symbol counts are recorded.
This measures the command's own cost; it is not a token-savings measurement.

Usage:
  measure_symbols.py --binary BIN --output OUT.json [--warmup 5] [--repeats 60]
"""

from __future__ import annotations

import argparse
import hashlib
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
sys.path.insert(0, str(BENCH))
sys.path.insert(0, str(HERE))
import measure_cli  # noqa: E402
import measure_check_latency as mcl  # noqa: E402


def symbols_command(binary: Path, target: Path) -> list[str]:
    return [str(binary), "symbols", "--format", "json", str(target)]


def _function(module: str, name: str, start: int, end: int, line: int, *, public: bool) -> dict:
    signature = f"fn {name}(_ value: borrow Int) -> Int" if public else f"fn {name}()"
    return {
        "abi": None,
        "file": "Sources/" + module.replace(".", "/") + ".ashe",
        "id": f"LargeGenerated.{module}#function:{name}",
        "kind": "function",
        "library": None,
        "location": {"column": 8 if public else 1, "line": line},
        "module": module,
        "name": name,
        "namespace": "value",
        "package": "LargeGenerated",
        "range": {"end": end, "start": start},
        "signature": signature,
        "visibility": "public" if public else "private",
    }


def expected_large_symbols() -> bytes:
    """The `symbols` document for the generated package, built from its source text."""
    files = mcl.generated_large_project()
    symbols = []
    for index in range(mcl.LARGE_MODULES):
        module = f"Gen.M{index:03d}"
        text = files[f"Sources/Gen/M{index:03d}.ashe"]
        for function in range(mcl.LARGE_FUNCTIONS):
            name = f"f{index:03d}_{function:02d}"
            start = text.index(f"fn {name}(")
            end = text.index("}", start) + 1
            symbols.append(_function(module, name, start, end, text.count("\n", 0, start) + 1, public=True))
    main_text = files["Sources/main.ashe"]
    start = main_text.index("fn main()")
    end = main_text.rindex("}") + 1
    symbols.append(_function("main", "main", start, end, main_text.count("\n", 0, start) + 1, public=False))
    document = {"command": "symbols", "schemaVersion": 1, "success": True, "symbols": symbols}
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode()


def expected_outputs() -> dict[str, bytes]:
    return {
        "small": (HERE / "expected" / "symbols-small.json").read_bytes(),
        "medium": (HERE / "expected" / "symbols-medium.json").read_bytes(),
        "large": expected_large_symbols(),
    }


def verify(binary: Path, target: Path, expected: bytes) -> None:
    run = subprocess.run(symbols_command(binary, target), capture_output=True, check=False)
    if run.returncode != 0 or run.stderr or run.stdout != expected:
        raise RuntimeError(f"symbols output mismatch on {target}: {run.stderr.decode(errors='replace')}")


def percentile(values: list[float], fraction: float) -> float:
    return measure_cli.percentile(values, fraction)


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--warmup", type=int, default=5)
    p.add_argument("--repeats", type=int, default=60)
    a = p.parse_args(argv)
    if not a.binary.is_file():
        p.error(f"--binary is not a file: {a.binary}")
    if a.repeats < 1 or a.warmup < 0:
        p.error("--repeats must be at least 1 and --warmup at least 0")
    binary = a.binary.resolve()

    with tempfile.TemporaryDirectory(prefix="ashe-symbols-") as d:
        work = Path(d)
        small = work / "small"
        mcl.write_files(small, {
            "Package.ashe": 'package "SmallSymbols" {\n    version "0.1.0"\n}\n',
            "Sources/main.ashe": mcl.SMALL.read_text(),
        })
        medium = work / "medium"
        shutil.copytree(mcl.MEDIUM, medium, ignore=shutil.ignore_patterns(".ashe"))
        large = mcl.write_files(work / "large", mcl.generated_large_project())
        classes = {"small": small, "medium": medium, "large": large}

        report: dict = {
            "loadavg_before_run": list(os.getloadavg()),
            "warmup": a.warmup,
            "repeats": a.repeats,
            "provenance": {
                "repository_revision": measure_cli.repository_revision(ROOT),
                "host": platform.platform(),
                "machine": platform.machine(),
                "binary": {"path": str(binary), "sha256": hashlib.sha256(binary.read_bytes()).hexdigest()},
            },
            "classes": {},
        }
        expected = expected_outputs()
        for name, target in classes.items():
            output = expected[name]
            verify(binary, target, output)
            document = json.loads(output)
            cmd = symbols_command(binary, target)
            for _ in range(a.warmup):
                mcl.require_exact(measure_cli.measure_command(cmd), cmd, output.decode())
            latency, rss = [], []
            for _ in range(a.repeats):
                m = measure_cli.measure_command(cmd)
                mcl.require_exact(m, cmd, output.decode())
                latency.append(m["elapsed_seconds"] * 1000)
                rss.append(m["peak_rss_bytes"] / (1024 * 1024))
            report["classes"][name] = {
                "symbols": len(document["symbols"]),
                "output_bytes": len(output),
                "output_sha256": hashlib.sha256(output).hexdigest(),
                "p50_ms": percentile(latency, 0.5),
                "p95_ms": percentile(latency, 0.95),
                "median_rss_mib": statistics.median(rss),
                "p95_rss_mib": percentile(rss, 0.95),
                "all_ms": [round(x, 3) for x in latency],
                "all_rss_mib": [round(x, 3) for x in rss],
            }

    report["loadavg_after_run"] = list(os.getloadavg())
    a.output.write_text(json.dumps(report, indent=2) + "\n")
    for name, row in report["classes"].items():
        print(f"{name:7} symbols={row['symbols']:5} output={row['output_bytes']:8} B "
              f"p50={row['p50_ms']:.2f} ms p95={row['p95_ms']:.2f} ms rss={row['median_rss_mib']:.2f} MiB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
