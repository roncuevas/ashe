# #102 U7 — Final access-policy audit and integration gate

**Audit base:** `65341a5bcfa2e95901fe4182835232a01b94a44c` (current main)
**Scope:** implementation audit of U1–U6, D1–D8 traceability, and testable gates for future MCP, LSP, and AI-8 work.
**Protocol status:** this audit found no MCP server, MCP transport adapter, LSP server, or LSP workspace service in the workspace. U6 is policy composition and query-path preparation, not protocol integration.
**Disposition:** internal policy-aware query infrastructure is present with documented limits. This audit does not close #102, approve AI-8, or authorize exposure to untrusted clients.

## Executive summary

The code at the audited `main` commit has one authorization decision type, `ashe_package::access_policy::AccessPolicy`. Package graph resolution, loader operations, and policy-aware semantic queries receive the same immutable request value. Resolver and loader tests observe denied manifest and source content reads, and query failures do not return a snapshot or partial semantic answer. Existing CLI entrypoints continue to use the permissive policy. `AccessPolicy::restricted_to_roots` narrows roots while preserving the grant set, including an intentionally unrestricted grant set when called on a permissive policy.

The implementation is a logical path-containment MVP. It is not an object-bound filesystem authorization mechanism, OS sandbox, or defense against an actor that changes symlinks or filesystem objects between checks and opens. The public API also includes permissive compatibility entrypoints, a raw source reader, lockfile update operations, and a generated-module callback whose filesystem behavior is outside loader enforcement. A future service adapter must use only policy-aware query entrypoints, construct explicit server grants, treat callback providers as trust boundaries, and prohibit write/process/network capabilities.

No persistent, process-wide, positive, negative, metadata, diagnostic, or cross-request semantic cache was found. A `Snapshot` is nevertheless a public in-memory value that retains sources and derived facts and has no embedded request identity or policy. It may be retained and queried by its holder. The contract is that new requests load with their current policy; no present adapter enforces that lifecycle. Future adapters must not reuse a snapshot across request authorities. Already returned information cannot be revoked retroactively.

U6's `restricted_to_roots` correctness fix is covered at the policy and query levels: explicit grants remain unchanged, and the tests exercise root-only restriction of a permissive policy. This makes it especially important for a future server to start from explicit server grants, rather than treating a root-restricted permissive policy as server authority.

## Audit method and evidence labels

The audit inspected the code at the base above, including `AccessPolicy`, resolver and manifest loading, loader discovery/read paths, public query entrypoints, snapshot/facts storage, generated-module callbacks, CLI callers, and U1–U6 tests and reports. `main` advanced from U6 merge `87e100e365f1017ff4a591adc8095009e65d3e84` to the audit base through three #186 documentation-only commits. The incoming diff changes only `docs/CORE_3C_GENERICS_DESIGN.md` and `docs/CORE_3_GENERICS_DESIGN.md`; no source, policy, query, loader, tests, or U1–U6 contract changed. The worktree was fast-forwarded to this current main before the audit report was finalized. It did not modify functional code and did not attempt a hostile concurrent-filesystem race.

Evidence is labeled as follows:

- **Source-confirmed:** directly present in the audited source.
- **Test-demonstrated:** an existing automated test executes the behavior or observes the relevant operation boundary.
- **Inference:** a consequence of the code/API shape that was not demonstrated as an exploit.
- **Not implemented:** there is no code path to test yet.

No reproduced unauthorized disclosure or protocol exploit was found in this audit. Existing policy tests are adversarial controls, not evidence of an incident.

## D1–D8 traceability

| Decision | Implementation on audited main | Test evidence | Limit and residual decision |
|---|---|---|---|
| **D1 — CLI compatibility** | Legacy resolver, loader, snapshot, and query functions route through `AccessPolicy::permissive()` or equivalent compatibility calls. `ashe-context` and current CLI query flows remain permissive. | `permissive_cli_policy_keeps_external_local_dependencies`; workspace CLI and query regressions. | **Test-demonstrated.** No restrictive CLI flag or public configuration exists. An adapter must not use a legacy entrypoint for an agent request. |
| **D2 — Multiple roots** | Policies hold a set of roots. Component-aware containment and intersection retain only overlapping ancestor/descendant roots; disjoint scopes become empty. One root is the one-element case. | `root_scope_narrows_server_roots_without_changing_grants`, `empty_or_invalid_request_roots_do_not_grant_access_or_echo_paths`, query tests for multiple roots, outside dependencies, reduction, and concurrency. | **Test-demonstrated for normalized absolute paths.** Root canonicalization is a caller responsibility. Per-dependency grants remain a possible future extension, not implemented. |
| **D3 — MCP authority and consent** | U6 adds protocol-neutral `restricted_to_roots`; the code has no MCP adapter, server configuration, authentication, client lifecycle, or consent flow. | Unit/query tests prove an existing policy cannot have its roots widened by request roots. | **Composition mechanism demonstrated; protocol policy not implemented.** Server authority must exist first and carry explicit grants. `restrictive` constructs explicit grants; `permissive().restricted_to_roots(...)` intentionally allows all classes/operations under the resulting roots and must not be used as agent authority. Client roots alone are not permission. |
| **D4 — Linked manifests** | Under restrictive resolver policy, the effective `Package.ashe` destination must be a strict descendant of that package's canonical root and pass the policy, even if another authorized root contains it. Legacy CLI behavior remains unchanged. | `restrictive_policy_allows_internal_manifest_symlink_and_preserves_identity`, `restrictive_policy_allows_a_chain_of_internal_manifest_symlinks`, and `restrictive_policy_rejects_manifest_symlink_outside_its_package_even_if_authorized`. | **Test-demonstrated on Unix symlinks and current canonicalization behavior.** Windows symlink behavior and hostile races are not verified. |
| **D5 — Read classes and operations** | `FileClass` distinguishes Manifest, Source, Metadata, GeneratedModule, and ExternalInput. `FileOperation` distinguishes content read, directory enumeration, metadata, symlink resolution, existence, and discovery. Restrictive construction stores explicit grants; unmatched class/operation pairs deny. | `restrictive_policy_allows_only_explicit_class_operation_and_roots`; resolver and loader event/read instrumentation; generated-provider policy tests. | **Policy decision behavior demonstrated.** Callback providers can ignore the passed policy; their operations are not intercepted. Permission for a directory listing is distinct from permission to expose or consume discovered entries. No write/process/network grants exist in this contract. |
| **D6 — Read-only issue scope** | Resolver/query and restrictive loader paths authorize graph and semantic inputs. Policy-aware semantic queries use `LockPolicy::Ignore`. Restrictive loader `Write` is denied; `Verify` authorizes lockfile metadata before reading. | Loader lock-policy tests and query policy tests; the query path calls `load_project_sources_with_policy(..., LockPolicy::Ignore, ...)`. | **Read policy demonstrated for the query path.** `update_lockfile` is a separate public read/write helper without a policy parameter, and build/CLI APIs remain broader. Future MCP/LSP query adapters must not call write/build/run APIs. |
| **D7 — TOCTOU and isolation** | Callers check lexical and canonical destinations before ordinary filesystem operations. Denials are path-free. | Path, symlink, traversal, and no-content-read tests. | **Logical containment only.** Canonicalize-then-open remains racy. No handle-bound authorization, process isolation, write restriction, network restriction, or sandbox is implemented. Untrusted exposure needs a separate security gate. |
| **D8 — Request lifecycle and caches** | Policy values are immutable. Resolver, loader, and policy-aware query receive the same value. New query calls load again. No cross-request cache exists. A held snapshot is stable and can answer from its loaded bytes. | `concurrent_client_requests_keep_root_scopes_independent`, `a_new_restrictive_request_does_not_reuse_a_permissive_snapshot`, and `a_transitive_manifest_denial_returns_no_query_result`; fresh-load tests from U4/U5. | **Request behavior demonstrated; protocol lifecycle not implemented.** Permission reduction applies to later loads. Active requests are not automatically cancelled; old results cannot be recalled. A retained snapshot has no policy fingerprint or enforced request lifetime. |

## Architecture and authority flow

```mermaid
flowchart LR
  CLI[Existing CLI adapter<br/>permissive compatibility] --> Q[ashe-query]
  Future[Future MCP / LSP adapter<br/>not implemented] -->|one immutable request policy| Q
  Q -->|same policy value| L[ashe-loader]
  L -->|same policy| P[ashe-package graph resolver]
  P -->|manifest decisions| A[AccessPolicy<br/>single decision contract]
  L -->|source / metadata decisions| A
  L --> FS[Native filesystem]
  P --> FS
  L --> GP[Generated-module provider<br/>caller-supplied boundary]
  GP -. must consult same policy .-> A
  Q --> S[Snapshot and Facts<br/>in-memory request result]
```

The dependency direction is acyclic: query uses loader/package; loader uses package; a future adapter can use query. The compiler, resolver, and policy do not import MCP or LSP. `AccessPolicy` itself does not perform I/O or canonicalize paths. The actual filesystem decision sequence remains split by responsibility: policy decides whether a supplied class/operation/destination is permitted; resolver and loader establish routes, canonicalize, and perform the operation.

### Single authority and alternate paths

There is one policy decision implementation. The compatibility APIs are alternate *permissive* entrypoints, not a second policy engine:

| Surface | Policy-aware path | Compatibility/broader path | Future adapter rule |
|---|---|---|---|
| Package graph | `resolve_graph_with_policy` | `resolve_graph`; public `update_lockfile` | Use the policy-aware resolver; never call lockfile mutation from semantic queries. |
| Package discovery/name | `project_root_with_policy`, `package_name_with_policy` | `project_root`, `package_name` | Do not use the legacy functions on a restricted client request. |
| Loader | `load_for_source_with_policy`, `load_project_with_policy`, `load_project_sources_with_policy` | Corresponding legacy methods | Use policy-aware methods and an audited provider. |
| Raw source | No policy-bound reader API; loader authorizes before its internal `read_source` call | Public `read_source` and `decode_source` | Do not expose raw reader to a protocol handler; keep authorization at the loader boundary. |
| Semantic query | `Snapshot::load_with_policy`, `package_symbols_with_policy`, `package_references_with_policy`, `package_types_with_policy` | `Snapshot::load` and non-policy query wrappers | Use only policy-aware methods and create a fresh snapshot under the effective request authority. |
| Generated modules | `PolicyGeneratedModules` receives `&AccessPolicy` | `GeneratedModules` ignores policy for CLI compatibility | Treat provider as privileged code; audit each read/metadata/enumeration before enabling it for restricted requests. |

`PolicyGeneratedModules` does not make arbitrary callback behavior enforceable. It passes the policy and documents the provider obligation. No external generated provider currently turns a client-controlled MCP/LSP request into filesystem access because no such adapter exists. This is a future integration gate, not a reproduced bypass in an existing protocol server.

## Filesystem surface inventory

| Area | Implemented operations and relevant policy | Observation / boundary |
|---|---|---|
| Root and package discovery | Metadata `CheckExistence` and `QueryMetadata`; manifest `DiscoverEntry`, existence, metadata, and symlink operations. | Policy-aware discovery checks before lookup. It may inspect the minimum authorized route metadata needed to discover the package. Denials map to path-free access errors. |
| Root/transitive manifests | Manifest symlink resolution, existence, metadata, then content read. | Resolver calls the instrumented reader only after checks. Denial returns no graph. Package identity is manifest name; declared dependency edge remains the normalized logical path; canonical root is used for I/O. |
| Source tree | `Sources/` resolution/metadata, directory enumeration, entry discovery/type metadata, recursive directory traversal, content read. | Each applicable class/operation is checked. Source collection is local; a denial discards the load. Symlink source entries are not followed as source files by enumeration. #135 package-local `Sources/` containment is a separate invariant. |
| Lockfile | `LockPolicy::Verify` checks metadata existence/type and content read under `Metadata`; `Ignore` performs no lockfile I/O; `Write` is disallowed by restrictive loader path. | Policy-aware semantic queries use `Ignore`. The separate public `update_lockfile` helper reads and can write without a policy parameter. This helper is outside read-only query flow and must not be exposed by future protocol query tools. |
| Generated module provider | Callback may produce modules and may access files on its own. Loader passes the immutable policy in the policy-aware callback form. | Loader cannot observe unreported callback I/O. Provider audit or a future constrained source mechanism is required before untrusted integration. No new generic filesystem abstraction is justified by current code. |
| Semantic query and snapshot | No filesystem operations after load; symbols, facts, text, digests, types and references use in-memory loaded data. | `Facts` chooses retained analysis records; it is not authorization. `Snapshot` does not carry policy/provenance sufficient to prove it is eligible for another request. |
| CLI build/run/bridge/test | Existing commands may update lockfiles, write artifacts, spawn Clang/Cargo, or execute output. | Outside D6's read-only query contract. No query policy grants these actions. |
| MCP/LSP | No server or adapter code found. | There are no implemented protocol reads, writes, subprocesses, or network paths to certify. |

### Identity, provenance, integrity, freshness, authorization

- **Identity:** declared package name, package graph edges, module IDs and logical module paths. These remain separate from canonical filesystem destinations.
- **Provenance:** the current `Snapshot` retains the loaded modules and derived facts, but does not expose a complete immutable contributor manifest (including every manifest, metadata input and provider input) for cache authorization.
- **Integrity:** references can include SHA-256 digests of source text; a digest detects content change relative to that text but does not establish origin, authorization, or authenticity.
- **Freshness:** a new policy-aware load rereads the required project inputs. No incremental or persistent query cache was found.
- **Authorization:** `AccessPolicy` decides a caller-specified class/operation/path. It does not grant access because a result is fresh, hashed, present in a snapshot, named by a manifest, or returned by a callback.

No positive/negative cache, snapshot registry, or cross-request fact cache was found. The in-memory snapshot is reusable by its holder, so the no-cross-request-reuse rule is currently a caller lifecycle contract, not an enforced type invariant.

## Security model

### Assets

1. Contents and names of files outside the server/user-authorized roots, including personal files and secrets.
2. Semantic facts, symbols, type information, references, diagnostics, snippets, and digests derived from protected inputs.
3. Separation of one client's/request's authority and results from another's.
4. Integrity of package identity and declared graph structure under the existing resolver rules.
5. Availability of query workers under bounded requests; no resource-budget mechanism is currently part of U1–U6.

### Trust boundaries and hostile inputs

- A future transport/client request, request roots or URI/path values are untrusted input.
- Package manifests and their dependency declarations are untrusted data; a manifest cannot add policy grants.
- Filesystem layout, `..`, similar path prefixes, symlinks, and a dependency graph are inputs to resolution.
- Generated-module providers are trusted in-process extension code unless a future design constrains them; their callback signature alone does not sandbox them.
- The OS filesystem namespace and process can change concurrently. U1–U6 do not assume that canonicalization makes the namespace immutable.
- The server's explicit user/admin configuration is the authority ceiling. Client roots may only narrow that ceiling.

### Threats addressed by current code

| Threat | Demonstrated control | Limit |
|---|---|---|
| A transitive `../dep` escapes the server's allowed roots | Resolver checks each transitive manifest before content read; parent root does not imply child access. | The CLI default remains permissive by design. |
| Path traversal or sibling with a similar prefix evades root comparison | Normalized absolute paths and component-aware `starts_with`; parent components are rejected for restrictive decisions. | Caller must canonicalize roots; platform path corner cases outside tested macOS/Linux remain unverified. |
| Manifest symlink escapes its package, including a chain or target in a different authorized root | Effective manifest must be a strict descendant of its own canonical package root; external chain target test observes zero content reads. | Canonicalize/read is check-then-use; TOCTOU remains. |
| Missing class/operation is treated as allowed in a restrictive policy | Explicit grant set uses default-deny membership. | Root restriction of a policy with unrestricted grants retains unrestricted grants by design; server adapter must start with explicit grants. |
| Denied manifest/source is nevertheless read before error is returned | Test-only readers observe zero content reads for denied root/source and only the previously permitted parent manifest for a denied transitive child. | Tests cannot prove all kernel activity or hostile race behavior. |
| Denial leaks denied target path or returns partial graph/query data | Access denial is path-free; resolver and query return error rather than partial graph/snapshot/result. | Other non-access errors may contain paths for authorized inputs; provider-generated errors require provider-specific sanitization. |
| Request authorities bleed through shared mutable state | Policy is immutable and passed per request; concurrent policy tests use distinct values. | No server/session implementation exists to validate adapter state isolation. |
| Old cached result is reused after permission reduction | No cross-request cache exists; a new policy-aware query loads again. | A held `Snapshot` can still be queried by its holder; future adapters must not use it for another authority. |

### Guarantees not offered

The implementation does not provide OS sandboxing, process/write/network isolation, secure handle-relative opens, race-free object identity, protection from concurrent filesystem mutation, retroactive revocation, authentication, protocol authorization, response cancellation, bounded CPU/memory, generated-provider isolation, Windows verification, or security against arbitrary malicious code loaded into the process.

## Adversarial controls and reproducibility

| Scenario | Test/source evidence | Result | Evidence class |
|---|---|---|---|
| Root manifest denied before reader | `ashe-package` policy tests record calls at the manifest content reader. | Reader event list is empty. | Test-demonstrated |
| Transitive manifest outside effective roots | `denied_transitive_manifest_is_not_read_and_parent_does_not_authorize_child`; query denied-dependency test. | Only the authorized parent manifest reaches reader; denied child does not. No graph or snapshot is returned. | Test-demonstrated |
| Similar-prefix neighbor and `..` | Resolver component-boundary test; loader tests include parent-navigation and symlinked-parent controls. | Neighbor is denied without content read; traversal is denied before the sensitive lookup. | Test-demonstrated on test platform |
| Internal, external, chained manifest symlinks | Resolver symlink tests. | Internal chain succeeds and retains identity; external target fails with zero target content reads. | Test-demonstrated on Unix |
| Policy roots intersect and empty scope | `AccessPolicy` unit tests and `ashe-query/tests/policy.rs`. | Broader request roots do not widen server roots; disjoint/empty requests deny. | Test-demonstrated |
| U6 P2 grant preservation | `root_scope_narrows_server_roots_without_changing_grants`; `root_scope_preserves_unrestricted_grants_inside_the_roots`. | Explicit class/operation grants remain exactly the same; an unrestricted grant set remains unrestricted only within narrowed roots. | Test-demonstrated |
| Enumeration/metadata permission removed | Loader event tests around directory enumeration and entry metadata/discovery. | Denied operations return before the corresponding instrumented operation. | Test-demonstrated for instrumented operation boundary |
| Source content denied | Source reader instrumentation in loader tests. | Reader is not invoked; project load returns no modules. | Test-demonstrated |
| Diagnostics and partial facts | Policy query denial tests and access-error mapping. | Access denial carries no destination and yields no snapshot/result. | Test-demonstrated |
| Reduced roots after successful snapshot | U6 query tests. | New request fails; old snapshot still answers its original data. | Test-demonstrated; retroactive revocation is not promised |
| Distinct concurrent requests | U6 query concurrency test. | Allowed request succeeds and empty-scope request is denied independently. | Test-demonstrated at query API, not protocol layer |
| External local dependency in compatibility mode | Package graph regression. | `../dep` resolves under permissive CLI behavior. | Test-demonstrated |
| Cache entry from a prior authority | No cross-request cache exists. | No implementation to exercise; future cache reuse must be separately reviewed. | Not implemented |
| Client missing roots, malformed protocol URIs, isolation between authenticated clients | No MCP adapter/server. | Cannot be tested on this base. | Not implemented |
| LSP document/workspace lifecycle and concurrent client isolation | No LSP service. | Cannot be tested on this base. | Not implemented |
| Symlink swap between authorization and open | No race harness or object-bound open. | Not tested and not guaranteed. | Residual risk |

The test instrumentation is local to test builds and records the reader or operation boundary. Passing a final `AccessDenied` assertion alone is not the evidence cited above.

## Findings

| ID / severity | Impact and reproducibility | Evidence and affected scope | Correction / gate | Blocks #102 close? | Blocks AI-8 or untrusted exposure? |
|---|---|---|---|---|---|
| **F1 — High: path authorization is not object-bound** | A concurrent actor able to replace path components after check and before open may change the object used. Not reproduced. | Source-confirmed check-then-open sequences in resolver and loader; D7 docs. Affects restrictive native filesystem loads. | Keep as explicit MVP limit. Before hostile-filesystem exposure, require a separately approved security design and platform tests for handle/object-bound access or an external OS boundary. | No for the approved logical MVP; yes if #102 is redefined to promise hostile-race protection. | **Yes** for environments where a hostile concurrent filesystem actor is in scope. |
| **F2 — High: generated provider can perform unobserved I/O** | A provider implementation could ignore the passed policy and read arbitrary inputs. No unauthorized deployed provider/request path found. | `PolicyGeneratedModules` is a public callback; loader passes policy but cannot intercept callback operations. | Audit every enabled provider and its exact input operations; do not expose unreviewed providers to restricted clients. A new enforcement mechanism needs separate design if auditing is insufficient. | The contract documents the responsibility; does not block logical core completion. | **Yes** until all enabled providers are audited or constrained. |
| **F3 — High: retained snapshot has no enforced request binding** | A holder can answer future calls using sources/facts loaded under an older, broader policy. No automatic cache does this today. | `Snapshot` retains public query methods and no policy/provenance token; U6 test deliberately shows active snapshot stability. | Future adapters must create/use a fresh snapshot per authority and discard it at request end; test two requests and forbid handing the earlier object to the later request. If enforcement is needed in core, requires a lifecycle/API decision. | No for current API's no-automatic-reuse contract; yes if the issue is interpreted to require core-enforced revocation. | **Yes** until adapter lifecycle tests and result-publication rules exist. |
| **F4 — Medium: permissive public entrypoints remain available** | An adapter that calls legacy query/loader functions bypasses restrictive enforcement by design. No protocol adapter currently calls them. | Public `Snapshot::load`, non-policy query wrappers, loader legacy APIs and `read_source`. | Adapter conformance test/allowlist: only policy-aware query entrypoints reachable from client handlers. Avoid removing legacy methods because that would change CLI compatibility. | No; D1 explicitly preserves them. | **Yes** until call graph is verified on the actual adapter. |
| **F5 — Medium: root restriction preserves `None` grants** | Applying client roots to a permissive policy creates root-bounded access to all classes/operations. This is intentional API behavior and can surprise an adapter. | U6 regression explicitly asserts all classes/operations remain allowed under the root. | Server must construct explicit grants first; test that all effective grants are a subset of server grants. Never turn client roots into the authority source. | No; the U6 correction is intentional and tested. | **Yes** unless the server-authority construction test rejects this configuration. |
| **F6 — Medium: raw read and lockfile mutation APIs are outside the policy contract** | Direct callers can read selected files or update lockfiles without a policy argument. No policy-aware semantic query uses these routes. | Public `read_source`, `update_lockfile`; loader's restricted `Write` path rejects lock mutation and query loads ignore lockfiles. | Protocol query adapters must not expose these calls. Keep them for existing CLI/build flows; add per-operation policy only if future scope includes those tools. | No for the D6 read-only semantic-query scope. | **Yes** if a future adapter exposes them as part of U6/U7 query capability. |
| **F7 — Medium: incomplete contributor provenance for hypothetical caches** | A cache keyed only by source digest or roots could reuse facts derived from other manifests, metadata or generated inputs. No such cache exists. | Snapshot retains in-memory data; references may carry source hashes but no complete cache provenance ledger. | Do not add cross-request cache under this gate. Any later cache needs complete contributor identity, current-policy reauthorization, integrity and freshness checks. | No; no cache is in the implementation. | **Yes** for any future cross-request result cache until separately designed and tested. |
| **F8 — Low: protocol lifecycle and error mapping are absent** | No way to verify per-client sessions, cancellation, URI validation, or suppression of stale responses. No protocol behavior exists to exploit. | No MCP or LSP implementation found. | Verify on the real server/adapters before claiming protocol integration. Keep protocol independent of compiler crates. | No for the internal contract; yes if the issue asks for a working MCP boundary. | **Yes** for protocol integration; not applicable to the current core. |
| **F9 — Low: platform coverage is incomplete** | Path/symlink semantics may differ on Windows and race behavior is untested elsewhere. | Existing evidence is macOS/Linux plus Unix-specific symlink tests; no Windows run. | Add supported-platform tests when platform support enters the integration gate; do not infer OS security from path tests. | No for current supported logical MVP. | **Yes** before claiming equivalent behavior on an unverified platform. |

Severity describes the consequence if a future adapter violates its contract; it is not a claim that an exploit occurred in current main.

## Three-level gate for future integrations

### Level 1 — Internal authorization infrastructure

**Current disposition: implemented and test-demonstrated for the documented paths, with the limitations above.** This level establishes only the transport-neutral policy/query path.

Required evidence:

1. One `AccessPolicy` decision implementation; roots canonicalized at request-context construction and effective destinations checked before each required operation.
2. The same immutable policy reaches resolver, loader, query, and any enabled provider.
3. Default-deny matrix for each enabled `FileClass` × `FileOperation`; client/request input and manifests cannot add roots or grants.
4. Instrumented negative tests prove denied manifests, source bytes, metadata, enumeration, and discovery do not reach their operation boundary.
5. Denials reveal no protected destination and return no partial graph, snapshot, facts, or semantic answer.
6. Policy changes are applied to newly constructed requests; no cache or retained snapshot crosses authority boundaries.
7. Compatibility tests preserve permissive CLI behavior.
8. Reports continue to state that path containment is not a sandbox and does not solve TOCTOU.

### Level 2 — Effective MCP/LSP protocol integration

**Current disposition: not implemented and not approved.** A future real adapter needs protocol-level proof; Level 1 is insufficient.

Required evidence for each protocol separately:

1. The server obtains explicit user/admin authority before handling a client query. It rejects absent/invalid authority; the CLI permissive default is never service authority.
2. Request-provided roots/scopes only intersect with server roots and cannot add any class/operation grant. Empty intersection denies before loading a package.
3. The adapter calls only policy-aware query entrypoints. No handler can reach `read_source`, legacy permissive query/loader, lockfile mutation, build/run, subprocess, or network code.
4. Every generated/provider input path is audited and authorized before its filesystem operation, or that provider is disabled for restricted requests.
5. Request identity, workspace scope, policy, cancellation token, snapshot, diagnostics, and response publication are request-local. Concurrent clients cannot share authority state.
6. Permission changes affect later requests. Active-request behavior is explicit: the current approval does not automatically cancel an active request; cancellation signals are handled separately, and stale/cancelled results are suppressed before delivery when required by the protocol.
7. Load denials and protocol errors are path-free. No partial query output is sent if any required input is denied.
8. MCP version/capability handling follows the selected official specification. The current MCP 2026-07-28 spec deprecates Roots and describes them as informational, not access control; a new adapter must not rely on roots as grants. Malformed URI and missing-authority cases need wire-level tests.
9. Protocol integration tests cover multiple clients, empty/broader/disjoint roots, transitive dependencies, source/provider denial, permission reduction, cancellation, response suppression, and CLI compatibility.
10. No write, execution, subprocess, or network tool is included in a read-query adapter.

### Level 3 — Exposure to clients or environments not trusted by the server

**Current disposition: blocked pending a separate security gate.** Do not unlock AI-8 from Level 1 or Level 2 completion alone.

Required evidence/decisions:

- Define whether clients can influence symlinks/filesystem state concurrently and whether the OS user can read more than the server authority.
- Decide whether logical path containment is sufficient for the actual deployment. If a hostile filesystem actor is in scope, require object-bound operations or an OS-enforced isolation boundary; document platform behavior and races. Do not label canonical paths a sandbox.
- Review authentication, server configuration ownership, per-client isolation, request resource limits, cancellation and result suppression on the deployed transport.
- Audit every provider and input class, including generated sources and metadata.
- Prohibit accidental process, write, and network capabilities in the service configuration and verify at the boundary.
- Test cleanup and failure behavior under denied paths, malformed requests, cancellation, concurrent clients, and filesystem mutation.
- Record platform-specific guarantees and residual risks, and obtain the separately required security approval before AI-8 exposure.

## Grouped-query optimization proposal

U6's benchmark compares three fresh policy-aware loads with one snapshot answering three questions. On one macOS ARM64 host, Rust/Cargo 1.100.1 and Clang 22.1.8, 10 paired samples per row:

| Files | Three fresh requests p50 | One snapshot / three questions p50 | Observed p50 reduction | p95 pair (fresh / one snapshot) |
|---:|---:|---:|---:|---:|
| 100 | 26.646 ms | 8.873 ms | 66.7% | 27.411 / 9.050 ms |
| 1,000 | 292.229 ms | 94.645 ms | 67.6% | 330.953 / 112.982 ms |
| 10,000 | 2,771.201 ms | 893.141 ms | 67.8% | 3,184.854 / 1,772.708 ms |

Raw samples, toolchain, source/lock/binary hashes and method are in [`u6-query-policy-macos-arm64-2026-12-30.txt`](../../benchmarks/results/u6-query-policy-macos-arm64-2026-12-30.txt). The p95 values use only 10 samples and are not statistical guarantees or budgets. The measured benefit comes from loading/resolving/analyzing once inside one request. It is not evidence for a cross-request cache.

Candidate for a separate design/authorization step:

- A batch carries one immutable effective authority and one loaded snapshot for its lifetime; each question is evaluated only against that snapshot.
- A changed authority requires a new batch and fresh load. No result, fact, negative answer, diagnostic, or metadata is reused across different authorities.
- Bound question count, source/response bytes, work units, and elapsed time; make cancellation request-scoped and stop before publishing cancelled output.
- Preserve per-answer provenance to the same snapshot and logical file identities. Do not accept a question that names an unrecorded fact without either loading the needed fact under the same authority or returning a bounded query error.
- A load-time authorization denial returns no batch results. If a syntactically valid batch contains an unknown symbol or invalid position after a fully authorized load, define whether those question-level errors are per-item or all-or-nothing before adding an API.
- Keep the work in an existing snapshot where possible; do not add persistent caching or a new public grouped-query API as part of U7.

No phase attribution proves canonicalization or metadata checks are the dominant cost. The current benchmark measures end-to-end query work and does not expose reliable operation counts, phase times, or RSS. Further optimization should first add benchmark-local instrumentation, preserve exact result equality, and compare the same fixture/toolchain with enough samples to characterize tails. The repeated full load is the only directly visible cost source. Do not remove authorization checks to improve it.

## Closure and implementation decisions

| Area | U7 disposition |
|---|---|
| #102 | **Keep open during review.** This audit finds the internal graph/query policy path in place and documents its gate. It does not claim a working MCP integration or hostile-filesystem protection. The owner decides whether the issue's acceptance is satisfied by this prerequisite or remains tied to a future protocol adapter. |
| AI-8 | **Not unlocked.** Require Level 2 protocol integration and Level 3 security review for the intended deployment before exposing queries to untrusted environments. |
| MCP | **Not integrated.** Current spec behavior and required adapter controls are documented; no wire-level evidence exists. |
| LSP | **Not integrated.** No server or workspace lifecycle exists; a future LSP must use the same policy-aware query path and satisfy its own Level 2 tests. |
| Sandbox / TOCTOU | **Not provided.** Requires separate scope and approval if stronger isolation is needed. |
| Persistent cache | **Not present or proposed for implementation.** Any future cross-request cache needs a separate provenance and authorization design. |

## References and exact baselines

- Ashe `main` audit base: [`65341a5bcfa2e95901fe4182835232a01b94a44c`](https://github.com/roncuevas/Ashe/commit/65341a5bcfa2e95901fe4182835232a01b94a44c); the U6 integration remains PR [#187](https://github.com/roncuevas/Ashe/pull/187), merged at `87e100e365f1017ff4a591adc8095009e65d3e84`.
- Approved D1–D8 and U1 placement: [`ISSUE_102_DEPENDENCY_GRAPH_ACCESS_POLICY.md`](ISSUE_102_DEPENDENCY_GRAPH_ACCESS_POLICY.md).
- U4 cache and access evidence: [`ISSUE_102_U4_CACHE_ACCESS_CONFORMANCE.md`](ISSUE_102_U4_CACHE_ACCESS_CONFORMANCE.md).
- U5 request-bound query evidence: [`ISSUE_102_U5_QUERY_REQUEST_AUTHORIZATION.md`](ISSUE_102_U5_QUERY_REQUEST_AUTHORIZATION.md).
- U6 authority/lifecycle evidence: [`ISSUE_102_U6_MCP_QUERY_AUTHORITY.md`](ISSUE_102_U6_MCP_QUERY_AUTHORITY.md).
- MCP specification `2026-07-28`: [Roots](https://modelcontextprotocol.io/specification/2026-07-28/client/roots), [versioning/lifecycle](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning), [cancellation](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation), and [SEP-2577](https://github.com/modelcontextprotocol/modelcontextprotocol/pull/2577), merged as `e085d3523d9280cf082a60383693a5f3d7e5f672` (PR head `e3514f77ff173cf4320a8a756be4f1aa9abc920b`). These are protocol sources; they do not implement Ashe authorization.
- AI-Native stage and gate: [`AI_NATIVE_ROADMAP.md`](../AI_NATIVE_ROADMAP.md), [`AI_NATIVE_DESIGN.md`](../AI_NATIVE_DESIGN.md), and [`AI-3 design`](../AI_NATIVE_AI3_DESIGN.md).
- Source and test locations are named inline in the traceability, inventory, and adversarial tables. All implementation claims in those tables refer to the audit base above.
