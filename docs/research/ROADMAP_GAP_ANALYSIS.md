# Roadmap gap analysis

**Audit baseline:** integrated `origin/main` `0c8ba5dc7c14e788f4c428929869b5280eea943b`, 2026-12-27. Open PRs #97 and #104 are recorded as work in flight, not as main evidence. This document does not alter official roadmaps.

## Executive summary

Most major feature families are already represented in the official roadmaps. The strategic problem is less “missing roadmap ideas” than accurate state, finite acceptance gates, and dependencies. In particular: CORE-2A-2 is still an open PR; AI-Native docs do not reflect the active AI-2 phase 0b PR; the ROADMAP description of IO3-B2/#87 is stale after #87 was merged; `COMPILER_ARCHITECTURE.md` has stale implementation notes; and v0.9 has bounded integrated slices but no global GO.

Do not start later slices that depend on public contracts or source/tooling boundaries still open. Finish CORE's numeric integration, update AI-2 status as #104 lands or changes, reconcile IO3-B2 after the document merge, and keep release gates scoped to concrete capabilities. The official roadmap remains the authority; recommendations here are proposed prioritization only.

## Status definitions

`IMPLEMENTED` means code exists in main with supporting tests for the claimed subset. `PARTIAL` means only a bounded slice is implemented. `PLANNED` means a roadmap item with no implementation. `NEEDS EVIDENCE` means implementation exists but a required validation/claim is not supported. `ARCHITECTURAL RISK` means documented boundaries or status are inconsistent or not demonstrated. An open PR is never counted as implemented.

## CORE Language II

| Stage/goal | Main evidence and state | PR / dependencies | Blocker, deviation and next step |
|---|---|---|---|
| CORE-0 architecture/state audit | Implemented as `CORE_LANGUAGE_II.md`, but its baseline SHA and several observations are historical | Integrated doc; no current code PR | Re-run only targeted state checks when a related change lands; retain explicit implemented/partial/proposed labels |
| CORE-1 type/protocol foundation | `CORE_2_NUMERICS.md` and CORE docs describe staged decisions; inspect actual parser/semantics before claiming any unmerged item | prior CORE work integrated; current sequencing feeds generic nominal types and later methods | Depends on fixing duplicated builtin type/protocol registries and coordinating mirrored semantic/IR types, where still applicable. Do not duplicate active numeric/operator work |
| CORE-2A fixed-width integers/operators | Fixed-width integer types, checked conversions/arithmetic, and several operator slices are integrated. Bitwise operators and shifts are in open PR #97, not main | #97 head `59972e9`; base main `0c8ba5d`; not integrated at audit | Finish review/CI and integrate before claiming full CORE-2A-2. At final recheck, Ubuntu and all three fuzz targets passed; Fedora was skipped by the main-only policy; no review decision was recorded. No intervention from this research |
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
| AI-2 | Semantic index/queries — partially integrated | `ashe-query`, `ashe symbols` in main; PR #104 adds generated bridge discovery | `AI_NATIVE_ROADMAP.md` still says 0b unimplemented/unauthorized and lists older PR state. Update after #104 resolves. Existing `symbols` is a query, not syntax |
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

The main ordering risk is starting public HTTP before Bytes/ownership decisions, or starting cross-syntax editing/identity before source provenance exists. Current roadmap ordering is broadly appropriate. Numerical work in #97 should land/review before later CORE work that relies on those integer semantics. AI #104 is limited phase 0b; it must not be confused with AI-3 or a new frontend.

## Contradictions and documentation drift

1. `ROADMAP.md`'s IO3-B2 paragraph still says PR #87 is open and cites older snapshot bases; #87 merged at `785d2e2` before this audit.
2. `AI_NATIVE_ROADMAP.md` predates the open PR #104 and says phase 0b is not implemented/authorized; current PR is open, draft and on main.
3. `COMPILER_ARCHITECTURE.md` includes old CLI command/runtime statements that conflict with current workspace and `STATUS.md`.
4. A number of stage reports cite historical baselines and aren't current-main performance measurements; this is acceptable when clearly labelled, but must not be summarized as a current cumulative result.

These are documentation reconciliation tasks, not reasons to alter active PR branches from this research.

## Sources

- Main `0c8ba5d`, `docs/ROADMAP.md`, `STATUS.md`, `CORE_LANGUAGE_II.md`, `CORE_2_NUMERICS.md`, `AI_NATIVE_ROADMAP.md`, `INTEROPERABILITY.md`, `IO3_*`, release checklists.
- Current open PR list: #97 `59972e9` (CORE bitwise/shifts); #104 `7420aaf` (AI-2 generated modules), both based on main; read only during this audit. At final recheck #104's Ubuntu check was still in progress and its three fuzz targets passed; no review decision was recorded. PR heads/checks can advance independently of this research branch.
- CI and architecture scripts: `.github/workflows/`, `scripts/check_architecture.py`, `scripts/test_check_architecture.py`, nested IO bridge validation from its generated manifest/lock.

## Open questions

- When will the official documentation status rows be reconciled to #87, #104, #103 and current main?
- What evidence is the owner willing to require before a component is called substitutable?
- Which v0.9 gates remain release requirements and which are proposals that should be removed or deferred?
