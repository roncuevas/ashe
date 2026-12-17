#!/usr/bin/env python3
"""Count pinned-tokenizer costs for representative v0.4 async fixtures."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
import platform
import subprocess
from pathlib import Path

from count_tokens import (
    DEFAULT_CACHE_ROOT,
    ROOT,
    load_encoders,
    sha256,
    source_metrics,
)


FIXTURES = (
    "async_await.ashe",
    "async_task.ashe",
    "async_taskgroup.ashe",
    "async_taskgroup_work.ashe",
)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--asset-cache", type=Path, default=DEFAULT_CACHE_ROOT)
    parser.add_argument(
        "--output",
        type=Path,
        default=ROOT / "benchmarks/results/token-counts-v0.4-async.json",
    )
    args = parser.parse_args()

    assets, count_functions = load_encoders(args.asset_cache)
    records = []
    fixture_root = ROOT / "benchmarks/fixtures/ashe"
    for name in FIXTURES:
        path = fixture_root / name
        raw = path.read_bytes()
        source = raw.decode("utf-8")
        for asset in assets:
            tokenizer_id = str(asset["id"])
            records.append(
                {
                    "fixture": path.relative_to(ROOT).as_posix(),
                    "source_sha256": sha256(raw),
                    "source_bytes": len(raw),
                    **source_metrics("ashe", source),
                    "tokenizer_id": tokenizer_id,
                    "tokenizer_sha256": asset.get(
                        "vocabulary_sha256", asset.get("tokenizer_sha256")
                    ),
                    "token_count": count_functions[tokenizer_id](source),
                }
            )

    revision = subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=False
    )
    report = {
        "schema_version": 1,
        "benchmark": "per-file token counts for v0.4 async syntax",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "host": platform.platform(),
        "machine": platform.machine(),
        "commit": revision.stdout.strip() if revision.returncode == 0 else None,
        "tokenizers": assets,
        "records": records,
        "limitations": [
            "Counts each checked-in source file separately; token counts are not additive across files.",
            "The synchronous baseline matches output/work but is not semantically identical to the async fixture.",
            "Counts do not measure generation correctness, repair cycles, reasoning, billed cost, runtime, or memory.",
        ],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(f"Wrote {len(records)} source/tokenizer counts to {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
