# AI-Native AI-0 / AI-1 report

**Scope:** audit, reuse comparison, measurement baseline, Ashe-only corpus, latency baseline, and AI-2 integration contract. No change to the compiler, language, CLI, packages, CI, or release. No agent campaign and no paid model call.
**Base:** `origin/main` at `411995b` (includes PR #70). The earlier baseline at `834b01f` is superseded; the repeated evidence in section 4 uses the new base.
**Branch:** `research/ai-native-ai0-ai1` (PR #72), rebased onto `411995b` and later merged with `main`. Atomic commits. No tag or release.
**Host:** macOS 27.3.1 arm64. Rust/Cargo 1.99.1, Clang 22.1.8 (Homebrew), Python 3.14.7 (system) and the pinned venv with tiktoken 0.14.0 and tokenizers 0.23.3.
**Binary used for every measurement:** `ashe` debug build of `411995b`, SHA-256 `68411b3e85c6df63…`, except the 2026-12-26 latency re-run, which used a rebuild with SHA-256 `b362fd64…` (see below). A rebuild of `411995b` on 2026-12-26 gives `b362fd64…` (same commit and crate sources; compilation is not byte-reproducible here). The latency re-run used that rebuild. The reproduction manifest records commit `480125c`; `git diff 480125c 411995b -- crates` is empty, so the compiler code is the same.
**Companion documents:** [`AI_NATIVE_ROADMAP.md`](AI_NATIVE_ROADMAP.md), [`AI_NATIVE_AI2_CONTRACT.md`](AI_NATIVE_AI2_CONTRACT.md), harness in [`../benchmarks/ai-native/`](../benchmarks/ai-native/).

## 1. Coordination state

| Item | Observed on 2026-12-26 (UTC) |
|---|---|
| `origin/main` | `411995b` (PR #70 merged). Earlier base `834b01f`. |
| Open PRs at the time of this report | #72 this report; #73 phase 0a loader; #71 async cleanup. #69 and #70 merged. |
| Files changed by #69 | `crates/ashe-cli/tests/common/*`, `io3_http.rs`, `native_io_bridge.rs` |
| Files changed by #71 | async codegen files, `async_frame_liveness.rs`, `docs/ASYNC_CLEANUP_EXPERIMENT.md`, one `.json.gz` result |
| Files changed by #70 (merged) | `async_child_errors.rs`, `function_async_taskgroup.rs` |
| Overlap with this line | **None.** This line adds `benchmarks/ai-native/**`, `docs/AI_NATIVE_*.md`, and small edits to `benchmarks/README.md` and `docs/reuse-decisions.md`. None of these appears in any PR or in the `834b01f..411995b` diff. |
| Rebase | Performed on the unpublished branch only. No force push was needed. |
| Other worktrees | Listed with `git worktree list`; none inspected, changed, or cleaned. |

Caveat: this is a snapshot. Re-check before integration.

## 2. Reuse decisions

Options per area: **R** existing Ashe or repository code reused; **T** third-party library; **M** minimal new code; **D** deferred.

| Area | Choice | Evidence |
|---|---|---|
| Token counting and validation | **R** `count_tokens.py`, `count_async_tokens.py`, `validate_tokenizer_fixtures.py`, `tokenizer_fixtures.py` | Reproduced exactly (section 4.1). New code calls them or imports their functions; no new BPE engine. |
| Tokenizers | **R** pinned `tiktoken 0.14.0` (MIT), `tokenizers 0.23.3` (Apache-2.0), locked by hash | `requirements-tokenizers.txt` installed with `--require-hashes`; versions in the manifest |
| Open-model tokenizer | **R** Qwen2.5-Coder-7B-Instruct at the locked revision | Open-model proxy only; not an exact count for any closed model |
| Isolated child measurement and percentiles | **R** `measure_cli.measure_command`, `measure_cli.percentile`, `require_success` | Used unchanged by `measure_check_latency.py` |
| Diagnostics for agents | **R** `ashe check --diagnostics json`, schema v1 | Read from stderr; the corpus gate checks exact codes |
| Module identity, visibility, bundling | **R** `ashe-modules`, `ashe-package`, the CLI module loader | Loader is in `ashe-cli` and is `pub(super)`; AI-2 needs it extracted (contract section 3) |
| Semantic facts | **R** `ashe-semantics::analyze` | Used as a gate by AI-2; references need a separate extension |
| Lossless syntax tree | **D** Rowan (Apache-2.0; last push 2026-12-12) | Changes the frontend; decide at AI-4 with CORE |
| Incremental queries | **D** Salsa (Apache-2.0; pushed 2026-12-25) | Measure repeated analysis first (AI-7) |
| Repository map ideas | **D** Aider (Apache-2.0; last push 2026-05-22) | Study only; activity is older than the others |
| Output reduction ideas | **D** RTK (Apache-2.0; active) | Recoverable-log concept only |
| Parser technology | **R** existing recursive descent | No benefit shown for combinators or generated parsers |

Reference repositories checked through the GitHub API on the snapshot date (license, archive state, last push, HEAD; the last-push values are as of that snapshot and change over time). Their APIs and fitness were **not** evaluated beyond these metadata and the notes above.

| Repository | License | Archived | Last push | HEAD observed |
|---|---|---|---|---|
| anomalyco/blood | MIT | no | 2026-12-26 | `cdf9f093661a` (pre-alpha; own workloads) |
| anomalyco/blood-benchmarks | MIT | no | 2026-12-25 | `0e90979cd3e1` |
| rust-lang/rust-analyzer | Apache-2.0 | no | 2026-12-25 | `7a25ec2e3a79` |
| rust-analyzer/rowan | Apache-2.0 | no | 2026-12-12 | `e3640be87f7e` |
| salsa-rs/salsa | Apache-2.0 | no | 2026-12-25 | `ddaada353e71` |
| swiftlang/swift-syntax | Apache-2.0 | no | 2026-12-22 | `54fe234b7946` |
| dotnet/roslyn | MIT | no | 2026-12-24 | `3d56c95bad98` |
| JetBrains/MPS | Apache-2.0 | no | 2026-12-25 | `e92a45371cfa` |
| Aider-AI/aider | Apache-2.0 | no | 2026-05-22 | `5dc9490bb35f` |
| tree-sitter/tree-sitter | MIT | no | 2026-12-25 | `d9abfc61a285` |
| rtk-ai/rtk | Apache-2.0 | no | 2026-12-25 | `bfdbcec4153f` |
| openai/tiktoken | MIT | no | 2026-11-08 | `79dc2c053368` |
| huggingface/tokenizers | Apache-2.0 | no | 2026-12-24 | `b54f6462d17b` |

No upstream code is copied, vendored, or executed.

## 3. What was implemented

Committed on `research/ai-native-ai0-ai1` (all under `benchmarks/ai-native/` unless noted):

| Commit | Content |
|---|---|
| `feat(benchmarks): add AI-native tokenizer reproduction harness` | `reproduce_baseline.py`, `summarize_counts.py`, two test files, reproduction manifest, generated Markdown tables |
| `feat(benchmarks): add verified Ashe corpus, latency and savings analysis` | `corpus/` (manifest, 15 programs and projects, expected outputs), `validate_corpus.py`, `count_corpus.py`, `measure_check_latency.py`, `savings_analysis.py`, three test files, README section, result files |
| `docs(benchmarks): correct cl100k generics count for Ashe to 120` | `benchmarks/README.md`, one sentence |
| `docs(ai-native): add AI-0/AI-1 roadmap, report and AI-2 contract` | `docs/AI_NATIVE_ROADMAP.md`, this report, `docs/AI_NATIVE_AI2_CONTRACT.md`, a section in `docs/reuse-decisions.md` |
| Evidence refresh on `411995b` (commit `ab2a03a`) | Updated result files for the new binary |

Tests: 53 tests under `benchmarks/ai-native/` and the existing 45 under `benchmarks/`, all passing. Tests include positive and negative cases, and one positive check against the committed snapshot for each claim they make.

Not implemented, by decision: the AI-2 slice (approved as a contract; phase 0a is PR #73; `ashe symbols` is not authorized); a read-only prototype; any agent run.

## 4. Baseline evidence

### 4.1 Reproduction of the existing evidence (rebased binary; tokenizer evidence is historical)

| Check | Result |
|---|---|
| Token records, 480 (160 files x 3 tokenizers) | **480/480 match** the committed v0.4 snapshot by count and source hash |
| Async records, 12 | **12/12 match** |
| Tokenizer validation, existing fixtures | Ashe, Python, Ruby, Rust, Swift: 20/20 variants each in the committed file of 2026-12-15 (`tokenizer-validation-macos-arm64.json`, binary `01fd2f4a…`, macOS 27.2.1). That file was not re-run on `411995b`. The reproduction manifest of 2026-12-25 records only `validate: ok`. Julia, Kotlin, Lua: skipped (no toolchain). |
| Negative reproduction (invalid interpreter) | Exit 1, failing step named |

### 4.2 Ashe-only corpus (15 entries, all verified)

Every positive entry was run with `ashe run` on a fresh copy and must match its expected stdout exactly with empty stderr and exit 0. Every negative entry must produce exactly the listed diagnostic codes from `ashe check --diagnostics json` with exit 1.

| id | category | kind | provenance | oracle or code |
|---|---|---|---|---|
| ownership_borrow_mutable | ownership | single | authored | 1 + 1 + 1 = 3 |
| ownership_own_copy | ownership | single | authored | 21; copy doubles 21 to 42 |
| errors_throws_do_catch | errors | single | authored | parse(4) = 8; parse(-3) throws, caught |
| errors_checked_arithmetic | errors | single | existing fixture | existing expected output |
| async_taskgroup_await | async | single | authored | 2² + 3² = 13, then `joined` |
| ffi_libc_libm | interop | single | authored | labs(-42) = 42; cbrt(27) = 3 |
| modules_basic | modules | project (3 modules) | authored | distances 7 and 0 |
| std_modules_foundation | modules | project | existing fixture | existing expected output |
| json_bridge_serde | interop | project + bridge | authored | `{"a":[1,2],"b":2}` and `JsonError.invalidJson` |
| neg_mutable_borrow_const | ownership | negative | authored | `semantic.mutable_borrow_requires_mutable_binding` |
| neg_use_after_move | ownership | negative | authored | `semantic.use_after_move` |
| neg_missing_try | errors | negative | authored | `semantic.missing_try` |
| neg_await_outside_group | async | negative | authored | `semantic.await_outside_async_function` |
| neg_unknown_name | names | negative | authored | `semantic.unknown_name` |
| neg_private_access | modules | negative project | authored | `module.inaccessible_symbol` |

Result: **15/15 pass** on binary `68411b3e…`. The validator also rejects malformed manifests and failing preparation steps; both are tested.

Compiler behavior observed while writing the corpus, which constrained the programs:

- Struct fields with more than one entry need commas. Field visibility modifiers are not accepted.
- Declarations used across modules must be `public`; the default is private.
- Enum cases do not take commas.
- Async errors inside task groups are not executable yet (per `SYNTAX.md`), so the async entry uses only the executable subset.
- `ashe run` on a package rewrites `Package.lock`; the corpus validator runs on copies so the fixture in the repository is never modified. The lock of the new `modules_basic` project is committed because it is deterministic.

Excluded: **HTTP.** No public HTTP API is validated. `docs/STATUS.md` records a private HTTP/1 GET provider (IO3-B1) only.

JSON: covered through the generated serde_json bridge, which builds offline from the local Cargo cache. Without the cache, that entry fails in its prepare step, and the validator reports the failure.

Interop: covered with real system libraries (libc and libm). The corpus does not build a custom C library.

### 4.3 Token counts of the corpus

`count_corpus.py` counts every Ashe file, including `Package.ashe` manifests, which the agent also reads. Totals across all 16 files for the corpus (sum of per-file counts, an approximation, not a prompt count):

| tokenizer | total |
|---|---|
| cl100k_base | 794 |
| o200k_base | 793 |
| Qwen (hf) | 803 |

Per-file rows are in `results/corpus-token-counts-2026-12-25.json`. The corpus is canonical only; it has no compact variant.

### 4.4 Latency and peak RSS of `ashe check`

Command: `ashe check <target>`, debug binary `b362fd64…` (rebuild of `411995b`), 3 warm-up rounds and 30 measured rounds per class; every sample is in `results/check-latency-411995b-samples-2026-12-26.json`, interleaved across classes. Each class was verified before timing: `check` exits 0 with empty stderr, and `run` prints exactly the expected stdout (for the generated class, the expected output follows a formula).

| class | input | files | non-blank lines | p50 | p95 | peak RSS (median) |
|---|---|---|---|---|---|---|
| small | one file | 1 | 15 | 5.2 ms | 5.6 ms | 5.3 MiB |
| medium | `modules_basic` package | 4 | 24 | 5.8 ms | 7.3 ms | 6.0 MiB |
| large | generated package, 80 modules x 12 public functions | 82 | 3,045 | 55.7 ms | 58.2 ms | 17.2 MiB |

Reproducibility: the 2026-12-25 summary run (`results/check-latency-baseline-2026-12-25.json`, binary `68411b3e…`, no samples recorded) gave p50 5.05, 5.58 and 53.96 ms for small, medium and large. The table above is the 2026-12-26 re-run with every sample recorded. Its p50 values are 3.6 %, 4.2 % and 3.3 % higher for the same commit and a rebuilt binary. The report does not treat this as a regression; the two runs cannot separate build differences from host drift, and the summary run lacks the samples needed to tell them apart.

Limits:

- Wall time of whole processes, including process startup. These are not lexer or analysis-only times.
- Debug build only. A release comparison is not measured; the compiler's `check` does not run Clang.
- One host. Compare only matching binary hashes.
- The large class is generated, so it is synthetic and reports its size explicitly.

### 4.5 Canonical-to-compact reduction: how the 17.6 % is computed

Source: the committed v0.4 snapshot (480 records). For each language, tokenizer, and task: `reduction = 1 - compact / canonical`. Five tasks.

| Choice | Value for Ashe | Why |
|---|---|---|
| **Headline**: unweighted mean of the five per-task percentages, cl100k_base, without comments | **17.6 %** | Each task counts equally. The result does not depend on how long each task is. |
| Token-weighted: 1 - sum(compact) / sum(canonical), same tokenizer and variant | 15.7 % | Weights large tasks more. The `invoice` task is the largest and saves 9.2 %. |
| Same as headline, with comments | 15.1 % | The commented variants reduce less. |
| Same as headline, Qwen tokenizer | 17.1 % | Open-model tokenizer proxy. |
| Same as headline, o200k_base | 17.3 % | Second OpenAI encoding. |

Per-task values for Ashe (cl100k_base, without comments): summary 18.5 %, invoice 9.2 %, generics 18.3 %, array_copy 18.6 %, protocols 23.2 %. The minimum and maximum across tasks are 9.2 % and 23.2 %.

Ranking of Ashe among eight languages is variant-dependent: canonical is highest on `invoice` and `generics`; compact is highest on `invoice` and `generics`, and tied with Rust on `summary` (53 tokens each). Ashe has the largest mean reduction of the eight languages (Kotlin 16.5 %, Rust 16.3 %).

Interpretation: this is a per-file syntax measurement on a finite corpus. It is not an agent saving, and five tasks support no confidence interval. The number is reproducible with `benchmarks/ai-native/savings_analysis.py`, and the full decomposition is in `results/savings-method-2026-12-25.md`.

### 4.6 Documentation discrepancy: corrected

`benchmarks/README.md` said `cl100k_base` gave Ashe 122 for canonical `generics`. The committed snapshot gives 120 for cl100k_base, 119 for o200k_base, and 122 for the Qwen Hugging Face tokenizer. The sentence now says so. The other seven values in that sentence were checked against the snapshot and are unchanged.

## 5. Defects found and fixed during this line

| Found by | Defect | Fix |
|---|---|---|
| Negative test | Validator crashed (`KeyError`) on a manifest entry without `expected_stdout` | Missing fields are reported as problems |
| Negative test | A failing preparation step aborted the whole run instead of being reported | Per-entry failures are recorded as failures; tested |
| Test arithmetic | Expected value in a savings test was wrong | Corrected; the function was right |
| Re-reading the contract | The contract assumed repeated function names could be distinguished by labels; they are rejected today | Discriminator reserved; collisions tested as rejections |
| Reading the code | The AI-0 plan required an `ashe-semantics` change before AI-2 | Not required for slice 1 (section 6) |

## 6. AI-2 integration finding

The earlier plan expected an identity extension inside `ashe-semantics` before any query. Reading the code shows that a declaration listing needs no change there:

- The AST carries names, visibility, labels, ownership, type names, and spans.
- `ResolvedModules` maps each span to its `ModuleId` through `SourceFile`.
- `analyze` already runs before lowering and can serve as the gate.

**Correction (CORE review):** the bundled program rewrites declaration names to canonical names, so listings must read pristine per-module programs, and identity must include namespace; the pristine-program rule is in contract section 2 and the identity rule in section 5.

The real blocker is different: the module loader that builds the module sources lives in `ashe-cli` and is not reusable. Extracting it is a separate, behavior-preserving change that needs CORE sign-off. The contract is in [`AI_NATIVE_AI2_CONTRACT.md`](AI_NATIVE_AI2_CONTRACT.md).

References (slice 2) do still need an extension of `Analysis`, which will be proposed separately.

## 7. Agent-level evaluation (specified, not run)

- Groups: A normal tools (rg, file reads, tests); B A plus repo map or signatures; C A plus selected semantic context; D compact view; E combinations with diagnostics and structured edits.
- Same task, commit, model, effort, base tools, budget, initial prompt, and limits. Isolated working tree per attempt; hidden tests withheld; independent oracles.
- Repetitions, fixed seeds where possible, alternating order, individual results and distributions.
- Metrics: input and output tokens; reasoning tokens when exposed without double counting; cache read and write; tool-output tokens; calls; retries; observed cost; p50/p95 time; first-attempt and final success; regressions; diff quality; runtime and RSS.
- Reports: tokens per successful task and success rate per arm; failures stay in the denominator; raw, cached, and billed tokens reported separately.
- Requires explicit authorization for any paid call or quota use. Offline replay is not a model benchmark.

No numeric target is proposed. A target needs a campaign's baseline first.

## 8. Verdicts

- **AI-0: GO** for audit, reuse comparison, coordination, and ADRs. The ADRs are in the roadmap.
- **AI-1, technical close: GO** for the baseline on the scope listed: reproduction of existing evidence, 15-entry corpus verified on `411995b`, latency and RSS baseline (one re-run with every sample committed, 2026-12-26), and the decomposed savings method.
  - Open within AI-1: cross-language equivalents for the new categories (the corpus is Ashe-only); a release-build latency comparison; the agent campaign (intentionally not run).
- **AI-2 readiness: approved by CORE; phase 0a implemented in PR #73** of the phase 0 loader extraction and of the contract decisions in section 12 of its document. Slice 1 does not change grammar, AST, `Analysis`, or diagnostics. No AI-2 code has been written.

This verdict covers this scope only. It is not a release, tag, merge, or CI-passed claim. CI has not been run on this branch.

## 9. Decisions (status)

Resolved by the CORE owner on 2026-12-25:

1. Phase 0 loader extraction: approved and implemented in PR #73 (`refactor/ashe-loader-phase0a`). Phase 0b, `ashe symbols`, and references remain unauthorized.
2. `ashe symbols --format json` (read-only, fail-closed, no `partial`): approved as a contract (`AI_NATIVE_AI2_CONTRACT.md`). Not implemented.
3. Cross-language equivalents for the new categories: open. Not in scope for AI-1 closure.
4. Agent campaign and budget: not authorized. Not run.
5. Review: both PRs go through independent review on their exact heads before any merge. Merge is decided by the owner.

## 10. Checklist from the plan (section 7)

| Item | Status |
|---|---|
| Inventory of code and exact revision; `main` and PRs re-checked | Done: `411995b`, sections 1–2 |
| Isolated worktree and branch; overlap measured | Done: none |
| Reuse audit with licenses and metadata | Done for 13 references (metadata only) |
| Roadmap and ADRs | Done |
| Compiler baseline by hash, toolchain, host | Done: `68411b3e…` for the original build, `b362fd64…` for the 2026-12-26 rebuild of the same commit |
| Existing counters and validators reproduced | Done: exact match |
| Isolated harness with positive and negative tests; reproducible outputs | Done: 53 tests; manifests and results |
| Corpus extended without missing features | Done for Ashe-only: 15 verified entries; HTTP excluded with reason |
| Token report by variant and tokenizer | Done for the existing corpus; corpus counts added |
| A/B protocol with budget; no unauthorized quota | Specified; no budget estimated; no run |
| Optional read-only prototype | Not built |
| Barriers for AI-2 | Done: contract |
| `git diff --check`, tests, CI | Diff check and tests run locally; CI on the PR head is the merge gate |
| GO/NO-GO limited to scope | Section 8 |
