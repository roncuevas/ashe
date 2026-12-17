#!/usr/bin/env python3
"""Count source tokens with pinned, existing LLM tokenizer implementations."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import csv
import hashlib
import importlib.metadata
import json
import os
import platform
import sqlite3
import sys
import urllib.request
from pathlib import Path
from typing import Callable

from tokenizer_fixtures import FIXTURE_ROOT, discover_fixtures


ROOT = Path(__file__).resolve().parents[1]
LOCK_PATH = ROOT / "benchmarks" / "tokenizer-lock.json"
TOKEN_OPTIONS = {
    "input": "exact UTF-8 source text, one file per record",
    "chat_wrappers": False,
    "special_tokens": False,
    "unicode_normalization": "none by benchmark; tokenizer-defined normalizers remain part of identity",
}
DEFAULT_CACHE_ROOT = Path(
    os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))
) / "ashe" / "tokenizers"
DEFAULT_CACHE_DB = Path(
    os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))
) / "ashe" / "token-counts.sqlite3"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def vocab_hash(mapping: dict[bytes | str, int]) -> str:
    digest = hashlib.sha256()
    for token, token_id in sorted(mapping.items(), key=lambda item: item[1]):
        encoded = token if isinstance(token, bytes) else token.encode("utf-8")
        digest.update(token_id.to_bytes(8, "big"))
        digest.update(len(encoded).to_bytes(8, "big"))
        digest.update(encoded)
    return digest.hexdigest()


def download_verified(url: str, destination: Path, expected_hash: str, expected_size: int) -> None:
    destination.parent.mkdir(parents=True, exist_ok=True)
    temporary = destination.with_suffix(f".tmp-{os.getpid()}")
    digest = hashlib.sha256()
    total = 0
    request = urllib.request.Request(url, headers={"User-Agent": "Ashe-token-benchmark/1"})
    try:
        with urllib.request.urlopen(request, timeout=90) as response, temporary.open("wb") as output:
            while chunk := response.read(1024 * 1024):
                output.write(chunk)
                digest.update(chunk)
                total += len(chunk)
        if digest.hexdigest() != expected_hash or total != expected_size:
            raise ValueError(
                f"pinned tokenizer asset mismatch: sha256={digest.hexdigest()}, bytes={total}"
            )
        temporary.replace(destination)
    except Exception:
        temporary.unlink(missing_ok=True)
        raise


def load_encoders(asset_cache: Path) -> tuple[list[dict[str, object]], dict[str, Callable[[str], int]]]:
    lock = json.loads(LOCK_PATH.read_text(encoding="utf-8"))
    required = {
        "tiktoken": lock["tiktoken"]["version"],
        "tokenizers": lock["huggingface"]["version"],
    }
    for package, expected in required.items():
        actual = importlib.metadata.version(package)
        if actual != expected:
            raise RuntimeError(f"requires {package}=={expected}; found {actual}")

    tiktoken_cache = asset_cache / "tiktoken" / required["tiktoken"]
    tiktoken_cache.mkdir(parents=True, exist_ok=True)
    os.environ["TIKTOKEN_CACHE_DIR"] = str(tiktoken_cache)

    import tiktoken
    from tokenizers import Tokenizer

    assets: list[dict[str, object]] = []
    count_functions: dict[str, Callable[[str], int]] = {}
    for encoding_name in lock["tiktoken"]["encodings"]:
        encoding = tiktoken.get_encoding(encoding_name)
        digest = hashlib.sha256()
        digest.update(vocab_hash(encoding._mergeable_ranks).encode("ascii"))
        digest.update(vocab_hash(encoding._special_tokens).encode("ascii"))
        identity_hash = digest.hexdigest()
        tokenizer_id = f"tiktoken:{required['tiktoken']}:{encoding_name}:{identity_hash}"
        assets.append(
            {
                "id": tokenizer_id,
                "library": "tiktoken",
                "library_version": required["tiktoken"],
                "encoding": encoding_name,
                "vocabulary_sha256": identity_hash,
                "special_tokens": False,
                "license": lock["tiktoken"]["package_license"],
                "upstream": lock["tiktoken"]["upstream"],
            }
        )
        count_functions[tokenizer_id] = lambda source, enc=encoding: len(enc.encode_ordinary(source))

    hf = lock["huggingface"]
    hf_path = (
        asset_cache
        / "huggingface"
        / hf["model"].replace("/", "--")
        / hf["revision"]
        / hf["tokenizer_path"]
    )
    if hf_path.exists():
        actual_bytes = hf_path.read_bytes()
        if len(actual_bytes) != hf["tokenizer_bytes"] or sha256(actual_bytes) != hf["tokenizer_sha256"]:
            raise RuntimeError(f"cached tokenizer asset does not match pinned SHA-256: {hf_path}")
    else:
        url = (
            f"https://huggingface.co/{hf['model']}/resolve/"
            f"{hf['revision']}/{hf['tokenizer_path']}"
        )
        download_verified(url, hf_path, hf["tokenizer_sha256"], hf["tokenizer_bytes"])
    hf_tokenizer = Tokenizer.from_file(str(hf_path))
    hf_id = (
        f"huggingface:{hf['model']}@{hf['revision']}:"
        f"{hf['tokenizer_path']}:{hf['tokenizer_sha256']}:tokenizers-{required['tokenizers']}"
    )
    assets.append(
        {
            "id": hf_id,
            "library": "tokenizers",
            "library_version": required["tokenizers"],
            "model": hf["model"],
            "revision": hf["revision"],
            "tokenizer_path": hf["tokenizer_path"],
            "tokenizer_sha256": hf["tokenizer_sha256"],
            "special_tokens": False,
            "license": hf["model_license"],
            "upstream": hf["upstream"],
        }
    )
    count_functions[hf_id] = lambda source: len(
        hf_tokenizer.encode(source, add_special_tokens=False).ids
    )
    return assets, count_functions


def read_fixtures() -> list[tuple[str, str, str, Path, bytes, str]]:
    fixtures = []
    paths, issues = discover_fixtures()
    if issues:
        raise RuntimeError("invalid tokenizer fixtures:\n- " + "\n- ".join(issues))
    for language, task, variant, path in paths:
        raw = path.read_bytes()
        source = raw.decode("utf-8")
        fixtures.append((language, task, variant, path, raw, source))
    if not fixtures:
        raise RuntimeError(f"no token-count fixtures found under {FIXTURE_ROOT}")
    return fixtures


def source_metrics(language: str, source: str) -> dict[str, int]:
    """Count Unicode characters, physical lines, and non-comment code lines."""
    comment_prefix = {
        "julia": "#",
        "kotlin": "//",
        "lua": "--",
        "python": "#",
        "ruby": "#",
        "rust": "//",
        "swift": "//",
        "ashe": "//",
    }[language]
    lines = source.splitlines()
    code_lines = sum(
        1
        for line in lines
        if line.strip() and not line.lstrip().startswith(comment_prefix)
    )
    return {
        "source_characters": len(source.replace("\r", "").replace("\n", "")),
        "source_lines": len(lines),
        "source_code_lines": code_lines,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--asset-cache", type=Path, default=DEFAULT_CACHE_ROOT)
    parser.add_argument("--cache-db", type=Path, default=DEFAULT_CACHE_DB)
    parser.add_argument("--no-cache", action="store_true")
    parser.add_argument("--output-json", type=Path, default=ROOT / "benchmarks/results/token-counts.json")
    parser.add_argument("--output-csv", type=Path, default=ROOT / "benchmarks/results/token-counts.csv")
    args = parser.parse_args()

    assets, count_functions = load_encoders(args.asset_cache)
    fixtures = read_fixtures()
    rows: list[dict[str, object]] = []
    connection = None
    if not args.no_cache:
        args.cache_db.parent.mkdir(parents=True, exist_ok=True)
        connection = sqlite3.connect(args.cache_db, timeout=30)
        connection.execute(
            "CREATE TABLE IF NOT EXISTS token_counts "
            "(cache_key TEXT PRIMARY KEY, token_count INTEGER NOT NULL)"
        )

    try:
        for language, task, variant, path, raw, source in fixtures:
            source_hash = sha256(raw)
            for asset in assets:
                tokenizer_id = str(asset["id"])
                cache_material = json.dumps(
                    {
                        "source_sha256": source_hash,
                        "tokenizer_id": tokenizer_id,
                        "options": TOKEN_OPTIONS,
                    },
                    sort_keys=True,
                    separators=(",", ":"),
                ).encode("utf-8")
                cache_key = sha256(cache_material)
                cached = None
                if connection is not None:
                    cached = connection.execute(
                        "SELECT token_count FROM token_counts WHERE cache_key = ?",
                        (cache_key,),
                    ).fetchone()
                cache_hit = cached is not None
                token_count = (
                    int(cached[0])
                    if cache_hit
                    else count_functions[tokenizer_id](source)
                )
                if connection is not None and not cache_hit:
                    connection.execute(
                        "INSERT OR IGNORE INTO token_counts(cache_key, token_count) VALUES (?, ?)",
                        (cache_key, token_count),
                    )
                    connection.commit()
                rows.append(
                    {
                        "language": language,
                        "task": task,
                        "variant": variant,
                        "source": path.relative_to(ROOT).as_posix(),
                        "source_sha256": source_hash,
                        "source_bytes": len(raw),
                        **source_metrics(language, source),
                        "tokenizer_id": tokenizer_id,
                        "tokenizer_sha256": asset.get("vocabulary_sha256", asset.get("tokenizer_sha256")),
                        "token_count": token_count,
                        "cache_hit": cache_hit,
                    }
                )
    finally:
        if connection is not None:
            connection.close()

    report = {
        "schema_version": 3,
        "benchmark": "per-file source token counts",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python_version": sys.version.split()[0],
        "packages": {
            "tiktoken": importlib.metadata.version("tiktoken"),
            "tokenizers": importlib.metadata.version("tokenizers"),
        },
        "options": TOKEN_OPTIONS,
        "tokenizers": assets,
        "records": rows,
        "limitations": [
            "Counts source files independently; totals across files are not included because token counts are not additive across concatenation boundaries.",
            "Characters are Unicode code points including whitespace but excluding line terminators; source_lines counts physical lines and source_code_lines excludes blank lines and lines beginning with the language's single-line comment marker.",
            "The fixtures cover scalar arithmetic, collection fallback and checked access, generic identity over integer and string arrays, and scalar-array copy independence; they do not measure general ownership safety, nested ownership, HTTP, JSON, async, modules, or multi-file projects.",
            "Token counts do not measure correctness, reasoning, retries, cost, runtime, or memory.",
        ],
    }
    args.output_json.parent.mkdir(parents=True, exist_ok=True)
    args.output_csv.parent.mkdir(parents=True, exist_ok=True)
    args.output_json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    with args.output_csv.open("w", newline="", encoding="utf-8") as output:
        writer = csv.DictWriter(output, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    print(f"Wrote {len(rows)} source/tokenizer counts to {args.output_json} and {args.output_csv}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
