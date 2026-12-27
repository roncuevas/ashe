# Architecture comparative audit

**Ashe snapshot:** `1b88ca44c62417b3aee0ef969d46e9658fd84526`, 2026-12-27. This is an audit, not a refactor proposal or component-substitutability claim.

**Integration note:** the detailed code audit is pinned to `1bd8b21393bde5621a15779b0ab7352fcee4a2fd`; the first research integration baseline was `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`. Main subsequently integrated PR #114 at `d012895`, adding top-level `ashe references` through the existing resolver/query/CLI layers. This makes that narrow query available; it does not establish local-node identity, incremental analysis, source-representation substitution, or persistent IDs. The detailed audit remains a dated snapshot; current integration updates are summarized in [`README.md`](README.md).

## Executive summary

Ashe's current dependency direction is sound for an early compiler: source-facing crates do not depend on LLVM; typed IR separates semantic checking from text emission; Clang is a process boundary; and IO bridge code is separate from the Ashe executor contract. The main architectural weakness is that several boundaries are documented more strongly than they are demonstrated. In particular, one source parser is implemented; `Span` couples facts and provenance in Analysis; the current backend has a single production route; runtime/IO replacement has no second conforming provider; and the CLI still owns substantial orchestration and platform behavior.

The appropriate response is not a rewrite or an interface-everywhere refactor. Keep the current vertical pipeline. Stabilize the semantic and ownership contracts, add conformance tests at existing seams, and extract an abstraction only when a second real implementation or a measured performance/testability need exercises it.

## Current architecture reconstructed from code

```text
Package / source files
  ├─ ashe-package: manifest parsing + dependency graph
  ├─ ashe-loader: filesystem loading and module source collection
  └─ ashe-modules: module identity, imports, visibility, rebasing
         │
         ▼
ashe-lexer ──> ashe-parser ──> ashe-ast::Program
                                      │
                                      ▼
                         ashe-semantics::analyze
                    types, scopes, moves, supported borrows,
                    errors, conversions, task captures/effects
                                      │
                                      ▼
                               ashe-ir::lower
                                      │
                                      ▼
                  ashe-codegen-llvm (textual LLVM + DWARF)
                                      │
                  ashe-cli invokes Clang / system linker
```

This is the current human syntax path. There is no lossless CST, alternate parser, or canonical syntax-neutral node identity. `ashe-query` consumes loaded/parsed/analyzed package information for top-level symbol and reference queries. `ashe symbols` is a semantic query and does not define a syntax. Generated bridge files are accepted through CLI discovery and package resolution; generated declarations are not behavior bodies.

### Layer audit

| Responsibility | Implemented owner | Coupling/evidence | Status |
|---|---|---|---|
| Source loading | `ashe-loader`, CLI | UTF-8 source and package/module roots; one human parser path | implemented, alternative dispatch absent |
| Lexing | `ashe-lexer` | Token enum describes present human spellings; byte spans; comments/trivia skipped | implemented, not lossless |
| Parsing/CST | `ashe-parser` | Direct parse to AST; parser and lexer separate crates; no CST | implemented parser only |
| AST/source locations | `ashe-ast` | declarations, types, expressions, statements, patterns, ownership syntax; source Span on nodes | implemented; Span is not semantic identity |
| Resolution | `ashe-modules`, semantic analyzer | module graph and visibility; semantic name/scope resolution follows AST | implemented for supported language subset |
| Types and ownership | `ashe-semantics` | one analyzer; move facts and supported borrow checks; no general field/region borrow checker | partial by design |
| Typed IR and drop | `ashe-ir` | lower consumes AST and Analysis; ownership/drop checks centralized across the implemented path | implemented subset; one current IR |
| Optimization/codegen | `ashe-codegen-llvm` | writes textual LLVM; Clang optimizes, generates objects and links | implemented backend route only |
| Runtime and IO | generated C support plus CLI private bridge | executor owns Ashe task/frame/scheduling; Tokio/Reqwest are provider-side implementation | contracts documented; substitute providers unproven |
| Standard library/package | `ashe-loader` bundled source modules, `ashe-package` | local packages and lock graph; no registry | finite functionality implemented |
| Tooling | CLI, diagnostics, query crate, benchmark scripts | check/build/run/test and `symbols`; LSP, formatter and broad incremental service absent | partial |

### Dependency direction

The Cargo manifests support the intended low-level separation: `ashe-codegen-llvm` depends on `ashe-ir`; `ashe-ir` depends on AST/semantics; lexer/parser have no LLVM dependencies. `ashe-query` is a workspace crate. `ashe-cli` composes all major components and has optional Reqwest dependency for HTTP integration plus a nested private bridge template. This is a useful coarse boundary. It does not by itself prove that compiler semantics can be replaced or that a different backend/provider can satisfy contracts.

## Gaps between architecture documents and code

`COMPILER_ARCHITECTURE.md` includes historical statements that are now stale (for example the old list of CLI commands and runtime crate). `ROADMAP.md`, `STATUS.md`, and post-merge PR reports contain newer information. The exact crate list and CLI are implemented in the repository root workspace; avoid copying stale diagrams as current-state truth.

The stale-doc issue is substantive because reviewers may plan against non-existent crates or mark existing functionality as future. A small docs reconciliation is warranted separately; this research branch does not edit the official architecture or roadmap document.

## Comparison with mature compiler architectures

| Project | Useful design | What Ashe can take | What not to copy automatically |
|---|---|---|---|
| rustc | HIR/MIR stages, query-driven compilation, rich diagnostics, codegen backends | explicit phase ownership, stable semantic facts and dependency-aware invalidation after workload evidence | full query engine before incremental workload; Rust's complexity/compatibility burden |
| Swift compiler/SIL | layered AST/SIL/IR, generic specialization, ownership-aware SIL work | clear semantic vs lowering vs optimization boundaries; ownership transforms expressed in IR | extra IRs and pass interfaces without measured need |
| Clang/LLVM | textual/bitcode IR tooling, mature optimization and backend reuse | retain LLVM as implementation backend; validate IR and use Clang tools | treating LLVM IR as Ashe's semantic contract or stable ABI |
| GCC | frontends and shared middle-end/backends; extensive target machinery | keep frontend language semantics separate from target emission | its size and historical implementation complexity |
| Zig | explicit compiler pipeline and data-oriented implementation, self-hosting goal | profiling before abstraction and explicit target behavior | self-hosting as a goal in itself; adopting unfinished internal APIs |
| Go | compact compiler/runtime with integrated standard toolchain | coherent developer commands, reproducible standard workflow | a language runtime/GC/scheduler model incompatible with Ashe without new design |
| Kotlin K2 | FIR as a shared semantic representation across frontends/tooling, phased analysis | semantic API contracts that multiple tools can share | a new persistent FIR layer if canonical AST and existing Analysis can serve the current need |
| Roslyn | syntax trees, semantic models, incremental generators and tooling APIs | preserve syntax/trivia for IDE use when formatter/refactor enters scope | carrying a lossless tree at all times before there is a consumer |
| Cranelift | fast code generation and embeddable APIs | possible future development backend experiment if Clang dominates iteration time | second backend support costs, ABI/optimization divergence, no evidence currently |
| MLIR | extensible dialects and progressive lowering | consider only if Ashe needs multiple meaningful domain/target IRs | generic dialect framework and dependencies for one current pipeline |

The closest architectural point is not “choose more layers.” It is to maintain one semantic authority and define information-preserving, testable transitions between the current layers.

## Recommended long-term shape

```text
source snapshot + representation selector
     ├─ human lexer/parser ─┐
     └─ future frontend ────┴─> shared language AST / normalized semantic input
                                  │
                           resolution + type/ownership analysis (one authority)
                                  │
                         typed IR + explicit source provenance
                                  │
                    measured optimization and lowering stages
                         ├─ existing LLVM/Clang route
                         └─ optional backend only after evidence
                                  │
                          runtime/external contracts
                     executor | scheduler | bridge | provider
```

The diagram is aspirational. Do not introduce a new canonical IR, persistent IDs, query database, backend trait, or provider vtable until a concrete second consumer validates the boundary. At the syntax boundary, semantic equivalence and textual round-trip are different guarantees. A future alternate representation should converge before semantic analysis, with source provenance retained for diagnostics and debugging. Current `Span` can remain snapshot-local while no real second frontend requires cross-representation correspondence.

## Testing architecture boundaries

Prefer conformance tests over claims of substitutability:

- Frontend: same language fixtures => equivalent type/ownership diagnostics and normalized IR, with separate source maps.
- Semantics/IR: positive and negative ownership cases; move/drop exactly once; partial initialization and error/cancel exits.
- Backend: equivalent observable results and traps, debug/release, LLVM verifier and applicable sanitizers.
- Runtime: deterministic scheduler/fake time tests, taskgroup join/cancel/error priority and stale-wakeup cases.
- IO provider: shared provider-neutral operation contract, fake deterministic provider, cancellation acknowledgement before resource release, saturation and shutdown.
- CLI/distribution: feature/link selection assertions for sync, async, timer and HTTP programs; clean consumer install without Cargo/rustc.

Keep the tests in the owning component where possible and add end-to-end tests only for cross-layer obligations. Lines covered are a secondary signal; test the invariants and negative conditions that could break users.

## Recommendation and open questions

**KEEP** existing layers and semantic authority. **PREPARE** only conformance specifications, source provenance, IR validation, and narrow test seams. **EXPERIMENT** with a fast backend or incremental engine only after the existing profiling demonstrates a bottleneck and the experiment reuses the current semantics.

Open: whether analysis results should use snapshot-local node handles rather than `Span`; what abstraction should own frontend dispatch; whether Clang subprocess is the right long-term backend boundary; and what evidence is required to call any runtime/provider substitutable.

## Sources

- Ashe: [`COMPILER_ARCHITECTURE.md`](../COMPILER_ARCHITECTURE.md), [`SUBSTITUTABLE_COMPONENTS.md`](../SUBSTITUTABLE_COMPONENTS.md), [`EXECUTOR_AND_MEMORY_CONTRACTS.md`](../EXECUTOR_AND_MEMORY_CONTRACTS.md), root `Cargo.toml` and `crates/*/Cargo.toml` at `1b88ca4`.
- rustc development guide: <https://rustc-dev-guide.rust-lang.org/>.
- Swift compiler/SIL: <https://github.com/swiftlang/swift/tree/main/docs/SIL> and <https://github.com/swiftlang/swift/blob/main/docs/SIL/SIL.md>.
- LLVM Language Reference: <https://llvm.org/docs/LangRef.html>; Clang command guide: <https://clang.llvm.org/docs/CommandGuide/clang.html>.
- GCC internals: <https://gcc.gnu.org/onlinedocs/gccint/>.
- Zig language reference: <https://ziglang.org/documentation/master/>.
- Kotlin compiler and FIR: <https://github.com/JetBrains/kotlin/blob/master/docs/fir/fir-basics.md> (replaces a link that returned 404 on 2026-12-27).
- Roslyn compiler platform: <https://github.com/dotnet/roslyn/blob/main/docs/wiki/Roslyn-Overview.md>.
- Cranelift: <https://github.com/bytecodealliance/wasmtime/tree/main/cranelift>.
- MLIR: <https://mlir.llvm.org/docs/>.

## Phase 2: boundaries tested against the integrated implementation

**Code reference inspected:** `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526` (2026-12-27), with a later recheck at `1bd8b21393bde5621a15779b0ab7352fcee4a2fd`. The compiler crate graph was unchanged through integration baseline `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`; no alternative implementation was built. Cargo edges below were read from `cargo metadata --no-deps`; code edges from the cited public functions/types and inspected `crates/` sources.

### Boundary status

The labels answer two different questions: whether code is separated today, and whether an implementation can be replaced without changing a neighbor. A crate boundary alone is not proof of substitutability.

| Boundary | Classification | Current evidence | What substitution would require today |
|---|---|---|---|
| Source text -> lexer | **Separated structurally, but not demonstrated** | `ashe-lexer` has no local crate dependency; `Token`, `TokenKind`, `Span` are its public transport. It is fuzzed. | Another lexer must emit precisely compatible tokens/spans and lexical errors. No common lexer conformance suite exists. Significant lexical invariants: UTF-8 offsets, escapes, comments and error recovery. |
| Lexer -> parser | **Partially coupled** | `ashe-parser` depends directly on `ashe-lexer` and pattern-matches its human-syntax `TokenKind`. Parser and lexer are different crates, but their token vocabulary is the human grammar. | An alternate tokenizer can adapt to the existing token enum only by implementing that enum's vocabulary. A truly different syntax needs an independent lexer/parser front, then a shared downstream input contract. |
| Parser -> AST/CST | **Strongly coupled** | `ashe-parser` constructs `ashe_ast::Program` directly. There is no CST; comments/trivia and original spellings are discarded. | A second parser can construct the same AST, but cannot preserve its own lossless syntax via current AST. Formatter/source maps require an additional representation-specific layer. |
| AST -> semantic analysis | **Partially coupled (high semantic impact)** | `ashe-semantics` depends on `ashe-ast`; `Analyzer` holds `&Program` and source text. `Analysis` records type/ownership/call facts under `Span`. | A second AST producer must preserve all required AST shapes and non-overlapping spans expected by analysis. There is no syntax-neutral semantic input contract. Replacing AST requires semantic traversal changes. |
| Name resolution and type/ownership | **Strongly coupled to current AST representation** | Resolution/type checking traverses AST directly; `move_analysis` also takes AST and spans. `ashe-modules` supplies parsed programs. The rules are centralized in one semantic crate; no second semantic engine exists. | Reusing one semantic engine is feasible only after a second frontend creates the current canonical AST or a reviewed normalized input. It is not feasible by swapping parser tokens alone. |
| Analysis -> lowering | **Strongly coupled / direct internal API** | `ashe-ir` depends on `ashe-ast` and `ashe-semantics` (`ashe-parser` is a test-only dependency; corrected in Phase 3); `lower(&AstProgram, &Analysis)` traverses AST and looks up span-keyed facts. | A changed AST identity or source representation affects both `Analysis` keys and lowering. A backend-only change does not address this seam. |
| Typed IR -> LLVM backend | **Separated structurally, but not demonstrated** | `ashe-codegen-llvm` depends on `ashe-ir` only and `emit(&Program)` consumes IR; output is textual LLVM. No alternate production backend implements the same contract. | A backend could consume current IR without changing semantic analysis, but needs a finite IR verifier/conformance suite for observable outputs, traps, errors, ownership/drop and debug locations. IR is internal and includes source spans/ABI tags. |
| Backend -> native toolchain/linker | **Partially coupled** | CLI invokes the system `clang` process, with flags/platform/link selection in CLI command code. No single toolchain contract or second linker integration is demonstrated. | Replacing Clang means adapting command/flags, LLVM version behavior, object/link options, diagnostics, and platform conditions. Keep textual LLVM as an internal protocol; no stable object ABI follows. |
| Compiler -> runtime/executor | **Strongly coupled in generated code** | Task/future frame state machine and ready queue behavior are emitted by codegen and internal C runtime support. `EXECUTOR_AND_MEMORY_CONTRACTS.md` explains ownership and lifecycle, but there is no independent executor implementation. | A new executor/scheduler needs codegen/runtime cooperation and conformance for scheduling order, cancellation, joins, errors, frames, cleanup and owner-thread rules. It is not a provider-only swap. |
| IO bridge -> provider | **Partially separated, not demonstrated** | `tokio_provider.rs` contains Tokio/Reqwest use; bridge contracts are provider-neutral on paper. One current provider and deterministic tests exist, but not a second conforming provider. | Another provider must satisfy admission, resource limits, completion, acknowledged cancellation/retirement, TLS verification and shutdown. Implementing a fake in tests can validate the contract but cannot prove a second production provider. |
| Standard library -> implementation | **Boundary not demonstrated** | Bundled standard-library source is loaded as modules. No separate stdlib provider/ABI, package conformance version or substitute implementation exists. | A replacement would need identical source-level API/semantics, packaging, resource/error behavior and platform/link support. There is no reason to create a plugin ABI now. |

### Concrete `Span` coupling

`ashe_ast::Span` is a half-open byte-offset range for a source snapshot. It is legitimate provenance for diagnostics/debug info. It is also used as lookup identity in the current analyzer, so the distinction is not yet represented in data types.

`crates/ashe-semantics/src/lib.rs` `Analysis` fields keyed by spans include `expression_types`, `constant_integers`, `generic_call_targets`, `specialized_generic_call_targets`, `ownership_transfers`, `exact_integer_conversions`, `task_captures`, and `task_error_types` (lines 136–155 at baseline). Internal analyzer state keys type facts, one-use futures, integer conversions/constants, task captures/errors and generic call metadata by `Span` (`analyzer/mod.rs` lines 10–45). `Analysis::type_of` performs a direct lookup by `expression.span` (lines 209–212). `SemanticError` also carries a span. `ashe-ir::lower` accepts both `Program` and `Analysis`, traverses AST nodes, copies spans into IR, and consults the span-keyed analysis. `ashe-query` exposes source `range: Span` in symbol results (`symbol.rs`), while its current `SymbolId` is top-level declaration/package/module/kind/name identity, not a general node ID.

Consequences:

- Reformatting or translating the same program changes byte spans; raw span equality cannot compare facts across representations.
- Within one immutable source snapshot, spans are valid practical keys because the analyzer and lowering consume the same AST/source. That is a current implementation convenience, not persistent identity.
- Diagnostics can preserve per-representation provenance only if a frontend carries a mapping from normalized nodes to its own source ranges. Copying a human span into an agent source would point at unrelated bytes.
- Type and ownership facts can be compared by pairing corresponding semantic nodes, not by comparing span maps. A differential harness should normalize types, calls, ownership transfers and drop events after correspondence.
- `ashe-query` can continue returning declaration IDs and source ranges as separate fields. References/edits need local node correspondence plus source snapshot versioning; persistent IDs are not a prerequisite to compare two complete source representations.
- Incremental caching keyed by current spans would invalidate broadly or risk stale collisions after edits. Sound caches need snapshot identity, semantic dependencies and explicit invalidation; persistent IDs by themselves do not solve dependency correctness.

### Minimum conformance and differential tests

These tests can validate existing seams without shipping an alternate compiler:

1. **Lexer:** a table-driven token/error corpus with byte ranges, Unicode, comments, string escapes, EOF and malformed input. Add randomized UTF-8 inputs to the existing lexer fuzz target; compare only the documented token contract.
2. **Parser/AST:** construct a test-only normalized AST from a small fixture manifest and compare it with parser output for representative human fixtures. Normalize source ranges but compare declaration/expression/operator/ownership shape. Include malformed syntax and ensure error ranges map to the original snapshot.
3. **Semantic frontend contract:** run the analyzer on equivalent, test-built canonical programs and human-parsed fixtures; compare success/failure, normalized semantic types, resolved targets, ownership transfer and negative diagnostics. The hand-built input is a bounded oracle, not a second frontend.
4. **Representation differential test when a candidate exists:** pair fixtures with an explicit node correspondence map. Require equal normalized semantic graph, analysis facts, lowering result, error classes and runtime observables; permit representation-specific spans, comments and formatting. Preserve exact test fixtures and expected equivalence manifest.
5. **Lowering/IR:** validate every `Analysis` lookup is represented and no ownership marker is lost. Compare IR structure after dropping source provenance; assert owned values move/drop exactly once for success, trap/error and cancellation paths.
6. **Backend:** run the same IR fixtures through each backend candidate and compare exit code, stdout/stderr, trap/error identity and cleanup. In Debug and Release, validate LLVM when LLVM is used; sanitizer/ownership checks cover the generated boundaries.
7. **Provider:** run a reusable deterministic contract suite against a fake provider and each production provider. Include queue saturation, response/body limits, cancellation acknowledgement, shutdown and late completion. Keep TLS certificate verification tests intact.
8. **Standard library:** compile the same consumer programs against each candidate implementation and test API behavior/resource limits. Until a second implementation exists, this seam is unknown.

### Future capabilities: defer implementation, preserve low-cost options

“Do not implement now” is not the same as “do not prepare a boundary” or “reject forever.”

| Capability | Current readiness | What would change | Current blockers | Cost of later adoption / minimal preparation | Proof that the seam is ready |
|---|---|---|---|---|---|
| JIT | **Possible after current IR; not designed as a product mode** | Add an in-process code/execution path or JIT library, code/module lifetime and error/debug handling. Keep semantics and ownership upstream of the backend. | Text LLVM and Clang are process based; runtime/FFI, target and debug contracts assume native artifact flow. | Medium to high implementation cost, but no source language redesign is required if IR is complete. Minimal prep: define IR semantic tests and isolate host process flags in CLI docs/code over time; do not introduce a backend interface yet. | A later prototype executes the same IR conformance corpus and preserves traps, ownership and debug identity; compile-to-first-result measured separately. |
| MLIR | **Not prepared beyond generic IR input** | Add dialect definitions and staged lowering or replace/augment `ashe-ir`. | One current Ashe IR and one target route provide no domain-dialect consumers. LLVM IR itself already supplies a mature low-level target IR. | High dependency, learning, build and pass-verification cost. Later migration could require rewriting lowering and diagnostics. Minimal prep: keep Ashe semantic invariants above LLVM and avoid LLVM types in AST/Analysis; already mostly satisfied. | At least two real domain/target lowering paths with repeated transformations justify dialect sharing; prototype preserves current IR tests and reduces measured code/maintenance cost. |
| Incremental compilation | **Query crate exists; Ashe-program incremental analysis is absent** | Add dependency graph, snapshot IDs, query keys, persistent/in-memory store, invalidation and cancellation. | Public `Analysis` is span-keyed, all source is parsed/analyzed as one snapshot per call, and no complete dependency invalidation model is documented. | High correctness and memory cost. Minimal prep now: capture representative edit traces; distinguish source snapshot identity from spans in contracts; keep clean-analysis equivalence tests as the future oracle. Do not choose Salsa or a persistent ID scheme prematurely. | For each edit/module change, incremental diagnostics/IR exactly match clean analysis; invalidation tests cover dependency edges and cache corruption; include time/RSS and no-cache controls. |
| Macros / compile-time source generation | **Not prepared as a language macro phase; package/tool generation already provides a lower-risk route** | Add expansion phases, origin/source maps, hygiene/name resolution semantics, diagnostics and build reproducibility/security policy. | Current parser lowers directly to AST; no macro-origin/provenance, hygiene or compile-time execution contract. | High grammar/semantics/security cost if language macros are selected. Minimal prep: keep generator outputs ordinary validated source packages with fingerprints; preserve source-map origin in diagnostics if future expansion is approved. `ROADMAP.md` already prefers package/tool-based generation. | A concrete user workload cannot be served by tools/packages; expansion has deterministic output, hygiene rules, resource caps, fuzzing and expansion-origin diagnostic tests. |
| Persistent IDs | **Not prepared; current IDs are top-level query identities and facts are span-keyed** | Introduce snapshot-local or persistent node identities and correspondence across edits. Re-key `Analysis`, lowering and reference/rename APIs. | Ambiguous moves/clones/reordering/shadowing; current public map fields expose spans directly. | Medium/high migration cost across analyzer/lower/query/tests. Minimal prep: explicitly treat spans as provenance, never compare cross-source raw offsets, and version query results by source snapshot. Do not allocate persistent ID fields now. | Fixtures with edits including moves, duplicate subtrees, shadowing and cloned nodes prove identity rules and clean/incremental equivalence; measure churn/storage against snapshot-local matching. |
| Alternative backend | **Structural seam exists at `ashe-ir`, no second backend proof** | Implement a backend consuming IR, target options, diagnostics and runtime/link contract. | IR contains backend-adjacent `ForeignAbi` and `Span`; some runtime behavior is emitted by LLVM backend. No common backend suite or a second production path. | Medium/high for Cranelift, high for semantic parity and debugging. Minimal prep: treat `ashe-ir` as the semantic boundary, keep new target semantics out of parser/Analysis, and create tests with each actual transformation; no trait now. | A candidate passes one backend conformance suite for supported types/errors/ownership/async and improves a defined compile/run workload enough to offset maintenance. |

No capability above is **rejected permanently**. MLIR is “do not design now” absent multiple real dialect consumers; JIT and alternative backend are “do not implement now” until the developer-loop profile motivates them; macros are deferred in favor of external tools; incremental design is prepared by measurements and snapshot contracts; persistent identity is deferred until a concrete cross-edit consumer exists.

### Proposed target shape

Keep the current pipeline for near-term work:

```text
source snapshot
  -> current representation-specific frontend (lexer/parser -> AST)
  -> module/name/type/ownership analysis (one semantic authority)
  -> typed Ashe IR with explicit source provenance
  -> measured transformations and validation
  -> LLVM text -> Clang/linker
  -> generated runtime/executor + provider-neutral IO contract
```

If a second representation or backend becomes justified, add only the seam it exercises:

```text
human frontend ----\
                    -> shared semantic input/AST -> one Analysis/ownership -> same Ashe IR
future frontend ---/                                      |                     |
                                                         source maps       LLVM backend
                                                                            candidate backend
```

The intermediate `shared semantic input/AST`, node correspondence, and backend conformance APIs are **not current implementation**. The target does not require a second compiler, persistent IDs, a universal IR framework, or runtime vtables. Source maps stay frontend-specific while the semantic/IR payload stays shared.

## Phase 3: independent review

A second investigation read the same code separately. Full evidence is in [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

| Finding in this document | Verdict | Detail |
|---|---|---|
| Dependency direction is sound; no rewrite | CONFIRMED | Same conclusion from manifests and code |
| `Span` joins provenance and identity | CONFIRMED | No collision in 25,682 expressions, so this is a future limit and not a present bug |
| No boundary is proven substitutable | CONFIRMED | Bridge operations also carry Tokio in their names |
| Typed IR is a practical backend seam | COMPLEMENTED | Drop flags, temporaries, and error cleanup live in the LLVM crate. A second backend would have to repeat them |
| Parser boundary | COMPLEMENTED | It stops at the first syntax error and overflows the stack on very deep input |
| `ashe-ir` depends on `ashe-parser` | DISAGREED | Test-only dependency; corrected above |

**Added recommendation.** Make the IR carry every ownership action, so that codegen only translates it. Decide whether that needs a control-flow IR before closures and `defer` are designed. The review compares three target architectures, with diagrams, in its section 4.

## Phase 4: correction on ownership and the backend

The Phase 3 note above is COMPLEMENTED by a closer reading. Language rules (moves, borrows, `Copyable`) live only in `ashe-semantics`. What is split is their *lowering*: drop flags, the end of temporaries, some retains, `switch` payload ownership, and child cancellation are worked out in the LLVM crate. Generating retain and release code there is normal and should stay.

A second backend would not repeat language rules, but it would have to rediscover those five facts. Section 15.4 of [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md) proposes an IR contract. The recommended first step is a shared cleanup tree in the current IR, not a new IR.
