# Strategic recommendations for Ashe

**Research baseline:** `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526`, 2026-12-27. This is a proposed strategy. It does not modify the official roadmap, authorize implementation, or declare a release GO.

**Current integration note:** the initial baseline was `origin/main@5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`; main subsequently integrated AI-2 top-level references in #114 at `d012895`. Strategic conclusions below remain based on the pinned code/survey evidence and do not imply a general reference or incremental IDE service. See [`README.md`](README.md) for scope.

## Executive answer

### 1. Are we building the right language?

The intended combination—low-friction readable code, static types, memory safety without GC, native AOT performance, structured concurrency, and explicit interop—addresses a real niche. The current evidence is not yet enough to say Ashe is “easy as Ruby, expressive as Swift, near Rust performance” in practice. It is an aspiration supported by language design choices and small compiler workloads, not broad user studies or matched application results.

The best product bet is not another systems-language feature list. It is a dependable native language for tools/services and embedded libraries where APIs are approachable, costs and errors are explicit, and Rust/Swift/C interop is generated or documented rather than hand-waved. Mobile is a possible later differentiator, contingent on real Swift/Kotlin packaging and debugging. Agent productivity is a potential multiplier only if measured task success and semantic tooling beat ordinary source editing.

### 2. Are we building it correctly?

Mostly, at the architectural level: the current frontend is separated from LLVM by AST, semantics and typed IR; ownership cleanup is centralized; the executor/provider boundary is explicit; dependency reuse is preferred; performance claims are scrutinized; and stage GO is separated from release publication. Those choices lower rewrite risk.

The risks are incomplete guarantees and stale documentary truth. Ashe has only one frontend and one backend; borrowing and async lifetime analysis are partial; provider substitution has not been proven against a second provider; source provenance is span-based; full debugger fidelity and incremental analysis are absent; and roadmap/status documents have drifted behind merges and open PRs. Fixing these with tests and status reconciliation is more valuable now than adding a backend, general optimizer, or syntax.

### 3. Which design decisions are strongest?

- One semantic pipeline, independent of source representation and backend technology.
- Explicit safety and integer behavior across Debug/Release.
- `Result`/throws and traps remain distinct.
- Ownership/drop obligations are centralized and finite-tested.
- Structured taskgroups rather than unstructured default spawning.
- Executor owns Ashe task/frame lifecycle; providers deliver external readiness/results.
- `Bytes` is independent as a public type direction; internal storage remains a CORE choice.
- Conditional linkage and no consumer Cargo/rustc requirement for compiled artifacts.
- Measurements distinguish compiler stages, profiles, symbols, and historical candidates.

These are good decisions; their guarantees should remain appropriately scoped.

## Ten high-impact opportunities

| # | Opportunity | Classification | Impact | Complexity/risk | Evidence and acceptance |
|---|---|---|---|---|---|
| 1 | Finish a coherent public ownership/type subset with actionable diagnostics | ADAPT | Safety + ergonomics | High; semantic compatibility | CORE slices, negative tests, partial-init/move/drop matrix, Debug/Release sanitizers |
| 2 | Make compiler diagnostics and IDE/query workflows reliable | ADOPT | Developer time + agent accuracy | Medium | errors by task; stable codes/spans; semantic query agreement; realistic LSP/editor use |
| 3 | Reconcile documentation against actual main and protect status freshness | ADOPT | Architecture and contributor safety | Low | single source map + exact source/PR SHA; remove stale commands/PR states |
| 4 | Add contract conformance suites for runtime and IO providers | PREPARE | Safety + replaceability | Medium | deterministic fake provider plus Tokio/private provider both pass same cancellation, saturation, shutdown, ownership tests |
| 5 | Establish representative multi-module build/edit benchmark corpus | EXPERIMENT | Performance and roadmap quality | Medium | cold/warm, one-file/interface/dependency edits, exact output and cache invalidation correctness |
| 6 | Finish Bytes as an independent, value-semantic type before public HTTP | PREPARE | Interop + ecosystem | High | API contract, ownership/CoW/slicing/UTF-8 tests, no frozen layout/ABI |
| 7 | Deliver useful buffered HTTP with bounded resources before streaming | DEFER pending CORE/IO contracts | Application utility | High | statuses preserved, typed transport/TLS/timeout/cancel/capacity errors, resource accounting, TLS validation |
| 8 | Improve DWARF and verify dynamic debugging for async code | EXPERIMENT | Developer confidence | Medium/high | LLDB breakpoints/stepping/errors/cancellation on supported Debug and Release targets |
| 9 | Use property/differential tests at semantic/IR boundaries | ADAPT | Correctness and agent-generated code | Medium | generated valid/invalid programs, normalized IR, exact behavior and sanitizer checks |
| 10 | Make agent support semantic-first, then test alternate syntax | PREPARE | Productivity | High | held-out tasks show tokens + first-pass edit correctness + repair cost + comments/source map preservation |

## Five main architectural risks

1. **Scope of safety promises:** explicit ownership syntax and finite tests can be overread as complete borrow checking or thread safety.
2. **Span as dual-purpose key:** spans are source provenance and currently key Analysis facts; cross-representation and robust incremental identity will need a migration strategy, though no IDs should be added prematurely.
3. **Document/code drift:** `ROADMAP.md`, `AI_NATIVE_ROADMAP.md`, and `COMPILER_ARCHITECTURE.md` have observed stale PR and implementation statements after integrated main changed.
4. **Provider replaceability is theoretical beyond current provider:** having a C ABI and neutral contract doesn't prove lifecycle equivalence under a second implementation.
5. **One backend/toolchain path:** LLVM IR and Clang are well reused, but all production output depends on external Clang/linker conventions and current codegen semantics; a backend switch would need extensive equivalence evidence.

## Five potential competitive advantages

1. Readable, statically typed source with explicit, explainable ownership rules.
2. Predictable failure distinctions and structured cancellation that preserve resource lifetimes.
3. A small, native AOT distribution path that can use existing Rust libraries without requiring Cargo in end-user environments.
4. Semantic tooling intended to serve both human IDEs and agent workflows from one analysis.
5. A deliberately narrow language surface with measured compile/runtime behavior and provider-neutral IO contracts.

They are potential because ecosystem, diagnostics, real interop adoption and user evidence are not yet mature.

## Five under-addressed developer needs

1. An editor/debugger loop with complete enough DWARF and stable diagnostics.
2. Reproducible dependency fetching/builds, offline/cache controls, and a trustworthy package supply chain.
3. Useful error messages for ownership and async failures.
4. Fast incremental whole-project workflows, not just quick small fixture builds.
5. Real, supported deployment paths (Linux/macOS first; mobile only when cross compile, packaging and debug are demonstrated).

## Five promising optimization directions

1. Phase-specific measurement and representative incremental workload design.
2. Safe IR sharing/simplification with DWARF preserved and regression-proof normalized equivalence.
3. Selective semantic/query recomputation after correct invalidation is proven.
4. Lowering/codegen allocation or data-layout changes only after allocation/cache profiles.
5. Conditional linking and startup/binary-size measurement by actual consumer class.

The existing `LLVM/Clang` optimizer already handles many local machine-level optimizations. Ashe should focus first on duplicated codegen/IR growth and compile iteration, not create a general optimizer.

## Three priority experiments

1. **Edit-to-diagnostic and incremental trace:** a small realistic multi-module CLI/service project; baseline cold, no-op, body edit, public signature edit, dependency edit, and package-lock edit; compare clean build to any cache result. Track correctness, latency, RSS, and memory retained by cache.
2. **Debugging async code:** a finite program with multiple awaits, thrown errors, nested taskgroups, cancel/shutdown and owned cleanup. Validate line/step/stack behavior in LLDB on supported Debug and Release builds; compare current metadata and any opt-in compiler-internal metadata transformation. No DWARF disabling.
3. **Provider conformance:** use current provider and a deterministic fake against identical tests for resource admission, cancellation acknowledgement, stale notification, timeout, error priority, and shutdown. This validates a boundary without committing a second production provider.

Do not run costly performance work in hosted CI. Keep paired runs local and use CI for correctness/conformance.

## Strategic KEEP / ADOPT / ADAPT / EXPERIMENT / PREPARE / DEFER / REJECT

| Decision | Recommendation | Why / limit |
|---|---|---|
| One semantic model, multiple frontends | KEEP | Avoids split type/ownership rules; future frontend must converge before analysis |
| Rust static semantics and explicit unsafe boundaries | ADOPT | Strong safety model; keep stage-specific supported subset explicit |
| Swift API/value ergonomics | ADAPT | Apply to standard-library call sites and diagnostics, not ARC by default |
| Ruby low-ceremony readability | ADAPT | Familiar expressions and defaults; retain static errors and explicit costs |
| Blood services/provision for deterministic testing | EXPERIMENT/ADAPT | Valuable testing idea; language-level capabilities bring design cost and are not required to build provider tests |
| Blood query engine | EXPERIMENT | Study invalidation and store model; only adopt after Ashe project-scale measurements and clean-build equivalence |
| Rattle contracts/proofs | PREPARE | Specify/verifier structure for high-risk IR operations; do not adopt dependent type system wholesale |
| Cranelift backend | EXPERIMENT | Only if external Clang repeatedly dominates a real development workflow; keep no production support promise |
| MLIR | REJECT for current pipeline | One current language and one backend give no measured dialect need |
| JIT/interpreter/tiered runtime | DEFER | No demonstrated workload need; multiplies semantics/runtime paths |
| General macro system | DEFER | Build/package-based generation can answer narrower needs first; macros affect hygiene/security/debug |
| Persistent AST IDs | DEFER | AI-7 should compare snapshot-local maps first; persistence introduces reconciliation complexity |
| Broad automatic foreign imports | DEFER | ABI and ownership metadata are not universal or stable; continue bounded adapters |
| More profiles | REJECT for now | Existing Debug/Release and consumer-conditional links have actual uses; new profile requires benchmark/release need |
| Publish “near Rust performance” as current fact | REJECT | Evidence is not broad or matched enough |

## Proposed roadmap sequence (not an official change)

### Gate A — close current contracts and state (first-phase recommendation; refresh PR state before reuse)

- Reconcile official AI-Native status against current main: #114 integrated top-level references at `d012895`; keep local references, type queries, incremental analysis and AI-3 separately gated.
- Preserve integrated CORE-2A-2 behavior and review subsequent CORE work against the confirmed operator semantics in both profiles.
- Keep IO3-B2 as proposal until CORE settles public Bytes semantics; no public Bytes/HTTP implementation by implication.

**Accept when:** no stale integrated/open state claims remain; each active roadmap item links to exact main/PR SHA, and open design questions have owners/decision conditions (project owner, not agent-to-agent consensus).

### Gate B — finish core value/type semantics

- Continue generic nominal types, protocol methods and ownership work in CORE's order.
- Define Bytes semantics only after the type/ownership rules needed by storage, copies, views and task transfers are available.
- Add finite conformance tests for ownership/drops before adding public container APIs.

**Accept when:** positive/negative type tests; copy/move/borrow/drop tests cover each supported control-flow and partial-initialization class; Debug/Release agree; sanitizers cover applicable generated-code paths.

### Gate C — improve the developer loop

- Close the most valuable diagnostic and formatter/LSP slices with reusable semantic services.
- Measure a realistic package edit trace before building incremental infrastructure.
- Complete async DWARF stepping validation for documented platforms.

**Accept when:** stable source ranges and IDs/provenance are correctly mapped; formatter preserves comments/docs; clean vs incremental semantics agree; debugger scenarios have recorded dynamic evidence.

### Gate D — IO public surface

- CORE owns public `Bytes`; IO owns transport and bridge behavior.
- Start with buffer-limited GET/POST and no implicit redirects/retries; streaming is a later stage after pull/backpressure/cancel acknowledgement is validated.
- Use provider-neutral conformance tests. Retain Tokio/Reqwest only as current providers.

**Accept when:** all response/error, memory, ownership, cancellation, TLS, shutdown and link-selection tests pass on candidate provider; public docs avoid Rust provider types; no consumer needs Cargo/rustc.

### Gate E — expand platform and formal assurance only if demanded

- Add Swift/Kotlin/other platform consumers where target audience and CI/toolchain support justify them.
- Add proof/translation-validation for a bounded optimization only if a demonstrated correctness risk warrants its cost.
- Keep backend experiment separate from a user-facing language release.

## Source and evidence policy

For every future claim: pin source/commit/toolchain, distinguish official implementation from proposals and marketing claims, and retain negative results. Survey data can show use/satisfaction trends but not causal design superiority. Project benchmarks must be repeated under equivalent algorithms/flags/safety settings before quantitative comparison.

## Open strategic questions

- Which initial user profile is the product optimizing for?
- What workloads and compatibility commitments define “near Rust” without cherry-picking?
- Is the primary differentiator deployment simplicity, safer systems programming, interop, or agent productivity? Which two can be supported by near-term evidence?
- What is the sustainable platform/release support budget?

## Phase 2: consolidated decision brief

**Integrated code baseline:** `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526`. The 20 developer needs and 20 pain points are documented in [`DEVELOPER_PAIN_POINTS.md`](DEVELOPER_PAIN_POINTS.md); ranks below are technical prioritization, not survey rankings.

### Executive answers after the second evidence pass

1. **Are we building the right language?** Ashe has a plausible product space: readable statically typed AOT code, explicit memory safety and a coherent compiler/service boundary. Evidence supports correctness, performance, simple tools and deployability as attractive; it does not show broad demand for one more language or for a compact AI grammar. The opportunity is credible but unvalidated with external target users.
2. **Are we building it correctly?** The current incremental implementation strategy is sound: typed semantics before expansion, reuse LLVM, finite ownership gates, explicit cancellation. It must be paired with clearer stage-level contracts and better user-visible diagnostic/debug/tooling evidence.
3. **Is the architecture separated?** Structurally at Cargo level for lexer/parser/AST/semantics/IR/backend; not substitutable in several places. The AST and `Span` are part of analyzer/lowering interfaces, the executor is generated code, and only one IO provider/backend exists. `SUBSTITUTABLE_COMPONENTS.md` correctly states that no component should be called replaceable before conformance evidence.
4. **Which decisions are strong?** One semantic authority; ownership and trap semantics not weakened for speed; optional provider dependencies; LLVM behind typed IR; explicit separation between provider notifications and executor semantics; exact-output/Debug/Release validation.
5. **Which decisions could become problems?** Span-keyed analysis, direct AST traversal into semantics and lowering, stale architecture snapshots, incomplete debug metadata, no representative multi-module edit trace, and calling a dependency boundary “substitutable” before a second implementation passes.
6. **What should change now?** Research/document and test seams only: source-provenance vs semantic identity; phase metrics and workloads; compiler/IR invariants; current docs/code state synchronization. Do not change public semantics.
7. **What can wait?** JIT, MLIR, macros, persistent node IDs, alternate backends, general interning/arenas, remote registry and public streaming. None is permanently rejected; none has a current workload that justifies its cost.
8. **What do Blood and Rattle add?** Blood supplies concrete examples of invalidation stores, deterministic host-service injection and replayable generative tests, with pre-alpha safety caveats. Rattle supplies a useful assurance ladder for IR invariants and bounded transformation validation, while its dependent types/proof backend would fundamentally expand Ashe's TCB and user workflow.
9. **What is the largest product risk?** Not missing exotic compiler features: it is failing to deliver fast, diagnosable, well-documented, installable native projects with credible safety and interop evidence.
10. **Long-term architecture?** A single semantic input and analysis authority; representation-specific parsers/source maps; shared typed IR and explicit ownership; validated transformations; backend candidates behind tested contracts only when a second real backend exists; runtime executor and provider contracts kept separate and validated against implementations.

### Ten most promising differentiators

| Rank | Opportunity | Evidence and fit | Classification / gate |
|---:|---|---|---|
| 1 | Ownership safety with diagnostics that explain cause and repair | Rust evidence supports correctness value and shows borrow UX friction; Ashe already has a bounded ownership base. | ADAPT; CORE finite matrix and repair-task study. |
| 2 | Native performance with phase-separated evidence | Rust/Go surveys value performance; Ashe already targets LLVM/Clang and has reproducible benchmark tooling. | KEEP; do not advertise unmeasured superiority. |
| 3 | Quick, predictable developer feedback | Rust compiler survey names edit, IDE/type-check and CI bottlenecks. | PREPARE; build an Ashe edit workload before AI-7 or a second backend. |
| 4 | Small coherent toolchain and native deployment | Go survey values integrated tools and ease of deployment. | ADAPT; finish commands, packages and consumer packaging before breadth. |
| 5 | Readability without runtime dynamism | Ruby and Swift inspire syntax ergonomics; no evidence says Ashe needs dynamic mode/GC. | KEEP; validate with source tasks and diagnostics. |
| 6 | Interop that preserves explicit ownership | Rust survey reports interop need; Ashe has bounded C/Rust/Swift bridges. | ADAPT; concentrate on tested explicit ABI surfaces and real consumers. |
| 7 | Shared semantics that serve humans and agents | SO 2025 reports agent productivity alongside near-correct-output/debugging frustration. | PREPARE; semantic queries, context, source maps and structured edits before second syntax. |
| 8 | Provider-neutral structured concurrency | Ashe already makes taskgroup/error/cancellation behavior explicit; actual IO provider replacement is not proven. | KEEP/PREPARE; conformance tests before more providers or public APIs. |
| 9 | Good Debug behavior for ownership and async | Rust debugging survey records async state-machine and stack-trace pain. | EXPERIMENT; validate LLDB on actual programs and platforms. |
| 10 | Verifiable implementation contracts without mandatory proofs | Rattle illustrates the leverage and limits of formally specified IR. | ADAPT; invariant tables and translation validation, not dependent types. |

### Five principal architectural weaknesses

1. **Provenance and identity are conflated in Analysis.** Multiple maps use `Span` as keys. A new representation or incremental edit needs node correspondence and per-representation source maps; raw offsets cannot identify semantic facts across snapshots.
2. **Parser and semantic input contracts are syntax-shaped.** `ashe-parser` constructs AST directly; semantics and `move_analysis` traverse AST. This is viable today but means alternate frontends are not plug-in substitutes yet.
3. **Lowering is directly tied to AST and Analysis layout.** `ashe-ir::lower(program, analysis)` traverses AST and span-keyed facts, so source identity/analysis refactors have a broad fan-out.
4. **Runtime/provider substitution is less modular than the docs can imply.** Executor/queue/frame logic is partly generated and current Tokio/Reqwest lives in one provider path; no second conforming provider or executor proves the seam.
5. **Documentation and code state can drift.** Main has stale #87 status and a historical `ashe-runtime` workspace description. That weakens planning and review more than it changes runtime behavior.

### Five principal architectural strengths

1. **One semantic pipeline and no compiler fork.** `ashe-query` reuses `ashe-semantics`; future syntax can converge before the same analyzer/IR.
2. **Crate direction excludes LLVM from frontend and semantics.** Cargo metadata confirms `ashe-codegen-llvm` depends on `ashe-ir`, while lexer/parser/AST/semantics have no LLVM-specific Rust dependency.
3. **Typed IR is a practical backend seam.** It is a good structure for validators and a later backend candidate without making LLVM the language model.
4. **Ownership and runtime invariants are explicit.** Memory and executor documents separate semantic rules, generated executor and provider notification responsibilities.
5. **The project favors measured bounded work.** Existing specialization indexing, source-location and async cleanup investigations show that actual workload profiles can reveal targeted improvements; this is stronger than speculative broad optimization.

### Ten optimization opportunities with highest expected return

1. Phase-separated representative edit/build workload and exact output (compiler latency; high value, low implementation risk).
2. Sound incremental frontend/query reuse after workload and invalidation design (latency/diagnostics; high possible value, high correctness cost; AI-7).
3. Control async IR expansion and Clang cost for demonstrated high-fanout paths (compile time/IR size; medium-high and workload-specific; existing IO async evidence).
4. Improve Debug/DWARF stepping for variables/coroutines (productivity; uncertain cost; existing runtime evidence).
5. Preserve measured generic specialization indexes (compiler time; proven for specific 1,024 case; no broad interning claim).
6. Reuse analysis results across semantic queries with snapshot-safe invalidation (agent/IDE latency; high uncertainty; AI-2/AI-7).
7. Profile compiler heap allocations and peak RSS before arena/compact-tree changes (compiler memory; uncertain; external profiler needed).
8. Measure executable, dependency archive and debug-symbol sizes for actual consumers (binary/deployment; medium potential; no generic link rewrite).
9. Improve selective provider/runtime linking only where consumer measurements show footprint (binary/link; medium uncertainty; IO3/package gates).
10. Measure agent context and structured-edit success/correction rather than tokens alone (token/productivity; possible differentiation; AI-3/5/6).

No current evidence supports a general Ashe optimizer, guaranteed zero-copy, JIT, MLIR, SIMD surface, PGO or always-on LTO. LLVM already supplies standard low-level passes; Ashe-specific transforms must exploit a language invariant and prove they preserve it.

### Five developer needs least well served by the current roadmap implementation

1. Fast and predictable small-edit diagnostics on multi-module projects.
2. Causal ownership errors with an actionable minimal repair path.
3. Useful async/coroutine source debugging across supported platforms.
4. A dependable ecosystem path from first package to distributable consumer without arbitrary native setup.
5. Agent output that a human can understand, verify and repair without silent semantic mismatch.

These are gaps in evidence and user-facing completeness, not missing language features all requiring new roadmap phases.

### Three priority research/experiment tracks

1. **Build-loop trace:** select a representative Ashe multi-module sample, record real edit classes, phase timings, p50/p95/RSS, Clang/link and correctness; no CI campaign. This informs AI-7, Cranelift/JIT and optimization decisions.
2. **Ownership diagnostics tasks:** construct a fixed set of supported and rejected moves/borrows/captures; measure whether users/agents identify the cause and produce a safe repair. Keep static safety and semantics fixed.
3. **Conformance seam inventory:** turn current frontend, IR, executor and provider contracts into test manifests over existing implementations, including negative/cancellation/resource cases. This can show which boundary has a feasible second implementation without building one now.

### Proposed research roadmap (does not alter official schedule)

| Order | Research gate | Deliverable | Dependency / exit condition |
|---:|---|---|---|
| 0 | Reconcile source-of-truth drift | Proposed exact doc corrections in gap analysis | Check exact main/code/PR SHA before each official-doc update. |
| 1 | Representative developer workload | Build/edit/diagnostic task corpus and reproducible host/toolchain record | At least small and multi-module project; measured output/errors and phase cost. |
| 2 | Ownership and async experience | Diagnostic repair study plus Debug/LLDB behavior record | No safety rule changes; all supported and negative cases have expected results. |
| 3 | Current seam conformance | Positive/negative contract suites for IR, frontend handoff and provider behavior | Tests target invariants and current implementation; no abstraction added just to host tests. |
| 4 | Incremental feasibility | AI-7 proof-of-concept design and invalidation oracle | Only if workload shows repeated analysis dominates; exact clean-run equivalence. |
| 5 | Alternate representation evidence | AI-5 held-out agent task design; candidate only after AI-4 source maps | Measurable precision, repair effort and token use; same semantics and no final grammar decision from research alone. |
| 6 | Backend comparison | Cranelift/JIT/MLIR research only if phase profile identifies a backend ceiling | Candidate reuses shared IR conformance and demonstrates benefit worth its maintenance. |

### Decision matrix

| Decision | Recommendation | Why / boundary |
|---|---|---|
| One semantic language / shared ownership and type rules | KEEP | Essential identity and already codified in architecture docs. |
| Textual LLVM/Clang AOT today | KEEP | Current route works and is measured; no stable ABI inferred. |
| Better source provenance and snapshot contracts | PREPARE | Needed for diagnostics, alternate syntax and edits; does not require ID selection. |
| Semantic query and provider conformance tests | ADOPT | Tests strengthen current seams without production abstraction. |
| User-facing first-party toolchain/docs | ADAPT | Strong Go survey signals; prioritize cohesive build/test/package/format steps. |
| Alternate syntax | EXPERIMENT | AI-5 held-out tasks after AI-4; no grammar/source authority commitment. |
| Incremental analysis | EXPERIMENT | AI-7 after real edit trace and correctness oracle. |
| Compact AST/interner/arena | DEFER | Need allocation/cache profile, not generic intuition. |
| JIT / Cranelift | DEFER | Need repeated Clang dominance in edit-to-executable measurements. |
| MLIR | DEFER | No multiple domain dialect consumer. Not permanently rejected. |
| Macros | DEFER | External tool/package generation remains simpler until a concrete gap exists. |
| Persistent node IDs | DEFER | Snapshot provenance and ambiguity tests first. IDs are not current semantic contract. |
| Dependent types / required proof assistant | REJECT for current product scope | No target-user benefit evidence; would reshape language/TCB. Revisit only for a defined high-assurance market. |
| Weaken ownership or bounds checks for speed | REJECT | Conflicts with safety and no proof-based measured benefit. |

## Phase 3: combined position

This section joins both investigations. Evidence, diagrams, and scripts are in [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md). It does not change the official roadmap.

**Is Ashe the right language?** Plausibly. The strongest distinct position is memory safety without lifetimes or a garbage collector, by keeping borrows call-scoped. User demand is still unproven.

**Is it being built well?** Yes in structure. Both investigations agree on one semantic authority, a typed IR, and no rewrite. The gaps are in ordinary behavior: build scaling, silent failures, and text handling.

### Priorities

| # | Action | Position |
|---:|---|---|
| 1 | Share synchronous error cleanup | ADOPT |
| 2 | Report traps and flush output | ADOPT |
| 3 | Decide unary minus and error conversion | OWNER DECISION |
| 4 | Parser depth limit and recovery | ADOPT |
| 5 | Tagged-union enums | ADOPT |
| 6 | Direct string building and output | ADOPT |
| 7 | Nested places (CORE-10a) | KEEP |
| 8 | Non-copyable type with destructor | PREPARE |
| 9 | Choose tree or control-flow IR | DECIDE before closures |
| 10 | Realistic edit trace, provider tests, ownership-error study | KEEP from Phase 2 |

### Where this differs from earlier phases

- Phase 2 said not to change public semantics now. Unary minus and error conversion are exceptions worth deciding, because existing code raises their cost.
- Phase 2 ranked incremental work near the top. Measurements put Clang and linking first.
- An earlier table says "REJECT" for MLIR and a later one says "DEFER". DEFER is the combined position.
- Phase 1 described ownership cleanup as centralized. It is shared between IR lowering and the LLVM backend.

Remaining disagreements, with the experiment that would settle each, are in section 12 of the review.

## Phase 4: final consolidated decisions

This is the closing position of both investigations. It replaces earlier rankings in this file where they differ; those stay as history. Evidence: sections 15–18 of [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md). Roadmap mapping: Phase 4 of [`ROADMAP_GAP_ANALYSIS.md`](ROADMAP_GAP_ANALYSIS.md).

**Origin:** *both* means confirmed by the two investigations. *Second* means found by the second. *First* means found by the first and not contradicted.

### Ten most important architectural decisions

| # | Decision | Label | Origin |
|---:|---|---|---|
| 1 | One semantic authority; every tool and syntax uses it | KEEP | Both |
| 2 | Typed tree IR, extended with a shared cleanup tree | IMPROVE | Second |
| 3 | IR states every ownership action; the backend only translates | ADAPT | Second |
| 4 | Decide on a control-flow IR before closures and `defer` | EXPERIMENT | Second |
| 5 | Borrows last only for a call, as a permanent rule | KEEP | Second |
| 6 | Ahead-of-time LLVM through Clang | KEEP | Both |
| 7 | Internal layouts are never a public contract | KEEP | Both |
| 8 | Errors travel as typed values, not text | ADOPT | Second |
| 9 | Snapshot-local node IDs at the first generated node or second frontend | PREPARE | Both; timing differs |
| 10 | Provider-neutral names and contract tests, without a plug-in interface | PREPARE | Both |

### Ten priority technical problems

| # | Problem | Label | Evidence |
|---:|---|---|---|
| 1 | Quadratic cleanup on `try`, `throw`, and `return` | ADOPT the fix | 400 exits: 17–22 s |
| 2 | Traps give no reason or location and lose output | ADOPT | Ran here; report cost under 1% |
| 3 | No checker for ownership in the IR | ADOPT | Checks run only inside the backend |
| 4 | Parser overflows on deep input and stops at one error | IMPROVE | 20,000 parentheses |
| 5 | Resources can be copied or left open | PREPARE | Closed the same descriptor twice |
| 6 | Errors lose their type between layers | ADAPT | Text pointer in the calling convention |
| 7 | Enum storage is the sum of its cases | IMPROVE | 64 cases: 1,067 MB against 20 MB |
| 8 | Text accumulation is quadratic | ADOPT an append operation | 200,000 steps: 1.7 s |
| 9 | Unary minus traps on representable results | ADOPT tighter binding | 13 of 65,536 8-bit pairs |
| 10 | No growth or random equivalence tests | ADOPT | Problem 1 went unnoticed |

### Ten optimization opportunities

| # | Opportunity | Label | Measured potential |
|---:|---|---|---|
| 1 | Share cleanup | ADOPT | 16.8 s to 0.46 s at 400 calls |
| 2 | Store cleanup once in the IR | ADOPT | Removes the remaining `check` growth |
| 3 | Fill strings directly, without a stream | ADOPT | About 330 to 50–100 ms per million |
| 4 | Write output in one call | ADOPT | About 1,160 to 114 ms per million lines |
| 5 | Tagged-union enums | IMPROVE | 4 to 50 times less memory |
| 6 | Prebuilt async runtime object | ADOPT | Avoids compiling C on each async build; time not measured |
| 7 | Cache constant folding per node | IMPROVE | 3,000 chained additions: 154 ms |
| 8 | Null-pointer niche for `String?` and `Array?` | EXPERIMENT | 16 to 8 bytes |
| 9 | Skip `dsymutil` when not needed | EXPERIMENT | About 0.03 s per build |
| 10 | Incremental analysis | DEFER | Analysis is about 45 ms per 1,500 functions |

### Ten differentiation opportunities

Potential only. None has been tested with users.

| # | Opportunity | Label | What would prove it |
|---:|---|---|---|
| 1 | Memory safety without lifetimes or a collector | KEEP | Task study against Rust |
| 2 | Same arithmetic and bounds safety in every build | KEEP | Already true; Rust and Zig change by profile |
| 3 | Traps that explain themselves in release builds | ADOPT | Time to find a fault. Swift `-O` prints nothing |
| 4 | Errors that compose and stay exhaustive | ADAPT | Port a three-layer program |
| 5 | Resources that close themselves, with simple rules | PREPARE | Same file and socket tasks as Rust and Swift |
| 6 | Ownership errors that show both places | ADOPT | Repair success for people and agents |
| 7 | One set of facts for editors, agents, and the compiler | PREPARE | A second consumer of `ashe-query` |
| 8 | Predictable build time, tested for growth | ADOPT | Growth tests. Swift is also quadratic on this case |
| 9 | Provider-neutral structured concurrency | PREPARE | A second provider passing the same tests |
| 10 | Bindings that keep ownership explicit | ADAPT | One real Rust and one real Swift consumer |

### Strengths and weaknesses

| Strengths | Weaknesses |
|---|---|
| Clear crate direction; no LLVM in the frontend | IR repeats cleanup at each exit |
| All language ownership rules in one crate | Ownership lowering split between two crates |
| Loops and calls as fast as Rust in five programs | Text and output rely on C stdio |
| Same safety in every profile | Failures are silent |
| Bounded stages with evidence | Tests check shape more than growth |
| Measured, small standard dependencies | One backend and one provider, so substitution is unproven |

### Recommendations and the roadmap

| Already there | Label |
|---|---|
| Nested mutation (CORE-10a), then collections | KEEP |
| Typed `catch` (CORE-6) | IMPROVE: carry a typed value |
| `defer` (CORE-12) | KEEP, after shared cleanup |
| `deinit` ("Later") | IMPROVE: move earlier, for non-copyable structs only |
| Enum storage (open question) | IMPROVE: give it a date |
| Semantic queries, lossless syntax, formatter | KEEP |
| Incremental queries (AI-7), agent syntax (AI-5) | DEFER until their gates have evidence |

| Not there | Label |
|---|---|
| Shared cleanup and explicit ownership in the IR | ADOPT |
| Trap reports as a scheduled item | ADOPT |
| Unary minus decision | ADOPT |
| Error conversion in `try` | ADAPT |
| Non-copyable types | PREPARE |
| Direct string building, text append, block output | ADOPT |
| Parser depth limit | ADOPT |
| Growth and random differential tests | ADOPT |
| Related locations in diagnostics | ADOPT |

| Do not do | Label |
|---|---|
| Cranelift, JIT, MLIR, link-time or profile-guided optimization, interning | DEFER |
| Dependent types, required proofs, implicit isolation rules, dynamic typing | REJECT |
| Copy Swift's cleanup emission | REJECT |
| Weaken checks for speed | REJECT |

### Differences that remain between the investigations

| Question | First | Second | Settled by |
|---|---|---|---|
| Is incremental analysis a leading opportunity? | Yes, after a workload exists | No | Edit trace on over 20,000 lines; build it above 30% of the loop |
| Should public semantics change now? | No | Three cases only: unary minus, errors, resources | The owner |
| When to replace span keys? | Compare in AI-7 | At the first generated node | The CORE-3 design |
| Study effects in signatures? | Experiment | Avoid | One deterministic I/O test with a service parameter |

### Decisions that need the owner

1. Bind unary minus tighter than `*`, before `%` is added?
2. Print trap reports in both profiles, and treat the format as unstable?
3. Widen CORE-6 to a typed error value? Allow a marked case for `try` later?
4. Design non-copyable structs with `deinit` now, separate from reference types, and require them before public streaming?
5. Is `Client` a non-copyable owner or a shared handle?
6. Add in-place text append as a built-in, or wait for methods?
7. Fix enum storage before any exported enum?
8. Accept related locations as an addition to the diagnostics schema?

### Experiments before deciding

| # | Experiment | Decides |
|---:|---|---|
| 1 | Cleanup tree in the IR, covering return, loops, tasks, and temporaries | Tree or control-flow IR |
| 2 | IR ownership checker over the existing tests | Whether the backend can stop tracking temporaries |
| 3 | Shared enum payload, with sizes, speed, and sanitizers | Enum layout |
| 4 | Trap report on Linux and with two threads | Flushing policy |
| 5 | A three-layer program with each error form | Error conversion |
| 6 | File and socket wrappers with non-copyable structs, including cancellation | Resource stage 1 |
| 7 | Repair tasks with and without related locations | Diagnostics schema |
| 8 | Edit trace on a large project | Incremental work and backends |
| 9 | Repeat sections 15.1–15.3 on Linux | Whether the conclusions are portable |
