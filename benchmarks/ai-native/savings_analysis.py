#!/usr/bin/env python3
"""Reproduce and decompose the canonical-to-compact reduction (AI-1).

Reads the committed v0.4 snapshot (`benchmarks/results/token-counts-v0.4-
reference-baseline-20261217.json`) and computes, for each language and
tokenizer, the percentage reduction from the canonical to the compact
variant of each of the five tasks. The headline figure in the report is the
unweighted mean of those five per-task percentages under cl100k_base,
without comments. Other aggregations are printed so the sensitivity to
weighting, tokenizer and comments is visible.

Statistics: with five tasks, no confidence interval is claimed. Min, max,
and the per-task values are reported so the spread is visible.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import json
import statistics
import sys
from typing import Mapping, Sequence

HARNESS = Path(__file__).resolve().parent
BENCHMARKS = HARNESS.parent
SNAPSHOT = BENCHMARKS / "results" / "token-counts-v0.4-reference-baseline-20261217.json"
TASKS = ("summary", "invoice", "generics", "array_copy", "protocols")
HEADLINE_LABEL = "cl100k_base"


def tokenizer_label(tokenizer_id: str) -> str:
    parts = tokenizer_id.split(":")
    if parts[0] == "tiktoken":
        return parts[2]
    return "hf:" + parts[1].split("@")[0].rsplit("/", 1)[-1]


def index(records: Sequence[Mapping]) -> dict[tuple[str, str, str, str], int]:
    """(tokenizer_id, language, task, variant) -> token count."""
    table: dict[tuple[str, str, str, str], int] = {}
    for record in records:
        key = (record["tokenizer_id"], record["language"], record["task"], record["variant"])
        if key in table:
            raise ValueError(f"duplicate record {key}")
        table[key] = record["token_count"]
    return table


def reduction(canonical: int, compact: int) -> float:
    if canonical <= 0:
        raise ValueError("canonical count must be positive")
    return 1 - compact / canonical


def per_task_reductions(table, tokenizer_id, language, pair=("canonical", "compact")):
    base, compact = pair
    values = {}
    for task in TASKS:
        values[task] = reduction(
            table[(tokenizer_id, language, task, base)],
            table[(tokenizer_id, language, task, compact)],
        )
    return values


def aggregations(table, tokenizer_id, language, pair=("canonical", "compact")):
    per_task = per_task_reductions(table, tokenizer_id, language, pair)
    base, compact = pair
    canonical_total = sum(table[(tokenizer_id, language, t, base)] for t in TASKS)
    compact_total = sum(table[(tokenizer_id, language, t, compact)] for t in TASKS)
    values = list(per_task.values())
    return {
        "unweighted_mean": statistics.fmean(values),
        "median": statistics.median(values),
        "min": min(values),
        "max": max(values),
        "token_weighted": reduction(canonical_total, compact_total),
        "per_task": per_task,
    }


def render(table, languages: Sequence[str]) -> str:
    lines = [
        "# Canonical-to-compact reduction, decomposed (generated)",
        "",
        "Headline: unweighted mean of five per-task percentages, cl100k_base, no comments.",
        "Five tasks give no confidence interval; min/max show the spread.",
        "",
    ]
    for pair, title in ((("canonical", "compact"), "without comments"),
                        (("canonical-commented", "compact-commented"), "with comments")):
        lines += [f"## {title}", "",
                  "| language | tokenizer | unweighted mean | median | min | max | token-weighted |",
                  "|---|---|---|---|---|---|---|"]
        for tokenizer_id in sorted({key[0] for key in table}):
            for language in languages:
                a = aggregations(table, tokenizer_id, language, pair)
                lines.append(
                    f"| {language} | {tokenizer_label(tokenizer_id)} | "
                    f"{a['unweighted_mean']*100:.1f} % | {a['median']*100:.1f} % | "
                    f"{a['min']*100:.1f} % | {a['max']*100:.1f} % | {a['token_weighted']*100:.1f} % |"
                )
        lines.append("")
    lines += ["## Per-task reductions, Ashe, cl100k_base, without comments", "",
              "| task | reduction |", "|---|---|"]
    headline = next(key[0] for key in table if tokenizer_label(key[0]) == HEADLINE_LABEL)
    detail = aggregations(table, headline, "ashe")["per_task"]
    lines += [f"| {task} | {value*100:.1f} % |" for task, value in detail.items()]
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--snapshot", type=Path, default=SNAPSHOT)
    parser.add_argument("--output", type=Path, help="write Markdown here instead of stdout")
    args = parser.parse_args(argv)
    records = json.loads(args.snapshot.read_text(encoding="utf-8"))["records"]
    table = index(records)
    languages = sorted({key[1] for key in table})
    report = render(table, languages)
    if args.output:
        args.output.write_text(report, encoding="utf-8")
    else:
        sys.stdout.write(report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
