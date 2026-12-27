# Compiler optimization opportunities

**Snapshot:** Ashe main `1b88ca44c62417b3aee0ef969d46e9658fd84526`, 2026-12-27. No benchmark was run for phases 1 and 2. Phase 3, at the end, adds the first measurements and changes the ranking.

## Executive summary

The repository already contains measured, narrow compiler optimizations: indexed generic-specialization reuse, single-pass source-location lookup, ownership traversal scratch reuse, output capacity work, and LLVM cleanup sharing in the recent async line. LLVM/Clang already perform conventional machine-level optimization in Release builds. The most promising unclosed opportunities are not a generic optimizer: they are better measurement boundaries, a representative project/incremental workload, more complete user-visible debug information, selective reuse of existing analysis, and reducing work or artifact size only when profiles identify it.

Do not add string interning, a global query engine, a second IR, Cranelift, MLIR, ThinLTO, PGO, or a new profile by intuition. Existing engineering rules correctly prohibit generic interning until representative evidence and distinguish source compile time from Clang/link and runtime.

## Existing measurement and optimization evidence

`docs/performance.md` records stage timing, p50/p95, RSS and artifact sizes for selected macOS and Fedora contexts, plus historical ownership/LLVM optimizations. `benchmarks/README.md` requires exact output and toolchain/host matching. Historical results must not be attributed to HEAD unless the fixture, compiler SHA, tools and final artifact correspond.

Relevant existing conclusions:

- Generic specialization lookup was quadratic in a demonstrated path and an index reduced the 1,024-specialization semantic p50; small cases showed slight cost. Keep deterministic source-ordered vectors as output authority.
- One-pass source position mapping fixed a demonstrated quadratic debug-location scan.
- LLVM cleanup sharing materially reduced IR/optimization cost for the workload without DWARF; normal Debug/Release benefits were much smaller. DWARF compatibility remains a design/performance boundary, not a reason to remove debug data.
- HTTP/IO and async evidence is workload-specific and must be separated from compiler-only timing.

## Opportunity matrix

| Opportunity | Current status | Likely owner | Benefit/workload | Cost/risk | Classification |
|---|---|---|---|---|---|
| Phase-level compiler metrics | Existing benchmark harnesses and CLI timing; no universal phase contract | CLI/compiler | diagnose frontend vs IR vs Clang/link | instrumentation drift and timing overhead | KEEP and extend existing harness only for a demonstrated question |
| Incremental semantic/query computation | Not implemented as a general engine; Cargo incremental compiles Rust crates, not Ashe programs | compiler/query | larger projects, editor edits | dependency graph, invalidation soundness, memory/cache | EXPERIMENT after representative edit workload (AI-7) |
| Arena allocation for frontend | Not adopted; no evidence it dominates | frontend | allocation-heavy parse/analysis | lifetime coupling, retained memory, allocator complexity | DEFER until allocation profile |
| Symbol/string interning | Not adopted; explicit policy says profile first | semantic/query | repeated identifier comparisons | global state, invalidation, memory, nondeterminism | DEFER |
| Data-oriented compact AST/IR | Some modular, typed structs; broad packed rewrite not present | compiler | cache locality and memory at large modules | debugability, churn, complexity | EXPERIMENT only if RSS/profile points here |
| Lazy analysis | analyzer currently runs as part of check/build and query service | semantics/query | narrow tooling queries | partial diagnostics, duplicated semantics, invalidation | PREPARE clear query contract; do not optimize via incomplete validation |
| Parallel analysis | no general parallel compile engine | compiler | large modules/projects | deterministic diagnostics, synchronization, memory pressure | DEFER until scaling evidence |
| Ownership/codegen specialization | existing flags and shared cleanup; only safe transformations proven | IR/codegen | managed values and async frames | ownership soundness, debug metadata, code size | KEEP and verify with finite matrices |
| Bounds-check elimination | LLVM can remove proven checks; language traps must remain | semantics/LLVM | loops and indexed data | undefined behavior if assumptions are wrong | KEEP LLVM proof-based removal; no unchecked flags without proof |
| Devirtualization/inlining | current generic functions monomorphize; protocol runtime dispatch limited/deferred | LLVM/semantic | future methods/protocol values | code bloat, compile time | DEFER until supported dispatch and workload |
| SIMD | no broad Ashe SIMD API/optimization claim | language/LLVM | numerical/media workloads | portability, alignment, semantic differences | DEFER; explicit API requires CORE design |
| Small-buffer optimization / COW | Array CoW exists; not a universal string/container contract | stdlib/CORE | small values and buffer workloads | hidden copies, retention, aliasing | ADAPT only per type with measurement |
| LTO/ThinLTO/PGO | future in docs, not a default contract | CLI/toolchain | whole-program release | build latency, reproducibility, artifact/toolchain coupling | EXPERIMENT post-API/project baseline |
| Fast dev backend (Cranelift) | absent | backend | edit-to-executable latency | semantic divergence, backend maintenance, two debug stories | EXPERIMENT only if Clang dominates representative dev loop |
| MLIR | absent | backend/IR | multiple domain dialects and staged lowering | dependency, multiple IR invariants, compilation cost | DEFER; reconsider only with multiple real lowerings |
| Runtime startup/binary size | some conditional link and release data, no broad runtime decomposition | CLI/IO | sync vs timer vs HTTP consumers | platform-specific static/dynamic link behavior | MEASURE existing paths, avoid new distribution architecture first |

## Required experiment protocol

Before any future optimization claim:

1. Pin main commit, source and fixture hashes, host/OS/CPU, compiler/toolchain, profile and target.
2. Use an existing representative fixture where possible; add expected output or explicit trap/cancel outcome.
3. Alternate and pair baseline/candidate in each round. Preserve every sample and report p50/p95 with a suitable interval; include A/A noise for short measurements.
4. Separate source loading, lexing, parsing, resolution/type/ownership analysis, lowering, LLVM emission, Clang optimization/codegen, linking, executable startup and steady-state runtime.
5. Measure peak RSS with its exact process accounting, object/IR/binary size, and allocations only with an external profiler when relevant.
6. Verify exact output, stderr, exit status, error identity, ownership cleanup, and Debug/Release behavior before timing.
7. Record negative and neutral results. Do not use GitHub Actions for costly timing campaigns.

## Priority order

1. **ADOPT:** instrumentation and reproducibility; it is already a project principle and a low-risk foundation.
2. **PREPARE:** an incremental-build workload spanning a small package graph and a realistic edit distribution, without implementing an engine yet.
3. **EXPERIMENT:** determine whether Clang optimization, Ashe frontend, or linking dominates representative async applications with and without DWARF.
4. **EXPERIMENT:** benchmark a development backend only if external Clang time is a repeated developer bottleneck; preserve LLVM/Clang release path for a candidate.
5. **DEFER:** interning, arenas, broad parallelization, PGO, LTO, and small-buffer changes until a profile points to a specific cost.
6. **REJECT for now:** a general Ashe optimizer duplicating LLVM's mature passes or a second IR framework without multiple measured consumers.

## Roadmap relation

The current roadmap already plans measured incremental tooling, formatter/LSP, stronger optimization and distribution work across AI-7, v0.9 and v1.0. These are not new feature requests. Current work should finish the contract and measurements for one stage at a time. A fast backend, general caching, PGO, and advanced cross-target linking remain deferred.

## Sources

- Ashe: `docs/performance.md`, `docs/POST_V0.4_AUDIT.md`, `benchmarks/README.md`, `docs/AGENT_OPTIMIZATION.md`, `docs/ROADMAP.md` at main `1b88ca4`.
- LLVM optimization remarks and pass pipeline: <https://llvm.org/docs/Remarks.html>, <https://llvm.org/docs/NewPassManager.html>.
- Clang options: <https://clang.llvm.org/docs/CommandGuide/clang.html>.
- rustc incremental compilation overview: <https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html>.
- rustc query system: <https://rustc-dev-guide.rust-lang.org/query.html>.
- Swift SIL performance and ownership docs: <https://github.com/swiftlang/swift/tree/main/docs>.
- Wasmtime/Cranelift repository and design docs: <https://github.com/bytecodealliance/wasmtime/tree/main/cranelift>.
- Blood commit `36eefb4`; its own benchmarks and methodology are linked from <https://github.com/anomalyco/blood/tree/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/bench>.

## Open questions

- What representative Ashe project and edit trace should define incremental performance?
- What Debug stepping behavior is required before enabling cleanup sharing with DWARF?
- At what measured edit-to-executable latency would a second backend be worth its semantic and maintenance cost?
- Which memory profile tool can be supported consistently on both macOS and Fedora?

## Phase 2: Ashe-specific return ranking

**Code baseline:** integrated `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526`. **No new benchmark or build suite was run for this document.** The benefit column is a potential benefit until the named workload is measured.

### Ranked opportunities by user-visible cost

| Rank / cost | Evidence in Ashe today | Opportunity and reference | LLVM/tool already does this? | Expected benefit / uncertainty | Complexity and risk | Required experiment and roadmap state |
|---|---|---|---|---|---|---|
| 1. Compile and edit latency | Existing harnesses separate CLI/phase costs (`benchmarks/README.md`); `ashe-query` is read-only and not an incremental build engine. Rust's focused survey R2 identifies small-change rebuild, type-check/IDE, and clean/CI workflows as distinct. | Establish one representative multi-module project and edit trace; capture source loading, lex/parse, resolution/type/ownership, lowering, emission, Clang optimization/codegen, link and first run separately. Then evaluate AI-7 selective invalidation. | LLVM cannot remove repeated frontend work; it only handles backend IR. | High product potential if large edits dominate; uncertainty high until a representative workload exists. | Measurement low; sound incremental graph/cache high risk, especially stale diagnostics/ownership facts. | Before AI-7, collect exact edit traces and clean-build oracle. AI-7 gate requires clean/incremental semantic and test equality, hit/miss/RSS controls. |
| 2. Async generated IR and optimizer time | `IO3_ASYNC_COMPILATION_SCALING.md`, `ASYNC_CLEANUP_DWARF_RESEARCH.md`, benchmark JSON; changes #71/#74/#81/#86 are integrated. Workload-specific evidence shows cleanup sharing reduces generated blocks/IR in selected routes, including DWARF-compatible work. | Track emitted IR bytes, blocks and functions per operation/fanout; avoid repeated expansion only when an invariant-preserving shared representation is proven. Extend only for reproduced shapes. | LLVM optimizes emitted IR but cannot avoid frontend/codegen expansion that already happened; optimization cost grows with input IR. It may later simplify some generated patterns. | High for async fanout workloads already implicated by a measured case; low/medium elsewhere. | Medium/high: changes touch cleanup, cancellation and debug mapping. Safety and drop-once proof dominates speed. | Reuse existing scaling harness, exact output, verifier, Debug/Release/DWARF matrix. No claim of general latency benefit from one workload; IO/async roadmaps only. |
| 3. Debug info generation and stepping | `codegen-llvm::emit_with_debug_info` supports function/statement line metadata; #81's DWARF-compatible cleanup exists; v0.9 reports distinguish LLVM size, compile and LLDB evidence. | Improve source-level variable/type/scope fidelity or reduce debug-only IR only after real debugger traces show a gap. | LLVM/Clang generate/optimize DWARF; Ashe must map language scopes, ownership and coroutine states correctly. | High developer value, uncertain implementation cost and runtime-neutrality. | Medium/high: incorrect variable locations mislead users; aggressive removal hurts stepping. | Same fixture/host/toolchain; inspect LLDB frame/variable values at suspend/resume; separately measure IR, build time, DWARF size and runtime. `ENGINEERING_GUIDELINES.md` §2.7 and v0.9 cross-cutting. |
| 4. Semantic lookup and repeated analyses | `Analysis` has dedicated hash maps and `generic_instance_indices`; `POST_V0.4_AUDIT.md` records a measured index fix for 1,024 unique generic instances. `ashe-query` invokes package analysis for symbols and top-level references but has no incremental cache. | Preserve measured indexes; profile repeated identical type/name/ownership traversals before adding caches. Build query reuse only under AI-7 dependency keys. | LLVM cannot optimize semantic compile-time work. Rust standard collections already meet current measured needs. | Medium on large/generic modules; low for small files. | Cache invalidation and memory retention are high risk; extra indexes add allocation/complexity. | Grow fixture sizes and analyze hot/warm query pairs. Include clean reanalysis equality and retained memory. Roadmap AI-2/AI-7. No general interning absent profile (`AGENTS.md`, `AGENT_OPTIMIZATION.md`). |
| 5. Compiler peak memory | `Analysis` stores maps/vectors; parser builds owned AST; LLVM emitter builds `String` buffers. Existing reports record RSS, but not a representative full-project allocation profile. | Use external Heaptrack / Valgrind DHAT where supported to identify dominant allocators and lifetimes; consider compact data only if allocations/cache locality dominate. | LLVM and Rust allocator internals do not remove the source/AST/Analysis retention period. LLVM can affect codegen memory but not frontend allocations. | Potentially high on large project graphs, highly uncertain at current Ashe scale. | Medium: arenas couple lifetimes and can retain whole-file storage; packed AST harms diagnostics and maintainability. | Profile a realistic package graph in Debug and Release; report peak RSS, allocation size/count and parser/semantic phase. Keep arenas/interning deferred pending data. |
| 6. Binary size and link time | `ashe-cli` feature-gates `http`; bridge dependencies are split; generated code conditionally emits runtime fragments (`codegen-llvm/src/lib.rs`), with existing consumer size reports. | Measure feature/link closure per real consumer before changing static/dynamic linkage or dead-code policy. Prefer excluding unused provider archives and retaining minimum runtime. | LLVM/Clang already perform dead-code elimination/link optimizations depending on flags; static archive selection and feature graph remain Ashe/build-system concerns. | Medium for mobile/CLI distribution, uncertain until consumer matrix. | Medium: link behavior differs by OS; LTO can increase link time/memory and harm debug reproducibility. | Build no-IO, timer and HTTP consumers with same target/toolchain; record archive, executable, debug-symbol sizes and link time. Cross-platform release roadmap; not a reason to add general LTO now. |
| 7. First executable latency / alternate fast backend | Current `ashe-ir` is backend-independent in dependency direction; one production backend is textual LLVM and CLI launches Clang. No second backend exists. | Only test Cranelift or another fast backend if Clang+link repeatedly dominates the edit-to-executable loop. | LLVM performs strong Release optimizations; this opportunity is development compile latency, not presumed runtime superiority. | Potentially large for iterative Debug; uncertainty high. | High: second backend has semantic, ownership, async, ABI and debug parity burden. | Prototype against existing IR conformance corpus and compare compile-to-first-run, exact output, Debug stepping, memory and final workload performance. Defer until Roadmap gate/workload authorizes. |
| 8. Query/diagnostic response latency | `Analysis::type_of` uses `Span`; `ashe-query` returns top-level symbols and references; no incremental query engine or source-edit service exists. | Reuse semantic facts for narrower queries instead of rerunning whole packages, only once query identity and invalidation are sound. | LLVM not involved. | High for IDE/agent tasks if packages grow; currently speculative. | High correctness risk if cached spans/facts outlive the source snapshot; no general local-node IDs. | Benchmark end-to-end queries on small and multi-module samples; report p50/p95, stale rejection, memory and semantic result equality. AI-2/3/7. |
| 9. Runtime allocations and program RSS | Generated code uses checked `malloc`/`free`, CoW arrays and strings; allocator tracking is test-only. No comprehensive allocation-profile corpus exists. | Measure representative app allocations and peak process RSS; optimize hot data paths only after profile. Do not replace allocator or make all refcounts atomic by assumption. | LLVM can eliminate proven stack/temporary allocations and inline; it cannot invent a valid allocator contract or make non-atomic RC thread-safe. | High in data-intensive applications, unknown for current apps. | High safety and memory-model risk; custom allocator can affect FFI and OOM behavior. | Fixed correctness outputs, ASan/UBSan, exact counts from external profiler; measure Release and Debug separately. Memory/IO contracts; no public allocator design yet. |
| 10. Agent token and task productivity | Existing AI-1 tokenizer corpus is small/single-file and measured format variants, not agent success. SO S1 records near-correct AI output frustration and difficulty understanding generated code. | Compare semantic navigation/context/diagnostics and structured edits against current source tokens; include task success/repair, reviewer comprehension and token cost. | LLVM is irrelevant; semantic queries and formatter/source maps matter. | Potentially distinct differentiation; uncertainty high because current corpus is not held-out agent work. | Medium/high to design unbiased tasks; risk of optimizing only for one model/tokenizer. | AI-3/5/6 gates; same model/version/tools, held-out tasks, repeated runs, exact outputs, retry and human review costs. No syntax/grammar claim from token count alone. |

### Decisions by optimization category

- **Compile time:** first measure phases and representative project/edit shapes. Reuse the already proven specialization index and cleanup sharing; do not build a generic optimizer or incremental engine before its input workload and correctness oracle exist.
- **Runtime:** maintain typed, checked semantics. LLVM's optimizer is the default for proven machine-level simplification; only add Ashe transformations for a language-specific invariant or a demonstrated missed optimization.
- **Compiler memory:** no current evidence that an arena/interner is a bottleneck. Use external allocation profilers; preserve local state and deterministic results.
- **Program memory:** profile actual generated executables, allocator calls and peak RSS. Current managed-value lifetime rules and thread-affinity constraints outrank speculative atomic/allocator fast paths.
- **Binary size/link:** existing optional features and generated-runtime selection are stronger direct levers than adding another IR. Validate whole consumer artifacts, not LLVM IR bytes alone.
- **Diagnostics:** source snapshot and correspondence correctness precede caching. Measure time-to-first-diagnostic and repair attempts on representative invalid programs.
- **Human productivity:** documentation, debugger fidelity, formatting and build determinism are better-supported needs than a new syntax. Verify with task completion and correction time.
- **Agent tokens:** preserve AI-1 as an early baseline only. AI-3 context and AI-5 alternate representation require success/precision evidence, not token compression in isolation.

### Highest-return order

1. **ADOPT (practice):** phase-separated reproducible measurement using existing harnesses and exact-output contracts.
2. **KEEP (completed narrow optimization):** generic-instance indexing, source mapping work, cleanup sharing and output-buffer improvements; rerun only when a current workload needs comparison.
3. **PREPARE:** representative project and edit trace plus clean semantic/IR oracle for AI-7.
4. **EXPERIMENT:** debug fidelity and current async IR/Clang stages on the existing fixture family; no new expensive campaign without a product question.
5. **DEFER:** arenas, generic interning, broad parallel analysis, PGO, ThinLTO, Cranelift/JIT and MLIR until their corresponding phase dominates measured workloads.
6. **REJECT (current scope):** a homegrown general optimizer duplicating LLVM passes with no demonstrated semantic opportunity or test corpus.

## Phase 3: first measurements

Earlier phases ran no benchmarks. A later review measured small synthetic programs on one macOS arm64 host. Method, limits, and scripts are in [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

### Effect on the earlier ranking

| Earlier position | Verdict | Evidence |
|---|---|---|
| Measure phases first | CONFIRMED | Measurement changed the order below |
| Incremental analysis ranked first | DISAGREED for measured programs | 1,500 functions: about 45 ms in Ashe, 532–985 ms in Clang |
| Async IR growth | COMPLEMENTED | Synchronous `try` has the same growth and is not fixed |
| Alternate backend has potentially large benefit | DISAGREED | Rust reports an average of 10–15% from Cranelift for single-crate builds |
| No interning, arenas, or general optimizer | CONFIRMED | Analysis time does not justify them |
| Run-time cost unknown | COMPLEMENTED | Five workloads match Rust; string building is 4 times slower |

### Opportunities by category

"LLVM?" asks whether LLVM already solves the problem.

| Category | Opportunity | Evidence | LLVM? | Risk | Metric | On the roadmap? |
|---|---|---|---|---|---|---|
| Compile time | Share synchronous error cleanup | 400 calls: 17.04 s, Rust 0.62 s | No, it is the victim | Medium: drop order | IR lines and seconds over n | No |
| Compile time | Prebuilt async runtime object | Compiled on every async build | No | Low | Build time | No |
| Compile time | Cache constant folding per node | 3,000 chained additions: 154 ms | No | Low | `check` time over n | No |
| Run time | Direct string building | 339.7 ms, Rust 85.1 ms | No | Low to medium | String workload | No |
| Run time | Write strings in one call | 1,116 ms, C `puts` 84 ms | No | Low | Output workload | No |
| Run time | Function attributes on emitted IR | Only inlining hints on async helpers, `noreturn`, and test sanitizers; no `nounwind` or `noalias` | Partly inferred | Medium: a false attribute is undefined behavior | Needs a workload that improves | No |
| Program memory | Tagged union for enums | 64 cases: 935 MB for 1M values | No | Medium: drop and copy glue | Peak memory | Open question |
| Compiler memory | None proposed | Not profiled | – | – | Peak memory | – |
| Binary size | Share error cleanup | 800 calls: 4.0 MB debug executable | No in debug | Medium | File size | No |
| Startup | None proposed | Not measured alone | – | – | – | – |
| Diagnostic latency | Report several syntax errors per run | Parser stops at the first | No | Medium: follow-on errors | Runs needed to fix a file | Stated as a parser duty, not built |
| Productivity | Trap reason, location, and flush | Silent exit today | No | Low | Time to find a fault | Observation only |
| Agent tokens | Better errors before new syntax | [Research on type errors](https://arxiv.org/abs/2606.01522) favors detail | No | Low | Attempts per solved task | Partly |

**Revised order:** cleanup sharing, trap reports, enum layout, strings and output, prebuilt runtime. Build a realistic edit trace before any incremental engine; that earlier recommendation stands.

## Phase 4: causes and measured potential

| Phase 3 opportunity | Verdict | Cause and potential |
|---|---|---|
| Share error cleanup | COMPLEMENTED | Starts in the IR, not only in codegen. Early `return` is affected too. A prototype cut 16.8 s to 0.46 s |
| "LLVM is the victim" | CONFIRMED | With 200 exits, 76% of pass time went to merging duplicated block endings |
| Direct string building | CONFIRMED | The memory stream and number allocations are about 70% of the time |
| Write strings in one call | CONFIRMED | `putchar` per byte explains all of it |
| Tagged union | COMPLEMENTED | Also saves time: 64 cases took 0.31 s against 0.01 s in Rust |

Swift 6.4.4 shows the same quadratic growth for this pattern (11.4 s at 400 calls), so its cleanup emission is not a model. Details are in sections 15.1–15.3 of [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md); scripts are in [`experiments/`](experiments/README.md).
