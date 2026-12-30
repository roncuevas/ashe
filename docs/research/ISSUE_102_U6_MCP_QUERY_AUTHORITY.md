# #102 U6 — MCP query authority and request lifecycle

**Base:** `97fc48fd7750e82c7e38f990b3daedfd60c7b460` (main after the U6 sync)
**Scope:** request-scoped authority composition and policy-aware semantic queries.
**Protocol status:** no MCP server, MCP crate, or LSP implementation exists in this base.

## Executive summary

U5 added policy-aware snapshot, symbol, reference, and type query entrypoints.
The same immutable `AccessPolicy` reaches package resolution, source loading,
generated-module providers, and semantic analysis. U6 adds one small operation
to narrow an existing policy by a request's canonical roots without copying or
reconstructing the policy's file-class and operation grants. Tests exercise
that composition through the real loader and query snapshot.

This is a transport-neutral contract, not MCP integration. The official MCP
`2026-07-28` specification deprecates Roots and says they are informational,
not an access-control mechanism. A future adapter must build explicit server
authority first, then use any client-provided roots or request scope only to
narrow it. A client cannot grant a file class, operation, or dependency.

No persistent or cross-request query cache exists. Each policy-aware query
loads a new request-local snapshot. Permissions changed between requests apply
to the next load. An active request may finish with the information it loaded;
already delivered information cannot be revoked retroactively. This path-based
policy remains a logical containment mechanism, not a sandbox or a solution to
TOCTOU.

## State inspected on `main`

| Component | Implemented behavior | U6 boundary |
|---|---|---|
| `ashe-package::AccessPolicy` | Immutable root and `(FileClass, FileOperation)` grant sets; `permissive`, `restrictive`, `constrained_by`, `restricted_to_roots`, and decisions over caller-supplied effective paths. A root-only restriction preserves unrestricted grants inside those roots. | Remains the only authorization decision authority. It does not canonicalize paths or access the filesystem. |
| `ashe-package` resolver | Owns manifest resolution and package identity; policy-aware resolution authorizes manifests before content reads. | Unchanged. A manifest cannot alter the request policy. |
| `ashe-loader` | Authorizes discovery, metadata, source and generated-module inputs before operations; returns path-free access denial. | Unchanged. Resolver and loader keep the same request policy. |
| `ashe-query` | Policy-aware `Snapshot::load_with_policy` and symbol/reference/type query entrypoints load anew and fail without a partial snapshot/result. | U6 composes request roots before calling these entrypoints. |
| `Snapshot` and `Facts` | In-memory data for one load; facts select recorded semantic data. No process-global, persistent, positive, negative, metadata, or diagnostic query cache was found. | No cache or AI-3 redesign. Facts do not grant access. |
| CLI | Existing query and context flows preserve permissive compatibility behavior. | No behavior change to CLI defaults. |
| MCP | No implementation source, crate, server, session model, transport, or query adapter. | No protocol integration is claimed. |
| LSP | No server, transport, document store, or workspace lifecycle implementation. | Future work only. |
| AI-Native / AI-8 | AI-8 remains planned and gated after a stable CLI and the required contracts/security review. | U6 does not declare AI-8 ready. Issue #139 remains open for deeply nested expression stack overflow. |

`AccessPolicy` checks lexical component containment against paths that callers
already resolved. It does not prove the identity of the filesystem object
eventually opened. Canonicalization and policy checks still have TOCTOU limits.

The branch started at U5 merge `c24c1231de868762d4feff00ac9b30ddd33f0ab9`
and was synchronized with a normal merge of `origin/main` at
`97fc48fd7750e82c7e38f990b3daedfd60c7b460`. The incoming CORE-3C commits add
generic-struct semantic analysis and type rendering. They do not modify
`AccessPolicy`, package resolution, loader authorization, snapshot policy
propagation, or U6 tests; the merge had no conflicts. Against the updated main
base, the functional U6 diff remains the policy root restriction, its tests,
and benchmark/report evidence.

The broader Cargo, rust-analyzer, SwiftPM, SourceKit-LSP, gopls, Zig, Nim,
Mojo, Goose, Blood, and Rattle comparison remains in the
[U4 cache/access conformance research](ISSUE_102_U4_CACHE_ACCESS_CONFORMANCE.md).
U6 extends only the request, workspace, cancellation, and result-publication
points needed here.

## Request authority

For each request, the future adapter must start with a server-authorized policy
`P_server`. That policy must carry explicit roots and the file classes and
operations the server is allowed to use. A client-provided set of canonical
roots `R_client` is a scope restriction, not a source of grants. The effective
policy is:

```text
P_request = P_server restricted to R_client
```

The new root restriction preserves the server policy's grant set exactly and
intersects roots by path components. An empty client scope yields no allowed
roots. A broader client root cannot widen a narrower server root; disjoint
roots yield no access. For a dependency outside the effective intersection,
the existing resolver/loader denies the required manifest operation before
reading its contents and returns no graph, snapshot, or query result.

The adapter must reject a request when there is no valid, explicitly
server-authorized policy. It must not turn `AccessPolicy::permissive()` (the
CLI compatibility default) into MCP authority merely by intersecting it with
client roots. U6 has no server configuration or adapter where this guard can
be implemented; it is a required integration condition for future MCP work.

```mermaid
flowchart LR
  S[Explicit server policy] --> I[Intersect with request roots]
  C[Client scope for this request] --> I
  I --> Q[Policy-aware ashe-query entrypoint]
  Q --> L[ashe-loader with same immutable policy]
  L --> R[ashe-package resolver and package identity]
  R --> L
  L --> F[Authorize each operation before filesystem access]
  L -->|complete input set or path-free denial| Q
  Q -->|complete result or error| A[Transport adapter]
```

The dependency direction remains one way: an adapter may depend on
`ashe-query`; `ashe-query` depends on loader/package; the compiler and package
resolver do not depend on MCP, LSP, or a transport. Package identity, logical
paths, effective filesystem destinations, semantic provenance, and request
authorization remain separate values and responsibilities.

## Request lifecycle and cancellation

* Each request gets its own immutable effective policy. Concurrent requests do
  not share mutable authorization state.
* Changes to roots or server grants affect subsequent requests. The adapter
  must construct a new policy and invoke the policy-aware query again.
* A snapshot already held by a request remains the result of the inputs loaded
  for that request. U6 provides no cross-request reuse and no mechanism to
  retroactively erase data already returned.
* A manifest, dependency edge, generated module, fact, or diagnostic cannot
  add roots or grants. A dependency outside the intersection causes the whole
  operation to fail.
* MCP cancellation is a separate per-request signal. The specification does
  not require cancelling active requests solely because roots or permissions
  changed. For cancellation explicitly requested by a client, the receiver
  should stop processing and release request resources where possible. A
  Streamable HTTP disconnect is a cancellation signal in the current spec.
* If future product policy wants permission reduction to cancel already active
  requests, that is a lifecycle decision beyond U6. It must be approved before
  an adapter implements it.

The U4 reference review shows how mature language servers keep request
consistency separate from filesystem permission:

| Reference | Lifecycle behavior relevant here | Security limit |
|---|---|---|
| rust-analyzer | VFS changes feed an in-memory file model and Salsa snapshots; request cancellation and database state govern work and result consistency. | VFS roots/file IDs and cancellation do not authorize filesystem reads or revoke a result already returned. |
| SourceKit-LSP | Workspace/document events and request cancellation manage asynchronous work; adapters suppress stale/cancelled responses. | Workspace folders are context/routing, not an access-control boundary. Cancellation cannot recall delivered data. |
| gopls | Views and snapshots model workspace overlays, file state, derived packages and invalidation for later requests. | Freshness/invalidation does not authorize access under a newly reduced policy. |

The U4 source revisions are rust-analyzer
[`fbe7817207cf3e3163db4a1255bd5fad30cf91bd`](https://github.com/rust-analyzer/rust-analyzer/tree/fbe7817207cf3e3163db4a1255bd5fad30cf91bd),
SourceKit-LSP
[`ec580f05f35ade009ce7d89e7174c2e771d48a21`](https://github.com/swiftlang/sourcekit-lsp/tree/ec580f05f35ade009ce7d89e7174c2e771d48a21),
and Go tools/gopls
[`c4f9459170b3f2cbd9f3e870c48d7404a7d316ac`](https://github.com/golang/tools/tree/c4f9459170b3f2cbd9f3e870c48d7404a7d316ac).
These are lifecycle/incremental references, not access-policy precedents.

## MCP specification findings

The applicable official revision checked for this design is
[`2026-07-28`](https://modelcontextprotocol.io/specification/2026-07-28/).

* [Roots](https://modelcontextprotocol.io/specification/2026-07-28/client/roots)
  is deprecated under SEP-2577. New implementations should not adopt it; the
  specification says roots are informational and are not access control. It
  suggests tool parameters, resource URIs, or server configuration for new
  designs. Legacy roots still require `file://` URIs, and clients should only
  expose roots with appropriate permissions. Server-side validation remains
  the server's responsibility.
* [Versioning and compatibility](https://modelcontextprotocol.io/specification/2026-07-28/basic/lifecycle)
  defines the modern per-request metadata model; it does not establish a
  long-lived authorization session. A future adapter must bind the effective
  policy to each query request rather than a mutable global/session grant.
* [Cancellation](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation)
  describes explicit request cancellation and transport disconnect behavior.
  It does not require cancellation on a root-list change.
* [SEP-2577](https://github.com/modelcontextprotocol/modelcontextprotocol/pull/2577)
  records the Roots deprecation. MCP roots are therefore not a suitable
  security boundary for Ashe, whether used as legacy request scope or not.

U6's root restriction is protocol-neutral. A future adapter may translate
legacy roots or a newer request parameter into canonical paths, but that
translation is not implemented here. Malformed URI handling and protocol error
mapping therefore remain untested.

## Adversarial evidence

| Case | Evidence in this change | Expected behavior |
|---|---|---|
| Client scope includes a parent/outside root | Integration test uses a narrower explicit server root. | Effective roots remain within the server root. |
| Client asks for an external dependency the server did not authorize | Real package graph test calls `Snapshot::load_with_policy`. | Transitive manifest denial; no snapshot or partial result. Existing resolver tests observe no denied content read. |
| Multiple roots are authorized by server and client | Real root/dependency graph test. | Query completes when all required package roots are in both sets. |
| Scope becomes narrower between requests | First snapshot succeeds; new request omits the dependency root. | New load is denied; the already-active snapshot remains internally unchanged. |
| Empty or malformed request roots | Policy unit tests. | Empty roots deny; malformed roots return a path-free error. |
| Concurrent clients carry distinct root scopes | Integration test runs allowed and empty-scope requests concurrently. | One succeeds and one is denied; no shared mutable policy. |
| Client roots imply additional file classes | Test queries a generated-module class absent from server grants. | Denied despite the client's root scope. |
| Denied query might publish partial facts or paths | Existing policy integration test and loader/manifest tests. | `AccessDenied`, no partial snapshot, path-free query error. |
| Client has no MCP roots capability or a protocol error occurs | No MCP adapter exists. | Not implementable or claimed in U6; a future adapter must fail closed without path-bearing errors. |
| Permissions shrink while a query is active | Lifecycle contract and per-request immutability. | New requests use narrower policy; already delivered data cannot be recalled. No automatic cancellation is promised. |

The tests exercise `AccessPolicy` and the existing query path. They do not
simulate MCP wire messages, authenticate a client identity, or validate a
transport's URI parser because no such adapter exists.

## Snapshots, facts, and cache boundaries

* **Authorization** is evaluated for the current request by `AccessPolicy`
  before loader operations.
* **Provenance** is the set of actual manifests, source files, generated
  modules, and metadata inputs that contributed to a result. Existing
  snapshots retain their loaded project and derived facts in memory.
* **Integrity** would detect stored-data corruption or substitution. No
  persistent cache is introduced by U6.
* **Freshness** concerns whether a later request reflects changed files. Each
  new policy-aware query loads again; U6 does not add incremental reuse.

These properties are not interchangeable. Existing snapshots are request
values, not a cross-request cache. There is no positive or negative result
lookup to bypass current authorization. If a cache is added later, every
contributing input and derived answer must be reauthorized under the current
policy before reuse; diagnostics and negative answers must not bypass that
check.

## Performance and optimization proposal

U5's local measurements remain the whole-query baseline: 100, 1,000, and
10,000 source files; three package roots; Rust/Cargo 1.100.1 and Clang 22.1.8;
macOS ARM64. The prior raw samples and conditions are in
[`u5-query-policy-macos-arm64-2026-12-30.txt`](../../benchmarks/results/u5-query-policy-macos-arm64-2026-12-30.txt).
The user-provided p50 values were 3.414/12.182 ms (permissive/restrictive) at
100 files, 53.868/263.754 ms at 1,000, and 687.837/1,984.031 ms at 10,000.
These are one-host observations, not general budgets.

The extended existing harness measures multiple sequential policy-aware loads
of the same fixture, including root-policy composition, against one snapshot
answering several questions inside its original request. The latter is an
in-request comparison only; it does not propose cross-request reuse. Results
record raw samples, source/hash data and p50/p95 in the adjacent U6 artifact.
No production counters or RSS hooks are added; exact filesystem-operation
counts and RSS remain unavailable under the local environment's restrictions.

| Files | Root composition p50 / p95 | 3 fresh requests p50 / p95 | 1 snapshot, 3 questions p50 / p95 |
|---:|---:|---:|---:|
| 100 | 0.005 / 0.005 ms | 26.646 / 27.411 ms | 8.873 / 9.050 ms |
| 1,000 | 0.008 / 0.009 ms | 292.229 / 330.953 ms | 94.645 / 112.982 ms |
| 10,000 | 0.017 / 0.022 ms | 2,771.201 / 3,184.854 ms | 893.141 / 1,772.708 ms |

These 10-sample p95 values are the maximum observation under the harness's
rank rule. This rerun supersedes the earlier U6 artifact because the benchmark
binary was rebuilt with the AccessPolicy correction. An earlier run varied
materially, so these remain local observations only. The paired output and
environment hashes are in the raw artifact.
The cost difference is consistent with full resolution/loading/analysis on
each new request. Policy composition is small relative to those full loads in
this run. This does not justify sharing results across requests or authorities.

Potential optimization signals are not yet causes: canonicalization or
metadata duplication may be measured only with test/benchmark instrumentation;
repeated graph resolution and full snapshot loads are visible in the API path;
reuse across requests would require complete provenance and reauthorization.
The least risky future experiment is request-local phase timing and operation
counts in the benchmark harness. Any cross-request cache is a separate design
and authorization review, not a U6 optimization.

## Limits and follow-up

U6 does not add a server, transport, protocol data types, client/session
identity, authentication, workspace lifecycle, cancellation manager, LSP
integration, command execution, writes, network access, persistent cache, or
kernel sandbox. It does not claim protection from hostile concurrent
filesystem mutation or TOCTOU. AI-8 remains gated; #139 remains open. #102
stays open.

Before a future MCP adapter, decide server configuration and how a client
request scope is obtained under the chosen MCP version. The official current
spec deprecates Roots, so a new adapter should prefer parameters, resource URIs
or server configuration while retaining the same policy composition. Any
exposure to untrusted environments needs the previously approved security gate
before AI-8.

U7 should be a final protocol/security conformance gate: prove the server's
explicit-authority requirement, per-request policy isolation, cancellation and
response suppression, safe protocol diagnostics, current MCP-version behavior,
no write/exec/network tools, and failure under unauthorized transitive inputs.
That gate must separately assess TOCTOU and OS-level isolation rather than
calling logical path containment a sandbox.
