# Blood comparative research

**Source snapshot:** `anomalyco/blood` `dev` at `36eefb4323b48135d55cbcaa4c0c70e28dd8046a`, inspected 2026-12-27. Blood is an early pre-alpha project; this report does not adopt its language or security claims.

## Executive summary

Blood is valuable to Ashe because it is a large, actively developed language/compiler that puts a query/store engine, compiler testing, ownership, capabilities, structured concurrency, and standard-library design in one self-hosted codebase. The repository contains implementations and test suites for these areas, not merely a README sketch. It also explicitly warns that the project is pre-alpha, its ownership checker has known gaps, and its cryptography/TLS are unaudited. Blood's published speed and WASM size claims are project claims with workload-specific methodology; they are not independent proof that Blood is generally faster than Rust.

The strongest lesson for Ashe is methodological: Blood exposes service dependencies in function signatures and uses replaceable layers for deterministic tests; it makes ownership and provider choices visible; and it invests in query invalidation, repository mapping, compiler tests, and agent-facing tools. Ashe should adapt the service/conformance-testing principle at its IO boundary and study Blood's incremental store architecture when its own workload requires it. It should not copy Blood's breadth, service/`needs` language design, or replace its current Rust implementation with a self-hosted compiler.

## Scope and evidence

Inspected the Blood compiler source tree, ownership guide/spec, compiler stage map, cache/query implementation, compiler workflow and security policy, plus benchmark documentation at the pinned SHA. The implementation is supported by source and tests, but the research did not bootstrap Blood, independently rerun its full suite, or reproduce benchmarks. A project-local test proves code exists and passes in the project's harness; it does not establish the overall soundness of ownership, query invalidation, TLS, or performance claims.

## What is implemented at the inspected snapshot

| Claim | Evidence inspected | Classification and limit |
|---|---|---|
| Self-hosted compiler | `compiler/README.md`, `compiler/` source, bootstrap docs; build instructions bootstrap repeatedly and compare final O3 builds | IMPLEMENTED by project description/source tree; not independently bootstrapped in this research |
| Incremental checking and test selection | compiler `query/`, `store_v2/`, cache/facts tests, `docs/compiler-workflow.md` | IMPLEMENTED as a substantial compiler subsystem with test coverage; the ~0.2 s check is a project-reported measurement on Blood's repository, not Ashe-comparable evidence |
| Ownership without lifetime parameters | `docs/guide/ownership.md`, `docs/features/ownership-spec.md`, `compiler/own/` and tests | IMPLEMENTED but explicitly known to accept some unsafe programs; not a stronger safety guarantee than Rust |
| Services and replaceable test providers | `docs/guide/effects.md`, `needs` signatures, `provide` layers, deterministic test implementations | IMPLEMENTED language/runtime mechanism; a good pattern for making external effects testable |
| Property testing and shrinking | `docs/guide/testing.md` and seeded test runner | IMPLEMENTED with replay tokens; not equivalent to exhaustive proofs or model checking |
| Finite model checking | `pkg/verify/` and README examples | IMPLEMENTED as a library facility; scope is a finite model and reachable states described by the model |
| Structured concurrency | concurrency guide and runtime packages | IMPLEMENTED, including race cancellation/wait in examples; not evidence that all cancellation races are sound |
| Compile-time generation | compiler derive/eval subsystems and examples | IMPLEMENTED; breadth and security model differ from Ashe's deferred codegen decision |
| Native and WebAssembly | compiler backend, target table, wasm bench source | IMPLEMENTED for documented targets; Windows experimental |
| Faster/smaller than Rust | Blood's WASM duel, optimized flags and author claims | CLAIM / workload-limited. README's 25–27% smaller claim references gzip-compressed modules; speed table intentionally removed from benchmark docs pending remeasurement. Do not generalize. |

### Architecture observed

The compiler is organized into front end (`syntax`, `ingest`, `resolve`, `rewrite`), types/derives/compile-time evaluation, ownership/CFG/BIR verification, code generation/linking/backends, query/store/serialization, and driver/tooling. It is written in Blood. The codebase's stage boundaries are explicit but the whole tree is large and tightly coordinated around Blood's language/runtime and store.

The `blood check` incremental results appear backed by a project-specific query/store architecture and explicit content/fingerprint tests. Blood's compiler workflow advises one store per worktree, external persistent caches, cache budgets/pruning, and measured self-profiling. That is a concrete systems answer to incremental state; it is also a substantial implementation and cache security burden.

### Ownership design

Blood uses explicit `move`, `view`, `mut`, owned `str`/`Vec`, non-owning slice views, and a no-hidden-RC policy in the cited guide. It infers origins and last-use loan endings, includes linear resources, and uses `defer`/`errdefer`. This can reduce explicit lifetime syntax while preserving a compiler-enforced story. Its own security statement says the checker remains early pre-alpha and accepts some unsafe programs. For Ashe, this is an alternative worth studying for diagnostic ergonomics and place/origin analysis, but it is not a ready replacement for Rust's mature borrow checker.

### Capabilities and testability

The `needs { Service }` and `provide { Layer }` model makes host effects explicit and lets tests choose deterministic providers. The design is compelling for IO, clock and filesystem testing, and can make missing dependencies compile-time visible. It adds new language concepts (service, layer, bundles, provision scopes and effect propagation). Ashe can obtain the immediate test benefit by applying the existing provider-neutral bridge contract and shared conformance tests before deciding whether language-level capabilities are needed.

## Performance claims and limitations

Blood's project README reports an approximately 0.2-second incremental check after a one-line compiler function change in its 3.6-million-line compiler. This result is explicitly a project claim and tied to its cache, codebase, machine, compiler revision and edit. The WASM report describes six workloads, exact fixture hashes, output checksum gates, ABBA timing, and builds each language with materially different toolchains/flags. It excludes speed numbers pending remeasurement. It says the Blood binary uses zero `unsafe` for the fixture, while Rust is built with LTO, one codegen unit, panic abort, stripped symbols and SIMD; workloads are hand-matched where libraries otherwise do different work. This is a better methodology than a single uncontrolled chart, but still does not isolate language design from compiler, standard library, SIMD, codegen, or feature coverage.

No claim here says Blood is faster, safer, or more productive overall. Its public security caveats are more important than promotional performance language when considering any production dependency.

## Lessons for Ashe

1. **ADAPT** explicit host-service injection as a testing principle: deterministic fake clocks/providers and conformance suites. Keep it in IO/runtime contracts unless a language-level capability feature has a separately approved design.
2. **EXPERIMENT** with Blood's query invalidation ideas only after Ashe has a realistic multi-module edit trace. First write clean-build equivalence tests; cache correctness is a semantic/security property.
3. **KEEP** Ashe's explicit type/ownership sematics and layer separation. Use Blood's range/last-use diagnostics as a comparison corpus for future borrow checker UX.
4. **PREPARE** replayable property-based tests and deterministic runtime modeling where they test real invariants. Do not equate generated examples with proofs.
5. **DEFER** language services/capabilities, derive-based broad code generation, and a self-hosting goal. Their cost is not justified by current Ashe scope.
6. **REJECT** Blood's early implementation as a production safety/runtime dependency until independent audit and maturity change.

## Ashe roadmap comparison

- Incremental queries: AI-Native AI-7, planned; Ashe `ashe-query` currently offers top-level semantic symbols, not a build query engine.
- Ownership: v0.3 and `MEMORY_MODEL.md` define staged semantics; current implementation is narrower than Blood's source-level design but implemented in Rust and tested for its supported cases.
- Concurrency/IO: `CONCURRENCY.md` and `EXECUTOR_AND_MEMORY_CONTRACTS.md` specify authority and cancellation boundaries; provider substitutability is not demonstrated with multiple providers.
- Property testing/fuzzing: Ashe has lexer/parser/package fuzzers and deterministic tests; no general property testing framework is currently a requirement.
- Agent tooling: AI-2 symbols exists; AI-3 onward remains planned.

## Primary sources

- Repository at exact snapshot: <https://github.com/anomalyco/blood/tree/36eefb4323b48135d55cbcaa4c0c70e28dd8046a>.
- `README.md`: <https://github.com/anomalyco/blood/blob/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/README.md>.
- Compiler map: <https://github.com/anomalyco/blood/blob/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/compiler/README.md>.
- Ownership guide and explicit caveats: <https://github.com/anomalyco/blood/blob/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/docs/guide/ownership.md> and <https://github.com/anomalyco/blood/blob/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/.github/SECURITY.md>.
- Compiler workflow/cache: <https://github.com/anomalyco/blood/blob/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/docs/compiler-workflow.md>.
- WASM benchmark setup/limitations: <https://github.com/anomalyco/blood/blob/36eefb4323b48135d55cbcaa4c0c70e28dd8046a/bench/wasm/README.md>.

## Open questions

- What workload and cache invalidation invariants would justify an Ashe query engine beyond Cargo's crate build cache?
- Could deterministic provider injection stay a library/runtime contract, avoiding service syntax?
- What level of independent soundness audit should be expected before Ashe describes its own memory model as robust?
