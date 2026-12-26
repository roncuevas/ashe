# AI-Native AI-0 / AI-1 report

**Scope:** audit, reuse comparison, measurement baseline, and an isolated harness. No compiler, language, CLI, package, CI, or release change. No agent campaign and no paid model call.
**Base:** `origin/main` = `834b01f0a000eb6c4895cf8d5cb86ade4454b10e` (merge of PR #67). Verified at the start of the line.
**Branch:** `research/ai-native-ai0-ai1` in a separate worktree (`ashe-ai-native`), created from that commit. Changes are uncommitted; no push, no PR, no merge.
**Host:** macOS 27.3.1 arm64. Rust/Cargo 1.99.1, Clang 22.1.8 (Homebrew), Python 3.14.7, tiktoken 0.14.0, tokenizers 0.23.3.
**Proposal:** [`AI_NATIVE_ROADMAP.md`](AI_NATIVE_ROADMAP.md).

## 1. Coordination state

| Item | Observed |
|---|---|
| Local `HEAD` and `origin/main` | Identical: `834b01f` |
| Open PRs (all to `main`) | #69 HTTP test servers (`fix/io-http-test-accept-deadline`); #70 fallible-join cancellation index (`perf/fallible-join-index`); #71 async cleanup draft (`experiment/async-cleanup`, draft) |
| Files changed by PRs | #69: `crates/ashe-cli/tests/common/*`, `io3_http.rs`, `native_io_bridge.rs`. #70: `crates/ashe-cli/tests/async_child_errors.rs`, `crates/ashe-codegen-llvm/src/function_async_taskgroup.rs`. #71: async codegen, liveness tests, `docs/ASYNC_CLEANUP_EXPERIMENT.md`, a `.json.gz` result |
| Overlap with this line's files | **None.** Added paths are `docs/AI_NATIVE_*.md`, `docs/reuse-decisions.md` (section appended), and `benchmarks/ai-native/`. |
| Other worktrees | Several exist under `~/orca`, `~/Documents` and `/private/tmp`. None was inspected, changed, or cleaned. |
| Local build output | `.ai-native-target/` is excluded through git's resolved `info/exclude` (local only, not versioned). |

Caveat: the observed PR state is a snapshot from 2026-12-25 (UTC). Re-check before any integration.

## 2. Reuse comparison

Options per area: **R** existing Ashe code reused; **T** third-party library; **A** adapt upstream; **M** minimal new code.

| Area | Choice | Evidence |
|---|---|---|
| Token counting | **R** `benchmarks/count_tokens.py`, `count_async_tokens.py`, `validate_tokenizer_fixtures.py` | Reproduced exactly (section 4). No new BPE engine. |
| Tokenizer libraries | **R** pinned `tiktoken 0.14.0` (MIT), `tokenizers 0.23.3` (Apache-2.0) with hashes | `requirements-tokenizers.txt` installed with `--require-hashes`; versions confirmed in the manifest |
| Tokenizer asset | **R** Qwen2.5-Coder-7B-Instruct at the locked revision | `tokenizer-lock.json`; open-model proxy only |
| Diagnostics for agents | **R** `ashe check --diagnostics json`, schema v1 | Verified on a deliberately broken file: code `semantic.unknown_name`, byte range, one-based line/column, relative path |
| Module identity and bundling | **R** `ashe-modules`, `ashe-package`, CLI module loader | `resolve` and `resolve_package` exist; the CLI shifts spans for bundles; `SourceFile::local_offset` maps back |
| Semantic facts | **R** `ashe-semantics::analyze` → `Analysis` | Types by `Span`, generic instances, ownership transfers, task captures. **No** symbol table or reference index: **M** needed (ADR-002) |
| Lossless syntax tree | **Defer** Rowan (Apache-2.0, last push 2026-12-12) | Would change the frontend; requires CORE coordination. Evaluate at AI-4. |
| Incremental queries | **Defer** Salsa (Apache-2.0, pushed 2026-12-25) | Measure repeated analysis first (AI-7) |
| Structural repo map | **Study** Aider (Apache-2.0, last push 2026-05-22) | Idea only. Activity is older than the others; re-check before any reuse. |
| Output reduction for tools | **Study** RTK (Apache-2.0, active) | Recoverable logs concept; not a dependency |
| Parser technology | **Keep** existing recursive descent | No benefit shown for a combinator or generated parser |
| Formatter | **Defer** to AI-4 | Requires CST/trivia decision |

Reference repositories checked with the GitHub API on 2026-12-25 (license, archive state, last push, default-branch HEAD). Their APIs and fitness were **not** verified beyond these metadata and the study notes above.

| Repository | License | Archived | Last push | HEAD observed |
|---|---|---|---|---|
| anomalyco/blood | MIT | no | 2026-12-26 | `cdf9f093661a` (pre-alpha; its benchmarks are its own workloads) |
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

No upstream code is copied, vendored, or executed. No upstream installer was run.

## 3. What was implemented, designed, and deferred

**Implemented (uncommitted, in `ashe-ai-native`):**

- `benchmarks/ai-native/reproduce_baseline.py`: runs the existing validator and both counters into a new directory, records provenance (commit, dirty flag, binary SHA-256, Clang version, pinned package versions, lock and requirements hashes, host), and compares every record with the committed v0.4 snapshot.
- `benchmarks/ai-native/summarize_counts.py`: Markdown tables by tokenizer and variant; unavailable languages and missing records render as `n/a`.
- `benchmarks/ai-native/test_reproduce_baseline.py`, `test_summarize_counts.py`: 19 tests, positive and negative, including checks against the committed snapshot.
- `benchmarks/ai-native/README.md`: reproduction commands and limits.
- `benchmarks/ai-native/results/reproduction-manifest-2026-12-25.json` and `baseline-token-counts-2026-12-25.md`: small, versioned evidence.
- `docs/AI_NATIVE_ROADMAP.md`: roadmap, ADR-001 to ADR-004, AI-2 slice proposal, coordination rules, risks.
- `docs/AI_NATIVE_AI0_AI1_REPORT.md`: this report.

**Designed, not implemented:** the AI-2 read-only slice (section 7 of the roadmap); the agent A/B protocol in section 6 below.

**Not done in this pass (AI-1 items still open):**

- Corpus extension (HTTP/JSON, async, taskgroups, modules, multi-file, diagnostics, refactors). No new fixture was written, so no new oracle was validated. Writing them requires a feature-by-feature check against the pinned binary; that check is the next step.
- Compile-latency and RSS baseline for `ashe check`. A 5-run probe read 0.00 s at the shell's resolution, which is too coarse to be a baseline. A perf-counter sampler with p50/p95 and interleaving is needed.
- Agent campaign (groups A–E). Only the protocol is specified. No model was run, and no quota was used.
- Read-only prototype. Not built, per the plan's "optional" status. The AI-2 proposal asks for approval first.

## 4. Baseline: reproduction and results

### 4.1 Reproduction of existing evidence

| Check | Result |
|---|---|
| Unit tests, existing `benchmarks/test_*.py` | 45 tests, OK |
| New harness tests, `benchmarks/ai-native/test_*.py` | 19 tests, OK |
| Tokenizer validation, 8 languages, binary `7d66a21b…bf92e` | Ashe, Python, Ruby, Rust, Swift: 20/20 variants passed each. Julia, Kotlin, Lua: skipped (toolchains absent). |
| Token counts, 480 records (160 files x 3 tokenizers) | **480/480 match** the committed `token-counts-v0.4-reference-baseline-20261217.json` by token count and source hash |
| Async counts, 12 records (4 fixtures x 3 tokenizers) | **12/12 match** the committed `token-counts-v0.4-async-20261217.json` |
| End-to-end `reproduce_baseline.py` | PASS, manifest written |
| Negative: invalid interpreter | Exit 1 with the failing step named |
| `git diff --check` | Clean |

### 4.2 Canonical variant, `cl100k_base` (tokens per file)

| task | Ashe | Julia* | Kotlin* | Lua* | Python | Ruby | Rust | Swift |
|---|---|---|---|---|---|---|---|---|
| summary | 65 | 56 | 60 | 55 | 53 | 47 | 66 | 57 |
| invoice | 173 | 102 | 130 | 115 | 116 | 83 | 130 | 126 |
| generics | 120 | 55 | 73 | 64 | 54 | 53 | 80 | 64 |
| array_copy | 43 | 33 | 45 | 110 | 32 | 33 | 46 | 34 |
| protocols | 69 | 45 | 69 | 66 | 82 | 57 | 95 | 64 |

\* Counted but not output-verified on this host (toolchain absent).

All eight tokenizer/variant combinations are in [`results/baseline-token-counts-2026-12-25.md`](../benchmarks/ai-native/results/baseline-token-counts-2026-12-25.md).

Ranking of Ashe among the eight languages (`cl100k_base`):

- **Canonical:** highest in `invoice` (173) and `generics` (120); second in `summary` (Rust 66 is higher); fourth in `array_copy` (Lua 110 is higher); third in `protocols` (Rust 95 and Python 82 are higher).
- **Compact:** highest in `summary` (53), `invoice` (157) and `generics` (98); fourth in `array_copy` (35; Lua 88 is higher); third in `protocols` (53, tied with Kotlin; Rust 72 and Python 65 are higher).

So the compact variant changes Ashe's position in this corpus. Ranking is variant-dependent and must be reported per variant.

Canonical-to-compact reduction for `cl100k_base` over the five tasks (summary, invoice, generics, array_copy, protocols):

| language | summary / invoice / generics / array_copy / protocols | mean |
|---|---|---|
| **Ashe** | 18.5 / 9.2 / 18.3 / 18.6 / 23.2 % | **17.6 %** (largest mean of the eight) |
| Kotlin | 20.0 / 8.5 / 15.1 / 15.6 / 23.2 % | 16.5 % |
| Rust | 19.7 / 10.0 / 12.5 / 15.2 / 24.2 % | 16.3 % |
| Swift | 17.5 / 4.0 / 12.5 / 8.8 / 20.3 % | 12.6 % |
| Python | 15.1 / 0.0 / 7.4 / 9.4 / 20.7 % | 10.5 % |
| Lua | 14.5 / 4.3 / 10.9 / 20.0 / 24.2 % | 14.8 % |
| Julia | 16.1 / 4.9 / 7.3 / 12.1 / 2.2 % | 8.5 % |
| Ruby | 10.6 / 1.2 / 7.5 / 12.1 / 12.3 % | 8.8 % |

This is a per-file syntax measurement on a finite corpus. It is not an agent saving. It is consistent with the preliminary v0.4 signal (about 15 %) mentioned in the plan, but that signal is not a result of this HEAD, and this line does not establish an agent-level reduction.

- These are syntax counts for five single-file tasks. They are not agent costs and not a judgment of language quality.
- Counts are per file and are not summed across files.

### 4.3 Documentation discrepancy (found, not corrected here)

`benchmarks/README.md` states that for canonical `generics`, `cl100k_base` gives **Ashe 122**. The committed snapshot gives **120** for `cl100k_base`, **119** for `o200k_base`, and **122** for the Qwen Hugging Face tokenizer. The 122 is the Hugging Face value. The README mislabels the tokenizer. This is a one-line documentation fix in a shared benchmark document, so it is recorded here for the owner and not edited in this line.

### 4.4 Async fixtures (`cl100k_base`, from the committed snapshot)

`async_await` 59 · `async_task` 41 · `async_taskgroup` 39 · `async_taskgroup_work` 160.

## 5. Agent-level evaluation protocol (specified, not run)

- Groups: A normal tools (rg, file reads, tests); B A + repo map or signatures; C A + selected semantic context; D compact view; E combinations with diagnostics and structured edits.
- Same task, commit, model and version, effort, base tools, budget, initial prompt, and limits. Isolated working tree per attempt. Hidden tests are not given to the agent. Independent oracles.
- Repetitions per group, fixed seeds where possible, alternating order, individual results and distributions.
- Metrics: input and output tokens, reasoning tokens when exposed without double counting, cache read/write, tool output tokens, calls, retries, observed cost, p50/p95 time, first-attempt success, final success, regressions, diff quality, runtime and RSS.
- Reports: tokens per successful task and success rate per arm; no removal of failures from the denominator; raw, cached and billed tokens reported separately.
- Requires explicit authorization for any paid call or quota use. Offline replay is not a model benchmark.

**Numerical targets:** none proposed. The plan forbids inventing a saving percentage before a real campaign exists. The first campaign should establish the baseline that a target would be set from.

## 6. Decisions needed from the owner

1. **Approve or reject AI-2 slice 1** (`ashe symbols --format json`) and the new crate `crates/ashe-query/`.
2. **Declaration-identity extension of `ashe-semantics`.** Who owns it, and when it can land given CORE changes to the same crate.
3. **Coordination.** Whether CORE accepts a read-only query path that calls `analyze` after `parse` and before `lower`.
4. **Corpus scope.** Which of the missing categories (HTTP/JSON, async, modules, multi-file, refactor) are in scope for the first extension, and whether any private code may be used (the plan says no without permission).
5. **Authorization for a paid agent campaign** and the budget, if one is wanted.
6. **Permission to commit and open a draft PR** for this branch. Nothing has been committed or pushed.
7. **Documentation fix** for the 122/120 label in `benchmarks/README.md` (section 4.3).

## 7. Checklist from the plan (section 7)

| Item | Status |
|---|---|
| Code inventory and exact revision; main and PRs updated | Done (sections 1–2) |
| Isolated worktree and branch; no overlap | Done; overlap measured as none |
| Reuse-first audit with versions and licenses | Done for the 13 references (metadata observed; APIs not verified) |
| Roadmap and ADRs | Done (`AI_NATIVE_ROADMAP.md`) |
| Compiler baseline by hash, toolchain and host | Done (binary SHA-256 in the manifest) |
| Existing counters and validators reproduced | Done: exact match |
| Isolated harness, positive and negative tests, reproducible outputs | Done (19 tests; manifest) |
| Corpus extension without nonexistent features | **Open** |
| Token report by variant and tokenizer | Done for existing corpus; source tokens only |
| A/B plan with budget, no unauthorized quota | Specified; no budget estimated (needs owner) |
| Optional read-only prototype | Not built |
| Barriers for AI-2 | Done (roadmap, decisions 1–3) |
| `git diff --check`, tests, CI status | Diff check and tests run; CI not run (no push) |
| GO/NO-GO limited to scope | Section 8 |

## 8. Verdicts

- **AI-0: GO.** Audit, reuse comparison, coordination, and ADRs are complete for this scope.
- **AI-1: GO for the reproduction and harness; open for the corpus, latency, and agent campaign.** The baseline reproduces exactly. The claims about agent savings are not established by this line and must not be cited.
- **AI-2 readiness: GO conditioned on owner approval.** The compiler already runs `parse` and `analyze` before lowering, so a read-only query has a clean entry point. It is blocked on the missing declaration-identity layer in `ashe-semantics` and on CORE coordination. No production code has been changed.

This verdict covers the scope above only. It is not a release, tag, merge, or CI-passed claim.
