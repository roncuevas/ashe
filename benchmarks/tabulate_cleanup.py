#!/usr/bin/env python3
"""Tables for the A2 report that `measure_cleanup_scaling.py --summarize` does not show."""

from __future__ import annotations

import gzip
import json
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from benchmarks.measure_cleanup_scaling import summarize  # noqa: E402


def load(path: Path) -> list[dict]:
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt") as file:
        return [json.loads(line) for line in file]


def exponent(small: float, large: float, sizes: tuple[int, int]) -> str:
    """Log-log slope between two sizes: 1 is linear, 2 is quadratic."""
    if not (small and large):
        return "—"
    return f"{math.log(large / small) / math.log(sizes[1] / sizes[0]):.2f}"


def tables(records: list[dict]) -> str:
    timing = summarize(records)
    diagnostics = [r for r in records if r["type"] == "diagnostic"]
    lines = [
        "## Times and memory (p50/p95 over successful samples; p95 is the maximum when n <= 5)",
        "",
        "| workload | n | live | profile | runs | build s | build RSS MiB | semantic ms | ownership ms "
        "| IR lowering ms | LLVM emission ms | clang+ld s | run ms | run RSS KiB | ld s (1 sample) |",
        "|---|" + "---:|" * 14,
    ]
    for d in diagnostics:
        t = timing.get(d["case"], {})

        def pair(key, scale, digits):
            return "/".join(f"{v / scale:.{digits}f}" for v in t[key]) if key in t else "—"

        lines.append(
            f"| {d['workload']} | {d['size']} | {d['live']} | {d['profile']} | {t.get('n', 0)} "
            f"| {pair('build_seconds', 1, 2)} | {pair('build_peak_rss_bytes', 2**20, 0)} "
            f"| {pair('semantic_ns', 1e6, 2)} | {pair('ownership_analysis_ns', 1e6, 2)} "
            f"| {pair('ir_lowering_ns', 1e6, 2)} | {pair('llvm_emission_ns', 1e6, 1)} "
            f"| {pair('clang_compile_link_ns', 1e9, 2)} | {pair('run_seconds', 1e-3, 1)} "
            f"| {pair('run_peak_rss_bytes', 1024, 0)} | {d.get('ld_seconds', 0):.3f} |")
    unfinished = [d for d in diagnostics if d.get("status", "ok") != "ok"]
    if unfinished:
        lines += ["", "## Cases without timings", ""] + [
            f"- {d['workload']} n={d['size']} live={d['live']} {d['profile']}: {d['status']}"
            for d in unfinished
        ]
    lines += [
        "",
        "## IR shape (one instrumented build per case)",
        "",
        "| workload | n | live | profile | IR KiB | blocks | instructions | suspends | drop sites "
        "| drop sites by path | h blocks | h instructions | optimized IR KiB | optimized drop sites "
        "| longest LLVM passes s |",
        "|---|" + "---:|" * 14,
    ]
    for d in diagnostics:
        if "llvm" not in d:  # not attempted after a censored smaller size
            continue
        ir, h, optimized = d["llvm"], d["llvm"].get("h", {}), d.get("optimized_llvm", {})
        by_path = " ".join(f"{k}={v}" for k, v in ir["drop_sites_by_path"].items()) or "—"
        passes = sorted(d.get("passes_seconds", {}).items(), key=lambda item: -item[1])[:3]
        lines.append(
            f"| {d['workload']} | {d['size']} | {d['live']} | {d['profile']} | {ir['bytes'] / 1024:.0f} "
            f"| {ir['blocks']} | {ir['instructions']} | {ir['suspend_points']} | {ir['drop_sites']} "
            f"| {by_path} | {h.get('blocks', '—')} | {h.get('instructions', '—')} "
            f"| {f'{optimized['bytes'] / 1024:.0f}' if optimized else '—'} "
            f"| {optimized.get('drop_sites', '—')} "
            f"| {'; '.join(f'{name} {seconds:.2f}' for name, seconds in passes)} |")
    index = {(d["workload"], d["size"], d["live"], d["profile"]): d for d in diagnostics}
    lines += [
        "",
        "## Growth exponent from n=100 to n=200",
        "",
        "| workload | profile | drop sites | IR bytes | build time p50 | build RSS p50 |",
        "|---|---|---:|---:|---:|---:|",
    ]
    for (workload, size, live, profile), large in index.items():
        if size != 200 or live:
            continue
        small = index.get((workload, 100, 0, profile))
        if not small:
            continue
        row = [
            exponent(small.get("llvm", {}).get(key), large.get("llvm", {}).get(key), (100, 200))
            for key in ("drop_sites", "bytes")
        ] + [
            exponent(
                timing.get(small["case"], {}).get(key, (0,))[0],
                timing.get(large["case"], {}).get(key, (0,))[0],
                (100, 200))
            for key in ("build_seconds", "build_peak_rss_bytes")
        ]
        lines.append(f"| {workload} | {profile} | " + " | ".join(row) + " |")
    return "\n".join(lines) + "\n"


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: tabulate_cleanup.py RESULTS.jsonl[.gz]", file=sys.stderr)
        return 2
    print(tables(load(Path(sys.argv[1]))), end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
