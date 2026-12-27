# Semantic identity and substitutable components

**Status:** principle and audit, 2026-12-27. No code changed. This document does not declare any component substitutable: that claim needs an alternative implementation or passing conformance tests, and none exist yet for the components listed here.

## 1. Principle

Ashe owns its semantics, its syntactic representations, and its guarantees. It is not bound to one technology. Rust, C, LLVM, Tokio, reqwest, and rustls are implementation choices. They stay while they fit, and they must not leak into public APIs or into layers that should not know about them.

The properties below must hold no matter which components implement them:

- simplicity, expressiveness, and a strong static type system;
- ownership and borrowing, memory safety without a mandatory garbage collector, and value semantics;
- explicit error handling and structured concurrency;
- a human syntax and an agent syntax over one shared semantics;
- interoperability and native performance.

Ownership of each area: CORE owns types, memory, ownership, and the semantic identity. AI-Native owns the human and agent syntax over that shared semantics. IO owns the executor, scheduling, thread management, services, and external providers. CI/CD verifies contracts, dependencies, conformance, security, and performance.

## 2. Substitutable components

"Boundary today" describes what the code shows, not what is intended. A component is only *replaceable* when a second implementation passes its contract.

| Component | Current implementation | Boundary today | Substitutable? |
|---|---|---|---|
| Lexer | `ashe-lexer` | Depends on no other crate. Fuzzed (lexer target). | Not demonstrated |
| Parser | `ashe-parser` | Depends on `ashe-ast` and `ashe-lexer` only. Fuzzed. | Not demonstrated |
| Syntax representation | `ashe-ast` | Pure data crate. | Not demonstrated |
| Semantic analysis | `ashe-semantics` | Depends on `ashe-ast` only. Its result (`Analysis`) is the gate for `check` and `emit`. | Not demonstrated |
| Typed IR | `ashe-ir` | Depends on `ashe-ast` and `ashe-semantics`. | Not demonstrated |
| Backend (LLVM text) | `ashe-codegen-llvm` | Depends on `ashe-ir` only. Emits text; no LLVM Rust binding. | Not demonstrated |
| Linker/toolchain | `clang` invoked by name from `ashe-cli` (`commands/native.rs`) | Not configurable through one contract. | Not demonstrated |
| Module loading | `ashe-loader` (phase 0a), `ashe-modules`, `ashe-package` | Loader is a library used by the CLI. | Not demonstrated |
| Generated modules (bridges) | `ashe-cli` `bridge_generator`, `rust_api_bindings`; invoke `cargo` and rustdoc | Rust-specific code sits in the CLI layer. | Not demonstrated |
| Async executor | Generated LLVM code (`ashe-codegen-llvm/src/async_runtime.rs`, `function_async_taskgroup.rs`) | The scheduling order, join, and cleanup are emitted code; the queue itself is C in `crates/ashe-cli/src/commands/io_runtime.c`, a separate piece. Not one separable component. | Not demonstrated |
| I/O provider | `ashe-cli/src/tokio_provider.rs` (Tokio; reqwest) | The only `src/` file that uses `tokio::` or `reqwest::` (`build.rs` is the build-script exception). It exposes only `pub(super)` items to `io_bridge`. Tokio enters the CLI only through the private I/O bridge built by `build.rs`, and reqwest is an optional normal dependency behind the `http` feature. | Not demonstrated |
| Allocator / memory | Generated code calls `malloc`, `free`, `memcpy`, `strlen`, `memcmp` directly (`docs/C_RUNTIME_BOUNDARY.md`) | No allocator contract. | Not demonstrated |
| C runtime | Generated C runtime calls, documented as an implementation boundary, not an Ashe ABI | Documented; not an interface others can implement. | Not demonstrated |

Two positive results: the frontend crates (lexer, parser, AST, semantics) depend on no LLVM, Tokio, or reqwest, and the backend depends only on the typed IR. `AGENTS.md` states the layering rule for LLVM only; the Tokio and reqwest rule extends it. CI checks the workspace dependency graph through #92 and the nested I/O bridge through #94. Those checks establish dependency-layering constraints, not frontend equivalence or binary-level archive selection.

## 3. Conformance contract

A component may be replaced only if its contract states each of these items and a second implementation passes the conformance tests:

1. Responsibilities: what the component does and what it does not do.
2. Inputs and outputs: the types and formats crossing the boundary.
3. Invariants: what holds before and after every call.
4. Ownership guarantees: who owns each value and when it is released.
5. Error model: which failures are returned, which abort, and how diagnostics are reported.
6. Concurrency requirements: thread affinity, reentrancy, and what may run in parallel.
7. Safety requirements: unsafe obligations and what the component must never do.
8. Conformance tests: tests that any implementation must pass, runnable against both implementations.
9. Comparable benchmarks: a fixed workload, host, and toolchain, with interleaved measurements and exact-output checks, as `docs/performance.md` requires.
10. Justified dependencies: each external crate or tool named, with its reason and license, recorded in `docs/reuse-decisions.md`.

An alternative implementation is compatible only if it satisfies the contract. Until then, the component is described as implemented by X, with no substitutability claim.

## 4. Coupling audit

Each coupling below is a fact from the code. Severity reflects the cost of replacing that component.

**C1. `clang` is invoked by bare name from the CLI.** `crates/ashe-cli/src/commands/native.rs` runs `Command::new("clang")` in `native.rs`, `commands/emit.rs`, and `commands/ffi_allocation_failure.rs`, with no configured path and no contract for the toolchain. Replacing the linker or the Clang version means editing the CLI. *Medium.* Proposal P3.

**C2. Generated bridges depend on `cargo` and rustdoc.** `bridge_generator.rs` and `rust_api_bindings` run `cargo` and `rustup`, and read rustdoc output. Those are Rust technologies, and they sit in the CLI layer, not in the language. Interop with other ecosystems (C, Swift, Kotlin) would need its own generator, not a change to this one. *Medium for interop; not a language-level coupling.* Proposal P5.

**C3. The async executor is compiled code, not a component.** The taskgroup loop, round-robin order, join, error observation, and cleanup are emitted as LLVM IR (`async_runtime.rs`, `function_async_taskgroup.rs`, calling `ashe_runtime_future_*`). A different scheduler therefore means a compiler change, not a component swap. The IO0 provider contract (`docs/V0.9_IO0_PROVIDER_CONTRACT.md`) already separates the provider, which notifies availability, from the Ashe executor, which resumes frames; the code reflects that split for Tokio, but the executor itself is not separable. *High.* Proposal P4.

**C4. Memory is tied to libc.** Generated code calls `malloc` and `free` directly, and the C runtime boundary doc lists those calls. An allocator change touches generated code, and no allocator contract exists. *High for allocator work.* Proposal P4.

**C5. Tokio and reqwest are confined to one file.** `tokio_provider.rs` is the only source file that uses either crate, and it exposes only `pub(super)` items to `io_bridge`. In `ashe-cli/Cargo.toml`, Tokio is declared only as a build dependency and a dev dependency, not as a normal dependency. The production path reaches Tokio through the private I/O bridge that `build.rs` builds from `io-bridge/Cargo.toml.in`. That bridge has its own manifest and lock, so Cargo's graph does not show it. reqwest is an optional normal dependency of `ashe-cli` behind the `http` feature. *Low for the frontend.* PRs #92 and #94 now check the workspace and nested bridge dependency graphs; they do not establish runtime replacement or link-time archive selection.

**C6. Rust technology appears in the CLI's public-facing behavior.** Diagnostics, exit codes, and the JSON envelope are CLI-level; they do not expose Rust types. No Rust type leaks into the language, so this is a containment question, not a leak. *Low. Not verified against code yet.*

## 5. Incremental proposals

Each proposal is independent, small, and gated on evidence. None is implemented by this document.

- **P1. This document** is the central statement of principles and audit. Keep it current when a boundary changes.
- **P2. Layering invariant in CI.** Implemented in main by #92 (`scripts/check_architecture.py`, run by the existing Fedora validation step) and #94 (nested I/O bridge manifest and lock audit). The workspace check reads `cargo metadata` and checks allowed dependencies per crate and dependency kind, including transitive denied dependencies. The bridge audit checks the isolated bridge graph separately. Neither check establishes frontend equivalence, runtime substitutability, or binary-level archive selection. Owner: CI/CD.
- **P3. Toolchain contract for the linker.** Move the `clang` invocation behind one module with a documented contract: the tool, its version, its flags, and its failure modes. Keep the name `clang` as the default and add no trait until a second toolchain is actually needed. Owner: CORE with CI/CD.
- **P4. Allocator and executor contracts before any change.** Documentary proposal in PR #95 (`docs/EXECUTOR_AND_MEMORY_CONTRACTS.md`, not yet on `main`): responsibilities, the candidate executor boundary (the existing `ashe_io_queue_*` and `ashe_io_sink_*` ABI), and an allocator contract with an alignment finding. No code change until CORE and IO review it and a second implementation is planned. Owner: CORE and IO.
- **P5. Generator contract for bridges.** Document what a bridge generator must produce and how it is discovered, so that a non-Rust generator would fit the same contract. Owner: CORE and AI-Native for the user-visible rules.

## 6. Non-goals

- No rewrite of the compiler and no speculative abstraction. The existing traits and modules stay until a second implementation needs them.
- No replacement of a working component without evidence.
- No claim of substitutability for any component in section 2 until its conformance tests pass against two implementations.
- No dynamic dispatch is added solely to claim modularity. Static selection and conditional linking remain implementation options, subject to evidence and the needs of a second implementation.

## 7. Verification of this audit

Facts were taken from `Cargo.toml` files (dependency graph of the workspace), from `grep` of `tokio`, `reqwest`, `Command::new`, and `ashe_runtime_` across `crates/`, and from the existing documents `C_RUNTIME_BOUNDARY.md`, `V0.9_IO0_PROVIDER_CONTRACT.md`, and `COMPILER_ARCHITECTURE.md`. No test was run, because no code changed.

## 8. Syntactic identity (principle)

**Status:** principle only. It is not a source-authority decision and defines no grammar. Reviewed by PR comment; AI-Native review of the revised head is requested, not yet received.

- **Implemented today:** one syntax, the human `.ashe` syntax. `ashe symbols` is an AI-2 semantic query over the analysis. It is not a syntax and not a source representation.
- **Principle:** Ashe may later have more than one frontend, for example a first-class agent syntax with its own parser. Any such frontend must converge to the same canonical language model and shared types, ownership, semantic analysis, IR, and execution guarantees. It may not define its own type system or ownership rules.
- **Selection:** runtime and archive selection (for example which bridge variant is linked) follows semantic and IR usage, never the source representation.
- **Semantic reversibility:** a conversion between representations preserves language meaning. Exact byte-for-byte round trips are reserved for a lossless same-representation concrete syntax tree with trivia. That contract is not defined here.

**Left open, not decided here:** agent grammar; which artifact is authoritative in Git; extension mechanisms; input selectors; persistent identifiers; compact encodings (the Caveman work).

### Backlog and evidence limits

- The only implemented frontend is the human `.ashe` frontend. No second frontend, canonical conversion tool, lossless CST/source-map contract, or differential conformance suite is implemented.
- `Analysis` still uses source `Span` for several facts. This document proposes no identity migration; cross-representation node correspondence and persistent identity remain future work, with persistent IDs deferred until a measured AI-7 need.
- AI-Native's final review of the updated #93 head and coordination of the shared `AI_NATIVE_ROADMAP.md` changes with #78 remain pending. This PR does not edit the #78 branch.
- Token savings, edit precision, malformed-input parity, and semantic/runtime equivalence for an agent representation are unmeasured. AI-5 remains gated on those results.
