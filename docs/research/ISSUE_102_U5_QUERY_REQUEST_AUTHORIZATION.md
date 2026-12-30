# #102 U5 — Policy-bound semantic query requests

**U4 integration base:** `25f082f7fda50e246c9401ebd5776a29cfa21649`
**Final PR base:** `878c50d35b90f2d1ba8b6b29d477149a006aa8a0` (includes #176)
**U5 functional implementation HEAD:** `120f8a3a566494fa1b274c83978f856f5f47f358`
**Scope:** protocol-neutral query entrypoints, request lifecycle tests, and measured evidence. No LSP server, MCP adapter, persistent cache, or AI-3 redesign.

The final PR branch incorporates `origin/main` through a normal merge. The only incoming change after U4 was #176, a parser performance correction and its benchmarks. It did not overlap U5's query, package-policy, loader, AI-Native, or issue #102 research contracts. The functional U5 diff remains the 12 files listed in the pull request diff against the updated main base.

## Executive summary

U1–U4 already provide a single immutable `AccessPolicy`, policy-aware package graph resolution, and policy-aware source loading. Before U5, `ashe-query::Snapshot::load` and the `package_*` query functions only entered through compatibility-permissive loader functions. AI-3 snapshots were request-local values, but their API did not offer a restrictive path.

U5 adds a policy-aware snapshot constructor and policy-aware symbol, reference, and type query wrappers. Each calls the existing loader with the same policy reference; the loader still owns pre-read authorization and generated providers receive that policy. The existing CLI-facing entrypoints keep their permissive behavior. A load, resolution, or semantic error returns no snapshot or query result.

There is no LSP server or LSP transport in the current workspace. `ashe-context` is a CLI command over `ashe-query`; its existing path remains permissive. U5 supplies the independent query contract that a future LSP adapter can use, but does not expose restricted queries to an untrusted client.

There is no cross-request query cache. A new request makes a new policy-bound load and cannot receive an earlier snapshot through a query cache. A snapshot already held by an active request retains the bytes and derived facts it loaded. Permission changes govern subsequent requests; they do not erase information already returned or retroactively revoke an active in-memory operation.

## Current implementation inspected

| Component | Actual behavior on the U5 base | U5 boundary |
|---|---|---|
| `ashe-package::AccessPolicy` | Immutable path/class/operation decisions; no filesystem access. | Remains the one authorization decision authority. |
| Package graph | `resolve_graph_with_policy` checks root and transitive manifests before parsing. | Query passes the same policy into the existing loader. |
| `ashe-loader` | Checks manifest, metadata, discovery and source operations; returns `AccessDenied` without the denied destination. Generated providers receive the policy. | Remains responsible for all filesystem enforcement and fail-closed loading. |
| `ashe-query::Snapshot` | Loads once and retains a `LoadedProject`, selected facts, references, analysis and source-map data in memory. | Adds a policy-aware constructor; no policy-sensitive data store or cache is added. |
| `Facts` | Selects which semantic records a snapshot retains. | Facts are not grants and do not change authorization. All derive from the same loaded graph. |
| Query wrappers | Symbols, references and types each load anew; existing wrappers are permissive. | Adds explicitly policy-aware sibling entrypoints. |
| `ashe-context` | CLI-only selection and budgeting over query data; no compiler/protocol dependency. | Not changed. Its existing CLI path stays permissive. |
| LSP | No LSP crate, server, transport, document store, or workspace lifecycle exists in `crates/`. AI-Native AI-8 plans MCP/LSP after stable query/source-map contracts and review. | No server is built here. |
| Cache | No process-wide, persistent, negative, metadata, diagnostic, fact, or cross-request semantic result cache was found. | No invalidation mechanism is required for the implemented path. |

## Request lifecycle and flow

One adapter constructs the effective immutable policy for one request. A policy-aware query loads the graph and every required input under that policy, then resolves and analyzes the loaded bytes. Only a fully successful operation yields a snapshot or answer.

```mermaid
flowchart LR
  A[CLI, future LSP, future MCP adapter] -->|immutable request policy| Q[ashe-query request entrypoint]
  Q -->|same policy reference| L[ashe-loader]
  L -->|authorize before manifest reads| P[ashe-package resolver and identity]
  L -->|authorize source and discovery operations| FS[Filesystem]
  L -->|same policy| G[Generated-module provider]
  P --> L
  L -->|fully loaded project or denial| Q
  Q -->|resolve and analyze loaded bytes| S[Request-local Snapshot and facts]
  S -->|complete result or error| A
```

```mermaid
sequenceDiagram
  participant Adapter
  participant Query as ashe-query
  participant Loader as ashe-loader
  participant Resolver as ashe-package
  participant FS as Filesystem
  Adapter->>Query: query(root, request_policy)
  Query->>Loader: load_sources(root, same_policy)
  Loader->>Resolver: resolve graph with policy
  loop root and each transitive manifest
    Resolver->>Loader: authorize effective manifest operations
    Loader->>FS: read manifest only after authorization
  end
  loop discovered source inputs
    Loader->>FS: authorize metadata/discovery/read before operation
  end
  Loader-->>Query: complete LoadedProject or path-free denial
  Query->>Query: resolve and analyze; collect requested Facts
  Query-->>Adapter: complete snapshot/result, or no partial result
```

The dependency direction remains acyclic: an adapter uses `ashe-query`; `ashe-query` uses the loader and package policy; `ashe-loader` uses `ashe-package`; package identity and resolution do not depend on query or a protocol. The new direct `ashe-query` dependency on `ashe-package` names the existing policy type. It adds no crate or external dependency. No AST, span, backend, MCP or LSP type enters the policy contract.

### Permission changes and active work

* Each request receives one immutable policy value. Mutating caller configuration cannot change that value in flight.
* A later request must call a policy-aware query entrypoint again. That call reaches the loader and rechecks required inputs; there is no cross-request snapshot lookup.
* An active snapshot remains internally consistent with the bytes it loaded. It may still answer for its creating request after the filesystem or policy configuration changes.
* U5 does not implement cancellation of active requests, retroactive result erasure, or transport-level revocation. A future adapter must stop publishing results for cancelled/stale requests if its protocol contract requires that behavior. This is distinct from a security guarantee that already disclosed information can be recalled.
* No global mutable authorization state is introduced. Concurrent requests carry independent policy references and snapshots.

## Facts, provenance, and reuse

All returned facts, symbols, references, types, snippets and digests are derived from the bytes loaded for that one request. `Snapshot::text` reads its in-memory source; it does not reopen files. A denied graph/input fails before a query result is assembled. The policy-aware wrappers do not serve results from a permissive snapshot or any cache.

AI-2 reference/type records carry logical file names and content digests where their response schema already defines them. Package and module identities remain the resolver's identities. Effective filesystem destinations remain the loader's concern. U5 does not create new persistent provenance records: because no cross-request cache exists, there is no stored result to reauthorize or validate for freshness. If a future cache is introduced, every contributing manifest, source, generated input, metadata-derived decision, diagnostic and negative answer must carry enough provenance to be authorized under the current request before reuse. Integrity, freshness and authorization remain separate checks.

## LSP and reference systems

The source review in [U4](ISSUE_102_U4_CACHE_ACCESS_CONFORMANCE.md) pinned exact repositories and revisions for rust-analyzer, SourceKit-LSP and gopls. Their workspace/snapshot/VFS lifecycle supports consistency and incremental invalidation; those mechanisms are not file authorization.

| System | Lifecycle fact relevant to U5 | Authorization interpretation |
|---|---|---|
| rust-analyzer | VFS changes are applied to an in-memory file model and Salsa database snapshots provide consistent query state. Cancellation and changed-file state belong to the request/database lifecycle. | VFS roots and file IDs do not prove an access grant. Ashe can reuse the request/snapshot separation, not infer a sandbox. |
| SourceKit-LSP | Workspace/document events and request cancellation coordinate asynchronous results; workspace folders scope project behavior. | Workspace membership is routing/context, not an OS access boundary. A cancelled/stale response must be suppressed by an adapter; cancellation does not undo an already delivered response. |
| gopls | A view owns workspace configuration and snapshots represent consistent file/content overlays plus derived package state; edits create/invalidate later snapshots. | Snapshot invalidation provides freshness, not authorization. A new Ashe policy must be checked before loader reads regardless of overlay or future incremental reuse. |

References and revisions are recorded in the U4 report: rust-analyzer `fbe7817207cf3e3163db4a1255bd5fad30cf91bd`, SourceKit-LSP `ec580f05f35ade009ce7d89e7174c2e771d48a21`, and Go tools/gopls `c4f9459170b3f2cbd9f3e870c48d7404a7d316ac`. Their repository source links and official architecture/specification links are pinned there. None of these observations establishes request-scoped filesystem authorization.

## Adversarial test matrix

| Scenario | Control | Evidence/result |
|---|---|---|
| Authorized root manifest and sources | Positive | Policy-aware symbols, references and types equal permissive answers for the same fixture. |
| Source content grant removed | Negative | New policy-aware query returns `LoadError::AccessDenied`; no symbols/facts result. Existing U3 loader observation proves denied bytes do not reach the reader. |
| Permissive snapshot then restrictive request | Negative | The restrictive wrapper performs a new load and denies; it cannot retrieve the old snapshot through a cache. The old value remains valid only for its original active request. |
| Transitive manifest outside authorized roots | Negative | `Snapshot::load_with_policy` returns no snapshot; U2/U4 resolver controls prove denial precedes manifest content read. |
| Derived facts from multiple sources | Negative/positive | Any denied graph input prevents snapshot creation; permitted graph results remain complete. No partial fact set is returned. |
| Two simultaneous requests with different policies | Positive/negative | Independent threads: allowed request succeeds and denied request fails for the same filesystem tree. |
| Generated module provider | Observational | Policy-aware provider type receives the identical request policy reference; U3 provider controls remain responsible for each provider filesystem read. |
| Diagnostic destination privacy | Negative | Query exposes only the path-free `AccessDenied` variant for policy denial. Existing U2/U3 tests cover sanitized loader and manifest diagnostics. |
| CLI compatibility | Regression | Existing permissive methods and CLI paths remain unchanged and pass the full workspace suite. |
| Permissions reduced after an answer was delivered | Boundary | Later requests are denied; already returned bytes cannot be recalled. This is documented, not tested as retroactive revocation. |

## Performance evidence

### Method

The standalone harness `benchmarks/u5-query-policy` creates a three-package graph (root → dependency → transitive dependency) with 100, 1,000, and 10,000 independent source files. Its restrictive policy authorizes all three canonical roots. It runs three warmups and 20 paired samples per size, alternating a permissive snapshot load and a restrictive snapshot load with `Facts::ALL`. Both paths resolve and analyze the same generated fixture; symbol identities and logical file names are compared after every pair. Fixture writing is outside timed samples. The cold/hot filesystem state, full-request scope, toolchain, raw samples and hashes are recorded with the result.

This measures total policy propagation and query cost, not an isolated authorization function. The loader does not expose public counters for canonicalizations, metadata calls or enumerations. Adding global production counters solely for this measurement would violate the no-global-state boundary, so exact operation counts and phase timings are not claimed. `/usr/bin/time -l` and `ps` RSS collection were denied by the local environment (`sysctl ... Operation not permitted`, `ps: Operation not permitted`); no memory value is claimed.

### Results

macOS ARM64, Rust/Cargo 1.100.1, Clang 22.1.8, 20 paired samples over a transitive three-root graph; see raw results [`u5-query-policy-macos-arm64-2026-12-30.txt`](../../benchmarks/results/u5-query-policy-macos-arm64-2026-12-30.txt).

| Source files | Permissive p50 / p95 | Restrictive p50 / p95 |
|---:|---:|---:|
| 100 | 3.414 / 13.372 ms | 12.182 / 149.534 ms |
| 1,000 | 53.868 / 169.893 ms | 263.754 / 659.159 ms |
| 10,000 | 687.837 / 1,574.166 ms | 1,984.031 / 3,979.396 ms |

These figures include package loading, path checks, resolution and semantic analysis. The long tails, especially at 100 files, show substantial host noise; the run is retained as raw evidence but does not support a stable latency estimate. It is one macOS host observation and does not establish a general budget or cross-platform performance claim. Restrictive authorization adds repeated canonicalization and filesystem checks; it must not be optimized by removing checks. Future phase-level counts should use test/benchmark-local instrumentation or platform tracing with documented permissions, not permanent global metrics.

## Guarantees and limits

**Demonstrated:** policy-aware query entrypoints exist for symbols, references and types; the same policy reaches the loader and generated provider; request-local snapshots are freshly loaded; denials produce no query result; the legacy permissive entrypoints still work; concurrent requests use separate policy values.

**Not claimed:** persistent-cache authorization, because no persistent cache exists; retroactive revocation of active snapshots or delivered results; object-bound authorization; race freedom; kernel sandboxing; a full LSP or MCP integration; untrusted-client security; Windows behavior; or universal performance characteristics. Canonicalization retains the U1–U4 TOCTOU limitation.

## Transition to U6

U5 leaves protocol adapters independent. U6 can later map protocol request/workspace state into an immutable policy, call the same query entrypoints, suppress cancelled/stale responses, and prove that roots requested by a client cannot broaden server/user restrictions. It must not cache a result across different effective policies without complete input provenance and current-policy reauthorization. MCP remains gated by AI-8 and the separate security review; U5 alone does not authorize exposure to untrusted environments.
