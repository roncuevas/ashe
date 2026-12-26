#!/usr/bin/env python3
"""Render token-count and validation records as Markdown tables (AI-1).

Missing records for a language that has at least one record are shown as
explicit gaps ("n/a"), never as zero, so a partial language cannot look
cheaper. A language with no records at all is not a column: it is absent from
the table, and the validation table lists only the languages it was given.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any, Mapping, Sequence

TASKS = ("summary", "invoice", "generics", "array_copy", "protocols")
VARIANTS = ("canonical", "canonical-commented", "compact", "compact-commented")
GAP = "n/a"


def tokenizer_label(tokenizer_id: str) -> str:
    """Short, stable label such as `cl100k_base` or `hf:Qwen2.5-Coder-7B`."""
    parts = tokenizer_id.split(":")
    if parts[0] == "tiktoken" and len(parts) >= 3:
        return parts[2]
    if parts[0] == "huggingface" and len(parts) >= 2:
        return "hf:" + parts[1].split("@")[0].rsplit("/", 1)[-1]
    raise ValueError(f"unrecognized tokenizer identity: {tokenizer_id!r}")


def count_table(
    records: Sequence[Mapping[str, Any]], tokenizer: str, variant: str
) -> dict[str, dict[str, int]]:
    """Map task -> language -> token count for one tokenizer and variant."""
    table: dict[str, dict[str, int]] = {}
    for record in records:
        if record["variant"] != variant or tokenizer_label(record["tokenizer_id"]) != tokenizer:
            continue
        cell = table.setdefault(record["task"], {})
        if record["language"] in cell:
            raise ValueError(
                f"duplicate record: {record['language']}/{record['task']}/{variant}/{tokenizer}"
            )
        cell[record["language"]] = int(record["token_count"])
    return table


def languages_of(records: Sequence[Mapping[str, Any]]) -> list[str]:
    return sorted({record["language"] for record in records})


def render_count_table(
    records: Sequence[Mapping[str, Any]], tokenizer: str, variant: str
) -> str:
    table = count_table(records, tokenizer, variant)
    languages = languages_of(records)
    lines = [
        f"### {tokenizer} · {variant}",
        "",
        "| task | " + " | ".join(languages) + " |",
        "|---" * (len(languages) + 1) + "|",
    ]
    for task in TASKS:
        cells = table.get(task, {})
        values = [str(cells[lang]) if lang in cells else GAP for lang in languages]
        lines.append(f"| {task} | " + " | ".join(values) + " |")
    return "\n".join(lines) + "\n"


def render_validation(validation: Mapping[str, Any]) -> str:
    lines = [
        "| language | available | variants passed |",
        "|---|---|---|",
    ]
    for language in validation["languages"]:
        variants = language.get("variants", [])
        passed = sum(1 for variant in variants if variant["passed"])
        status = "yes" if language["available"] else "no (skipped)"
        lines.append(f"| {language['language']} | {status} | {passed}/{len(variants)} |")
    return "\n".join(lines) + "\n"


def render_report(counts: Mapping[str, Any], validation: Mapping[str, Any]) -> str:
    records = counts["records"]
    tokenizers = sorted({tokenizer_label(r["tokenizer_id"]) for r in records})
    sections = ["# Token counts (generated)", "", "## Validation", "", render_validation(validation)]
    for tokenizer in tokenizers:
        for variant in VARIANTS:
            sections.append(render_count_table(records, tokenizer, variant))
    return "\n".join(sections)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--counts", type=Path, required=True)
    parser.add_argument("--validation", type=Path, required=True)
    parser.add_argument("--output", type=Path, help="write Markdown here instead of stdout")
    args = parser.parse_args(argv)
    counts = json.loads(args.counts.read_text(encoding="utf-8"))
    validation = json.loads(args.validation.read_text(encoding="utf-8"))
    report = render_report(counts, validation)
    if args.output:
        args.output.write_text(report, encoding="utf-8")
    else:
        print(report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
