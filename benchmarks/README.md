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

`fixtures/tokenizer/` contains four single-file tasks in Ashe, Julia, Kotlin, Lua, Python, Ruby, Rust, and Swift. `summary` is a scalar arithmetic baseline; `invoice` sums line-item tuples and applies an optional coupon fallback, using arrays, checked indexing, `try`/`catch`, and optionals in Ashe; `generics` passes integer and string arrays through one inferred generic identity function; `array_copy` appends to a copied array and checks that the original value is preserved. Each task has canonical, compact, and commented forms. `validate_tokenizer_fixtures.py` runs every installed toolchain and requires identical output per task. Missing toolchains are recorded as skipped. Its report includes task and source hashes, tool versions, and the Ashe binary hash (the CLI does not currently expose `--version`).

The counter reuses pinned `tiktoken` and Hugging Face `tokenizers` implementations. The first run needs network access to fetch tokenizer assets; downloaded assets are cached and hash-verified. Versions, licenses, tokenizer revision, and asset hash are in `tokenizer-lock.json`; Python dependency hashes are in `requirements-tokenizers.txt`. Reproduce on macOS or Linux with Python 3.10+:

```sh
python3 -m venv /tmp/ashe-tokenizer-venv
/tmp/ashe-tokenizer-venv/bin/python -m pip install --require-hashes -r benchmarks/requirements-tokenizers.txt
cargo build -p ashe-cli
/tmp/ashe-tokenizer-venv/bin/python benchmarks/validate_tokenizer_fixtures.py --output benchmarks/results/tokenizer-validation.json
/tmp/ashe-tokenizer-venv/bin/python benchmarks/count_tokens.py --output-json benchmarks/results/token-counts.json --output-csv benchmarks/results/token-counts.csv
```

The validator checks output equivalence, not performance. On macOS ARM64, Ashe, Python, Ruby, Rust, and Swift passed all 16 variants each; Julia, Kotlin, and Lua were unavailable. Token counts are one record per file and pinned tokenizer identity, with source and vocabulary hashes. The report contains 384 records (128 files × three tokenizer identities). For the canonical `generics` task, `cl100k_base` counts are Ashe 122, Julia 55, Kotlin 73, Lua 64, Python 54, Ruby 53, Rust 80, and Swift 64. All produce the same output, but dynamic-language examples do not encode compile-time generic checking, so these counts compare source syntax rather than identical type-system guarantees. The `array_copy` task checks only one shallow scalar-array copy and append; Ashe and Swift use copy-on-write, Rust clones its vector, and other examples copy explicitly. It does not measure those strategies' speed or memory use, nor establish general ownership or nested-value correctness. Fixture results are design signals, not evidence of an overall language advantage or a complete AI-development cost. The task set still does not measure HTTP/JSON, async, modules, or multi-file projects. Counts are not summed across file boundaries.

Recorded artifacts: [`results/tokenizer-validation-macos-arm64.json`](results/tokenizer-validation-macos-arm64.json), [`results/token-counts.json`](results/token-counts.json), and [`results/token-counts.csv`](results/token-counts.csv). The older CLI timing report remains a separate process-startup benchmark; neither benchmark measures allocator counts or peak memory.
