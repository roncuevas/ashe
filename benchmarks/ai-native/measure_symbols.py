#!/usr/bin/env python3
"""Latency, peak RSS, and output size of `ashe symbols --format json`.

Workload classes are packages (the command accepts only packages):
  small  one-file package built from the single-file corpus entry
  medium the committed `modules_basic` package
  large  the generated 80-module package used by the `ashe check` harness

Each class is verified before timing: the command must exit 0 with empty
stderr, print a JSON document whose `success` is true, and print identical
bytes on repeated runs. Latency and peak RSS are per process (RUSAGE_CHILDREN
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


def verify(binary: Path, target: Path) -> bytes:
    """Runs the command three times; returns the output after checking it is stable."""
    outputs = []
    for _ in range(3):
        run = subprocess.run(symbols_command(binary, target), capture_output=True, check=False)
        if run.returncode != 0 or run.stderr:
            raise RuntimeError(f"symbols failed on {target}: {run.stderr.decode(errors='replace')}")
        document = json.loads(run.stdout)
        if document.get("success") is not True:
            raise RuntimeError(f"symbols did not report success on {target}")
        outputs.append(run.stdout)
    if len(set(outputs)) != 1:
        raise RuntimeError(f"symbols output differs between runs on {target}")
    return outputs[0]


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
        for name, target in classes.items():
            output = verify(binary, target)
            document = json.loads(output)
            cmd = symbols_command(binary, target)
            for _ in range(a.warmup):
                measure_cli.require_success(measure_cli.measure_command(cmd), cmd)
            latency, rss = [], []
            for _ in range(a.repeats):
                m = measure_cli.measure_command(cmd)
                measure_cli.require_success(m, cmd)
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
