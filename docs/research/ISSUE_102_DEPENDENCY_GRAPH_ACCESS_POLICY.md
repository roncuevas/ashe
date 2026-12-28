# Issue #102 — Dependency-graph access policy and MCP isolation

**Status:** technical design proposal recording owner-approved directions D1–D8; no implementation or public API is authorized. Related to [issue #102](https://github.com/roncuevas/ashe/issues/102). Independent of the package-local Sources decision in [#100](https://github.com/roncuevas/ashe/issues/100), implemented by [#135](https://github.com/roncuevas/ashe/pull/135) at 5b50a5831a687c74eddd41900e20ec7fbc143e8e.

**Repository baseline inspected:** origin/main at 5b50a5831a687c74eddd41900e20ec7fbc143e8e (2026-12-28). Recheck all implementation facts against origin/main before implementation.

**Post-merge recheck:** origin/main at 6e2816c92506800bcf51f7db4bf1415426144a31 (2026-12-28). Since the original baseline, AI-2 2c was integrated and the AI-3 design was approved; neither adds graph-wide read authorization. The resolver and loader paths described below have no source changes in that interval. Query surfaces now include type queries, so future policy enforcement must cover them through the same request contract. This recheck is not an exploit reproduction or a security guarantee.

## Approved design directions

The owner approved these directions for this design on 2026-12-28. They do not authorize implementation, public APIs, flags, configuration keys, or concrete type/crate names.

| Decision | Approved direction | Still open |
|---|---|---|
| D1 — CLI compatibility | Default CLI policy preserves current behavior, including legitimate external local dependencies. The architecture can support a later explicit restrictive policy. | Whether/how a public flag or config selects a restrictive CLI policy. |
| D2 — Agent roots | Multiple explicitly authorized canonical roots are the initial agent-query model; a single root is a one-element case. | Per-dependency grants remain a possible future extension. |
| D3 — MCP roots | Reject requests with no valid client roots unless explicit authorized server configuration supplies roots. Client roots cannot widen user/admin server restrictions. No interactive consent in loader; manifests cannot grant access. | Protocol error shape and server configuration UX. |
| D4 — Linked manifests | Under restrictive policy, allow Package.ashe symlink only when its canonical target is inside that package's canonical root and satisfies access policy. Do not silently change historical CLI behavior. | Exact diagnostics and treatment of a manifest link that points inside another separately authorized root: it is still rejected by the package-local rule. |
| D5 — Read classes | Read authorization is limited to inputs required for the requested operation. Under restrictive policy, deny by default any file class not explicitly authorized for that request. Distinguish manifests, source, metadata, generated modules, and future external inputs. Read does not grant write, execution, subprocess, or network access. | Exact inventory and names of classes in implementation. |
| D6 — Scope | #102 concerns read authorization for the dependency graph and semantic queries. Write/process/execute/network isolation is separate. | Whether a later security gate needs OS isolation before any untrusted MCP exposure. |
| D7 — TOCTOU | Path authorization is an acceptable logical-containment MVP with explicit limits; it is neither a sandbox nor adequate against hostile concurrent filesystem mutation. Untrusted-environment exposure needs an additional security gate before AI-8. | Platform-specific stronger enforcement if that gate requires it. |
| D8 — Request lifecycle | Immutable policy per request. Canonicalize/validate roots when constructing the request context and validate each effective destination before access. Changes affect subsequent requests; caches cannot expose data denied by the current policy. | Whether revocation should cancel an in-flight request or only govern the next request; see lifecycle notes below. |

These decisions supersede the corresponding alternatives below. They preserve current CLI behavior and #135; they do not make authorization a package-resolution rule.

## Executive recommendation

Adopt a hybrid boundary: keep package resolution and identity in ashe-package, but introduce an explicit, protocol-neutral access policy contract shared with the loader. For agent-facing queries, the caller constructs an immutable request policy from multiple canonical roots, intersected with server/user restrictions. The resolver must consult it before reading the root manifest and before every transitive manifest read; loader/query input reads use that same request policy. A dependency outside those roots fails closed with a stable diagnostic that gives only the authorized declaring location and a generic denial reason; it does not disclose the denied target's path, name, contents, or metadata.

For MCP, client roots are restricted by explicit server/user roots; they can narrow but never widen those grants. If the client does not provide valid roots, require explicit authorized server configuration or reject the query. A package manifest must never expand authorization. Current CLI behavior remains permissive by default; MCP must not become a dependency of compiler or loader crates.

This is application-level path authorization, not a sandbox. Canonical checks followed by ordinary filesystem opens remain vulnerable to TOCTOU and do not constrain subprocesses or generated programs. If protection against a malicious concurrent filesystem actor or untrusted build execution is required, use OS/container isolation and handle-based operations as a separate security project.

## Scope and evidence labels

- **Observed:** directly confirmed by source inspection at the baseline above.
- **Reproduced:** supported by a controlled execution against that baseline. No new adversarial runtime reproduction was run for this document.
- **Inference/risk:** follows from the code path or platform model but was not reproduced as an exploit.

The scope is graph-wide read authorization for loader and semantic-query operations, with MCP as a future consumer. It does not redesign package resolution, impose a registry, change #135, authorize filesystem writes, or sandbox native execution.

### Evidence confidence

| Classification | Finding | Evidence and limit |
|---|---|---|
| Demonstrated in integrated behavior | Package-local Sources containment is implemented and its regression suite covers the approved #135 behavior; external local path dependencies remain resolvable against their own package roots. | Current loader/package source plus integrated #135 tests/docs. This demonstrates those bounded behaviors, not graph isolation. |
| Confirmed by source inspection, not adversarially reproduced here | The resolver canonicalizes roots, reads manifests during recursive traversal, and has no request authorization context; relative .. dependencies are accepted while absolute manifest paths are rejected. | Current ashe-package graph and manifest code. No crafted attack or alternate filesystem provider was run. |
| Source-derived risk | A symlinked Package.ashe may be followed by ordinary file reading after only its containing package directory was canonicalized. | The current path construction and filesystem read imply symlink following; no dedicated reproducer was run for this issue. |
| Inference, not measured proof | Per-file authorization checks may add overhead; path-based check-then-open has a TOCTOU window; broad permission/cache reuse could expose unauthorized query data. | Platform/file-system design risks. No timing, race, or cache-isolation experiment exists yet. |
| Not observed | No evidence that a user secret was read or disclosed, no MCP operation currently exists in main, and no #102 exploit has been reproduced. | This design must not describe those risks as confirmed incidents. |

## Current behavior in Ashe

### Resolution and identity

Observed in ashe-package/src/graph.rs: resolve_graph canonicalizes the requested package root, reads its Package.ashe, parses local dependencies, and recursively visits dependency roots. The manifest grammar rejects absolute dependency paths and normalizes relative paths, but allows ..; each dependency resolves relative to its containing package. Canonical roots are used for filesystem access. The resolved package map is keyed by declared package name, and a repeated name at a different canonical root is rejected. The lock records normalized dependency paths and package versions, not absolute roots or content hashes.

A local dependency such as path "../dep" is intentionally supported. The loader independently validates each dependency's Sources/ against that dependency's own canonical root, per #135. This is package-local containment, not authorization of the graph.

A root argument can be absolute or name a directory through a symlink; the resolver canonicalizes it. A Package.ashe entry is read by joining it to the canonical package root. Ordinary file reads follow a symlink at the manifest path; no separate manifest containment check exists. This follows from the code; no exploit-specific test was run.

### Reads, writes, and execution by command

| Operation | Observed behavior | Access outside the initially named root |
|---|---|---|
| check package | Resolves transitive local packages, reads each manifest and each package Sources/**/*.ashe; validates each source root per #135. Without --locked it does not write Package.lock; with --locked it reads it. | Yes, by design: declared ../dep is read. A manifest symlink can target outside its package. No workspace allowlist exists. |
| build package | Same graph/source reads; updates Package.lock unless locked, writes artifacts, invokes Clang. Bridge Cargo operations require explicit bridge commands. | Yes: dependencies, outputs/staging locations, and external toolchain inputs. |
| run package | Builds then executes the native program. | Compile-time graph access plus generated program has the invoking user's OS permissions. Loader authorization cannot sandbox runtime access. |
| symbols / references | Query routes through load_project_sources with LockPolicy::Ignore; query commands are read-only and do not invoke LLVM/Clang. They read the complete local graph and generated-module inputs supplied by the CLI callback. | Yes: explicit external dependencies and a followed manifest symlink. Sources escape is rejected per package by #135. No graph-wide allowlist exists. |
| Single-file check/build/run | Accepts a caller-selected source file and reads it directly; build invokes Clang, and run executes the produced program. Package discovery may also load a package when the file belongs to a package. | The selected source can be anywhere the caller can name/read. Build and run add process/write/execute capabilities beyond query reads. |
| test | Discovers test files and sidecars below the current project and runs build/program processes for each case. | Reads package test fixtures and executes programs with the user's OS permissions; process isolation is not an OS sandbox. |
| Bridge discovery/build/plan | Explicit commands may read recipes and generated/package metadata and invoke Cargo/rustup/rustdoc; Cargo may use registry/cache paths outside the package. Some commands write generated files. | Yes, intentionally broader access and process behavior. It is not part of read-only query semantics and should not be implicitly granted by a query policy. |
| init and output-producing commands | init writes files in the current directory; build and bridge commands write outputs or generated artifacts. Output paths may be caller-selected. | Write destinations are not covered by a read-root policy and need distinct authorization if future tools expose them. |

ashe-loader performs IO and exposes loading functions without an access-policy parameter. ashe-package owns graph traversal but has no caller-supplied authorization context. ashe-query owns semantic query functions and uses the loader; CLI commands parse roots and choose lock behavior. No MCP server or MCP roots adapter is integrated. Current AI-Native docs put MCP/LSP at AI-8 after stable query/source-map contracts and a security review.

### Example layouts

Assume an MCP query has authorized root /work/app:

    /work/app/Package.ashe
      └── path "../shared" -> /work/shared/Package.ashe

/work/shared is outside the one authorized root. Policy A rejects the graph before shared sources are read. Policy B permits it only if /work/shared is also authorized. Policy C requires an explicit grant for the dependency edge or canonical package root. The recommended hybrid passes roots from the adapter to one shared policy service; the manifest cannot add a root.

    /work/app/Package.ashe -> /private/account/secret-package/Package.ashe  (symlink)

Today the manifest read follows this symlink after canonicalizing the package directory. A strict graph policy must authorize the effective manifest target too, not just the lexical package directory. Whether to categorically reject symlinked manifests is a separate compatibility decision.

    /work/app/Sources -> /work/app/generated-sources   (internal symlink)
    /work/app/Sources -> /private/account/shared       (external symlink)

#135 permits the first if the target is a directory strictly inside the canonical package root, rejects the second, and skips symlinks found below a valid Sources root. These rules do not imply that Package.ashe or other files are contained.

## Threat model

### In scope

1. Direct or transitive local dependencies outside workspace roots the user intended to expose to an agent.
2. Relative path traversal across multiple dependency edges. Ashe manifests reject absolute dependency strings today, but root arguments and other interfaces can be absolute.
3. Symlinked package roots or manifests redirecting reads outside authorized roots.
4. Multi-package workspaces where only a subset is authorized.
5. MCP clients without roots support, with no roots, or with stale/ambiguous roots.
6. Accidental reads of personal data, credentials, or another checkout through dependencies or links.
7. Concurrent filesystem changes between validation and later read.
8. Confusion between read-only query and write/process/execute capabilities.

### Out of scope unless separately expanded

- Preventing a hostile process with write access from racing path checks using current path-based APIs.
- Sandboxing run, Clang, Cargo, rustup, rustdoc, or generated binaries.
- Network isolation or registry trust; the current graph is local only.
- Protecting a host where the MCP server itself is compromised or overprivileged.
- Immutable/reproducible source contents: Package.lock stores graph/version data, not source hashes.

### Distinguish the concepts

| Concept | Meaning | Ashe status |
|---|---|---|
| Resolution | Determine the packages and source paths in a graph. | Implemented in ashe-package. |
| Package-local containment | Require each Sources target inside its own package. | Implemented by #135. |
| Authorization | Decide whether a caller may read every resolved package/file. | Not implemented graph-wide; issue #102. |
| Sandbox | OS-enforced limits on filesystem, process, and other effects including races. | Not implemented by #135 or the loader. |

## Reference systems

Package/workspace membership must not be read as a security guarantee.

| System | Relevant mechanism and limit | Lesson for Ashe |
|---|---|---|
| Rust/Cargo | Manifest path dependencies resolve relative to the manifest; workspaces and --manifest-path select build inputs. Cargo config, build scripts, proc macros and build commands may access outside package roots; Cargo is not a filesystem sandbox. Official docs: [dependency specification](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html), [workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html), [configuration](https://doc.rust-lang.org/cargo/reference/config.html). | Explicit dependency graph is not an allowlist. |
| Swift / SwiftPM | Manifests declare local dependencies and targets. Package and target membership organizes builds; it is not general OS access control. See the [SwiftPM documentation index/source](https://github.com/swiftlang/swift-package-manager/blob/main/Documentation/README.md) and [Apple PackageDescription API](https://developer.apple.com/documentation/packagedescription/). | Preserve local package ergonomics while query callers authorize roots separately. |
| Go | go.mod and go.work select modules/workspace use paths; workspace membership does not sandbox arbitrary process file access. [Go Modules Reference](https://go.dev/ref/mod#workspaces). | Workspace roots can be policy inputs, but the file-opening process must enforce them. |
| Deno | Runtime grants are explicit and separated by capability, including path-scoped read, write, network and run permissions. [Deno security](https://docs.deno.com/runtime/fundamentals/security/). | Separate read, write, process and network rights. This does not prove string-path checks defeat all host races. |
| Bazel | Sandboxing constrains action inputs/outputs using platform-dependent strategies and OS facilities; it is distinct from package resolution and has strategy/fallback limits. [Bazel sandboxing](https://bazel.build/docs/sandboxing). | Use OS isolation for stronger untrusted-build guarantees; document platform enforcement and fallbacks. |
| MCP | The 2025-06-18 Roots capability lets a client expose roots and notify changes. Roots communicate intended filesystem boundaries; the server must enforce them, and the protocol does not supply OS sandboxing. [MCP Roots](https://modelcontextprotocol.io/specification/2025-06-18/client/roots) and [current security best practices](https://modelcontextprotocol.io/docs/2025-11-25/tutorials/security/security_best_practices). | Intersect client roots with server/user restrictions. Missing roots must not silently mean unrestricted. |
| MCP filesystem server | The reference server documents allowed directories and path checks for its tools; this is application policy, not isolation of arbitrary subprocesses or filesystem races. [Official server source at a pinned revision](https://github.com/modelcontextprotocol/servers/tree/aeb33c4a7f9761f1428760579209344cbb7cb997/src/filesystem) (main at 2026-12-25). | Enforcement belongs in one reusable service, not duplicated per tool handler. |

These are official docs or project-maintained sources. TLS-verified URL checks ran on 2026-12-28; two old SwiftPM documentation URLs returned 404 and were replaced with the repository-maintained documentation index and Apple's API docs. Reachability does not validate every interpretation. Docs are live and may evolve; implementation must pin source revisions and re-check claims. No security or performance guarantee is inferred from commercial claims.

## Alternatives

Qualitative score: High/Medium/Low. Security means application-level read protection; none except E provides strong OS enforcement on its own.

| Option | Security | External local dependencies | Ergonomics | Cost/complexity | Portability/testing | Future remotes/cache | Protocol independence |
|---|---|---|---|---|---|---|---|
| A. One authorized root for whole graph | Medium; clear, but TOCTOU remains. | Low; sibling ../dep rejected unless common parent is granted. | Simple but surprising for monorepos. | Low. | High for basic tests; races platform-specific. | Medium. | High if enforced by loader. |
| B. Multiple explicit roots | Medium; least privilege with same TOCTOU limit. | High. | Good with clear root display; no loader prompts. | Medium for overlap, identity, lifecycle. | High deterministic testability; filesystem differences remain. | High; caches can be explicit roots. | High if one service owns matching. |
| C. Per-dependency grants | Medium-high if edge/root grants explicit. | High and precise. | Repeated transitive prompts can be confusing. | Medium-high: edge identity, content changes, persistence/revocation. | Portable logic; more cases. | Medium; remote identity/content pinning complicates. | High only if shared; otherwise duplicated. |
| D. Inject policy independent of loader | Enables consistent checks; policy itself does not decide grants. | Depends on policy. | High across callers. | Medium initial, small check overhead to measure. | High via fake policy/filesystem. | High for new source kinds. | Highest independence; lowest duplication. |
| E. OS/runtime sandbox | Strongest for covered effects when correctly configured; platform dependent. | Medium via mounts. | Operational setup cost. | High. | Uneven macOS/Linux/Windows support. | High with mounted caches. | Protocol-independent, not a replacement for semantic policy. |
| F. Hybrid (recommended) | D plus B for initial policy; E only when hostile execution is in scope. | High. | Server/user grants constrain protocol roots; deterministic denial. | Medium-high, staged. | Portable contract with OS-specific stronger mode. | High. | High if D is the single authority. |

Choose F: D as the shared boundary and B as the initial agent-query model. An MCP request's effective roots are the intersection of valid client roots and server/user-authorized roots; if client roots are absent or invalid, only explicit server configuration can supply a grant. Deny unauthorized dependencies deterministically; a user can change grants for a later request. A single root is the one-root instance of B. Keep current CLI behavior permissive by default; any future restrictive mode must be explicit and owner-approved. Do not add interactive prompts to the loader. E remains separate unless the threat model expands to untrusted execution.

## Proposed architecture and responsibilities

Names and signatures are conceptual and unapproved.

1. **ashe-package — resolution and identity authority:** deterministic graph traversal, package identity and edge provenance. It must not own user grants or know MCP. Every manifest read in traversal is guarded before contents are opened.
2. **Shared access-policy contract and implementation:** adapters construct an immutable request policy; a protocol-neutral contract evaluates operation class, package boundary, effective canonical candidate, provenance and allowed roots. It owns permit/deny decisions, not graph resolution. Contract placement remains open: expose a minimal resolver contract at the package boundary or use a dependency-neutral layer consumed by package and loader. Do not make ashe-package depend on ashe-loader, or place the only implementation in a loader-only layer that the resolver cannot consult.
3. **ashe-loader — loading coordination:** passes the same request policy into graph resolution and uses it for source, metadata and generated-input reads. It retains #135's per-package Sources containment as an additional rule. It does not recreate root matching.
4. **ashe-query — semantic engine:** receives policy-governed inputs and performs queries. It has no MCP concepts, prompts or separate filesystem authorization.
5. **CLI adapter:** selects current permissive behavior by default. A future restrictive policy can be selected explicitly without changing that default; selection mechanism remains unapproved.
6. **MCP and LSP adapters:** build request contexts from protocol/user/server data and pass them inward. MCP roots cannot exceed server/user grants. Adapters remain independent from each other and compiler semantics.
7. **Optional OS isolation:** separate from this read policy and loader API; relevant to compiler subprocesses or generated program execution.

### Component dependencies and request flow

```mermaid
flowchart LR
  CLI[CLI adapter] --> C[Request access context]
  MCP[MCP adapter] --> C
  LSP[LSP adapter] --> C
  C --> L[ashe-loader]
  C --> P[Shared access-policy contract]
  L --> G[ashe-package resolver]
  L --> P
  G --> P
  G --> F[Manifest reads]
  L --> S[Source metadata and generated reads]
  P -. authorizes each read .-> F
  P -. authorizes each read .-> S
  L --> Q[ashe-query]
  Q --> A[ashe-semantics]
```

The edges to the contract represent checks, not policy ownership inside the resolver. The resolver computes graph structure and identity; the policy decides whether each attempted read is allowed. No protocol adapter is a dependency of package, loader, query or semantic crates.

```mermaid
sequenceDiagram
  participant Adapter as CLI MCP LSP adapter
  participant Policy as Immutable request policy
  participant Resolver as ashe-package resolver
  participant FS as Filesystem
  participant Loader as ashe-loader
  Adapter->>Policy: Build context from canonical roots and server restrictions
  Adapter->>Resolver: Resolve requested root with policy context
  Resolver->>Policy: Authorize root manifest candidate
  Policy-->>Resolver: Permit or deny
  alt denied
    Resolver-->>Adapter: Error before manifest content read
  else permitted
    Resolver->>FS: Read manifest content
    Resolver->>Resolver: Parse dependency edges with spans
    loop each direct and transitive dependency
      Resolver->>Policy: Authorize effective manifest destination
      Policy-->>Resolver: Permit or deny
      alt permitted
        Resolver->>FS: Read dependency manifest
      else denied
        Resolver-->>Adapter: Denial at edge; no partial query result
      end
    end
    Resolver-->>Loader: Graph, canonical roots and edge provenance
    Loader->>Policy: Authorize each required source/metadata/generated input
    Policy-->>Loader: Permit or deny
    Loader->>FS: Read authorized inputs only
  end
```

For each manifest the order is: establish canonical package root; resolve the effective manifest target without reading contents; under restrictive policy require a regular file strictly inside that package's canonical root; ask the immutable request policy for manifest-read permission; only then read and parse bytes. The parent manifest supplies dependency path, expected name and span, so the resolver can deny before opening a transitive manifest. Canonicalization/stat is filesystem interaction, but denial must precede reading file contents.

Authorize read classes separately: package manifests, Sources/**/*.ashe, generated descriptors/data, package metadata and future external inputs. Under restrictive policy, a class is denied unless explicitly allowed for the request. Root authorization constrains where an allowed class may be read; it does not permit arbitrary files under that root. The operation limits which classes are needed. Generated inputs need their own checks. Embedded standard-library data is compiler-owned. A read grant never implies writes, process launch, program execution or network access.

### Request lifetime and revocation

The policy is immutable for one request. Root, server configuration and revocation changes govern subsequently constructed requests. Unless cancellation is separately designed, an in-flight request completes or fails under its original snapshot; it is not silently switched mid-resolution. Revocation is therefore not retroactive for active work. An adapter may separately cancel active requests, but this is not part of the loader contract.

Any query cache must include an authorization-policy identity/version and source snapshot. Before returning cached data, it must verify that every contributing input is still authorized by the current request. It cannot serve results produced from a root the current request may not read. A restrictive-policy denial returns no partial query result even if some graph nodes were already read or analyzed internally.

### Transitive dependency flow

1. Caller selects operation intent and explicit capability policy.
2. Canonicalize requested root; verify policy before resolution reads its manifest. Preserve logical paths for diagnostics and identity.
3. Resolve graph retaining edge provenance. Before each dependency manifest read, authorize its effective canonical target. Manifest cannot expand policy.
4. Authorize every package root, then preserve #135's per-package Sources containment and authorize every source file.
5. Authorize generated module/metadata inputs independently.
6. On denial, stop before reading the denied file and return no partial symbols/references. Use a stable diagnostic with only the authorized declaring manifest's span (when available), a generic denial reason and an authorized policy label. Do not echo the denied target's path, name, contents or metadata, and do not reveal absolute external paths.
7. On MCP root changes, apply the new policy to the next query and invalidate stale query/cache data as required.

Canonicalization helps resolve ordinary path equivalence but is not race-free. A future stronger backend may use directory handles/open-beneath/no-follow primitives with platform adapters and explicit fallback disclosure. This is a separate decision, not a portable guarantee.

## Compatibility, diagnostics, migration

- Current CLI behavior remains permissive by default, preserving external local dependencies. A future explicit restrictive mode may reject packages previously accepted and needs an owner-approved selection and diagnostics contract; #135's default behavior must not change.
- Under restrictive policy, a Package.ashe symlink resolving outside its own canonical package root is rejected even when its target is inside another authorized root. This prevents borrowing another package's manifest as this package's identity. The new restriction does not change the historical CLI default.
- Denial is new behavior for a future restrictive query surface. Stable diagnostic code/schema changes need compatibility review.
- Do not expose the denied target's path, name, contents, metadata or absolute destination. A diagnostic may cite only an already-authorized declaring location, generic reason and authorized policy label.
- Fail closed without partial output, consistent with AI-2 query behavior on load/analysis errors.
- Migration proposal: prototype policy semantics internally; leave CLI selection unchanged until approved; enable MCP enforcement only after AI-8 authorization; let non-MCP query embeddings use the same policy contract. No flags/config keys/API names are selected.

## Cost and measurement

Expected extra work is canonicalizing/checking each graph package and each file before read. Current loader already canonicalizes package roots and Sources roots, so package overhead may be small; per-file metadata/open checks may dominate large graphs or network filesystems. Measure before claiming cost.

Use deterministic representative graphs: 1 package; 100/1,000 files; 50-node deep graph; overlapping/multiple roots; internal symlink tree. Test on macOS ARM64 and Linux x86_64. Record exact commit, toolchain, OS/filesystem, warm/cold cache, samples, p50/p95, RSS, file count, canonicalization count and exact query output. Interleave permissive/authorized runs. Keep network/mounted filesystems separate. Include early and deep denial. Do not add costly benchmarks to hosted CI.

## Validation matrix

| Case | Expected result |
|---|---|
| One package, all files under authorized root | Query succeeds with identical logical paths and identities. |
| ../dep outside root, second root authorized | Succeeds; each Sources remains contained by its own package. |
| Direct/transitive dependency outside roots | Fail before first unauthorized manifest/source read; no partial query. |
| Two edges converge on one authorized package | Deterministic single identity; consistent authorization. |
| Duplicate package name at two canonical roots | Existing resolver error remains. |
| Absolute manifest dependency | Existing rejection remains; absolute CLI root is evaluated by policy. |
| Manifest symlink inside authorized package | Behavior matches explicit manifest-symlink rule. |
| Manifest symlink outside authorized roots | Denied before parsing contents. |
| Manifest symlink target is in a different explicitly authorized package root | Restrictive policy still denies: manifest target must remain inside its own package root, even if the target root is otherwise authorized. Permissive CLI behavior remains unchanged. |
| MCP client asks for roots broader than server/user roots | Effective policy is their intersection; server/user restriction wins. Requests outside it are denied. |
| No valid client roots and no explicit server grants | Reject before reading the requested package manifest. |
| Unauthorized transitive dependency | Deny before opening its manifest contents; diagnostics retain parent edge provenance and span where available. |
| Permission revoked after request context creation | Existing request keeps its immutable snapshot unless adapter cancels it; next request uses new policy and cannot reuse now-unauthorized cached results. |
| Same package/query under permissive CLI and restrictive agent policy | Default CLI retains current accepted behavior; restrictive query denies when its roots exclude an input. Results are not treated as equivalent authorization outcomes. |
| Part of graph read before a later denial | No symbols/references or cached result are returned; no partial-output contract. |
| Symlinked package root | Check canonical target; preserve deterministic logical identity. |
| External Sources symlink | Still rejected by #135. |
| Internal Sources symlink and nested symlink | #135 behavior retained: root allowed, nested link skipped. |
| Similar prefixes (/work/app, /work/application) | Component containment does not confuse sibling prefix. |
| MCP roots absent/unsupported | Fail closed absent explicit server grants. |
| Overlapping/duplicate/changed MCP roots | Deterministic normalization; next-request policy applies; no stale cache exposure. |
| Generated metadata outside authorized roots | Deny before reading. |
| CLI check/build/run under current behavior | Unchanged until explicitly authorized; run remains unsandboxed. |
| symbols and references, same graph/policy | Same authorization and logical paths; no partial denial result. |
| Concurrent path swap | Document residual TOCTOU; reproduction is informative, not a pass claim. |
| Windows drive/UNC and macOS/Linux case rules | Platform-specific containment tests; Windows is a portability target, not verified support. |

Use fake policy/filesystem seams for deterministic unit tests; retain end-to-end symlink fixtures on supported hosts. Compare policy-allowed output against current loader output. Tests do not prove sandboxing.

## Candidate implementation units

These are candidate boundaries only; none is authorized by this document. Do not expose restrictive policy to users until U1–U3 are integrated and the authorization path covers manifest, source and metadata reads end-to-end.

| Unit | Scope | Dependencies | Independent work | Acceptance |
|---|---|---|---|---|
| U1 — Shared read-policy contract and request semantics | Specify immutable request context, multi-root intersection, read classes, package-edge provenance, denial/no-partial-result behavior, default permissive CLI selection, cache identity and dependency-neutral placement. No public names/API fixed here. | None. | Design can begin immediately; other units can review this contract. | No cycles: package and loader consume a lower-level contract; no protocol crate dependency. Tests/spec cover root normalization, intersection, operation/file class and logical path preservation. |
| U2 — Pre-read manifest authorization in graph resolution | Ensure the root and every transitive manifest are authorized before contents are read; preserve resolver ownership of graph/identity; implement restrictive-only same-package canonical manifest target rule. | U1 integrated. | Resolver implementation can proceed without MCP adapter. | An unauthorized transitives' bytes are never read; parent edge/span retained; external manifest denied even if another allowed root contains it; default CLI behavior unchanged. |
| U3 — Loader authorization for source and metadata inputs | Apply the same request contract to sources, generated modules, descriptors and other loader inputs; keep #135 source-root containment. | U1 and U2 integrated. | Can implement independently of MCP/LSP adapters. | Each read is classified and checked before content; no broad “all files under root” grant; allowed output parity; no policy duplication. |
| U4 — Adversarial conformance and cache/revocation tests | Add deterministic policy, resolver and loader tests for denial ordering, multi-root intersection, manifests, source classes, no partial output, request snapshots and cache isolation. | U1 design can start now; resolver cases need U2 and full loader cases need U3. | Test design starts before implementations; final executable matrix integrates after U2/U3. | Tests prove denial precedes contents read with an instrumented reader; old request snapshot is stable; next request cannot retrieve revoked cached inputs. |
| U5 — LSP and non-MCP adapter policy contract | Define how non-CLI query adapters supply the same request context without protocol coupling. | U1–U3 integrated. | Design can proceed after U1; adapter integration needs enforcement. | Adapter cannot widen server/user grants; no MCP types leak into loader/query. |
| U6 — MCP roots adapter (AI-8) | Build request policy from MCP client roots intersected with explicit server/user grants; handle missing/invalid roots and root-change notification. | U1–U4 integrated; U7 passed for any untrusted-environment exposure; AI-8 query/security gate and separate owner authorization. | Protocol design may start independently; implementation blocked on AI-8. | Missing/invalid roots reject absent explicit server grants; server restrictions always win; denial returns no partial query; roots update only future requests. |
| U7 — Untrusted-environment security gate | Before AI-8 exposure to untrusted environments, decide if path MVP is sufficient or OS/handle isolation is required; scope subprocess, write and runtime protections separately. Combine this gate with, and do not replace, AI-3's separate pre-MCP requirements for input/output limits, response-string handling, #139, and its other listed prerequisites. | Threat model and U1–U4 evidence; does not block current CLI permissive mode. | Security design can proceed independently; OS sandbox is outside #102 implementation. | Written gate says which adversaries/platforms are covered, residual TOCTOU, fallback behavior, and whether untrusted MCP is permitted. U6 cannot expose untrusted workspaces until this gate and the other AI-3 pre-MCP gates pass. |

## Decisions requiring owner approval

1. What exact request-policy contract placement avoids dependency cycles while minimizing public surface: minimal resolver-boundary contract or dependency-neutral shared layer?
2. What error envelope/code should a restrictive query use, and how should it display a denied dependency without leaking absolute paths?
3. Should revocation cancel in-flight requests, beyond the approved default that each request uses an immutable snapshot and changes apply to later requests?
4. Which concrete file classes are required for each query and which are server-trusted embedded inputs?
5. What explicit public mechanism, if any, should select a future restrictive CLI mode? Current CLI default remains unchanged.
6. What evidence and platform coverage must the pre-AI-8 untrusted-environment security gate require? Does path MVP suffice for trusted local roots, while untrusted MCP remains blocked?
7. Should policy cache identity be a full normalized policy value or opaque version/token, while preventing cross-policy result reuse?

## Primary references

- Ashe #102: https://github.com/roncuevas/ashe/issues/102
- Ashe #100: https://github.com/roncuevas/ashe/issues/100
- Ashe #135: https://github.com/roncuevas/ashe/pull/135
- Package graph: [graph.rs](../../crates/ashe-package/src/graph.rs)
- Loader: [project.rs](../../crates/ashe-loader/src/project.rs), [sources.rs](../../crates/ashe-loader/src/sources.rs)
- Query: [ashe-query lib.rs](../../crates/ashe-query/src/lib.rs)
- CLI query adapters: [symbols](../../crates/ashe-cli/src/symbols_command.rs), [references](../../crates/ashe-cli/src/references_command.rs), [module loader](../../crates/ashe-cli/src/module_loader.rs)
- Ashe package rules: [v0.5 ecosystem design](../V0.5_ECOSYSTEM_DESIGN.md); AI-2: [contract](../AI_NATIVE_AI2_CONTRACT.md)
- AI-8/security gate: [AI-Native roadmap](../AI_NATIVE_ROADMAP.md), [design](../AI_NATIVE_DESIGN.md), and AI-3's [pre-MCP gates](../AI_NATIVE_AI3_DESIGN.md#before-mcp-not-part-of-ai-3)
- MCP 2025-06-18 Roots: https://modelcontextprotocol.io/specification/2025-06-18/client/roots
- MCP current security best practices (2025-11-25 docs): https://modelcontextprotocol.io/docs/2025-11-25/tutorials/security/security_best_practices
- MCP filesystem server (main pinned at `aeb33c4a7f9761f1428760579209344cbb7cb997`, 2026-12-25): https://github.com/modelcontextprotocol/servers/tree/aeb33c4a7f9761f1428760579209344cbb7cb997/src/filesystem
- Cargo dependency, workspace and config refs: https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html ; https://doc.rust-lang.org/cargo/reference/workspaces.html ; https://doc.rust-lang.org/cargo/reference/config.html
- SwiftPM docs index/source (main pinned at `899df27cf122f654fb6114632d8b48500afcb72c`, 2026-12-23): https://github.com/swiftlang/swift-package-manager/blob/899df27cf122f654fb6114632d8b48500afcb72c/Documentation/README.md
- Apple PackageDescription API: https://developer.apple.com/documentation/packagedescription/
- Go workspace: https://go.dev/ref/mod#workspaces
- Deno permissions: https://docs.deno.com/runtime/fundamentals/security/
- Bazel sandbox: https://bazel.build/docs/sandboxing

## Open questions and evidence limits

Absolute external local dependencies are independent of authorization; Ashe currently rejects them. Manifest symlink containment remains open. Future remotes/caches need content/source identity beyond current lock data. Windows is not currently verified. No controlled exploit reproduction, user study, MCP server implementation, Windows run, race reproduction, or authorization-overhead benchmark was performed.
