# Instructions for Codex and coding agents

## Project context
You are working on **Ashe**, an experimental compiled language. Read these files before making architectural or language-level changes:

1. `README.md`
2. `docs/STATUS.md`
3. `docs/V0.1_SCOPE.md`
4. The relevant design document for the task.

For compiler reuse, performance, tokenizer, or AI-facing tooling work, also read [`docs/AGENT_OPTIMIZATION.md`](docs/AGENT_OPTIMIZATION.md), consult [`docs/reuse-decisions.md`](docs/reuse-decisions.md) and the bounded [`post-v0.4 audit`](docs/POST_V0.4_AUDIT.md), and use [`benchmarks/README.md`](benchmarks/README.md) for benchmark commands and interpretation. Its reuse-first constraints apply to implementation choices; measurements must support optimization claims.

## Documentation map
- Product direction: [`docs/VISION.md`](docs/VISION.md), [`docs/AI_NATIVE_DESIGN.md`](docs/AI_NATIVE_DESIGN.md), and [`docs/ROADMAP.md`](docs/ROADMAP.md).
- Licensing: [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [`docs/LICENSES.md`](docs/LICENSES.md).
- Language rules: [`docs/LANGUAGE_OVERVIEW.md`](docs/LANGUAGE_OVERVIEW.md), [`docs/SYNTAX.md`](docs/SYNTAX.md), [`docs/SEMANTICS.md`](docs/SEMANTICS.md), [`docs/ARGUMENT_LABELS.md`](docs/ARGUMENT_LABELS.md), [`docs/LEXER.md`](docs/LEXER.md), and [`docs/PARSER.md`](docs/PARSER.md).
- Compiler and tools: [`docs/COMPILER_ARCHITECTURE.md`](docs/COMPILER_ARCHITECTURE.md), [`docs/C_RUNTIME_BOUNDARY.md`](docs/C_RUNTIME_BOUNDARY.md), [`docs/CLI.md`](docs/CLI.md), and [`docs/DIAGNOSTICS.md`](docs/DIAGNOSTICS.md).
- Frontend fuzzing: [`fuzz/README.md`](fuzz/README.md).
- Runtime and boundaries: [`docs/MEMORY_MODEL.md`](docs/MEMORY_MODEL.md), [`docs/CONCURRENCY.md`](docs/CONCURRENCY.md), [`docs/V0.4_RUNTIME_DESIGN.md`](docs/V0.4_RUNTIME_DESIGN.md), [`docs/PLATFORMS.md`](docs/PLATFORMS.md), [`docs/INTEROPERABILITY.md`](docs/INTEROPERABILITY.md), [`docs/V0.8_A_DATA_BOUNDARY.md`](docs/V0.8_A_DATA_BOUNDARY.md), and [`docs/PACKAGES_AND_MODULES.md`](docs/PACKAGES_AND_MODULES.md).
- Scope and status: [`docs/STATUS.md`](docs/STATUS.md), [`docs/V0.1_SCOPE.md`](docs/V0.1_SCOPE.md), and [`docs/OPEN_QUESTIONS.md`](docs/OPEN_QUESTIONS.md).
- Release governance: [`docs/release-gates.md`](docs/release-gates.md), [`docs/definition-of-done.md`](docs/definition-of-done.md), [`docs/acceptance-tests.md`](docs/acceptance-tests.md), [`docs/performance.md`](docs/performance.md), and [`docs/release-report-template.md`](docs/release-report-template.md).
- Post-v0.4 audit baseline and bounded optimization findings: [`docs/POST_V0.4_AUDIT.md`](docs/POST_V0.4_AUDIT.md). Preserve its distinction between measured stage improvements and user-visible latency claims; reuse its fixtures and toolchain metadata for future comparisons.
- v0.1 finite ownership audit and closure matrix: [`docs/OWNERSHIP_AUDIT.md`](docs/OWNERSHIP_AUDIT.md).
- Preventive engineering policy and implementation audit: [`docs/ENGINEERING_GUIDELINES.md`](docs/ENGINEERING_GUIDELINES.md) and [`docs/ENGINEERING_GUIDELINES_AUDIT.md`](docs/ENGINEERING_GUIDELINES_AUDIT.md).

## Before work for a new version
- Before starting work for **each new version or roadmap stage**, read `docs/ROADMAP.md`, `docs/STATUS.md`, the applicable [`docs/release-gates.md`](docs/release-gates.md), and that version's checklist in `docs/releases/` (see the index below). Treat this as a required release-pack review, not an optional final-review step. Recheck them before proposing, validating, tagging, or publishing the version. Also consult the definition of done, acceptance tests, performance criteria, and release report template.
- Confirm the upcoming version has a checklist in `docs/releases/` and is indexed below before work begins. For a version not covered yet, add its checklist from the supplied `ASHE_RELEASE_CHECKLISTS/docs/releases/` pack and update this index. Reconcile with existing progress and evidence; do not overwrite an in-progress checklist with an unchecked source copy.
- Version checklists are release gates, not proof of completion or replacements for Ashe's roadmap and language specifications. Audit each item against current code and test evidence; keep unchecked items unchecked, and justify any N/A item in the release report. If a checklist's proposed stage title conflicts with the current roadmap, follow the roadmap's stage scope and document the mismatch before release review.
- Complete the report in [`docs/release-report-template.md`](docs/release-report-template.md). Failed mandatory gates or missing evidence mean the version is not ready. Do not tag or publish a release without explicit user authorization.

## Finite release closure method
- Before expanding a release checklist, audit the roadmap, version scope, release gates, checklist, and current report together. Write the concrete blocker, its owner, and a reproducible acceptance condition. Separate reproduced defects, finite routes awaiting validation, and future-version work.
- Freeze the version's feature scope once its release closure begins. Do not add features to compensate for an open gate; fix only demonstrated defects in promised behavior or gather the evidence explicitly required by that stage.
- For architecture-wide risks such as ownership, trace the responsible lowering, typed IR, cleanup/drop glue, and backend paths. Build a finite matrix from supported types and control-flow classes. Add cases only for a reproduced defect, a changed in-scope feature, or a genuinely unrepresented class in that matrix.
- Close significant correction blocks with the smallest full relevant validation set. Avoid rerunning the entire suite or rewriting release documents for each isolated test; consolidate evidence in the audit/report at block boundaries. When a gate closes, update its report, checklist, status, roadmap, performance record, and platform evidence together. Before advancing, reconcile the next checklist against the roadmap. GO closes validation only; it does not authorize tags or publication.
- Scope gates to the version: v0.1 does not inherit v0.3 borrow/lifetime guarantees or v1.0 stability requirements. A known defect in a promised path or missing required evidence blocks GO; unbounded hypothetical cases do not.
- Performance for a first release establishes a reproducible baseline with fixed workload, host, toolchain, sample count, correctness output, p50/p95, and memory. Do not demand comparison with a nonexistent prior release. Distribution checks match the stage's actual deliverables: validate package contents, licenses, fresh installation, and exact release-file checksums when artifacts exist.

| Version | Checklist |
| --- | --- |
| v0.1.0 | [`docs/releases/v0.1.0-checklist.md`](docs/releases/v0.1.0-checklist.md) |
| v0.2.0 | [`docs/releases/v0.2.0-checklist.md`](docs/releases/v0.2.0-checklist.md) |
| v0.3.0 | [`docs/releases/v0.3.0-checklist.md`](docs/releases/v0.3.0-checklist.md) |
| v0.4.0 | [`docs/releases/v0.4.0-checklist.md`](docs/releases/v0.4.0-checklist.md) |
| v0.5.0 | [`docs/releases/v0.5.0-checklist.md`](docs/releases/v0.5.0-checklist.md) |
| v0.6.0 | [`docs/releases/v0.6.0-checklist.md`](docs/releases/v0.6.0-checklist.md) |
| v0.7.0 | [`docs/releases/v0.7.0-checklist.md`](docs/releases/v0.7.0-checklist.md) |
| v0.8.0 | [`docs/releases/v0.8.0-checklist.md`](docs/releases/v0.8.0-checklist.md) |
| v0.9.0 | [`docs/releases/v0.9.0-checklist.md`](docs/releases/v0.9.0-checklist.md) |
| v1.0.0-rc | [`docs/releases/v1.0.0-rc-checklist.md`](docs/releases/v1.0.0-rc-checklist.md) |
| v1.0.0 | [`docs/releases/v1.0.0-checklist.md`](docs/releases/v1.0.0-checklist.md) |

## How to work
- Work incrementally. Do not generate the entire compiler in one pass.
- Prefer compiling, tested vertical slices over speculative scaffolding.
- Keep lexer, parser, AST, semantic analysis, and language rules independent of LLVM.
- Keep host-specific paths and assumptions out of shared crates.
- Do not add a dependency without explaining why it is needed.
- Pin or constrain toolchain dependencies deliberately and document platform requirements.
- Add unit tests for lexer/parser/semantic behavior and integration tests for language programs.
- Run the bounded lexer and parser fuzz targets when changing frontend tokenization or grammar; see [`fuzz/README.md`](fuzz/README.md).
- Run formatting, linting, and tests after changes when feasible.
- Do not claim a feature works until a test demonstrates it.
- Do not silently change syntax or semantics already marked confirmed.
- Do not change public grammar, ABI, safety rules, or licensing policy without explicit user approval. If prior delegation specifically covers the decision, record the provisional choice and limits in the design docs.
- Ashe-authored code is dual-licensed under MIT OR Apache-2.0. Keep third-party code, packages, benchmark assets, and generated materials under their own licenses and preserve required notices; see [`docs/LICENSES.md`](docs/LICENSES.md).
- If a language feature is only a proposal, do not treat it as finalized. Ask for a decision or isolate it behind an explicitly provisional implementation.
- Keep error messages useful, deterministic, and source-located.
- Avoid unnecessary unsafe Rust. Any `unsafe` code requires a clear safety explanation.
- Avoid global mutable compiler state.
- Preserve cross-platform support for macOS Apple Silicon and Fedora Linux.
- When you finish working in a dedicated worktree, remove that worktree and its build artifacts locally (such as its `target/` directory and temporary build outputs) as soon as they are no longer needed. Delete only the worktree and artifacts you created; never remove another agent's or the user's worktrees, uncommitted work, or shared caches.

## Modularization and file size
- Review Rust source files above 1,000 lines, especially compiler backends, semantic analysis, and CLI integration tests; split code by cohesive responsibility or feature so contributors can navigate it without loading unrelated implementation context.
- Aim for 200–500 lines per file where that fits the code's ownership and cohesion. Keep tightly related logic together; do not create thin forwarding modules, arbitrary line-based splits, or abstractions used only once.
- Keep structural refactors behavior-preserving and separate from language features, diagnostics changes, or other functional work. Preserve public APIs unless the task explicitly requires a change.
- After each refactoring slice, run the full relevant test suite and formatting/lint checks when feasible. Record any skipped proof and the reason.
- Make independently reviewable refactors separate atomic Conventional Commits; never add an AI or assistant co-author trailer.

## Mandatory reuse-first policy
- Before building a non-trivial component, search the existing codebase, established open-source implementations, and relevant reference language repositories.
- Prefer mature libraries when they meet Ashe's correctness, safety, portability, and maintenance needs. Reuse existing algorithms only after checking their exact source, license, compatibility, and maintenance status.
- Implement from scratch only when existing solutions cannot meet an Ashe-specific requirement. Record the reason and measurable tradeoff in [`docs/reuse-decisions.md`](docs/reuse-decisions.md); do not reinvent commodity infrastructure.
- Focus custom engineering on Ashe's semantics, safety, interoperability, and developer experience. Apply [`docs/AGENT_OPTIMIZATION.md`](docs/AGENT_OPTIMIZATION.md) for the audit and measurement process.

## Current technical direction
- Compiler implementation: Rust Edition 2024.
- Workspace: Cargo workspace.
- Backend: textual LLVM IR compiled and linked by system Clang; 22.1.8 is used on macOS and in Ubuntu 24.04 and Fedora 44 CI, while native Fedora 45 provides 23.1.6. No Rust LLVM binding is selected or required. Record exact tool versions in benchmarks and compare only matching toolchains.
- Verified development targets: macOS ARM64, Fedora 44 x86_64/aarch64 containers, and native Fedora 45 x86_64 for v0.1 closure. The native reports record Fedora 45, Clang 23.1.6, Rust/Cargo 1.100.1, and source commit `7e71afc`; see [`docs/performance.md`](docs/performance.md) and [`docs/PLATFORMS.md`](docs/PLATFORMS.md). GitHub Actions CI is Linux-only: run 49594865626 passed the Fedora 44 container checks on commit ab73a45, and fuzz run 49594864170 passed both Linux targets. No macOS runner is configured.
- CI policy (details in [`docs/PLATFORMS.md`](docs/PLATFORMS.md#continuous-integration)): Ubuntu 24.04 x86_64 runs on pull requests targeting `main` and manual dispatch. On pushes to `main`, only Fedora 44 runs (it also runs on manual dispatch), so check the `main` run after a merge. The required checks are the Ubuntu job and the `lexer`, `parser` and `package_manifest` fuzzers. Only pushes to `main` save caches; pull requests and manual runs restore them. The Ubuntu and Fedora jobs set `CARGO_INCREMENTAL=0`. A push to a feature branch without a pull request triggers nothing. No macOS runner is configured.
- Frontend crates remain independent of LLVM-specific Rust bindings and must be testable without loading LLVM.

## Language design principles
- Readable, Swift-inspired syntax.
- Static, strong typing with type inference.
- Rust-inspired ownership and borrowing.
- Composition over class inheritance.
- Native performance.
- Future Swift and Kotlin interoperability, especially iOS and Android.
- The design is incremental; do not pull future features into v0.1 without an explicit scope decision.
- Apply the durable review guidance in [`docs/agent-review-guidelines.md`](docs/agent-review-guidelines.md): ordinary integer arithmetic traps safely by default in every profile; optional binding is `if const`; approved symbolic and textual operator spellings remain equivalent; new public syntax/API names require a decision. Keep open proposals distinct from confirmed rules.
- Checked arithmetic must return `Result`; `throws`/`try` are for recoverable errors and cannot make ordinary arithmetic or array subscripting recoverable. Keep wrapping/saturating behavior explicit and never use unchecked LLVM overflow flags without proven preconditions.
- Confirmed arithmetic and array-safety rules: ordinary integer arithmetic and ordinary array subscripting trap on overflow or invalid bounds in Debug and Release, without `try`/`throws`. Checked integer operations return `Result<T, E>` with `success` and `failure`; use `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`, distinguishing division by zero from quotient overflow. Provide explicit wrapping and saturating add/subtract/multiply operations. `Array.checkedAt(index)` returns `Result<Element, BoundsError>`. Apply equivalent integer rules as other integer types are implemented. LLVM may remove checks only when it proves the preconditions; never introduce undefined or silent overflow behavior. See `docs/STATUS.md` for implementation and platform evidence.
- Confirmed function argument-label rules: preserve current unlabeled calls by defaulting `name: Type` parameters to external label `_`; support independent external/internal names and explicit `_`, with mixed labeled and unlabeled parameters. Labels are compile-time checked and erased during typed-IR lowering. Overload identity is defined by base name, arity, ordered labels, and parameter types, never return type, internal name, ownership mode, or generic constraints. Parser and semantic checking are implemented; overload resolution remains pending. In v0.3, `own` supports tested whole-binding moves and cleanup. `borrow mutable` supports whole mutable local bindings, caller-visible mutation, reborrowing, and overlapping-argument diagnostics; field/index borrow places remain rejected. `copy T` requires structural `Copyable`, with `T: Copyable` for generic parameters; arrays retain independent CoW value semantics. See [`docs/ARGUMENT_LABELS.md`](docs/ARGUMENT_LABELS.md), [`docs/MEMORY_MODEL.md`](docs/MEMORY_MODEL.md), and the active v0.3 report for evidence and limits.
- Keep ownership forms (`borrow`, `borrow mutable`, `own`, `copy`) and macOS/Fedora portability intact. Sanitizers and container runs are evidence for tested cases, not proof of complete memory safety or native-platform coverage.
- During v0.1 closure, use the finite matrix in [`docs/OWNERSHIP_AUDIT.md`](docs/OWNERSHIP_AUDIT.md); do not continue open-ended ownership probing after its acceptance conditions pass.

## Preventive engineering and language evolution

Read [`docs/ENGINEERING_GUIDELINES.md`](docs/ENGINEERING_GUIDELINES.md) before designing a feature, changing compiler architecture, ownership, concurrency, performance, tooling, or interoperability, and before closing a roadmap stage. Use only the sections and release checks relevant to the active stage. The implementation contrast and stage mapping are in [`docs/ENGINEERING_GUIDELINES_AUDIT.md`](docs/ENGINEERING_GUIDELINES_AUDIT.md). Confirmed language decisions and the active checklist remain authoritative.

- Preserve confirmed syntax, operator aliases, arithmetic and array trap behavior, checked `Result` APIs, and current ownership forms. Do not change public design without the approval required above.
- Profile before optimization. Measure relevant compile phases, memory, artifacts, runtime, and AI-token costs with reproducible workloads; never weaken safety checks without proof.
- Benchmark fixtures must carry expected-output files, and the timing harness must verify exact stdout, empty stderr, and process success before recording timings. Compare v0.1/v0.2 only with matching source fixtures, host, toolchain, build profile, and command; report Rust workspace builds, Ashe CLI latency, compiler phases, Clang/link, and native execution separately.
- Use growing fixtures for ordinary AST work and generic specialization. Record all samples, p50/p95, and a 95% bootstrap interval for median deltas when comparing versions; distinguish a repeatable regression from noise and report functional growth as context. Proposed budgets in [`docs/performance.md`](docs/performance.md) are not gates until approved.
- Interleave benchmark variants and pair measurements by round, not by each variant's arrival order. Preserve exact-output checks, fixture/source/binary hashes, and host/toolchain metadata. Use external Heaptrack or Valgrind DHAT for allocation profiles instead of permanent compiler instrumentation; do not add general type or identifier interning until a representative workload demonstrates a relevant benefit.
- Keep ownership obligations in the existing IR/backend machinery. Verify affected temporaries are dropped or transferred; keep the global allocation registry test-only. Use finite matrices, negative tests, and generated-code sanitizers. Do not insert hidden copies to silence ownership errors.
- Keep lifecycle classifications distinct: `Copyable` governs whether values may be copied; it does not mean trivial copy or no destruction. `Array<Int>`, `String`, and `Future` can require retain/release or cleanup. Reuse Ashe's owned-storage predicates and traversal scratch in lowering and LLVM emission; record the conservative rewrite marker during existing lowering and skip only the drop rewrite for functions proven to contain no managed storage. Retains, transfers, temporary cleanup verification, and semantic ownership checks must still run. Keep scratch sets local to a compilation/emitter and clear them between queries.
- Apply concurrency and thread-safety requirements when that roadmap stage starts; current non-atomic reference counts do not imply thread safety. Apply package/tooling checks only when those features enter scope. LLVM code generation does not establish ABI compatibility.
- Permanent v0.4 syntax direction: `taskgroup`/`task`, `concurrent`, `async const`; `actor` with `fn` methods and `await actor.method()` calls; `parallel for`, `parallel {}`, `parallelMap`, `parallel(workers: N)`; `await operation() within duration`; and `Channel<T>(capacity: N)` with `send`/`receive`. Infer ownership transfer from `own` parameter signatures; calls need no redundant transfer annotation. The first async/task slice is approved: async calls do not spawn, `await` suspends without blocking the thread, and `await` is valid inside `async fn` or a `taskgroup`/`concurrent` body (including a group entered from synchronous `main`). `concurrent` aliases `taskgroup`, `task` and `async const` start at declaration, a group initially returns `Void`, normal exit joins without cancellation, and early exit, external cancellation, or an unhandled error cooperatively cancels remaining children and joins. A `Future` handle is non-`Copyable`; repeated awaits copy a completed `Copyable` result, while a non-`Copyable` result transfers once. Reject unsafe borrows and shared mutable captures. Until async lifetime analysis can prove a borrow safe across suspension, async functions accept only `own` or valid `copy` parameters; this is a conservative implementation restriction, not a claim that all borrowing async APIs are inherently unsafe. `try await` follows existing `try` propagation; a `do/catch` inside the group handles the error without cancelling siblings. A child error is observed when its awaited parent resumes, or at implicit join if it was not awaited; propagation caught inside the group is handled, while an error escaping the group requests cancellation. Among failures completed before that request, choose the earliest-created child; cancellation outcomes and cleanup errors do not replace the primary error. Actors, channels, timeouts, and CPU parallelism remain later slices with semantics pending. Preserve transitive ownership/alias/CoW checks and synchronous programs' zero unnecessary concurrency-runtime cost. Use a provider-neutral scheduler; evaluate Tokio, Rayon, and libuv before custom runtime work; separate async, blocking, and CPU-parallel execution; do not make every reference count atomic; reject incompatible borrows across suspension/transfer. Follow [`docs/V0.4_RUNTIME_DESIGN.md`](docs/V0.4_RUNTIME_DESIGN.md) and its finite gates. Do not reopen earlier versions without demonstrated defects or invalidated evidence.
- Search the repository and mature upstream implementations before building non-trivial components. Review license, compatibility, platform fit, maintenance, and measured tradeoffs; record material decisions in [`docs/reuse-decisions.md`](docs/reuse-decisions.md). Keep modules cohesive; 200–500 lines is a guide, and files over 1,000 lines deserve review, not automatic splitting.
- For each change, state the requirement, expected behavior, negative cases, affected invariants, and proof. Run focused checks during development and the full applicable set at significant-block and release boundaries. Keep scope finite; do not add features to satisfy unrelated gates.
- Preserve the v0.1 GO unless a demonstrated defect in a supported path or invalidated evidence requires reopening. Do not keep a stage NO-GO for unlimited hypothetical scenarios, and do not declare GO with a known blocker or missing required evidence.
- Distinguish provisional behavior from guarantees. Never claim unsupported performance, safety, platform, or interoperability. Respect explicit authorization for commits, pushes, tags, and publication.

For recurring engineering pitfalls, update the detailed guide or linked design document rather than duplicating long rules here. These instructions remain active across context compaction and future sessions.

## Before editing
State briefly:
- What files will change.
- Which confirmed decision the change relies on.
- Any open design assumption.

## After editing
Report:
- What was implemented.
- Tests run and their results.
- Platform(s) tested.
- Known limitations and follow-up work.

## Commit practices
- When asked to commit, split independent, reviewable changes into multiple atomic commits.
- Use Conventional Commit subjects, such as `feat(parser): add tuple expressions` or `docs: clarify v0.1 scope`.
- Never add an AI or assistant co-author trailer.
