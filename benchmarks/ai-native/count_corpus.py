#!/usr/bin/env python3
"""Count pinned-tokenizer costs for every Ashe file in the AI-1 corpus.

Reuses `benchmarks/count_tokens.py` for tokenizer loading and source metrics.
Project totals are sums of per-file counts and are labelled as such: BPE
counts are not additive across files, so a sum is an approximation of the
prompt cost, not a measurement of it.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import sys

HARNESS = Path(__file__).resolve().parent
BENCHMARKS = HARNESS.parent
sys.path.insert(0, str(BENCHMARKS))

from count_tokens import DEFAULT_CACHE_ROOT, ROOT, load_encoders, sha256, source_metrics  # noqa: E402

MANIFEST = HARNESS / "corpus" / "manifest.json"


def corpus_files(entry: dict, root: Path = ROOT) -> list[Path]:
    """Ashe sources of one entry, in sorted path order; generated output excluded."""
    path = root / entry["path"]
    if path.is_file():
        return [path]
    files = [
        candidate
        for candidate in path.rglob("*.ashe")
        if not any(part in (".ashe", "Generated") for part in candidate.relative_to(path).parts)
    ]
    return sorted(files)


def count_entry(entry: dict, encoders: dict, identities: list[dict], root: Path = ROOT) -> dict:
    records = []
    for file in corpus_files(entry, root):
        raw = file.read_bytes()
        text = raw.decode("utf-8")
        metrics = source_metrics("ashe", text)
        for asset in identities:
            records.append({
                "entry": entry["id"],
                "category": entry["category"],
                "kind": entry["kind"],
                "file": file.relative_to(root).as_posix(),
                "source_sha256": sha256(raw),
                "source_bytes": len(raw),
                **metrics,
                "tokenizer_id": asset["id"],
                "token_count": encoders[asset["id"]](text),
            })
    return {"entry": entry["id"], "records": records}


def summarize(entries: list[dict]) -> dict[str, dict]:
    """Per tokenizer: total tokens over all files, and per category."""
    summary: dict[str, dict] = {}
    for entry in entries:
        for record in entry["records"]:
            bucket = summary.setdefault(record["tokenizer_id"], {"total": 0, "by_category": {}})
            bucket["total"] += record["token_count"]
            category = bucket["by_category"]
            category[record["category"]] = category.get(record["category"], 0) + record["token_count"]
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--asset-cache", type=Path, default=DEFAULT_CACHE_ROOT)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    identities, encoders = load_encoders(args.asset_cache)
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    entries = [
        count_entry(entry, encoders, identities)
        for entry in manifest["entries"]
        if entry["kind"] != "negative"
    ]
    report = {
        "schema_version": 1,
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "corpus_manifest_sha256": sha256(MANIFEST.read_bytes()),
        "counting_options": {"chat_wrappers": False, "special_tokens": False},
        "note": "project totals are sums of per-file counts, not prompt token counts",
        "tokenizers": [asset["id"] for asset in identities],
        "entries": entries,
        "summary": summarize(entries),
    }
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for tokenizer, bucket in report["summary"].items():
        print(f"{tokenizer.split(':')[2] if tokenizer.startswith('tiktoken') else tokenizer[:40]}: total {bucket['total']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
