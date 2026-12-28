# Issue #102 — Dependency-graph access policy and MCP isolation

**Status:** technical design proposal; this document approves no behavior or public API. Related to [issue #102](https://github.com/roncuevas/ashe/issues/102). Independent of the package-local Sources decision in [#100](https://github.com/roncuevas/ashe/issues/100), implemented by [#135](https://github.com/roncuevas/ashe/pull/135) at 5b50a5831a687c74eddd41900e20ec7fbc143e8e.

**Repository baseline inspected:** origin/main at 5b50a5831a687c74eddd41900e20ec7fbc143e8e (2026-12-28). Recheck all implementation facts against origin/main before implementation.

## Executive recommendation

Adopt a hybrid boundary: keep package resolution in ashe-package, but introduce an explicit, protocol-neutral access policy at the loader/query boundary. For agent-facing queries, the caller supplies a finite set of authorized canonical roots (or an explicitly designated unrestricted local-CLI policy); the loader resolves the complete graph and the access policy authorizes every package root and every file class the query will read before loading. A dependency outside those roots fails closed with a source-located, stable diagnostic that identifies the dependency edge and requested root without unnecessarily revealing an absolute path.

For MCP, client roots are policy input, not a security boundary by themselves. If the client does not advertise/provide roots, do not silently interpret that as “all paths are allowed”: require explicit user-approved server configuration or reject the query. A package manifest must never expand authorization. CLI compatibility is a separate owner decision; MCP must not become a dependency of compiler or loader crates.

This is application-level path authorization, not a sandbox. Canonical checks followed by ordinary filesystem opens remain vulnerable to TOCTOU and do not constrain subprocesses or generated programs. If protection against a malicious concurrent filesystem actor or untrusted build execution is required, use OS/container isolation and handle-based operations as a separate security project.

## Scope and evidence labels

- **Observed:** directly confirmed by source inspection at the baseline above.
- **Reproduced:** supported by a controlled execution against that baseline. No new adversarial runtime reproduction was run for this document.
- **Inference/risk:** follows from the code path or platform model but was not reproduced as an exploit.

The scope is graph-wide read authorization for loader and semantic-query operations, with MCP as a future consumer. It does not redesign package resolution, impose a registry, change #135, authorize filesystem writes, or sandbox native execution.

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
| Swift / SwiftPM | Manifests declare local dependencies and targets. Package and target membership organizes builds; it is not general OS access control. [SwiftPM dependencies](https://docs.swift.org/swiftpm/documentation/packagemanagerdocs/addingdependencies/) and [package description](https://docs.swift.org/swiftpm/documentation/packagedescription/). | Preserve local package ergonomics while query callers authorize roots separately. |
| Go | go.mod and go.work select modules/workspace use paths; workspace membership does not sandbox arbitrary process file access. [Go Modules Reference](https://go.dev/ref/mod#workspaces). | Workspace roots can be policy inputs, but the file-opening process must enforce them. |
| Deno | Runtime grants are explicit and separated by capability, including path-scoped read, write, network and run permissions. [Deno security](https://docs.deno.com/runtime/fundamentals/security/). | Separate read, write, process and network rights. This does not prove string-path checks defeat all host races. |
| Bazel | Sandboxing constrains action inputs/outputs using platform-dependent strategies and OS facilities; it is distinct from package resolution and has strategy/fallback limits. [Bazel sandboxing](https://bazel.build/docs/sandboxing). | Use OS isolation for stronger untrusted-build guarantees; document platform enforcement and fallbacks. |
| MCP | The 2025-06-18 Roots capability lets a client expose roots and notify changes. Roots are client context, not server-side filesystem enforcement or OS sandboxing. [MCP Roots](https://modelcontextprotocol.io/specification/2025-06-18/client/roots) and [security best practices](https://modelcontextprotocol.io/specification/2025-06-18/basic/security_best_practices). | Validate roots as policy input. Missing roots must not silently mean unrestricted. |
| MCP filesystem server | The reference server documents allowed directories and path checks for its tools; this is application policy, not isolation of arbitrary subprocesses or filesystem races. [Official server](https://github.com/modelcontextprotocol/servers/tree/main/src/filesystem). | Enforcement belongs in one reusable service, not duplicated per tool handler. |

These are official docs or project-maintained sources. Docs are live and may evolve; implementation must pin source revisions and re-check claims. No security or performance guarantee is inferred from commercial claims.

## Alternatives

Qualitative score: High/Medium/Low. Security means application-level read protection; none except E provides strong OS enforcement on its own.

| Option | Security | External local dependencies | Ergonomics | Cost/complexity | Portability/testing | Future remotes/cache | Protocol independence |
|---|---|---|---|---|---|---|---|
| A. One authorized root for whole graph | Medium; clear, but TOCTOU remains. | Low; sibling ../dep rejected unless common parent is granted. | Simple but surprising for monorepos. | Low. | High for basic tests; races platform-specific. | Medium. | High if enforced by loader. |
| B. Multiple explicit roots | Medium; least privilege with same TOCTOU limit. | High. | Good with clear package prompts; users manage roots. | Medium for overlap, identity, lifecycle. | High deterministic testability; filesystem differences remain. | High; caches can be explicit roots. | High if one service owns matching. |
| C. Per-dependency grants | Medium-high if edge/root grants explicit. | High and precise. | Repeated transitive prompts can be confusing. | Medium-high: edge identity, content changes, persistence/revocation. | Portable logic; more cases. | Medium; remote identity/content pinning complicates. | High only if shared; otherwise duplicated. |
| D. Inject policy independent of loader | Enables consistent checks; policy itself does not decide grants. | Depends on policy. | High across callers. | Medium initial, small check overhead to measure. | High via fake policy/filesystem. | High for new source kinds. | Highest independence; lowest duplication. |
| E. OS/runtime sandbox | Strongest for covered effects when correctly configured; platform dependent. | Medium via mounts. | Operational setup cost. | High. | Uneven macOS/Linux/Windows support. | High with mounted caches. | Protocol-independent, not a replacement for semantic policy. |
| F. Hybrid (recommended) | D plus B/C for policy; E only when hostile execution is in scope. | High. | Explicit grants with deterministic denial. | Medium-high, staged. | Portable contract with OS-specific stronger mode. | High. | High if D is the single authority. |

Choose F: D as boundary, B as initial agent-query model, and retain C as an optional future user experience. Do not require interactive prompts in the first server contract; deny unauthorized dependencies deterministically, let user/client update roots, retry. A may be offered as strict preset. E is separate unless threat model includes untrusted builds, subprocesses, or program execution.

## Proposed architecture and responsibilities

Names and signatures are conceptual and unapproved.

1. **ashe-package — resolution authority:** deterministic graph and edge provenance; canonical package roots; no user authorization and no MCP knowledge.
2. **Access policy service near loader/query boundary:** given operation intent, graph edge, canonical package root and concrete file candidate, return allow/deny with reason. Distinguish read, write, process and execute. Caller supplies explicit policy.
3. **ashe-loader — read enforcement:** query policy before each manifest/source/metadata read. Shared by CLI queries, CLI compilation, LSP and future MCP. Retain #135 validation as an additional stricter package rule.
4. **ashe-query — semantic engine:** consumes policy-governed loading; no MCP concepts, prompts or filesystem rules.
5. **CLI adapter:** selects local-user policy. Whether existing CLI remains unrestricted by default or receives explicit root flags is an owner decision. Do not silently change current CLI behavior in MCP-only work.
6. **Future MCP adapter (AI-8):** map client roots to validated policy. Missing/empty roots fail closed unless separate server grants exist. Normalize/canonicalize on server. Root-change notifications affect the next request; caches cannot outlive authorization.
7. **Optional OS sandbox wrapper:** separate from loader API; for Clang/Cargo/programs, not a synonym for read authorization.

Authorize every read class: package manifests, Sources/**/*.ashe, generated module descriptors/data and future metadata. Do not infer permission for generated inputs from Sources access alone. Embedded standard-library data is compiler-owned, not an external root.

### Transitive dependency flow

1. Caller selects operation intent and explicit capability policy.
2. Canonicalize requested root; verify policy before resolution reads its manifest. Preserve logical paths for diagnostics and identity.
3. Resolve graph retaining edge provenance. Before each dependency manifest read, authorize its effective canonical target. Manifest cannot expand policy.
4. Authorize every package root, then preserve #135's per-package Sources containment and authorize every source file.
5. Authorize generated module/metadata inputs independently.
6. On denial, stop before reading the denied file and return no partial symbols/references. Use a stable diagnostic with dependency edge, manifest span if available, denied logical path and reason; avoid absolute external paths by default.
7. On MCP root changes, apply the new policy to the next query and invalidate stale query/cache data as required.

Canonicalization helps resolve ordinary path equivalence but is not race-free. A future stronger backend may use directory handles/open-beneath/no-follow primitives with platform adapters and explicit fallback disclosure. This is a separate decision, not a portable guarantee.

## Compatibility, diagnostics, migration

- Strict policy on existing CLI breaks external local dependencies that #135 intentionally preserves. Do not reverse that contract implicitly.
- MCP-only denial is new behavior for a future MCP surface. Stable diagnostic code/schema changes need compatibility review.
- Do not expose absolute denied destinations by default; report manifest span, dependency name and configured root label.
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

These are candidate boundaries only; none is authorized by this document.

| Unit | Scope | Independent work | Acceptance |
|---|---|---|---|
| U1 — Access inventory and contract | Define operation/file classes, graph provenance, errors and CLI compatibility proposal. | Design can begin now. | Every loader/CLI/bridge/query access has owner/classification; no implicit allow default. |
| U2 — Policy contract prototype | Pure evaluation over roots, edges and file candidates; no loader behavior change. | After U1 draft; no MCP dependency. | Deterministic tests for root sets, component containment, aliases and denied transitives. |
| U3 — Loader enforcement design | Define gated reads and policy injection without MCP coupling. | Parallel design with U2. | Manifest/source/generated paths covered, no query bypass, public compatibility reviewed. |
| U4 — MCP adapter design | Map roots, absent roots, notifications and consent to policy. | Protocol design can proceed; integration waits AI-8 authorization. | Missing-root behavior, changes, privacy specified; package cannot grant itself access. |
| U5 — OS sandbox evaluation | Decide if stronger build/run isolation is needed; platform mechanisms/fallbacks. | Independent of read policy. | Threat model names covered subprocess/runtime effects; platform-qualified plan. |
| U6 — Enforcement implementation | Gate reads in loader and adapters. | Blocked on owner's access model/API/CLI decision. | Matrix passes; no unapproved CLI change; output parity preserved. |
| U7 — MCP integration | Expose stable queries through MCP roots. | Blocked on AI-8 and integrated query/security contracts. | CLI parity; missing/invalid roots fail closed; no duplicated semantics. |

## Decisions requiring owner approval

1. Apply graph-wide authorization only to future MCP/LSP, or also current CLI?
2. Choose B (multiple roots) for query baseline, A (one root) as strict preset, or C (per-dependency grants) as primary workflow?
3. With no MCP roots, reject unless admin/user config grants roots, or design visible per-query consent?
4. Allow symlinked Package.ashe if effective target remains authorized? Deny external target even when both package and target roots are authorized?
5. Does package-root grant cover all loader files or do manifests/sources/generated data need distinct capabilities?
6. Is #102 read-only only, or does it constrain write/process/execute tool exposure? Recommendation: distinguish intents; leave strong runtime isolation out unless expanded.
7. Is portable path authorization with documented TOCTOU acceptable for MCP query MVP, or is OS/handle enforcement prerequisite?
8. Canonicalize roots at server start and pin per request, or re-resolve for each read?

## Primary references

- Ashe #102: https://github.com/roncuevas/ashe/issues/102
- Ashe #100: https://github.com/roncuevas/ashe/issues/100
- Ashe #135: https://github.com/roncuevas/ashe/pull/135
- Package graph: [graph.rs](../../crates/ashe-package/src/graph.rs)
- Loader: [project.rs](../../crates/ashe-loader/src/project.rs), [sources.rs](../../crates/ashe-loader/src/sources.rs)
- Query: [ashe-query lib.rs](../../crates/ashe-query/src/lib.rs)
- CLI query adapters: [symbols](../../crates/ashe-cli/src/symbols_command.rs), [references](../../crates/ashe-cli/src/references_command.rs), [module loader](../../crates/ashe-cli/src/module_loader.rs)
- Ashe package rules: [v0.5 ecosystem design](../V0.5_ECOSYSTEM_DESIGN.md); AI-2: [contract](../AI_NATIVE_AI2_CONTRACT.md)
- AI-8/security gate: [AI-Native roadmap](../AI_NATIVE_ROADMAP.md), [design](../AI_NATIVE_DESIGN.md)
- MCP 2025-06-18 Roots: https://modelcontextprotocol.io/specification/2025-06-18/client/roots
- MCP 2025-06-18 security: https://modelcontextprotocol.io/specification/2025-06-18/basic/security_best_practices
- MCP filesystem server: https://github.com/modelcontextprotocol/servers/tree/main/src/filesystem
- Cargo dependency, workspace and config refs: https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html ; https://doc.rust-lang.org/cargo/reference/workspaces.html ; https://doc.rust-lang.org/cargo/reference/config.html
- SwiftPM: https://docs.swift.org/swiftpm/documentation/packagemanagerdocs/addingdependencies/ ; https://docs.swift.org/swiftpm/documentation/packagedescription/
- Go workspace: https://go.dev/ref/mod#workspaces
- Deno permissions: https://docs.deno.com/runtime/fundamentals/security/
- Bazel sandbox: https://bazel.build/docs/sandboxing

## Open questions and evidence limits

Absolute external local dependencies are independent of authorization; Ashe currently rejects them. Manifest symlink containment remains open. Future remotes/caches need content/source identity beyond current lock data. Windows is not currently verified. No controlled exploit reproduction, user study, MCP server implementation, Windows run, race reproduction, or authorization-overhead benchmark was performed.
