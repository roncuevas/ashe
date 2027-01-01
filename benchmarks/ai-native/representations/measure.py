#!/usr/bin/env python3
"""Cost of `print`, its check included, against `ashe fmt` on the same input
(budgets P1-P3 of `docs/AI_NATIVE_AI5_2_DESIGN.md`, section 11).

The input is generated and already formatted, so `ashe fmt --check` exits 0.
Every run must exit 0 with empty stderr and print what was verified first.

Usage: measure.py --ashe ASHE --tool ashe-representations --output OUT.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import statistics
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent.parent))
import response_analysis  # noqa: E402
from measure_responses import run  # noqa: E402

SIZES = {"1x": 25, "16x": 400}
TEMPLATE = """// Item {n}: a shape and what is done with it.
public struct Point{n} {{
    x: Int, // horizontal
    y: Int,
}}

enum Shape{n} {{
    case square(Int)
    case unknown
}}

fn area{n}(of shape: Shape{n}) -> Int {{
    switch shape {{
    case .square(side):
        return side * side
    default:
        return 0
    }}
}}

fn use{n}(point: own Point{n}) throws Shape{n} -> Int {{
    var total = point.x + point.y
    if total == 0 {{
        throw Shape{n}.unknown
    }}
    while total < 10 {{
        total = total + area{n}(of: Shape{n}.square(2))
    }}
    print("point {n}: \\(total) ñ")
    return total
}}
"""


def toolchain() -> dict:
    version = lambda *argv: subprocess.run(argv, capture_output=True, text=True, check=True).stdout.splitlines()[0]
    return {"rustc": version("rustc", "-V"), "cargo": version("cargo", "-V"),
            "python": platform.python_version(), "build": "cargo build --release --locked"}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--ashe", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=30)
    args = parser.parse_args()
    ashe, tool = args.ashe.resolve(), args.tool.resolve()
    timings, fixtures = {}, {}
    with tempfile.TemporaryDirectory() as work:
        for label, count in SIZES.items():
            path = Path(work) / f"{label}.ashe"
            path.write_text("\n".join(TEMPLATE.format(n=n) for n in range(count)), encoding="utf-8")
            printed = run([str(tool), "print", str(path)])["stdout"]
            path.write_bytes(printed)
            planned = {"fmt": [str(ashe), "fmt", "--check", str(path)], "print": [str(tool), "print", str(path)]}
            expected = {key: run(argv)["stdout"] for key, argv in planned.items()}
            if expected["print"] != printed:
                raise SystemExit(f"{label}: printing is not idempotent")
            samples: dict[str, list] = {key: [] for key in planned}
            keys = list(planned)
            for round_ in range(args.rounds):
                for key in keys[round_ % 2:] + keys[:round_ % 2]:
                    measured = run(planned[key])
                    if measured.pop("stdout") != expected[key]:
                        raise SystemExit(f"{label} {key}: the output changed between runs")
                    samples[key].append(measured)
            timings[label] = {key: {"samples": samples[key]} for key in keys}
            fixtures[label] = {"bytes": len(printed), "lines": printed.count(b"\n"),
                               "sha256": hashlib.sha256(printed).hexdigest()}

    comparisons, cases = {}, {"P1": [], "P2": [], "P3": []}
    distributions = {}
    for label, rows in timings.items():
        for budget, field in (("P1", "wall_ns"), ("P2", "peak_rss")):
            result = response_analysis.paired(rows, "print", "fmt", field)
            comparisons[f"{budget} {label}"] = result
            cases[budget].append((label, result["ratio"], result["ratio_ci95"]))
        distributions[label] = {
            key: {field: {"p50": statistics.median(s[field] for s in row["samples"]),
                          "p95": response_analysis.percentile([s[field] for s in row["samples"]], 0.95)}
                  for field in ("wall_ns", "peak_rss")}
            for key, row in rows.items()}
    small, large = ([s["wall_ns"] for s in timings[label]["print"]["samples"]] for label in SIZES)
    ratio = lambda at: statistics.median(large[i] for i in at) / statistics.median(small[i] for i in at)
    cases["P3"].append(("print", statistics.median(large) / statistics.median(small),
                        response_analysis.interval(ratio, len(small))))
    verdicts = {name: response_analysis.classify(found, {"P1": 4.0, "P2": 4.0, "P3": 20.0}[name])
                for name, found in cases.items()}
    report = {
        "captured": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "toolchain": toolchain(),
        "binaries": {name: hashlib.sha256(p.read_bytes()).hexdigest() for name, p in (("ashe", ashe), ("tool", tool))},
        "rounds": args.rounds, "fixtures": fixtures, "verdicts": verdicts,
        "comparisons": comparisons, "distributions": distributions, "timings": timings,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({"verdicts": verdicts, "distributions": distributions, "fixtures": fixtures}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
