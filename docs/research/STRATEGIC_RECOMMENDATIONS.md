# Strategic recommendations for Ashe

**Research baseline:** `origin/main` `0c8ba5dc7c14e788f4c428929869b5280eea943b`, 2026-12-27. This is a proposed strategy. It does not modify the official roadmap, authorize implementation, or declare a release GO.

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

### Gate A — close current contracts and state

- Reconcile official status documents with `main` after #87, #103, #96 and the current #97/#104 state.
- Complete active CORE-2A-2 review and preserve the operator semantics in both profiles.
- Keep IO3-B2 as proposal until CORE settles the semantic contract; no public Bytes/HTTP implementation by implication.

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
