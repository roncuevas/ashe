# Roadmap gap analysis

**Audit baseline:** integrated `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526`, 2026-12-27. PR states in the dated phase tables below are historical. At current integration baseline `origin/main@5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`, #104 and #110 are integrated, #113 records current CI policy, and draft #114 is the only open PR found; its reference-query implementation is not in main. See [`README.md`](README.md) for its exact head and checks. This document does not alter official roadmaps.

## Executive summary

Most major feature families are already represented in the official roadmaps. The strategic problem is less “missing roadmap ideas” than accurate state, finite acceptance gates, and dependencies. At the audit snapshot, `ROADMAP.md` still described #87 as open after its merge, and AI-2 statuses were behind. Those are historical findings; `AI_NATIVE_ROADMAP.md` has since been updated by #110 on main. `COMPILER_ARCHITECTURE.md` still has older workspace/CLI descriptions; v0.9 has bounded integrated slices but no global GO.

Do not start later slices that depend on public contracts or source/tooling boundaries still open. CORE numeric work in #97 and AI-2 documentation through #110 are integrated. Refresh statuses from current main and PRs; keep release gates scoped to concrete capabilities. The official roadmap remains the authority; recommendations here are proposed prioritization only.

## Status definitions

`IMPLEMENTED` means code exists in main with supporting tests for the claimed subset. `PARTIAL` means only a bounded slice is implemented. `PLANNED` means a roadmap item with no implementation. `NEEDS EVIDENCE` means implementation exists but a required validation/claim is not supported. `ARCHITECTURAL RISK` means documented boundaries or status are inconsistent or not demonstrated. An open PR is never counted as implemented.

## CORE Language II

| Stage/goal | Main evidence and state | PR / dependencies | Blocker, deviation and next step |
|---|---|---|---|
| CORE-0 architecture/state audit | Implemented as `CORE_LANGUAGE_II.md`, but its baseline SHA and several observations are historical | Integrated doc; no current code PR | Re-run only targeted state checks when a related change lands; retain explicit implemented/partial/proposed labels |
| CORE-1 type/protocol foundation | `CORE_2_NUMERICS.md` and CORE docs describe staged decisions; inspect actual parser/semantics before claiming any unmerged item | prior CORE work integrated; current sequencing feeds generic nominal types and later methods | Depends on fixing duplicated builtin type/protocol registries and coordinating mirrored semantic/IR types, where still applicable. Do not duplicate active numeric/operator work |
| CORE-2A fixed-width integers/operators | Fixed-width integer types, checked conversions/arithmetic, and several operator slices are integrated. Bitwise operators and shifts are integrated via #97; the current `main` merge is `1b88ca44` | #97 integrated into current main; it was open in the initial research snapshot | Treat #97 as integrated and check post-merge evidence through main CI. Do not infer v0.9/global release GO from slice integration. |
| CORE-2B float behavior/printing | Design/evaluation documents exist; state is split among integrated and upcoming slices | CORE-2 numeric docs; active work status not assumed from prose beyond main evidence | Reconcile approved D9/D10/D4 behavior with actual code/tests after active work. Avoid duplicating floating printing or arithmetic implementation |
| Generic nominal types, protocol methods, `Self`, extensions | `CORE_LANGUAGE_II.md` feature matrix marks many as absent/proposed; current AST/analyzer should be treated as authority | later CORE stages | Depends on generic type identity, protocol requirement representation, coherence and mutating receiver semantics. Implement in ordered slices after numeric work, not simultaneously in unrelated MAIN branch |
| `Hashable`, `Set`, `Dictionary`, general collection iteration | Not present as complete public types/features in main | Later CORE stages, with nested mutation and ownership dependency | Do not elevate because common in other languages. Define hash/equality/float normalization and nested mutation first |
| Typed errors/catch, closures, iterators, switch expressions, `defer` | Mostly planned/open; existing throws, Result and task errors cover a limited subset | CORE stages in `CORE_LANGUAGE_II.md` | Ownership/control-flow and diagnostic dependency. Preserve distinction between traps and recoverable errors. No prerequisites skipped by later work should be hidden |
| `Bytes` | Public independent type is a direction in CORE docs, not implemented in main | IO3-B2 design is now merged; public semantics remain CORE work | CORE must define Copyable/value semantics, mutability, slices, borrowing, transfer, and storage-independent contract before implementation. No API implementation authorized by the proposal |

## AI-Native

| Stage | Objective/status | Main evidence / PR | Dependencies, deviation and next step |
|---|---|---|---|
| AI-0 | Audit and architecture principles — done as documentation | `AI_NATIVE_ROADMAP.md`, AI-0/1 report | Good principles; do not duplicate with a second compiler or syntax before evidence |
| AI-1 | Token and CLI baseline — partial | `benchmarks/ai-native/`, reports | Existing tokenizer baseline is a formatting/sample characterization, not agent productivity. Need cross-language and held-out agent tasks before grammar claims |
| AI-2 | Semantic index/queries — partially integrated, with later draft work | `ashe-query`, `ashe symbols` and generated-module support from #104 are integrated; #110's design/documentation work is integrated. Draft #114 proposes top-level references at head `96e37f1c75f0fc138f9a8ce1f95ed0d11178f9d0`; it is not integrated evidence | Keep `symbols` as a semantic query, not syntax. #114 is independent of cleanup/ownership decisions; assess its package type-resolution finding on its own PR. |
| AI-3 | Budgeted context | Planned, no full tool in main | Depends on query contracts and measured context usefulness. Do not duplicate IDE index |
| AI-4 | Lossless CST/formatter/source maps | Planned, no lossless CST today | Depends on stable human grammar and CORE input; trivia loss is current. Avoid adopting Rowan/Salsa without fit measurements |
| AI-5 | Agent representation | Planned, no grammar selected and no second frontend | Depends on AI-4 and held-out agent-task evidence. No Caveman/extension/authority decision implied |
| AI-6 | Structured edits/refactoring | Planned | Depends on semantic provenance, stale-edit rejection and trivia preservation |
| AI-7 | Incremental queries/tests | Planned | Depends on baseline edit workload, sound invalidation and clean-analysis equivalence |
| AI-8/9 | MCP/LSP/integrated evaluation | Planned | Depends on stable query and source-map contracts, not solely a JSON command |

## IO and runtime

| Stage | Objective/status in main | Evidence | Dependency/blocker/next step |
|---|---|---|---|
| v0.4 async/tasks | Bounded taskgroup/Future behavior integrated | `CONCURRENCY.md`, runtime release report and tests | Actor/channel/timeout and broader external cancellation remain deferred; do not reopen without defect |
| IO0 | Provider boundary contract integrated | `V0.9_IO0_PROVIDER_CONTRACT.md`, executor/memory contract | Boundary is documented and tested in current bridge, but full replacement by another provider is not demonstrated |
| IO1 | External wake sink slice integrated | IO docs/reports | Retained callbacks after retirement are explicitly constrained; only providers satisfying lifetime/ack contract are eligible |
| IO2 | Bounded Tokio timer provider integrated | Roadmap and report | Limited GO for documented timer provider; direct provider scale data is not global Ashe workload evidence |
| IO2.5 | Frame index, bounded provider admission, hardening integrated | `IO2.5_SCALE_STUDY.md` | Finite measured scope; not a global socket or total-memory bound |
| IO3-A | HTTP design gate integrated | `IO3_HTTP_DESIGN_GATE.md` | Private GET provider is implemented in a bounded path; no public HTTP API yet |
| IO3-B1 | Private HTTP/1 GET and hardening integrated | IO3-B1 report | Limited provider evidence, not public HTTP/streaming/POST/JSON or a global v0.9 GO |
| IO3-B2 | Bytes + provider-neutral HTTP proposal now integrated via PR #87 | `IO3_B2_BYTES_HTTP_API_DESIGN.md`, `IO3_B2_CORE_IO_HANDOFF.md`; merge `785d2e2` | Proposal only. The old `ROADMAP.md` text still calls #87 open and the AI/IO snapshots are stale. Next: align with CORE's actual decisions, then a separately authorized functional design/implementation gate |
| Async compile optimization | Cleanup/throws/DWARF work integrated in #71/#74/#81/#86 | `IO3_ASYNC_COMPILATION_SCALING.md`, `ASYNC_CLEANUP_DWARF_RESEARCH.md`, `performance.md` | Historical measurements do not automatically characterize latest main. No current significant regression demonstrated; don't reopen campaign without need |
| Global v0.9 | Not approved | `ROADMAP.md`, checklist | Must not be inferred from bounded slice GO or documentary #87 merge |

## Architecture modularity

| Area | Goal and actual state | Evidence | Gap / priority |
|---|---|---|---|
| One semantic language/multiple representations | Documented proposal; one human frontend implemented | `COMPILER_ARCHITECTURE.md`, `AI_NATIVE_ROADMAP.md`, AST/parser crates | Keep principle; no agent grammar or frontend yet. `Span` is reused for provenance and Analysis keys |
| Frontend/backend separation | Implemented at crate level | Cargo manifests; no lexer/parser dependency on LLVM | Strong current boundary; retain |
| Typed IR | Implemented for subset | `ashe-ir` and codegen | One current IR/backend. LLVM text is not a public ABI |
| Incremental compilation | Not implemented for Ashe programs | Cargo incremental only builds Rust workspace | Planned in AI-7; get workload/invalidation evidence first |
| Component substitution | Contracts for candidate boundaries exist; replacement not demonstrated except tests/mocks | `SUBSTITUTABLE_COMPONENTS.md`, `EXECUTOR_AND_MEMORY_CONTRACTS.md` | Mark “documented”, not “substitutable”; add conformance tests with each actual second provider/backend |
| Source maps/CST | No lossless CST, source maps beyond current spans/module maps | lexer/parser/AST code | Planned AI-4; do not invent persistent IDs early |

## Interoperability

| Stage | State/evidence | Dependency and next step |
|---|---|---|
| C scalar ABI and Rust wrappers | Implemented bounded subset, tested real consumers | Keep experimental, not stable ABI |
| Swift consumer | One generated C module slice integrated | Does not establish general Swift ABI or interop |
| Rust library bridging | bounded generated bridge/discovery slices integrated | no arbitrary crate/API import; generated output is still limited |
| Kotlin/Android, C++/general bindings | Planned | Requires target toolchains, allocator/error/async contracts and real consumer tests |
| HTTP public API and `Bytes` | Design proposal integrated; not implemented | Depends on CORE semantic approval for `Bytes` and IO operation/resource contract. Tokio/Reqwest remain replaceable implementation choices |
| Stable ABI | Deferred to v1.0 policy | Do not freeze layout now |

## CI/CD

| Gate | Main evidence | State / gap |
|---|---|---|
| Workspace CI | `.github/workflows/ci.yml`; PR #103 moved Fedora to main/manual; Ubuntu check on PR | CI coverage changed deliberately: PR CI is Ubuntu plus applicable checks; Fedora runs on main/manual. No macOS hosted runner |
| Frontend fuzz | `.github/workflows/fuzz.yml`, `fuzz/` targets | lexer/parser/package-manifest hosted Linux targets. These do not fuzz semantic ownership or async runtime exhaustively |
| Architecture layering | PR #92 checker in scripts/workflow | Static dependency graph checks, includes positive/negative controls in the tool; verifies workspace Cargo metadata, not all runtime/link behaviors |
| Nested IO bridge | PR #94 checker from nested manifest/lock | Checks nested bridge dependency graph; does not establish runtime substitution, full packaged artifact selection, or all provider semantics |
| Security | sanitizer workflows/tests and GitGuardian in PR where configured | Sanitizer platform/tool support is partial; tests are finite evidence |
| Performance | checked-in scripts/reports | Not a pass/fail workflow by default; expensive benchmarks should remain local and reproducible |
| Release gates | `release-gates.md`, version checklists | Correctly distinguish technical GO from release/tag; reconcile stale checklist references before any version closeout |

## Security

| Guarantee | State | Evidence and limit |
|---|---|---|
| Memory-safe subset | Implemented/tested in bounded routes; not a universal formal guarantee | ownership audit, tests and sanitizer suites; coverage is finite |
| FFI safety | Explicit C scalar and adapter contracts | foreign ABI is experimental; foreign code and Rust cdylib internals may not be sanitizer-instrumented |
| Arithmetic/bounds | Specified traps/checked operations for implemented integer types | tests must track active integer type matrix; never weaken guards for speed |
| Concurrency safety | structured ownership and cancellation rules in bounded slice | non-atomic RC is not general thread-safe; broader parallel/shared state deferred |
| TLS | normal verification in private HTTP adapter | do not fix trust-store problems by disabling verification |
| Build/cache security | deterministic local lock graph and generator fingerprints; some source/identity limits remain | no remote package registry. Cross-worktree/remote cache policy not a current global guarantee |
| Supply chain | license checks and locked Rust deps | no full software bill of materials/security audit claim |

## Performance

| Area | State | Gap and priority |
|---|---|---|
| CLI warm/cold and workspace | Baselines in `performance.md` | Historical tool versions/commits; update only when comparison is actually needed |
| LLVM/Clang async | Evidence across #71/#74/#81/#86 | Separate DWARF/no-DWARF and integrated user-visible CLI from stage improvements; avoid re-running campaign absent regression |
| Generic specialization | Past measured index fix | No reason for generic interning now |
| Runtime | Bounded IO timer and HTTP tests/measurements | End-to-end operation-count, network and HTTP latency require controlled fixtures; don't infer from direct provider microbenchmark |
| Binary size/distribution | Conditional linking and several consumer sizes recorded | Public HTTP architecture remains future; no blanket archive/link redesign until public feature exists |
| Allocation/memory | RSS and some allocation probes | Not complete allocation counts across project workloads. Use external profilers when relevant |

## Release governance

v0.1–v0.8 have recorded technical closure for bounded scopes, not necessarily published releases. v0.9 checklist remains proposed; all checks should be tied to exact candidate SHA and stated platform. v1.0 checklists remain largely unverified. No current evidence authorizes a global v0.9 or stable-language promise. See `release-gates.md`, `releases/v0.9.0-checklist.md`, and `releases/v1.0.0-rc-checklist.md`.

## Dependency and ordering graph

```text
CORE numeric/type/ownership contracts ──> public Bytes contract
                                           │
IO0 executor/provider/memory contract ────┴──> public HTTP library design
                                                  │
                                            buffered GET/POST slice
                                                  │
                                            streaming later, only after
                                            pull/backpressure/cancel proofs

AI-2 semantic query ──> AI-3 context ──> AI-4 lossless/source maps
                                      └─> AI-5 second representation (evidence)
AI-4 + AI-2 ──> AI-6 structured edits
measured edit workload ──> AI-7 incrementality ──> AI-8 LSP/MCP

CI layering and nested-bridge checks are validation support, not substitutes
for semantic or runtime contract conformance.
```

The main ordering risk is starting public HTTP before Bytes/ownership decisions, or starting cross-syntax editing/identity before source provenance exists. Current roadmap ordering is broadly appropriate. Numerical work in #97 is integrated. AI-2 work in #104/#110 is integrated within its recorded bounds; open #114 is a references proposal, not AI-3 or a second frontend.

## Contradictions and documentation drift

1. `ROADMAP.md`'s IO3-B2 paragraph still says PR #87 is open and cites older snapshot bases; #87 merged at `785d2e2` before this audit.
2. `AI_NATIVE_ROADMAP.md` and #104/#110 status passages below reflect earlier snapshots. #110 is integrated at `main@8117365`; draft #114 is current open work and remains unintegrated.
3. `COMPILER_ARCHITECTURE.md` includes old CLI command/runtime statements that conflict with current workspace and `STATUS.md`.
4. A number of stage reports cite historical baselines and aren't current-main performance measurements; this is acceptable when clearly labelled, but must not be summarized as a current cumulative result.

These are documentation reconciliation tasks, not reasons to alter active PR branches from this research.

## Sources

- Main `1b88ca4`, `docs/ROADMAP.md`, `STATUS.md`, `CORE_LANGUAGE_II.md`, `CORE_2_NUMERICS.md`, `AI_NATIVE_ROADMAP.md`, `INTEROPERABILITY.md`, `IO3_*`, release checklists.
- PR evidence in the original audit snapshot: #97 was integrated and #104 was open at `44c78c75f4d85f07995c11df33fcb3a425e11b2e`, based on `main@1b88ca4`. At integration, #104/#110 are integrated, #113 is integrated, and draft #114 is open at the head recorded in [`README.md`](README.md). PR heads/checks can advance independently of this research branch.
- CI and architecture scripts: `.github/workflows/`, `scripts/check_architecture.py`, `scripts/test_check_architecture.py`, nested IO bridge validation from its generated manifest/lock.

## Open questions

- Which official documentation status rows still need reconciliation after #110/#113 and the current #114 PR state?
- What evidence is the owner willing to require before a component is called substitutable?
- Which v0.9 gates remain release requirements and which are proposals that should be removed or deferred?

## Phase 2: roadmap reconciliation and capability readiness

**Current baseline at this research integration:** integrated `origin/main` `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`. No official roadmap file is changed by this research. Historical statuses are labeled; #114 is not treated as implementation.

### High-level opportunity matrix

| Capability / problem | Reference evidence | Current Ashe code | Exact roadmap/document route | Status | Recommendation / dependency |
|---|---|---|---|---|---|
| Safer memory and ownership | Rust survey R1 says correctness/bug-free software is a leading employer reason; developer learning friction appears in Q1/Q2. | `ashe-semantics`/IR has tested move, whole-binding borrow and cleanup subsets; not full place/region/async borrowing. | `ROADMAP.md` v0.3; `CORE_LANGUAGE_II.md` ownership/borrow phases; `MEMORY_MODEL.md` | PARTIAL | Continue finite CORE slices and diagnostic quality. Depend on place/region and lifetime proofs before public broader borrowing. |
| Fast edit-to-diagnostic and build | Rust focused survey R2: incremental rebuild and type-check/IDE/clean CI are different bottlenecks. | CLI full-path compiler; no Ashe-program incremental query engine; `ashe-query` returns top-level symbols. | `AI_NATIVE_ROADMAP.md` AI-2, AI-3, AI-7; `ENGINEERING_GUIDELINES.md` §2.1; `benchmarks/README.md` | NEEDS EVIDENCE / PLANNED | Build representative edit workload first; then AI-7 invalidation. Phase metrics are prerequisite, not a new user-facing feature. |
| Useful debuggability | Rust debugging survey R4 reports async stepping/stack trace needs; code emits line tables only in the implemented slice. | DWARF exists; per-variable/type/async variable fidelity not generally established. | `ENGINEERING_GUIDELINES.md` §2.7; `ROADMAP.md` cross-cutting Debug info | PARTIAL | Validate actual Debug/Release stepping and variable state before changing backend. Depends on source provenance and IR mapping. |
| Shared semantic model for multiple source representations | Rust/Go/Stack Overflow evidence indicates diagnostics, code comprehension and assist matters; none directly proves an agent syntax wins. | One human parser; `Analysis` is keyed partly by `Span`; `ashe symbols` query is integrated and top-level. | `AI_NATIVE_ROADMAP.md` ADR-001/002 and AI-4–AI-7; `COMPILER_ARCHITECTURE.md` syntax proposal | ARCHITECTURAL PREPAREDNESS PARTIAL | Keep semantic-first. AI-4 source maps/CST, then measured AI-5. Never duplicate type, ownership or semantic passes. |
| Public binary `Bytes` / HTTP | APIs in Rust/Swift/Go/Kotlin are mature; user research supports interop/resources but no survey establishes one preferred Ashe surface. | IO3-B2 proposal merged; not public implementation. | `ROADMAP.md` IO3-B2; `IO3_B2_CORE_IO_HANDOFF.md`; `EXECUTOR_AND_MEMORY_CONTRACTS.md` | DESIGN | CORE ownership/value decisions -> buffered requests/responses -> streaming only after pull/backpressure/cancel contracts. No provider requirement. |
| Provider-neutral runtime | Go respondents value deployability/toolchain; Rust has interop/debug concerns. | Tokio/Reqwest private implementation behind IO bridge; only one current production provider, generated executor partly coupled. | `V0.9_IO0_PROVIDER_CONTRACT.md`; `EXECUTOR_AND_MEMORY_CONTRACTS.md`; `SUBSTITUTABLE_COMPONENTS.md` | DOCUMENTED, NOT DEMONSTRATED | Reusable provider contract suite can prove future candidates; a second passing implementation is required for “substitutable.” |
| Reproducible package ecosystem | Go survey G1 says library/docs gaps can outweigh core language barriers; R2 identifies CI cost. | Local package graph/lock; no remote package registry; dependency contents/identity guarantees are bounded. | `ROADMAP.md` v0.5 and deferred backlog; `PACKAGES_AND_MODULES.md` | PARTIAL | Improve deterministic local workflow first. Remote registry/source identity needs separate security design. |
| AI reviewability/productivity | SO S1: 66% frustration with near-correct AI outputs; 16.3% say generated code is hard to understand. | AI-2 semantic symbol query exists; no contextual editor/structured edit/incremental test service. | AI-3 through AI-9 in `AI_NATIVE_ROADMAP.md`; `AI_NATIVE_DESIGN.md` | PLANNED | Semantic context, source maps, precise edits, tests. A second syntax remains conditional on held-out task success and precision. |
| AOT native pipeline | Rust/Go reports value performance/deployment but are not comparable benchmarks. | textual LLVM IR + Clang/host linker. | `ROADMAP.md` v0.1, v0.9, v1.0; `COMPILER_ARCHITECTURE.md` | IMPLEMENTED SUBSET | Keep; LLVM is an implementation detail. Do not infer ABI or universal target support. |
| Faster dev backend / JIT | HN production reports show compiler latency attracts engineering investment; not evidence for Ashe workload. | No JIT or second backend; `ashe-ir` is a structural input seam only. | `ROADMAP.md` deferred features; `COMPILER_ARCHITECTURE.md` | DEFERRED / NOT REJECTED | Prepare IR conformance only as an actual alternative is considered. Require Clang dominance in representative edit-to-executable profile. |
| MLIR / dialect framework | LLVM ecosystem offers MLIR for multi-domain staged lowerings; no Ashe need evidenced. | One internal typed IR, one low-level LLVM backend. | `ROADMAP.md` deferred work; no specific phase | NOT PLANNED | Don't design a dialect framework. Revisit only after multiple live dialect/target pipelines produce duplicated transformations. |
| Macros | Swift/Rust have macros; Swift Forums pitches show compile-time generation interest, not universal demand. | No language macro expansion/hygiene model; external generated bridges exist. | `ROADMAP.md` deferred macros paragraph and compiler architecture; package/tool generation is current alternative | DEFERRED | Keep external tool/package generation. Reopen only with a user workload external tools cannot address; then define hygiene, source origins, deterministic output and resource limits. |
| Persistent node IDs | AI-4/6/7 need correspondence for sources/edits; current `Analysis` uses `Span`. | Top-level query `SymbolId` only; no general or persistent node ID. | `AI_NATIVE_ROADMAP.md` AI-4/6/7; `COMPILER_ARCHITECTURE.md` identity alternatives | OPEN / NOT PREPARED | No IDs now. Define source-snapshot and correspondence tests before deciding snapshot-local vs persistent identities. |
| Full formal verification | Rattle provides proof techniques but is a constrained unmaintained research preview with trusted frontend/proof limitations. | Typed IR and finite safety tests, but no formal semantics/proof backend. | `acceptance-tests.md`; `ENGINEERING_GUIDELINES.md` safety and finite matrices | NOT PLANNED | Adopt invariant tables/translation validation in tests. Don't add dependent types or claim formal verification. |
| Agent-oriented syntax | No survey source here establishes a broad preference for second syntax; token counts are not task quality. | No alternate frontend. | `AI_NATIVE_ROADMAP.md` AI-5 | PLANNED, CONDITIONAL | AI-4 and held-out task protocol required; no grammar or source-authority decision now. |

### Roadmap order constraints

1. Finish the agreed numeric/type work already integrated or in CORE's current branch before implementing later operations that depend on those semantics; the current main includes #97. This is a sequencing fact, not a new feature request.
2. For additional ownership/borrowing, define source diagnostics and negative tests with the owning CORE slice before growing APIs that rely on those guarantees. `Bytes` implementation depends on a public value/ownership contract.
3. For HTTP, implement neither public buffered API nor streaming without `Bytes` and IO provider/resource/cancellation contracts. Streaming has stronger backpressure and lifecycle dependencies than buffered body handling.
4. For AI-3/AI-5/AI-6/AI-7, establish symbol/query identity and per-snapshot provenance first. AI-2 top-level symbols are not persistent AST identities.
5. For new backend/JIT, preserve the shared IR and prove semantic/ownership conformance before optimizing developer latency. Do not add MLIR as a prerequisite.
6. Tooling and distribution reliability are adoption dependencies. Surveys support docs, libraries, toolchain, and deployment as practical concerns; this favors finishing existing slices over inventing more language syntax.

### Contradictions and recommended official-doc corrections (proposal only)

| File and location | Current contradiction at main baseline | Proposed correction (not applied) | Evidence needed before official edit |
|---|---|---|---|
| `docs/ROADMAP.md` v0.9 IO3-B2 paragraph (near lines 102–103) | Calls #87 an open design PR although #87 was merged into main (merge `785d2e2`). | Describe the merged proposal and state explicitly that it does not authorize implementation; update snapshot base if still useful. | Verify current IO3 documents and merge commit. |
| `docs/AI_NATIVE_ROADMAP.md` status/AI-2 rows | At `main@1b88ca4`, phase 0b was a pre-#104 snapshot; that audit recommendation is historical. #110 later updated and integrated AI-2 design/documentation at `main@8117365`. Draft #114 now proposes top-level references and is not integrated. | Read the current official status in main and keep the open #114 implementation distinct from integrated behavior. | Refresh exact PR head, base and checks before any later status change. |
| `docs/COMPILER_ARCHITECTURE.md` current/planned workspace (§ “Current and planned workspace”, near lines 41–61) | Diagram includes `ashe-runtime` as implemented and old CLI commands; actual `cargo metadata` has no `ashe-runtime` crate. | Replace with the actual workspace graph and mark bundled runtime support as generated C/LLVM/CLI components, not an independent crate. | Confirm Cargo graph and current CLI source. |
| `docs/COMPILER_ARCHITECTURE.md` § Responsibilities | Some paragraphs describe parser/semantics/runtime boundaries as if intended seams are interchangeable; actual facts show AST direct traversal, span-keyed analysis, generated executor and one IO provider. | Add “boundary documented vs demonstrated” matrix and actual coupling limits, linking `SUBSTITUTABLE_COMPONENTS.md`. | Validate exact code against current main; no alternative implementation exists. |
| `docs/AI_NATIVE_ROADMAP.md` AI-7 | Correctly defers persistent IDs; do not alter it to introduce persistent identity as an architecture requirement. | Keep decision open; add only snapshot-local provenance and clean-vs-incremental conformance acceptance if the owner agrees. | AI-7 design gate; no ID schema selected. |

These recommendations are for a future separately authorized documentation change. This branch does not alter `ROADMAP.md`, `AI_NATIVE_ROADMAP.md` or `COMPILER_ARCHITECTURE.md`.

## Phase 3: gaps found by running the compiler

**Historical state on 2026-12-27:** `origin/main` was `d894672`. #106 had merged, #107 (float printing) was open, and #104 was a draft at that snapshot. #104/#107/#110 later integrated before this report's current baseline; draft #114 is the current open PR at integration. Refresh remote state before reuse. Evidence is in [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

| Gap | Roadmap state | Proposed place | Depends on |
|---|---|---|---|
| Quadratic synchronous cleanup | Not recorded | Defect fix now | Nothing |
| Trap reason, location, and flush | Observation in `CORE_2_NUMERICS.md` | Diagnostics work | Nothing |
| Unary minus precedence | Documented as current | Owner decision before CORE-3 | Owner |
| Parser recovery and depth limit | `COMPILER_ARCHITECTURE.md` lists recoverable parse errors as a duty; no stage or depth limit found | Before a language server | Nothing |
| Enum storage | Open question | Before exporting enums | Nothing |
| Error conversion in `try` | Not found; CORE-6 covers only catch and rules out error unions | With CORE-6 | Owner |
| Non-copyable resource type | `deinit` is in "Later" and waits for reference types | Before public streaming I/O | CORE-4 methods; owner |
| IR form for ownership | Not found | Decision before CORE-9 and CORE-12 | Result of the cleanup fix |
| String building and output | Not found | With standard library work | Nothing |

**Order changed.** `deinit` need not wait for the reference-type decision: a non-copyable struct can have a destructor without shared references. AI-7 can stay late, because analysis is not the current bottleneck.

**Earlier findings.** Documentation drift and the CORE, `Bytes`, and HTTP order are CONFIRMED.

## Phase 4: exact contrast for each new finding

Checked against `origin/main` `1bd8b21393bde5621a15779b0ab7352fcee4a2fd` on 2026-12-27. At that snapshot #104, #106, #107, and #108 had merged; #110 (AI-2 slice 2) was an open draft. #110 later integrated at `8117365`; draft #114 is open at current integration. This is a proposal and changes no official roadmap. Causes are in sections 15 and 16 of [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

### Where each finding stands

| # | Finding | Current state | Official document and section | Phase | Already planned? |
|---:|---|---|---|---|---|
| 1 | Quadratic cleanup on early exits | Defect in `main` | None. `CORE_LANGUAGE_II.md` §3.9, §8, §9 builds `defer` on it; `ASYNC_CLEANUP_DWARF_RESEARCH.md` covers async only | None | No |
| 2 | Silent traps | Works as documented | `CORE_2_NUMERICS.md` Appendix A calls it "an observation for the diagnostics work"; §14.4 and §15 record it as existing behavior | None named | Noted, not scheduled |
| 3 | Unary minus | Implemented and documented | `SYNTAX.md`; `CORE_2_NUMERICS.md` §6.3 does not list it as a decision | Before CORE-2B-2 (`%`) | No |
| 4 | Enum storage | Sum of all cases | `OPEN_QUESTIONS.md`, language question 5 | None | Open question |
| 5 | String building and output | C stream; one call per byte | `reuse-decisions.md`, "IR/backend", records stdio as the choice | None | No |
| 6 | No in-place text append | Interpolation only | Not found | None | No |
| 7 | Text-only errors, no conversion | Exact match | `CORE_LANGUAGE_II.md` §3.5; decision 7 excludes unions | CORE-6 | Typed `catch` only |
| 8 | Non-copyable type with destructor | Copies allowed; no destructor | `CORE_LANGUAGE_II.md` §3.9 and §11 "Later"; `ROADMAP.md`, "Deferred feature backlog"; `IO3_B2_CORE_IO_HANDOFF.md` §10, question 4 | Later | `deinit` yes; non-copyable no |
| 9 | Ownership lowering split across IR and backend | Works | `COMPILER_ARCHITECTURE.md`; `OWNERSHIP_AUDIT.md` | None | No |
| 10 | Parser recovery and depth | Stops at first error; can overflow | `COMPILER_ARCHITECTURE.md`, parser duties | None | Duty stated, no stage |
| 11 | Related locations in diagnostics | One location per error | `DIAGNOSTICS.md`, schema version 1; `ENGINEERING_GUIDELINES.md` §2.8 | None | Not found |
| 12 | Growth tests and random differential tests | Async growth and input fuzzing only | `ENGINEERING_GUIDELINES.md` §5; `fuzz/README.md` | Cross-cutting | Partly |

### What to do about it

| # | Change priority? | New phase? | Depends on | Risk of waiting | Risk of acting too early |
|---:|---|---|---|---|---|
| 1 | Yes, first | No. Defect fix | Nothing | Ordinary functions take 20 s to build; `defer` multiplies it | A wrong merge double-frees. Needs the tests in 15.1 |
| 2 | Yes | No | Tests that expect silence must change | Every failure is harder to find; tools adapt to silence | Message format becomes a contract. Mark it unstable |
| 3 | Yes, decide now | No | Owner | Each new program can depend on it | Very low: only trap cases change |
| 4 | Yes, before exported enums | No | Backend only | Layout leaks into bindings; heavy syntax trees | Low if niches wait |
| 5 | Moderate | No | Coordinate with CORE-2B float text | None structural; easy later | Low |
| 6 | Moderate | Small library slice | Method syntax (CORE-4) or built-in, as arrays have | Users write quadratic loops | Fixing an API before methods exist |
| 7 | Decide with CORE-6 | No. Widen CORE-6 to a typed error value | Owner | Libraries hide causes in strings | Freezing a spelling before layered code exists |
| 8 | Yes: design now, build before streaming | Yes, a small one: "resource types, stage 1" | 1; owner; IO handoff question 4 | Public I/O ships handles that can be copied | Hard cases (generics, async) enter the design |
| 9 | With 1 | No | 1 | Each new exit kind adds backend cases | A full control-flow IR before its consumers |
| 10 | Yes for depth, moderate for recovery | No | Nothing | Crashes on generated input; blocks editors | False follow-on errors |
| 11 | Moderate | No | Schema change | People and agents guess at the other half of the error | Fixing a schema before two consumers exist |
| 12 | Yes, with 1 | No | Nothing | The next growth defect is also invisible | None significant; keep it off timed CI |

### Order

```text
1 cleanup tree + 12 growth and random tests + 9 explicit ownership in IR
   ├─▶ CORE-12 defer
   └─▶ 8 resource types, stage 1 ─▶ public streaming I/O
3 unary minus ─▶ CORE-2B-2 (%)
7 typed error value ─▶ CORE-6 ─▶ conversion in try
4 enum storage ─▶ any exported enum
2, 5, 10, 11 are independent
```

The Phase 3 table said unary minus should be decided before CORE-3. CORE-2B-2 comes earlier and adds `%`, so that is the better deadline.
