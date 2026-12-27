# Compiler optimization opportunities

**Snapshot:** Ashe main `0c8ba5dc7c14e788f4c428929869b5280eea943b`, 2026-12-27. No benchmark was run for this research document.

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
| MLIR | absent | backend/IR | multiple domain dialects and staged lowering | dependency, multiple IR invariants, compilation cost | REJECT for current single pipeline; revisit with multiple real lowerings |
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

- Ashe: `docs/performance.md`, `docs/POST_V0.4_AUDIT.md`, `benchmarks/README.md`, `docs/AGENT_OPTIMIZATION.md`, `docs/ROADMAP.md` at main `0c8ba5d`.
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
