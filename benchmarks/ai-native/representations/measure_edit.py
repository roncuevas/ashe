#!/usr/bin/env python3
"""Budgets of `view` and `apply` (`docs/AI_NATIVE_AI5_2B_PROTOCOL.md`, section
10). The input is generated, formatted and passes `ashe check`. Every run must
exit 0 with empty stderr and print what was verified first.

Usage: measure_edit.py --ashe ASHE --tool ashe-representations --output OUT.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import statistics
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent.parent))
sys.path.insert(0, str(HERE))
import response_analysis  # noqa: E402
from measure import SIZES, TEMPLATE, toolchain  # noqa: E402
from measure_responses import run  # noqa: E402

EDITED = "var total = point.x + point.y"
NEW = "var total = point.x - point.y"


def handles(view: bytes) -> list[int]:
    """The ids of the statements to edit, in order."""
    found = []
    for line in view.decode().splitlines()[2:]:
        margin, _, code = line.partition("\t")
        if code.strip() == EDITED:
            found.append(int(margin.split(":")[0].lstrip("#")))
    return found


def request(path: Path, ids: list[int]) -> bytes:
    operations = [{"op": "replace", "node": {"id": i, "kind": "binding"}, "code": NEW} for i in ids]
    digest = "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
    return json.dumps({"version": 1, "file": str(path), "digest": digest, "operations": operations}).encode()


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
            body = "\n".join(TEMPLATE.format(n=n) for n in range(count)) + "\nfn main() {}\n"
            path.write_text(body, encoding="utf-8")
            path.write_bytes(run([str(tool), "print", str(path)])["stdout"])
            ids = handles(run([str(tool), "view", str(path)])["stdout"])
            assert len(ids) == count, (label, len(ids))
            one, many = Path(work) / f"{label}-1.json", Path(work) / f"{label}-64.json"
            one.write_bytes(request(path, [ids[count // 2]]))
            planned = {
                "check": [str(ashe), "check", str(path)],
                "fmt": [str(ashe), "fmt", "--check", str(path)],
                "view": [str(tool), "view", str(path)],
                "view-declaration": [str(tool), "view", str(path), "--declaration", f"area{count // 2}"],
                "apply": [str(tool), "apply", str(path), str(one)],
            }
            if count >= 64:
                many.write_bytes(request(path, ids[:: count // 64][:64]))
                planned["apply-64"] = [str(tool), "apply", str(path), str(many)]
            expected = {key: run(argv)["stdout"] for key, argv in planned.items()}
            for key in planned:
                if key.startswith("apply") and b'"status":"applied"' not in expected[key]:
                    raise SystemExit(f"{label} {key}: {expected[key][:500]!r}")
            samples: dict[str, list] = {key: [] for key in planned}
            keys = list(planned)
            for round_ in range(args.rounds):
                at = round_ % len(keys)
                for key in keys[at:] + keys[:at]:
                    measured = run(planned[key])
                    if measured.pop("stdout") != expected[key]:
                        raise SystemExit(f"{label} {key}: the output changed between runs")
                    samples[key].append(measured)
            timings[label] = samples
            data = path.read_bytes()
            fixtures[label] = {"bytes": len(data), "lines": data.count(b"\n"),
                               "sha256": hashlib.sha256(data).hexdigest()}

    def value(label, key, field, at=None):
        rows = timings[label][key]
        return statistics.median(rows[i][field] for i in (at or range(len(rows))))

    # Each bound is a difference or a ratio of medians, with its 95 % bootstrap
    # interval over whole rounds.
    measures = {}

    def bound(name, limit, estimate):
        low, high = response_analysis.interval(estimate, args.rounds)
        verdict = "met" if high <= limit else "exceeded" if low > limit else "inconclusive"
        measures[name] = {"limit": limit, "estimate": estimate(range(args.rounds)),
                          "ci95": [low, high], "verdict": verdict}

    for label in SIZES:
        bound(f"apply_over_check_and_fmt_ms {label}", 5.0, lambda at: (
            value(label, "apply", "wall_ns", at) - value(label, "check", "wall_ns", at)
            - value(label, "fmt", "wall_ns", at)) / 1e6)
        bound(f"apply_rss_over_check {label}", 1.5, lambda at: (
            value(label, "apply", "peak_rss", at) / value(label, "check", "peak_rss", at)))
        for key in ("view", "view-declaration"):
            bound(f"{key}_over_fmt_ms {label}", 2.0, lambda at: (
                value(label, key, "wall_ns", at) - value(label, "fmt", "wall_ns", at)) / 1e6)
    small, large = SIZES
    for key in ("apply", "view"):
        bound(f"{key}_growth_16x", 20.0, lambda at: (
            value(large, key, "wall_ns", at) / value(small, key, "wall_ns", at)))
    bound("64_operations_over_1", 1.3, lambda at: (
        value(large, "apply-64", "wall_ns", at) / value(large, "apply", "wall_ns", at)))

    distributions = {
        label: {key: {field: {"p50": statistics.median(s[field] for s in rows),
                              "p95": response_analysis.percentile([s[field] for s in rows], 0.95)}
                      for field in ("wall_ns", "peak_rss")}
                for key, rows in samples.items()}
        for label, samples in timings.items()}
    report = {
        "captured": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "toolchain": toolchain(),
        "binaries": {name: hashlib.sha256(p.read_bytes()).hexdigest() for name, p in (("ashe", ashe), ("tool", tool))},
        "rounds": args.rounds, "fixtures": fixtures, "measures": measures,
        "distributions": distributions, "timings": timings,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for name, found in measures.items():
        print(f"{name}: {found['estimate']:.2f} (limit {found['limit']}) "
              f"[{found['ci95'][0]:.2f}, {found['ci95'][1]:.2f}] {found['verdict']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
