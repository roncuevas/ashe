# AI-Native measurement harness (AI-1)

Isolated tooling for the AI-Native baseline. It reuses the existing tokenizer
validator and counters in `benchmarks/` and adds provenance, record-by-record
comparison with the committed reference snapshot, and Markdown summaries.
It does not change the compiler, the CLI, the workspace, or any published
benchmark result.

## Contents

| File | Purpose |
|---|---|
| `reproduce_baseline.py` | Runs validation and both counters into a new output directory, records provenance, and compares every record with `benchmarks/results/*-20261217.json`. |
| `measure_references.py` | Cost of `ashe references` (recording on) against `ashe symbols` (recording off) for one binary, with exact expected documents built from the fixture text. `--suite types` does the same for `ashe types`. |
| `ab_check_latency.py` | Interleaved A/B latency of `ashe check`, `build`, `run`, `symbols`, `references`, `references-position` or `types` (`--command`; `--large-modules` scales the large input) for a baseline and a candidate binary, with p50/p95, RSS, a 95 % bootstrap interval for the paired median difference, and binary SHA-256 plus repository revision in the output. |
| `lexer_cost.py` | Cost of `lex` against another revision and of `lex_lossless` against `lex`, on generated inputs of 20 kB, 200 kB and 2 MB, with an A/A control, 60 shuffled rounds, time and peak RSS (macOS). |
| `parser_cost.py` | Cost of parsing files with structs (issue #171) against another revision: time, allocations and peak RSS at 1×, 10× and 100×, with an A/A control (macOS). Budgets in [`performance.md`](../../docs/performance.md). |
| `lex_equivalence.py` | Builds `ashe-lexer` at two revisions into one program and requires identical tokens and errors from `lex` on seeded inputs (3,000,000 by default). The report records revisions, compiler, seed, count and totals, not the inputs. |
| `fmt_cost.py` | Cost of `ashe fmt --check` against `ashe check` on the 80-module fixture, and of formatting against parsing on generated sizes, nestings and line lengths, with A/A controls, time and peak RSS (macOS). |
| `ab_bridge_queries.py` | Interleaved A/B of `ashe symbols` and `ashe check` for AI-2 phase 0b, including generated recipe v1 and v2 packages (needs Cargo and the pinned nightly). Exact expected output for every run; binary and recipe hashes in the report. |
| `summarize_counts.py` | Renders token counts and validation status as Markdown. Missing records for a present language appear as `n/a`, never as `0`; a language with no records is absent from the table. |
| `test_*.py` | Positive and negative tests for each harness, including a real comparison against the committed snapshot. Files: `test_reproduce_baseline.py`, `test_summarize_counts.py`, `test_savings_analysis.py`, `test_validate_corpus.py`, `test_measure_check_latency.py`, `test_ab_check_latency.py`, `test_ab_bridge_queries.py`, `test_measure_references.py`, `test_lexer_cost.py`, `test_lex_equivalence.py`, `test_fmt_cost.py`, `test_parser_cost.py`. |
| `results/check-latency-411995b-samples-2026-12-26.json` | `ashe check` latency and RSS of the 411995b rebuild, every measured sample in round order (30 per class). |
| `results/check-latency-baseline-2026-12-25.json` | Earlier summary run of the same command, without samples. Kept for comparison. |
| `results/reproduction-manifest-2026-12-25.json` | Provenance and comparison result of the run that produced the summary below. |
| `results/baseline-token-counts-2026-12-25.md` | Generated tables: 3 tokenizer identities x 4 variants x 8 languages x 5 tasks. |

## Reproduce

To compare two revisions, build each in its own `CARGO_TARGET_DIR` and check that
the two binaries differ: with a shared one, Cargo can take the second revision as
up to date and leave the first one's binary in place. The A/B scripts refuse two
identical binaries unless `--same-binary` declares an A/A control.

`--command context --baseline-command references` compares the two commands of
one build (pass it as both binaries with `--same-binary`), and `--hub-users N`
measures a declaration that N others use.

On macOS, peak memory also depends on the binary's identity. `uuid_memory.py`
measures several copies of each build that differ only in `LC_UUID`.

Use the pinned tokenizer environment and write raw outputs outside the repository.
The paths below are examples.

```sh
export CARGO_TARGET_DIR="$PWD/.ai-native-target"   # keep build output out of git
cargo build -p ashe-cli --locked

python3 -m venv "$OUT/tok-venv"
"$OUT/tok-venv/bin/python" -m pip install --require-hashes -r benchmarks/requirements-tokenizers.txt

python3 -m unittest discover -s benchmarks/ai-native -p 'test_*.py'
python3 benchmarks/ai-native/reproduce_baseline.py \
  --ashe-binary "$CARGO_TARGET_DIR/debug/ashe" \
  --python "$OUT/tok-venv/bin/python" \
  --output-dir "$OUT/run"

python3 benchmarks/ai-native/summarize_counts.py \
  --counts "$OUT/run/token-counts.json" \
  --validation "$OUT/run/tokenizer-validation.json" \
  --output "$OUT/run/baseline.md"
```

`$OUT` is any new directory outside the repository. The first run may download
tokenizer assets; they are cached and verified against `tokenizer-lock.json`.
The harness exits 1 if any step fails or any record differs from the snapshot.

## Scope and limits

- The tables count source text only. A language without an installed toolchain
  (Julia, Kotlin, Lua in the 2026-12-25 run) is counted but not output-verified;
  `no (skipped)` in the validation table marks a skipped language.
- Counts are per file. They are not additive across files or prompts.
- The Qwen (`hf:`) tokenizer is an open-model proxy. It is not an exact count for
  any closed provider model.
- This harness does not run an agent, a model, or any paid API.

## Corpus, latency, and savings (AI-1, second part)

| File | Purpose |
|---|---|
| `corpus/manifest.json` | 15 verified Ashe entries (single files, packages, negative diagnostics) and the excluded categories with reasons. |
| `validate_corpus.py` | Positive entries: exact stdout, empty stderr, exit 0. Negative entries: the exact diagnostic-code set from `ashe check --diagnostics json`. Each run uses a fresh copy, so no lock or build output touches the repository. |
| `count_corpus.py` | Pinned-tokenizer counts for every Ashe file (reuses `benchmarks/count_tokens.py`). Project totals are sums and are labelled as approximations. |
| `measure_check_latency.py` | p50/p95 wall time and peak RSS of `ashe check` for small, medium, and large inputs. Reuses `benchmarks/measure_cli.py`. Each class is verified before timing. |
| `savings_analysis.py` | Decomposes the canonical-to-compact reduction (headline 17.6 %) by weighting, tokenizer, and comments. |
| `results/` | Small outputs: corpus validation, corpus token counts, latency baseline, savings method. |

Commands (debug binary; the same binary is used by every step):

```sh
python3 benchmarks/ai-native/validate_corpus.py --ashe-binary "$CARGO_TARGET_DIR/debug/ashe" --output "$OUT/corpus-validation.json"
"$OUT/tok-venv/bin/python" benchmarks/ai-native/count_corpus.py --output "$OUT/corpus-token-counts.json"
python3 benchmarks/ai-native/measure_check_latency.py --binary "$CARGO_TARGET_DIR/debug/ashe" --warmup 3 --repeats 30 --output "$OUT/check-latency.json"
python3 benchmarks/ai-native/savings_analysis.py --output "$OUT/savings.md"
```

The `bridge` project (`corpus/project/json_bridge_serde`) runs `ashe bridge build --offline`. It needs `serde_json =1.0.157` in the local Cargo registry cache. Without that cache, the entry fails in the prepare step, which is reported as a failure, not skipped.

### Savings: how the 17.6 % is computed

- Data: the committed v0.4 snapshot, 480 records (5 tasks x 8 languages x 4 variants x 3 tokenizers).
- Per task: `reduction = 1 - compact / canonical`, computed per language and tokenizer.
- Headline: the **unweighted mean of the five per-task percentages**, cl100k_base, without comments. For Ashe it is 17.6 %.
- Sensitivity (same data): token-weighted (1 - sum(compact) / sum(canonical)) gives 15.7 %; with comments the headline gives 15.1 %; the Qwen tokenizer gives 17.1 %.
- No confidence interval is claimed: five tasks are too few. Min, max, and median are in the generated file.
