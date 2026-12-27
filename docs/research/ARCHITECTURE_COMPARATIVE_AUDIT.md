# Architecture comparative audit

**Ashe snapshot:** `0c8ba5dc7c14e788f4c428929869b5280eea943b`, 2026-12-27. This is an audit, not a refactor proposal or component-substitutability claim.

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

This is the current human syntax path. There is no lossless CST, alternate parser, or canonical syntax-neutral node identity. `ashe-query` consumes loaded/parsed/analyzed package information for top-level symbol queries. `ashe symbols` is a semantic query and does not define a syntax. Generated bridge files are accepted through CLI discovery and package resolution; generated declarations are not behavior bodies.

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

- Ashe: [`COMPILER_ARCHITECTURE.md`](../COMPILER_ARCHITECTURE.md), [`SUBSTITUTABLE_COMPONENTS.md`](../SUBSTITUTABLE_COMPONENTS.md), [`EXECUTOR_AND_MEMORY_CONTRACTS.md`](../EXECUTOR_AND_MEMORY_CONTRACTS.md), root `Cargo.toml` and `crates/*/Cargo.toml` at `0c8ba5d`.
- rustc development guide: <https://rustc-dev-guide.rust-lang.org/>.
- Swift compiler/SIL: <https://github.com/swiftlang/swift/tree/main/docs/SIL> and <https://github.com/swiftlang/swift/blob/main/docs/SIL/SIL.md>.
- LLVM Language Reference: <https://llvm.org/docs/LangRef.html>; Clang command guide: <https://clang.llvm.org/docs/CommandGuide/clang.html>.
- GCC internals: <https://gcc.gnu.org/onlinedocs/gccint/>.
- Zig language reference: <https://ziglang.org/documentation/master/>.
- Kotlin compiler and FIR: <https://kotlinlang.org/docs/fir-overview.html>.
- Roslyn compiler platform: <https://github.com/dotnet/roslyn/blob/main/docs/wiki/Roslyn-Overview.md>.
- Cranelift: <https://github.com/bytecodealliance/wasmtime/tree/main/cranelift>.
- MLIR: <https://mlir.llvm.org/docs/>.
