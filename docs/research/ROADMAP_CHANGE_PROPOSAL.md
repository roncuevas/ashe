# Roadmap change proposal

**Status:** historical research proposal. The owner-approved consolidation is being carried into the existing official documents in PR B; preserve this file as decision provenance, not as a parallel or active roadmap.
**Main baseline at PR A preparation:** `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`.
**Scope:** consolidate existing CORE/IO/AI-Native/runtime roadmap; this is not a parallel release roadmap.

## Executive proposal

Keep existing release stages and independent workstreams. Add a cross-cutting **ownership IR correctness and scalability gate** before resource destructors and public streaming. Resolve unary-minus precedence before remainder is added. Move enum representation work ahead of any enum ABI stabilization. Keep string builder work independent of method syntax. Expand CORE-6 error design to typed value-preserving propagation without approving implicit conversions or unions. Extend diagnostic JSON with optional related locations under a versioned format proposal.

Do not impose a global serial chain: CORE can study D3 and D7 while cleanup IR/verifier work proceeds; D6 measurement is independent; IO can keep provider-neutral API research going while ownership/streaming blockers are documented; AI-Native can consume the diagnostics/source-map contracts without waiting for persistent IDs.

## Proposed change to existing phases

| Existing roadmap location | Proposed adjustment | Why / evidence | Dependency / acceptance |
|---|---|---|---|
| `ROADMAP.md` §Deferred feature backlog, ownership/resources | Add shared cleanup IR + verifier as cross-cutting P0/P1 gate; state it precedes public destructors and streaming | Current synchronous cleanup expansion measured 16.8 s at 400 calls; prototype 0.46 s but lacks cases | Reproduced Linux result + IR growth + semantic matrix + sanitizer evidence |
| CORE Language II CORE-2B/remainder and `CORE_2_NUMERICS.md` | Add unary precedence and signed-minimum design/compatibility decision before `%` grammar/API | Current parse changes `-a * b` into `-(a*b)` and affects overflow; remainder must match division edge behavior | D1 grammar/semantics decision + parse/constant/runtime tests |
| CORE Language II CORE-6 typed catch | Expand design question from catch binding to typed error value preservation/composition | Today typed throws exist, but typed catch/error conversions are incomplete; user approved direction only | Representation, ownership, ABI and explicit conversion contract reviewed before implementation |
| CORE Language II current “deinit later” | Split resource-type/destructor prerequisites from reference-type deinit; prioritize noncopyable value resources after cleanup verifier | Public IO streaming needs deterministic resource destruction; value resource does not imply reference type | Noncopyable state/drop tests across return/error/cancel/partial-init |
| CORE enums / `OPEN_QUESTIONS.md` enum storage | Add private tagged-union layout milestone before stable enum export/ABI | Recorded enum memory grows up to 1,067 MB for 1M 64-case values in one macOS run | Target layout, alignment, active payload destruction and sanitizer matrix |
| CORE string/text and numeric printing | Add internal append/builder investigation before general methods; do not wait for full method system | Current interpolation path opens C memory streams; one workload ~4x Rust; static concatenation also quadratic | Exact output and workload benchmark, allocation profile, no public syntax assumption |
| `DIAGNOSTICS.md` / AI-Native contracts | Proposal for optional related locations and source-map references; keep main location unchanged | Move/borrow errors need origin and conflict locations; agent-facing tools need structured provenance | Backward-compatible JSON fixtures, LSP range mapping, path privacy |
| IO roadmap / public streaming acceptance | Require approved noncopyable resource/drop contract and cleanup verification; keep `Client` ownership open | Stream lifetime, cancellation and provider shutdown depend on resource state but do not require unique Client ownership | Deterministic provider contract tests; no arbitrary sleeps/services |
| `AI_NATIVE_ROADMAP.md` | Add no separate compiler/identity scheme; use shared semantics and source provenance. Consider related-location diagnostics independently | AI-2 is integrated in main; semantic single-authority remains right direction | Existing symbol/bridge tests; new diagnostics consumer fixture if adopted |
| `ROADMAP.md` cross-cutting performance | Add compile-stage/IR-growth/reproducibility criteria; preserve current baseline and limits | Current evidence separates compiler from Clang; costly CI not appropriate | Local reproducible script, exact output, matching toolchain, samples/p50/p95/RSS |

## Consolidated order and dependencies

```mermaid
flowchart TD
  D1[D1 precedence + compatibility] --> REM[CORE remainder]
  CLEAN[Shared cleanup IR design/prototype] --> VERIFY[IR verifier + lowering validation]
  VERIFY --> RES[Noncopyable resource state]
  RES --> DTOR[Deterministic destructors]
  DTOR --> STREAM[Public streaming IO gate]
  CLEAN --> DEFER[defer design/implementation]
  ERR[D3 typed error-value design] --> ERRCOMP[Explicit composition/conversion design]
  ERR --> VERIFY
  ENUM[D7 tagged enum representation] --> ABI[Future enum ABI/export]
  STR[D6 text accumulation investigation] --> STRIMPL[Internal builder implementation]
  DIAG[D8 related diagnostic schema] --> AI[AI-Native consumers]
  DIAG --> LSP[LSP/source-map projection]
  CLIENT[D5 HTTP Client ownership decision] --> HTTP[HTTP API stabilization]
  RES --> HTTP
  PROVIDER[Provider-neutral HTTP contracts] --> HTTP
  PREP[Snapshot/source provenance + conformance fixtures] -. measured trigger .-> INC[Incremental compilation]
  IR[Explicit typed IR + conformance] -. measured trigger .-> BACK[Alternate backend/JIT]
```

Edges are actual prerequisites where solid: remainder must share unary/binary precedence and edge semantics; destructors/streaming need ownership state and cleanup correctness; HTTP API stabilization needs Client lifetime and provider contract; exported enum ABI needs representation. D3 conversion semantics are intentionally a separate decision after typed propagation. Dashed arrows mean preparation/evidence, not scheduled implementation.

### Work that may proceed independently

- D1 design/tests and D7 layout design can proceed in CORE without waiting on cleanup IR.
- D3 error-value representation can be researched in parallel, but its implementation should use the cleanup verifier once available for drops.
- D6 string cost profiling and builder prototype are independent of method syntax and public mutation APIs.
- D8 schema design and JSON/LSP compatibility analysis can proceed alongside AI-Native; no node identity redesign required.
- D5 HTTP ownership comparison and fake-provider contract design can proceed while functional streaming waits on D4.
- Incremental compilation, JIT, MLIR, macros and alternate backends stay out of near-term implementation absent measured triggers.

## Proposed priority bands

### P0 — correctness and active blockers

1. Decide D1 semantics/compatibility and apply before `%` is added.
2. Reproduce cleanup growth on Linux and finish a cleanup graph proof for synchronous return/error paths; keep the existing known test intact and replace brittle assertions only if code inspection shows the exact block count is not a user or IR contract.
3. Define cleanup verifier invariants before claiming shared cleanup safe.

### P1 — architectural foundations

4. Integrate a verified cleanup representation for current sync paths; then expand to async/taskgroup/cancellation/temporaries.
5. Design resource noncopyability/destruction and its exact-once test contract.
6. Design typed error value preservation and explicit composition path.
7. Implement correct tagged enum storage before stable enum ABI/export.
8. Decide HTTP Client ownership before HTTP surface stabilization; do not block provider-neutral research.

### P2 — user experience and measurable performance

9. Build internal text accumulation prototype with exact-output, allocations and workload comparisons.
10. Add related locations to versioned JSON diagnostics and prove source-map/LSP mapping.
11. Improve cold trap reporting after path privacy and runtime/FFI output rules are explicit.

### P3 — advanced/future, trigger-based

12. Incremental compilation only when representative edit traces justify query/cache complexity.
13. JIT/alternative backend only when a real developer loop or target requires it and IR conformance is ready.
14. MLIR only with multiple proven consumers; macros only if packages/tools fail a concrete generation case; niche enum packing after baseline tagged layout measurements.

## Proposed independent PR-sized work units

Each row is a future independent PR candidate, not authorization to open it.

| Unit | Scope | Explicit non-goals | Acceptance |
|---|---|---|---|
| R1 | D1 spec/grammar/test contract | No `%` implementation or unrelated arithmetic | Approved design, compatibility note, exhaustive parser/constant/runtime edge matrix |
| R2 | Cleanup experiment + Linux reproducer/proof script | No production code initially | Fresh unique temp directory; exact outputs/hashes; Linux host/toolchain metadata; baseline/prototype results |
| R3 | Typed cleanup IR for current sync error/return exits | No destructors or new source syntax | IR growth linear on 100/200/400/800; equivalent outputs/status/allocation; verifier state checks |
| R4 | IR verifier for existing IR cleanup/ownership facts | No duplicate semantic analyzer | Positive/negative verifier fixtures; lowering contract checks; current supported IR corpus passes |
| R5 | Extend cleanup representation for existing async/taskgroup paths | No public IO stream API | Cancellation/join/error/temporary matrix, Debug/Release, sanitizer evidence |
| R6 | D7 tagged enum layout | No stable ABI or niche optimization | Heterogeneous/nested payload memory/layout/drop tests and target validation |
| R7 | D3 typed-error design record | No implicit conversions, unions or syntax change | Representation/ownership/ABI/cost alternatives and owner-approved contract |
| R8 | D4 resource semantics design record | No implementation | State/drop/defer/error/async/FFI rules and finite acceptance matrix |
| R9 | D6 internal string builder prototype | No public methods or syntax | Identical bytes; representative interpolation/format benchmark; allocation/RSS evidence |
| R10 | D8 diagnostics JSON related-location proposal | No persistent IDs or public stable-format promise | Schema/version choice, compatibility fixtures, multi-file/LSP projection tests |
| R11 | D5 HTTP Client ownership and provider contract | No HTTP implementation/dependency | Alternative comparison, lifecycle state diagram, fake-provider deterministic contract suite specification |

## Contradictions to resolve in official docs later

1. `ROADMAP.md` keeps `deinit` in “Later” while CORE-6/IO direction now needs noncopyable value resources before streaming. Clarify that value-type resource destruction is a prerequisite; reference-type `deinit` remains separately deferred.
2. Existing docs describe cleanup as deterministic and already handled in IR, but the LLVM backend also derives flags/temporary/taskgroup/error cleanup; narrow claims to covered source cases and state split responsibility.
3. “Defer incremental compilation/advanced optimization” should not imply “do not preserve snapshot/source provenance”; the low-cost architecture preparation is separate from implementation.
4. Enum layout appears in open questions and the public ABI is still experimental; add a pre-export gate and avoid claiming current layout is suitable.
5. D1 precedence direction changes meaning of an existing parse; record compatibility migration and ensure `CORE_2_NUMERICS.md`, `SYNTAX.md`, `SEMANTICS.md` and tests agree.

## Reconciliation rule

When authorized for official roadmap edits, make these changes in the owning existing documents and remove duplicate proposed text here. Keep phase names and release gates canonical; add cross-links rather than create an independent “architecture roadmap.”
