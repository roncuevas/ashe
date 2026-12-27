# Ashe architecture target

**Status:** proposal for owner review; no production or public-language change is authorized by this document.
**Baseline:** `origin/main` at integration `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`; research branch tip before PR A corrections `7f654cfff3e883615454b248607d17e31294d869`. The reviewed compiler code is unchanged from its later audit recheck at `1bd8b21393bde5621a15779b0ab7352fcee4a2fd`.
**Evidence:** [`ARCHITECTURE_COMPARATIVE_AUDIT.md`](ARCHITECTURE_COMPARATIVE_AUDIT.md), [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md), and [`experiments/README.md`](experiments/README.md).

## Executive direction

Keep one language semantics and the current compiler pipeline. Strengthen the existing typed IR boundary before adding resource destructors, public streaming, or another backend. The immediate architectural defect is not that Ashe lacks another IR framework; it is that ownership decisions are partly materialized in `ashe-ir` and partly reconstructed by LLVM emission. Make cleanup obligations and ownership state explicit in the existing IR, then validate them before backend translation.

This is an incremental target, not a rewrite. The human lexer/parser can remain the only frontend. A future representation may map into the same semantic authority. LLVM remains the only backend until a measured workload justifies a second. Runtime and IO provider contracts remain separate from language semantics, while their replaceability stays a hypothesis until conformance is demonstrated.

## Target pipeline

```mermaid
flowchart LR
  S[Immutable source snapshot + module identity] --> F[Representation-specific frontend]
  F --> A[Canonical language AST + source provenance]
  A --> M[One resolver/type/ownership authority]
  M --> X[Analysis facts + typed IR lowering]
  X --> V[IR verifier and transformation validation]
  V --> B[Backend translation: LLVM today]
  B --> T[Clang / linker]
  T --> P[Native program]
  R[Provider-neutral runtime contracts] --> P
  IO[Provider-neutral IO contracts] --> R
  EP[External providers] --> IO
  SM[Frontend source maps] -. diagnostics/debug .-> A
  SM -. diagnostics/debug .-> X
```

The diagram describes a target boundary. Current implementation facts are documented in [`COMPILER_ARCHITECTURE.md`](../COMPILER_ARCHITECTURE.md): one direct lexer/parser-to-AST path; `Analysis` facts keyed in part by `Span`; `ashe-ir` lowering from AST plus Analysis; LLVM textual emission; and provider/runtime integration that is not yet proven interchangeable.

### Boundary contracts and status

| Boundary | Target contract | Current status | Minimum proof |
|---|---|---|---|
| Source snapshot → frontend | Immutable text, representation/version, module identity, representation-owned locations | Partial; loader path is human-syntax centered | Same normalized fixture corpus yields equivalent canonical AST and source-local diagnostics |
| Frontend → AST | Canonical language constructs; provenance remains frontend-specific | Direct parser→AST exists, no CST/trivia retention | Positive and malformed corpus; normalized AST equivalence when another frontend exists |
| AST → semantics | Exactly one authority for name, type, ownership, effects | Implemented for current frontend, coupled to AST traversal | Semantic fixtures compare complete resolved facts and negative diagnostics |
| Semantics → typed IR | Every semantically relevant type, ownership transfer, control exit and source provenance carried or explicitly represented | IR exists; some cleanup/drop mechanics remain inferred in LLVM | IR verifier + lowering differential fixtures |
| Typed IR → backend | Backend translates explicit IR contracts; it does not decide source ownership | Structural crate boundary exists; not demonstrated; LLVM emitter currently infers cleanup state | IR conformance corpus and differential backend suite before a second backend |
| Compiler → runtime/scheduler | Versioned internal contract for task lifecycle, cancellation, completion, errors and frame ownership | Strong codegen/runtime coupling | Fake executor contract tests first; second implementation only when justified |
| Bridge IO → provider | Provider-neutral request/body/limits/cancel/retirement behavior | Contract documentation and one provider; no substitute implementation proof | Same deterministic conformance suite against fake and each provider |
| Standard library → implementation | Source API semantics independent of implementation packaging | Not demonstrated | Consumer conformance suite before alternate stdlib implementation |

## IR cleanup and ownership target

### Alternatives

| Representation | Strengths | Risks/costs | Recommendation |
|---|---|---|---|
| Inline cleanup lists in each exit (current family of forms) | Simple local lowering; clear for small bodies | Copies suffixes per exit; quadratic IR and optimizer work; backend rebuilds active state | Retain only as a short-lived lowering representation, not canonical output |
| Cleanup tree / persistent cleanup stack | Interned suffixes; naturally represents lexical scope and reverse destruction order; compact insertion | Tree can encode scope shape but not necessarily arbitrary CFG joins or path-dependent partial initialization without state nodes | Prototype one representation; keep it as a candidate, not a settled architecture |
| Cleanup DAG with explicit cleanup actions and state edges | Shares identical suffixes; represents joins, error destinations and conditional drops; can be checked graph-wise | Requires resource-state identity, canonicalization and cycle/termination rules | Preferred candidate for the first experiment; select only after equivalence and growth proof |
| Explicit CFG blocks shared by exits | Backend-friendly and close to MIR/SIL control flow; cleanup is executable flow rather than reconstructed metadata | Larger IR refactor; may over-expand current tree IR; debug/source mapping and async lowering costs | Consider if tree/DAG needs repeated backend special cases or async CFG already warrants it |
| Persistent immutable cleanup scope snapshots | Cheaply share state snapshots and permit memoized suffixes; useful for branch joins | Persistent collections and IDs add complexity; can hide invalid state merge if identity is underspecified | Implementation technique, not a public or IR semantic contract |

Recommendation: specify a small typed cleanup graph in the current IR, allowing tree interning or persistent nodes as implementation details. A node describes a cleanup continuation and explicit action; it must not require the backend to rediscover source ownership. For branches that share a suffix, canonicalize by equivalent resource state and destination. For path-dependent initialization or moves, represent guarded/conditional actions explicitly or split states; never merge incompatible states just to maximize sharing.

### Required cleanup vocabulary

An IR cleanup contract should be able to express:

- A stable function-local `ResourceId` distinct from variable spelling and source byte offsets.
- Type/layout reference, ownership mode, and whether the resource needs destruction; `Copyable` must remain distinct from trivial copy and managed storage.
- Initialization state: uninitialized, initialized, partially initialized, moved, and consumed/destroyed, at the granularity the supported move paths require.
- The active cleanup scope and parent scope, with lexical nesting independent of backend block labels.
- Destruction order (reverse acquisition/declaration order for the applicable scope), including aggregate fields/payloads and temporaries.
- Exit kind/destination: normal fallthrough, return, `break`/`continue`, thrown/propagated error, taskgroup join/cancel, async suspend/resume/destroy, and future `defer`/destructor paths.
- Transfer events to a callee, result, task, FFI boundary, or enclosing scope.
- Conditional cleanup guards where state differs by path; a guard must be explicit and verifiable.
- Source provenance for diagnostic/debug presentation, without treating `Span` as cross-representation identity.

Do not introduce all future operations before their feature is approved. Define enough room for the current supported cases and add each new exit/resource class with its own acceptance tests.

### Five backend deductions to eliminate or expose as explicit IR contracts

The inspected LLVM emitter currently derives or reconstructs these facts (see `function_core.rs`, `function_errors.rs`, `function_move_tracking.rs`, `function_temporaries.rs`, and async/taskgroup emitters):

1. **Which types need managed retain/drop glue.** It consults recursive owned-storage predicates against module declarations. Move the semantic classification into typed IR metadata or a canonical IR type property; keep glue selection/backend layout implementation-specific.
2. **Which bindings need live/drop flags and what their state is at an exit.** The backend scans move sources, assigns flags, and branches on their runtime value. IR should state required initialization/move state and the guard semantics; backend may choose a flag representation.
3. **Which temporaries remain pending versus transferred or already dropped when an error occurs.** Temporary scopes and disposition are emitter state. Lowering should attach explicit transfer/drop events to the relevant cleanup continuation.
4. **Which taskgroup children/resources must be joined, cancellation-requested, and destroyed at an exit.** The emitter inspects active taskgroup stacks and child identities. IR must state group scope, child ownership, exit policy, and order; runtime implements the contract.
5. **The cleanup route’s target and ordering across catch depth, taskgroup depth, error destination and source site.** `ErrorCleanupKey` currently combines emitter-specific labels/slots and cleanup state. IR should name logical destinations and cleanup states; backend maps them to blocks, slots and debug attachments.

These are contracts to make explicit, not requirements to expose LLVM concepts in IR. Backend remains responsible for target layout, ABI lowering and machine-level control flow.

## IR verification and progressive assurance

Use separate passes so the verifier does not duplicate source semantic analysis:

1. **Source semantics:** `ashe-semantics` decides whether source names, types, borrows, moves, effects and calls are legal. It owns user-facing semantic diagnostics.
2. **IR well-formedness verifier:** checks internal representation invariants, IDs, types, control-flow targets, scope nesting, and the ownership-state lattice. It reports compiler bugs with IR/source provenance; it does not re-decide whether source code should have been accepted.
3. **Lowering validation:** for fixture programs, compare semantic facts to IR operations; assert every transfer/move/cleanup obligation is carried forward, including generated and temporary values.
4. **Transformation validation:** run the verifier before and after transformations; preserve normalized observable IR and use differential execution/output/allocation checks for transformations that change cleanup/control flow.
5. **Backend responsibility:** reject malformed unsupported IR, emit target representation, and preserve explicit contracts. It may optimize a proven redundant flag/check; it may not invent ownership rules.

Verifier minimum checks: use-after-move; duplicate transfer or destruction; live resource at a terminal exit; destroy of uninitialized value; missing or invalid partial-field initialization; state disagreement at joins; invalid cleanup continuation; pending temporary on an exit; error/cancellation paths missing their required group or resource actions; destruction order; and invalid cycles in cleanup continuations. A join is valid only when incoming states agree or the IR explicitly represents a path-sensitive/conditional state. Diagnostics should identify the resource, source provenance, predecessor exit and expected state.

Progressive Rattle-inspired validation means executable invariants and translation validation, not proof syntax in the language. Start with verifier assertions and bounded generated programs. Add property-based tests, differential backends and sanitizer runs when their relevant behavior exists. Formal proofs or dependent types are not prerequisites.

## Source locations, identity and representations

Treat `Span` as location in one source snapshot, not durable semantic identity. Current `Analysis` lookups and `lower` depend on spans; replacing that contract immediately would be an unnecessary broad refactor. Minimum preparation is to carry source snapshot/module identity alongside provenance in any new contract, avoid cross-source span equality, and normalize locations away in semantic differential tests while retaining location checks separately.

If a second frontend is justified, both produce canonical constructs consumed by the same resolver/type/ownership engine. Each frontend owns a source map from canonical nodes/diagnostics back to its own file/range. Do not require a CST, persistent IDs, or a universal node ID until formatter/refactor/incremental use demonstrates the need. For incremental caches, snapshot version and semantic dependency invalidation are necessary; persistent IDs alone are insufficient.

## Preparation decisions versus premature implementation

| Capability | Prepare now | Defer | Blocker that would justify a design/implementation phase |
|---|---|---|---|
| Shared cleanup | Define IR obligation/state vocabulary; graph prototype and verifier | Final representation and generalized cleanup DSL | Current quadratic growth and new return/error/resource paths |
| Alternate frontend | Keep semantic rules after frontend; source provenance distinct from identity | CST and persistent IDs | A concrete second representation/tooling workload |
| Incremental compilation | Record edit traces; distinguish snapshot from span; clean-build oracle | Query engine selection, persistent cache schema | Representative edit latency or workspace scale exceeds agreed targets |
| JIT | Keep semantics and ownership above LLVM; backend tests source-independent | Product JIT interface and code cache | Measured edit/run workload where native subprocess path dominates |
| MLIR | Keep Ashe semantics independent of LLVM types in AST/Analysis | Dialects and MLIR dependency | Multiple real staged/domain IR consumers whose shared passes offset dependency cost |
| Alternate backend | Add IR contracts and conformance tests as code changes require | Backend trait/plugin API | Specific workload and candidate pass conformance with net user benefit |
| Macros | Preserve source provenance for generated code if generation enters scope | Expansion phases, hygiene, macro syntax | Package/tool generation cannot meet a concrete validated workload |
| Enum niche optimization | Correct tagged union, explicit discriminant/payload lifetime | Niche packing and unstable public layout | Profiles show tag/padding cost after correct representation |

No listed feature is rejected forever. MLIR, JIT, macros and an alternate backend are not current designs; defer them while preserving the low-cost semantic and test seams above.

## Relationship to reference compilers

Rust MIR makes control flow, moves, drop flags and elaborated drops explicit; its cleanup scopes/DropTree are useful models for sharing suffixes. Swift SIL has ownership-qualified values and explicit ownership operations with verification passes. Ashe should borrow the lesson that ownership obligations must survive lowering explicitly. It should not copy either full IR or lifetime model wholesale. The minimal target is a verifier-friendly contract over Ashe’s current IR and actual supported cases.

## Open decisions

- Is the canonical cleanup representation an interned tree, cleanup DAG, or explicit CFG? Evidence gate: measured IR growth and full exit-path equivalence.
- What granularity of `ResourceId` and partial initialization is needed before public destructors/streaming?
- Which IR facts are invariant across backends and which are LLVM translation details?
- When does `Analysis` move from span-keyed facts to snapshot-local semantic identities? Only when a measured consumer needs it.
- What compatibility/version policy applies to serialized diagnostics and future IR fixtures?
