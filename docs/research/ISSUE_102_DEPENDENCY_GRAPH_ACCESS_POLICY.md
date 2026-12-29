# Issue #102 — Dependency-graph access policy and MCP isolation

**Status:** U1 and U2 are integrated in `main`; U2 merged in [#162](https://github.com/roncuevas/ashe/pull/162) at `aca874943c217c5e4f5bdd58bd005fe6b2fe1254`. U3 is implemented in [#169](https://github.com/roncuevas/ashe/pull/169), an open review candidate for [#102](https://github.com/roncuevas/ashe/issues/102): `ashe-loader` accepts the same immutable policy for graph resolution, package discovery, source discovery/reads, and lockfile verification. The existing CLI path remains permissive. This is path-based logical authorization, not a sandbox and not object-bound filesystem enforcement. No U4–U7 work is included. Independent of the package-local Sources decision in [#100](https://github.com/roncuevas/ashe/issues/100), implemented by [#135](https://github.com/roncuevas/ashe/pull/135) at `5b50a5831a687c74eddd41900e20ec7fbc143e8e`.

**Repository baseline inspected for this U1 closure:** `origin/main` at `b69abf5fb0e0e6dbb4d1d010a0ac202ed63f6cda` (2026-12-28). Recheck all implementation facts against `origin/main` before implementation.

**U3 implementation baseline:** `origin/main` at `aca874943c217c5e4f5bdd58bd005fe6b2fe1254`, after #162 integrated U2. Before opening #169, the branch was updated by normal merge to current `origin/main` at `1450eb80688dc39aaabc00a0af4d9b9c43b6e593`. The intervening #157 and #165 changes do not touch `ashe-package`, `ashe-loader`, `ashe-query`, or the CLI loader adapter. #168 remains open and was not used as a dependency.

**Change since prior review:** `origin/main` advanced from `6e2816c92506800bcf51f7db4bf1415426144a31` to `aaaebccdc235789b4836d4334bad9d59ece721e9` through #151 and #153, then to this baseline by integrating AI-3a in #150. Those changes add an in-memory query snapshot but no graph-wide request authorization. The current query surface includes symbols, references, and types; all must eventually use the same request contract. `docs/AI_NATIVE_ROADMAP.md` still labels AI-3a “in review” at this baseline even though #150 is integrated; this proposal records the mismatch and does not modify the official roadmap. This refresh is source inspection, not exploit reproduction or a security guarantee.

## Approved design directions

The owner approved these directions for this design on 2026-12-28. They do not authorize implementation, stable public APIs, flags, configuration keys, or concrete type/crate names.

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

### U1 placement decision

The owner approved **option C**: keep the authorization contract conceptually independent from package resolution, but initially host its implementation in a distinct module in `ashe-package` if and when implementation is authorized. `ashe-package` already owns graph traversal and is a direct dependency of `ashe-loader`; this is the smallest placement that lets resolver-time manifest reads and loader-time source/metadata reads consult the same decision without a dependency cycle or another crate. The module must not become the owner of package identity, dependency resolution, query semantics, protocol roots, or filesystem execution.

The hosting location is not an architectural claim that `ashe-package` is the permanent owner. Do not create a crate in advance. Reconsider extraction only when an objective trigger appears: a second non-workspace consumer must use the contract without depending on `ashe-package`; the module begins depending on package-specific graph types; a supported virtual/in-memory provider needs the contract without the resolver; or platform-specific secure-open implementations create a dependency direction or maintenance burden that cannot remain cohesive in the package crate. Any extraction needs a dependency graph and compatibility plan first.

The eventual cross-crate use from `ashe-loader` will require a Rust-visible workspace boundary. That boundary is not automatically a stable language or semver promise, but it is still a crate API and must be reviewed before implementation. This document deliberately fixes no item names, signatures, visibility declarations, or public re-exports.

There is one important placement limit: `ashe-package` currently depends on `ashe-lexer` because manifest dependency diagnostics carry source spans. Hosting the policy module there does not remove that crate-level dependency. The policy contract itself must not consume or expose `Span`, AST/parser/backend types, or protocol types; this is conceptual/type-level independence, not a claim that the containing Cargo crate has no such dependencies. If the owner requires crate-graph isolation from lexer/span dependencies, option C cannot provide it without a separate extraction or a broader package error refactor. Neither is authorized or recommended as part of U1 by default.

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

Since #150, `ashe-query` also exposes an in-memory `Snapshot`: one load and analysis can answer multiple query kinds from the same source text. The AI-3 design intends it to live for one operation, but the current object has no authorization context or enforced request lifetime; a caller can retain it. It does not persist to disk or incrementally invalidate data. Snapshot consistency is about one loaded text version; it does not restrict which files the loader reads. The official AI-Native roadmap's status sentence still says 3a is “in review,” which is stale relative to the integrated #150 code; that official-document correction is outside this proposal.

### U2 resolver implementation candidate

The policy-aware resolver path is in `ashe-package`; the existing `resolve_graph` entry delegates to the permissive policy and retains its historical CLI behavior. Resolution and package identity remain in the resolver, while each manifest filesystem operation is decided by the shared `AccessPolicy`. A manifest cannot add roots or grants. U2 is integrated by #162; U3 connects the loader to this resolver path.

For a restrictive request, the caller supplies the package route in the namespace of the request's canonical roots; the resolver still checks its effective package location. Before canonicalization, it authorizes the declared manifest route for symlink resolution, existence checks, and metadata access, covering the filesystem work needed to obtain the effective route. It then checks the effective package location, canonicalizes `Package.ashe`, requires the effective manifest to be a strict descendant of that package's canonical root, and applies the policy to the effective route before metadata inspection and content reading. The manifest must resolve to a regular file. A target in another authorized root is still rejected by the package-local linked-manifest rule. Package identity remains the parsed manifest name; graph edges keep normalized manifest-declared dependency paths; diagnostics use the logical manifest route rather than the effective target.

The reader instrumentation is compiled only for tests and records paths at the single helper immediately surrounding the actual manifest content read. Tests cover a denied root with zero reads, a denied transitive dependency after only the parent read, a missing content grant with zero reads, similar-prefix roots, permitted local external dependencies under the permissive path, internal/external manifest symlinks, sanitized denials, and preservation of allowed graph identity and edges. Resolver results are returned only after traversal completes, so a denial produces an error rather than a partial graph.

These checks authorize paths, not opened filesystem objects. Canonicalization can inspect a candidate route before the effective destination is known, and the ordinary metadata/read sequence still has a TOCTOU window. This candidate does not constrain source, lockfile, generated-module, write, process, execution, or network access; it is not a sandbox. U3 must apply the same policy contract to loader inputs before any broader query integration.

### U3 loader implementation candidate

U3 adds policy-aware loader entry points that receive the same immutable `AccessPolicy` and pass it to `resolve_graph_with_policy`. Package discovery metadata, source-root resolution, directory enumeration, entry discovery/type checks, source reads, and lockfile verification are checked under the `Metadata`, `Source`, or `Manifest` class before the corresponding operation. Restrictive lookup rejects parent-navigation components before resolving symlinked parents, so lexical normalization cannot change the path that the filesystem will inspect. A restrictive request cannot use `LockPolicy::Write`. Denial returns a path-free `LoadError::AccessDenied`, and source modules remain local until the complete load succeeds, so an error does not publish a partial project. Existing loader entry points wrap the policy-aware path with `AccessPolicy::permissive()` to preserve CLI behavior.

The callback used for generated modules has a policy-aware form and receives the same request snapshot. The current built-in CLI generators have not yet been instrumented per operation; their policy-aware adapter fails closed before invoking discovery under a restrictive policy. Permissive CLI behavior is unchanged. Fine-grained access to generated bridge/Rust-API inputs under a restrictive request remains a follow-up before those providers can be enabled there; a caller-supplied provider is responsible for checking the passed policy before each filesystem operation.

The loader test instrumentation observes the actual source-reader boundary and filesystem enumeration/type operations. Tests demonstrate a denied source content grant makes zero calls to the source reader, denied entry discovery prevents the entry metadata call, parent navigation through a symlink is rejected before probing the target, a permitted request preserves logical module paths, and restricted lock writes are rejected before creating a lockfile. These tests verify ordering in the exercised loader paths; they do not prove race-free filesystem-object authorization. `project_root`, `package_name`, `read_source`, and the legacy loading APIs remain permissive compatibility helpers; policy-aware counterparts are available for request-scoped callers.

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

1. **ashe-package — resolution and identity authority:** deterministic graph traversal, package identity and dependency-edge provenance. It does not own user grants or know MCP. Before root or transitive manifest contents are read, resolution asks the same request policy used by the loader.
2. **Authorization contract — one decision authority:** a protocol-neutral, value-level contract hosted initially in its own `ashe-package` module if later authorized. It evaluates the immutable request policy, requested operation/class, logical candidate and effective destination. It does not resolve dependencies, open files, parse syntax, or accept grants from manifests. Filesystem work remains with its caller/provider.
3. **ashe-loader — loading coordination:** passes the same request policy into graph resolution and uses it for source, metadata and generated-input reads. It retains #135's per-package Sources containment as an additional rule. It does not recreate root matching.
4. **ashe-query — semantic engine:** receives policy-governed inputs and performs symbols, references, and types queries. It has no MCP concepts, prompts or separate filesystem authorization.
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

The edges to the contract represent checks, not policy ownership inside the resolver. The resolver computes graph structure and identity; the one policy authority decides whether each filesystem operation is allowed. The loader and resolver may both request decisions, but neither duplicates root matching. No protocol adapter is a dependency of package, loader, query or semantic crates. The contract is not a generic filesystem abstraction: providers may evolve independently behind the operation boundary without adding generic traits now.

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

For each manifest the conceptual order is: check that the request permits attempting this manifest class under the already-granted logical package/root; resolve the effective target without reading contents; under restrictive policy require a regular file strictly inside that package's canonical root and authorized roots; ask the same immutable policy about that effective destination; only then read and parse bytes. The parent manifest supplies dependency path, expected name and span, so the resolver can deny before opening a transitive manifest. Path resolution and the metadata needed to identify an effective target are themselves filesystem interactions and can have observable errors; their output must be minimized and sanitized. Path-based ordering does not close TOCTOU.

Authorize file classes separately: package manifests, `Sources/**/*.ashe`, generated descriptors/data, package metadata and future external inputs. Under restrictive policy, a class is denied unless explicitly allowed for the request. Root authorization constrains where an allowed class may be accessed; it does not permit arbitrary files under that root. The operation limits which classes are needed. Generated inputs need their own checks. Embedded standard-library data is compiler-owned. A read grant never implies writes, process launch, program execution or network access.

### Filesystem operations covered by policy

Authorization is not just a guard around reading bytes. Under restrictive policy, the contract must classify and govern each operation that can reveal names, existence, type, location, or contents. Exact internal operation names remain open.

| Operation | What it can reveal or cause | Required policy treatment |
|---|---|---|
| Read file content | Source, manifests, metadata or generated input contents | Authorize the file class and effective destination before opening/reading. Do not return bytes after denial. |
| Enumerate directory | Entry names, counts, and sometimes ordering or type information | Permit only directories needed for the requested operation. Do not return or diagnose unauthorized entry names; don't treat a root grant as permission to enumerate every subtree. |
| Query metadata/type | Whether a path exists, is a file/directory, size or timestamps | Treat as a disclosure-capable operation; permit only the minimum metadata required for a class check and suppress denied-path details. |
| Resolve symlinks/canonical path | Effective destination and existence/error distinctions | Resolve only as needed to decide containment; consider this a policy-governed operation, not a harmless string transform. Do not reveal the resolved unauthorized destination. Path resolution still has TOCTOU limits. |
| Check existence | Presence or absence of manifest/source/metadata | Treat as metadata access; don't probe arbitrary candidates outside the request's allowed classes/roots. |
| Discover entries/root | Package discovery, manifest discovery, source discovery or generated-input discovery | The search scope and discovered class must already be allowed. Under restrictive policy, discovery cannot broaden the request or disclose unauthorized names. |

The policy decision and the operation executor are separate responsibilities. Initially the existing native filesystem remains the executor. The boundary must leave room for a native provider, a virtual filesystem, in-memory sources, deterministic test providers, and later platform-specific handle-based opening. These are future provider choices, not U1 implementations, and do not justify adding a generic trait hierarchy now. A future provider must report the effective object it opened (or an equivalent identity) if the system claims object-bound authorization; a path-only authorization result cannot establish that guarantee.

### Request lifetime and revocation

The policy is immutable for one request. Root, server configuration and revocation changes govern subsequently constructed requests. Unless cancellation is separately designed, an in-flight request completes or fails under its original snapshot; it is not silently switched mid-resolution. Revocation is therefore not retroactive for active work. An adapter may separately cancel active requests, but this is not part of the loader contract.

The inspected baseline now has `ashe-query::Snapshot`, integrated by #150. It keeps loaded project text and selected semantic facts in memory so several queries within one snapshot use a consistent source read. The snapshot is not written to disk and has no incremental invalidation. `Snapshot::load` obtains inputs through the existing loader, whose reads are not graph-authorized; the snapshot is not an authorization boundary, and its intended one-operation lifetime is not enforced by the type. If a cache or reusable snapshot is used, it must separate four properties:

* **Authorization:** the current request permits every contributing input and derived output to be returned.
* **Integrity:** cached bytes/records have not been corrupted or substituted.
* **Freshness:** the cache still corresponds to the current source and relevant metadata snapshot.
* **Provenance:** the exact contributing logical paths, effective objects, file classes, and derivation are known well enough to re-check access.

Before returning a cached result to a request, the current immutable request policy must authorize the contributing inputs again. Under a future policy-aware design, a snapshot may be reused within the request whose policy authorized its load; reuse across requests requires reauthorization of all provenance. This applies equally to positive entries, negative entries, cached diagnostics, and derived metadata. A denial may not reuse a prior success or a diagnostic that exposes an unauthorized path. Cache keys or versions can help isolate policies but are not proof of authorization. Revocation affects future requests; an in-flight request retains its original snapshot unless an adapter separately cancels it. No stale result from the old snapshot may be returned to a new request that denies an input. A restrictive-policy denial returns no partial query result even if some graph nodes were already read or analyzed internally.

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

For U1/U2 experiments, add operation counts and separately report policy-decision cost, path-resolution/metadata cost, file-read cost and end-to-end query latency. Compare a permissive context against the same request with an allowing restrictive context, plus early and deep denial. Use unchanged fixtures and exact output equivalence. Start with an unoptimized implementation; only cache canonicalization or policy decisions after measurements show a repeatable cost and after invalidation/revocation semantics remain explicit. No current performance claim or threshold is established.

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
| U1 — Shared read-policy contract and request semantics | **Design approved.** If separately authorized, define the internal workspace boundary in a separate `ashe-package` module, immutable request semantics, multi-root intersection, file classes and filesystem operations, provenance, denial/no-partial-result, permissive CLI behavior, cache authorization, provider seam and security limits. No new crate or stable public API is selected. | None. | Complete as design; future coding still needs an explicit implementation authorization and a reviewed Rust-visible cross-crate boundary. U2 remains separate. | One decision authority; package owns resolution/identity; policy owns access decisions; operation executor is separate; no dependency on syntax/backend/protocol; default CLI unchanged; tests specified for operation classes, no-read-before-denial, cache reauthorization and logical identity. |
| U2 — Pre-read manifest authorization in graph resolution | Ensure the root and every transitive manifest are authorized before contents are read; preserve resolver ownership of graph/identity; implement restrictive-only same-package canonical manifest target rule. | U1 integrated. | Resolver implementation can proceed without MCP adapter. | An unauthorized transitives' bytes are never read; parent edge/span retained; external manifest denied even if another allowed root contains it; default CLI behavior unchanged. |
| U3 — Loader authorization for source and metadata inputs | Apply the same request contract to sources, generated modules, descriptors and other loader inputs; keep #135 source-root containment. | U1 and U2 integrated. | Can implement independently of MCP/LSP adapters. | Each read is classified and checked before content; no broad “all files under root” grant; allowed output parity; no policy duplication. |
| U4 — Adversarial conformance and cache/revocation tests | Add deterministic policy, resolver and loader tests for denial ordering, multi-root intersection, manifests, source classes, no partial output, request snapshots and cache isolation. | U1 design can start now; resolver cases need U2 and full loader cases need U3. | Test design starts before implementations; final executable matrix integrates after U2/U3. | Tests prove denial precedes contents read with an instrumented reader; old request snapshot is stable; next request cannot retrieve revoked cached inputs. |
| U5 — LSP and non-MCP adapter policy contract | Define how non-CLI query adapters supply the same request context without protocol coupling. | U1–U3 integrated. | Design can proceed after U1; adapter integration needs enforcement. | Adapter cannot widen server/user grants; no MCP types leak into loader/query. |
| U6 — MCP roots adapter (AI-8) | Build request policy from MCP client roots intersected with explicit server/user grants; handle missing/invalid roots and root-change notification. | U1–U4 integrated; U7 passed for any untrusted-environment exposure; AI-8 query/security gate and separate owner authorization. | Protocol design may start independently; implementation blocked on AI-8. | Missing/invalid roots reject absent explicit server grants; server restrictions always win; denial returns no partial query; roots update only future requests. |
| U7 — Untrusted-environment security gate | Before AI-8 exposure to untrusted environments, decide if path MVP is sufficient or OS/handle isolation is required; scope subprocess, write and runtime protections separately. Combine this gate with, and do not replace, AI-3's separate pre-MCP requirements for input/output limits, response-string handling, #139, and its other listed prerequisites. | Threat model and U1–U4 evidence; does not block current CLI permissive mode. | Security design can proceed independently; OS sandbox is outside #102 implementation. | Written gate says which adversaries/platforms are covered, residual TOCTOU, fallback behavior, and whether untrusted MCP is permitted. U6 cannot expose untrusted workspaces until this gate and the other AI-3 pre-MCP gates pass. |

## Decisions requiring owner approval

1. Which concrete file and filesystem-operation classes each query requires, including whether directory discovery and metadata checks are separately granted.
2. What restrictive-query error envelope/code is appropriate, while keeping denied paths and metadata private.
3. Whether revocation should cancel in-flight requests; approved default is immutable request snapshots and next-request changes.
4. What explicit public mechanism, if any, should select a future restrictive CLI policy. Current CLI default remains unchanged.
5. What pre-AI-8 security evidence/platform coverage is required, and whether path MVP suffices for trusted local roots. Untrusted MCP remains gated.
6. Which cache identity/version model, invalidation and provenance mechanism is warranted if a cache is added; do not introduce one solely for this policy.
7. Whether the internal cross-crate Rust-visible boundary can remain an `ashe-package` crate API without a stable public-support promise, or an extraction trigger is met. No API names/signatures are approved.

## Proposed future implementation sequence for U1 and boundary with U2

This is a proposal for later authorization, not an implementation plan currently authorized. U1 establishes the smallest contract; U2 wires it into manifest resolution. Do not combine the two merely to avoid a second PR: they touch different trust boundaries and can be reviewed independently.

| Slice | Likely files/components | Dependencies | Observational tests and acceptance | Rollback boundary |
|---|---|---|---|---|
| U1 — internal policy model and request semantics | One cohesive future PR: new module under `crates/ashe-package/src/`; `crates/ashe-package/src/lib.rs` only as needed to expose the workspace boundary; focused package tests. No resolver, loader, or `Snapshot` enforcement in this slice. | This design plus a separately authorized minimal Rust-visible workspace boundary. No branch/PR dependency. | Pure deterministic cases: normalized canonical-root inputs and multi-root intersection; operation/file-class decisions; manifest cannot add grants; immutable request snapshot; provenance sufficient for later checks; sanitized denial classification. Policy decision logic does no filesystem IO or protocol dispatch. | Revert the self-contained module/test slice without changing graph resolution, loader behavior, CLI defaults or public language semantics. |
| U2a — resolver manifest read boundary | `crates/ashe-package/src/graph.rs`, package tests, and the authorized cross-crate surface used by `ashe-loader` | U1 integrated; no open branch dependency | Instrumented deterministic reader proves root and every transitive manifest are authorized before content access; external denial occurs before read; resolver name/identity/edge/span results remain identical when allowed; CLI default stays permissive; restrictive symlink rule is tested separately. | Preserve existing resolver path behind default permissive selection or revert the isolated resolver adapter; do not modify #135 containment semantics. |
| U2b — diagnostics and compatibility | `crates/ashe-package/src/graph.rs`, loader/CLI error mapping only where required, targeted tests and docs | U2a | No unauthorized target path/name/content in text or JSON; no partial query output after late denial; errors retain authorized declaring-edge provenance. Public error/diagnostic shape requires owner approval first. | Revert only error mapping/diagnostic changes; do not mask denial or fall back to unrestricted reads. |

Expected compatibility for the eventual U1-only change is none at CLI/runtime because no restrictive mode is exposed. Internal Rust item visibility is a workspace compatibility concern; no stable external support is promised by this design. U2 must preserve the existing permissive CLI default and #135's package-local Sources checks. Tests must compare successful outputs, diagnostics and identities to baseline. For rollback, a failed restrictive path must fail closed; never silently fall back to permissive reads. No strategy may remove or weaken an existing test to obtain parity.

## U1 acceptance criteria for future implementation

1. Exactly one policy authority decides access; resolver and loader call it rather than reimplementing path matching.
2. The request context is immutable and protocol-neutral. MCP, LSP, CLI and manifests are not dependencies of the contract; manifests cannot change grants.
3. Root and transitive manifest reads require a decision before content access. Loader inputs use the same decision authority.
4. Policy covers content reads, directory enumeration, metadata/type queries, symlink resolution, existence checks and entry discovery, with restrictive default-deny for unapproved classes.
5. Logical paths, effective destinations and package identity remain distinct. #135's per-package Sources containment stays an additional rule.
6. Denial cannot disclose unauthorized paths, names, existence/type details or partial query results.
7. Cached content, negative answers, diagnostics and metadata are reauthorized against the current request and retain sufficient provenance. No cache is required by U1.
8. Provider execution stays separate from policy decisions. The design does not require a generic trait, new crate, platform-specific implementation or sandbox.
9. Documentation states path containment is an MVP, not object-bound authorization or OS/process isolation; TOCTOU remains, and untrusted-environment exposure stays gated before AI-8.
10. Any implementation must pass deterministic contract tests and existing CLI/query tests; U2 adds read-order instrumentation and end-to-end tests. Performance claims require the measurement method above.

### U1 implementation boundary

The initial module models an immutable policy with a permissive compatibility mode and a restrictive mode containing canonical roots and explicit file-class/operation grants. A decision checks a caller-supplied effective path by path components and returns a path-free allow/deny value. Restricting one policy by another intersects roots and grants, so request input cannot enlarge an existing server/user policy. Policy construction and decisions perform no filesystem operations.

The caller must provide canonical roots and the effective destination. The contract checks that restrictive paths are absolute and contain no parent-navigation components; it does not prove that a path is canonical, resolve symlinks, identify the object later opened, or close TOCTOU. No caller is wired to this module in U1, so current CLI behavior and graph/query reads are unchanged. It does not authorize caches or enforce absence of partial query results; those become observable requirements when U2–U4 integrate the policy. The Rust module is a workspace crate boundary, not a stable public API commitment.

## Primary references

- Ashe #102: https://github.com/roncuevas/ashe/issues/102
- Ashe #100: https://github.com/roncuevas/ashe/issues/100
- Ashe #135: https://github.com/roncuevas/ashe/pull/135
- Package graph: [graph.rs](../../crates/ashe-package/src/graph.rs)
- Loader: [project.rs](../../crates/ashe-loader/src/project.rs), [sources.rs](../../crates/ashe-loader/src/sources.rs)
- Query: [ashe-query lib.rs](../../crates/ashe-query/src/lib.rs)
- Reusable snapshot: [snapshot.rs](../../crates/ashe-query/src/snapshot.rs), integrated by [PR #150](https://github.com/roncuevas/ashe/pull/150)
- CLI query adapters: [symbols](../../crates/ashe-cli/src/symbols_command.rs), [references](../../crates/ashe-cli/src/references_command.rs), [module loader](../../crates/ashe-cli/src/module_loader.rs)
- Ashe package rules: [v0.5 ecosystem design](../V0.5_ECOSYSTEM_DESIGN.md); AI-2: [contract](../AI_NATIVE_AI2_CONTRACT.md)
- Blood provider/service-injection lesson: [Ashe comparative report](BLOOD_COMPARATIVE_RESEARCH.md), based on `anomalyco/blood` commit `36eefb4323b48135d55cbcaa4c0c70e28dd8046a`. This is a testability/provider-substitution analogy only, not a security guarantee or an adopted Blood API.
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

Absolute external local dependencies are independent of authorization; Ashe currently rejects them. Under restrictive policy, linked-manifest behavior follows the approved same-package canonical-containment rule; default CLI behavior remains unchanged. Future remotes/caches need content/source identity beyond current lock data. Windows is not currently verified. No controlled exploit reproduction, user study, MCP server implementation, Windows run, race reproduction, or authorization-overhead benchmark was performed. Blood-style service injection is treated only as a conceptual reminder that the executor/provider can be substituted; no Blood security property, API or implementation is adopted by this contract.
