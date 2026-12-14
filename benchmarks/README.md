# Benchmark Fixtures

`fixtures/ashe/` holds small, deterministic, compilable programs covering the current language frontend:

- `core.ashe`: enum construction and exhaustive switching, tuples, optionals, and interpolation.
- `collections.ashe`: array literals, count, checked subscripting, and error handling.
- `errors.ashe`: a throwing function and `try`/`do`/`catch` propagation.

The CLI integration suite checks these fixtures so later measurements cannot silently use invalid Ashe programs. Run them directly with `cargo run -p ashe-cli -- check <path>`.

After building the debug CLI binary, collect warm process-latency samples with the Python 3.10+ standard-library harness:

```sh
cargo build -p ashe-cli
python3 benchmarks/measure_cli.py --repeats 30 --output benchmarks/results/macos-arm64-debug.json
```

The JSON records fixture hashes, source sizes, every sample, p50/p95, host, and Rust/Clang versions. These smoke fixtures measure complete `ashe check` process latency, not isolated lexer throughput. They do not establish allocation counts, peak memory, tokenizer cost, or cross-language equivalence. Add representative multi-file fixtures and separate pinned measurements before making those comparisons.

## Tokenizer comparison

`fixtures/tokenizer/` contains two single-file tasks in Ashe, Julia, Kotlin, Lua, Python, Ruby, Rust, and Swift. `summary` is a scalar arithmetic baseline; `invoice` sums line-item tuples and applies an optional coupon fallback, using arrays, checked indexing, `try`/`catch`, and optionals in Ashe. Each task has canonical, compact, and commented forms. `validate_tokenizer_fixtures.py` runs every installed toolchain and requires identical output per task. Missing toolchains are recorded as skipped. Its report includes task and source hashes, tool versions, and the Ashe binary hash (the CLI does not currently expose `--version`).

The counter reuses pinned `tiktoken` and Hugging Face `tokenizers` implementations. The first run needs network access to fetch tokenizer assets; downloaded assets are cached and hash-verified. Versions, licenses, tokenizer revision, and asset hash are in `tokenizer-lock.json`; Python dependency hashes are in `requirements-tokenizers.txt`. Reproduce on macOS or Linux with Python 3.10+:

```sh
python3 -m venv /tmp/ashe-tokenizer-venv
/tmp/ashe-tokenizer-venv/bin/python -m pip install --require-hashes -r benchmarks/requirements-tokenizers.txt
cargo build -p ashe-cli
/tmp/ashe-tokenizer-venv/bin/python benchmarks/validate_tokenizer_fixtures.py --output benchmarks/results/tokenizer-validation.json
/tmp/ashe-tokenizer-venv/bin/python benchmarks/count_tokens.py --output-json benchmarks/results/token-counts.json --output-csv benchmarks/results/token-counts.csv
```

The validator checks output equivalence, not performance. On macOS ARM64, Ashe, Python, Ruby, Rust, and Swift passed all eight variants (four representations × two tasks); Julia, Kotlin, and Lua were unavailable. The count report contains 192 per-file records (64 fixtures × three pinned tokenizer identities), with exact source and vocabulary hashes. For the canonical `invoice` files, the measured `cl100k_base` counts are Ashe 174, Python 116, Ruby 83, Rust 130, and Swift 126. These programs produce the same output but use different idioms; the Ashe version also exercises checked indexing and typed error handling. These figures are a small design signal, not evidence of an overall language advantage or a complete AI-development cost. The tasks do not measure HTTP/JSON, generics, ownership, async, modules, or multi-file projects. Counts are per file and are not summed across file boundaries.

Recorded artifacts: [`results/tokenizer-validation-macos-arm64.json`](results/tokenizer-validation-macos-arm64.json), [`results/token-counts.json`](results/token-counts.json), and [`results/token-counts.csv`](results/token-counts.csv). The older CLI timing report remains a separate process-startup benchmark; neither benchmark measures allocator counts or peak memory.
