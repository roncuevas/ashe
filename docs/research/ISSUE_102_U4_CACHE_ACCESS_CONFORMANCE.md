# #102 U4 — Access conformance, snapshots and cache evidence

**U3 baseline:** `fb7b17bbacb103dc6d8f279288f5c70262b2a7e4` (U3 integrated)
**Final PR base:** `29c5d76040ced2d6300bb9c93d878c26643663dd`
**Scope:** U4 evidence and regression tests only. No cache, protocol adapter, public query API, new crate, or external dependency is introduced.

Before final validation, `origin/main` advanced to `29c5d76040ced2d6300bb9c93d878c26643663dd` through #175. Its intervening changes covered A3 cleanup tests, IR/LLVM lowering and research documents; none overlapped the U4 files. The branch incorporated that commit with a normal merge and no conflicts. The effective PR diff against this final base remains limited to the U4 tests, conformance report and manual benchmark.

## Executive result

The inspected query path has no persistent cache, shared query database, negative-result store, or cached diagnostic store. `ashe-query::Snapshot` is an in-memory value built by one load and one analysis. It retains the loaded project and only the requested semantic facts; its methods reuse that value for the lifetime of the operation. Package-level wrappers load again for each call. `Facts` selects which data to retain; it is not a cache key or an authorization grant.

U4 adds adversarial tests at the existing package and loader boundaries, plus tests that a new query snapshot observes changed inputs and that a failed request does not poison a later load. An immutable request continues to answer from its original loaded bytes; a subsequent loader request applies its new policy before reading source content. No result is returned when a later dependency or generated-module provider denies access.

One boundary remains: `Snapshot::load` and the package query wrappers currently use the compatibility-permissive loader path. `Snapshot` does not carry policy provenance, and its Rust type cannot prevent a caller from retaining and manually reusing it after the logical request ends. U4 does not expose a restrictive query API or redesign AI-3. A future non-CLI query adapter must use a policy-bound load path and define the lifetime of the request object before it can claim that facts, diagnostics, or held snapshots are reauthorized for each new request. This is not an existing cache leak: no cross-request cache was found. It is a boundary that remains closed to MCP/LSP exposure.

## Current implementation inspected

| Concern | Implemented behavior | Security meaning |
|---|---|---|
| Package manifests | `resolve_graph_with_policy` authorizes root and transitive manifests before `read_manifest_contents`; denial returns no graph. | Manifest provenance remains in graph edges; a denied manifest is not parsed. |
| Loader sources and discovery | U3 passes one immutable policy through graph loading, source discovery, metadata checks, and source reads. | Existing tests observe denied reads and metadata operations before the underlying operation. |
| Generated modules | The loader passes the same policy to `PolicyGeneratedModules`; the provider is responsible for authorizing its own filesystem inputs. | A callback is not itself a sandbox. A provider must deny before reading an unapproved generated input. |
| Query snapshot | `Snapshot::load` calls `load_project_sources` (permissive compatibility path), then resolves/analyzes once. | Its in-memory contents are stable for that snapshot, not reauthorized if a consumer manually retains it. |
| Facts | `types`, `references`, and `bindings` control which semantic structures are retained. | Facts are derived from all project inputs loaded for that snapshot; they are not individually cached or independently authorized. |
| Positive cache | No persistent or process-global result cache found. `Snapshot` reuses data only inside the snapshot value; reference indexes are rebuilt for calls. | A new package-query invocation loads again. A manually reused old `Snapshot` is still the old request, not a new request. |
| Negative cache / diagnostics | `QueryError` values are returned by the current call. No storage or lookup of prior failures or diagnostics exists. | A later call retries from its current inputs; diagnostics are not served from a cache. |
| Integrity and freshness | There is no cache format, cache integrity check, or cache invalidation mechanism for query results. A snapshot intentionally reflects bytes loaded at its creation. | Content digests describe analyzed source bytes; they do not prove who authored them or authorize access. |

The four properties remain distinct:

* **Authorization** asks whether the current request permits the input and derived answer.
* **Provenance** identifies the logical input, effective destination, file class, and derivation needed to recheck authorization.
* **Integrity** detects corruption or substitution of stored data.
* **Freshness** determines whether data still corresponds to the intended filesystem/version state.

A valid digest, a fresh dependency fingerprint, or a cache key is not an access grant. If a persistent or cross-request cache is introduced later, every positive, negative, metadata, and diagnostic entry must be checked against the current request and all contributing inputs before its result is returned.

## Threat model exercised

The tests cover accidental or adversarial attempts to:

1. broaden server/user roots using a request policy;
2. reach a transitive manifest outside the effective root intersection;
3. route through symlink chains while bypassing the per-package manifest rule;
4. read a source after its read grant is removed for a later request;
5. return an already loaded project after a later transitive manifest denial;
6. produce generated modules when the provider receives no grant for their class;
7. serve stale positive facts or a stale negative result to a fresh query invocation.

The enforced MVP is path-based and request-scoped. Tests do not prove object-bound authorization, race freedom, sandboxing, or revocation of an already active in-memory request. TOCTOU remains possible between path validation and filesystem use.

## Comparative reference systems

Source revisions are pinned so the observations can be checked. “No access guarantee found” is limited to the named code and documentation; it does not assert that a tool has no unrelated operating-system protections.

| System | Provenance / reuse mechanism observed | Authorization and limits relevant to Ashe |
|---|---|---|
| Rust / Cargo | Cargo fingerprints and dep-info track compiler inputs and decide whether build work is dirty. | Fingerprints serve freshness/incremental work, not authorization of source paths or dependency graph reads. Cargo's normal package resolution does not provide an MCP-style request root policy. |
| rust-analyzer | VFS receives file changes from a loader/watcher and forwards changes to Salsa; file IDs and file sets support incremental invalidation. | VFS is an in-memory change model, not a permission boundary. A workspace root does not establish a security sandbox. |
| Swift / SwiftPM | `Workspace` owns dependency resolution, managed dependency state, manifest loading and identity lookup. Build planning delegates incremental work to the build system. | Package state and build fingerprints address resolution/freshness. The inspected package workspace is not an authorization policy for every file read. SwiftPM plugin sandboxing is a separate process-execution control and should not be generalized to ordinary package reads. |
| SourceKit-LSP | Workspace/build-server state and document events support reuse; a small actor caches inferred realpaths for a specific indexing operation. | LSP workspace folders identify client workspace context; they are not a filesystem sandbox. Realpath caching is a performance mechanism, not permission proof. |
| Go / gopls | A gopls `Snapshot` is an idempotent view of file existence/content and owns derived parsed/package state and invalidation bookkeeping. | Snapshot consistency and invalidation do not authorize reads. The inspected implementation does not treat workspace configuration as a sandbox. |
| Zig | `std.Build.Cache` hashes inputs and can reuse output from a cache directory; cache path prefixes normalize keys. | Content hashing addresses output reuse and freshness. No request-scoped file authorization guarantee was found in the inspected cache API. |
| Nim | Compiler dependency tracking and incremental compilation maintain dependencies for rebuild decisions; package source caches concern downloads. | Dependency tracking and package-cache integrity are not per-request read authorization. The manual/compiler source examined does not establish a sandbox for compiler input reads. |
| Mojo | Official documentation describes language/build workflows, but the compiler implementation and its full cache/provenance internals are not available for source inspection in the referenced material. | No authorization or cache-isolation guarantee is claimed. Evidence is insufficient to compare implementation internals. |
| Goose | Package and source layout support package discovery and compiler inputs. | No request-policy-aware semantic snapshot or cache authorization mechanism was found in the inspected package/compiler sources. Not a security reference. |
| Blood | The README documents injectable filesystem/clock services and an out-of-project compiler cache. | Service injection improves substitutability and testing; it does not itself enforce path authorization. The inspected cache docs do not define per-request read authorization. |
| Rattle | The README defines formal MIR semantics and proof obligations; AnTT includes incremental/block-cache tests. | Verification and cache reuse are separate from filesystem authorization. The README explicitly warns that checks do not defend against hostile build files or forged caches. No package dependency read policy equivalent to #102 was found. |

### Pinned references

* Cargo `13e182b5a4a472f72a77f4cebfb5cb4c46ff72d7`: [dep-info implementation](https://github.com/rust-lang/cargo/blob/13e182b5a4a472f72a77f4cebfb5cb4c46ff72d7/src/compiler/fingerprint/dep_info.rs), [build-cache and fingerprints reference](https://doc.rust-lang.org/cargo/reference/build-cache.html).
* rust-analyzer `fbe7817207cf3e3163db4a1255bd5fad30cf91bd`: [VFS contract](https://github.com/rust-analyzer/rust-analyzer/blob/fbe7817207cf3e3163db4a1255bd5fad30cf91bd/crates/vfs/src/lib.rs), [architecture guide](https://rust-analyzer.github.io/book/contributing/architecture.html).
* SwiftPM `899df27cf122f654fb6114632d8b48500afcb72c`: [Workspace](https://github.com/swiftlang/swift-package-manager/blob/899df27cf122f654fb6114632d8b48500afcb72c/Sources/Workspace/Workspace.swift), [documentation index](https://github.com/swiftlang/swift-package-manager/blob/899df27cf122f654fb6114632d8b48500afcb72c/Documentation/README.md).
* SourceKit-LSP `ec580f05f35ade009ce7d89e7174c2e771d48a21`: [Workspace](https://github.com/swiftlang/sourcekit-lsp/blob/ec580f05f35ade009ce7d89e7174c2e771d48a21/Sources/SourceKitLSP/Workspace.swift), [LSP workspace folders](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#workspace_folders).
* Go tools / gopls `c4f9459170b3f2cbd9f3e870c48d7404a7d316ac`: [snapshot](https://github.com/golang/tools/blob/c4f9459170b3f2cbd9f3e870c48d7404a7d316ac/gopls/internal/cache/snapshot.go), [gopls design](https://go.dev/gopls/design/design.md).
* Zig `18ce961fca33704095d3d09ddbc34703164812d0`: [build cache](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/lib/std/Build/Cache.zig), [build system](https://ziglang.org/learn/build-system/).
* Nim `d2dbaa9297a496fa7941c950f1a638b305565d5c`: [dependency tracking](https://github.com/nim-lang/Nim/blob/d2dbaa9297a496fa7941c950f1a638b305565d5c/compiler/deps.nim), [compiler options](https://nim-lang.org/docs/nimc.html).
* Mojo: [official manual](https://docs.modular.com/mojo/manual/), [build command](https://docs.modular.com/mojo/cli/build/). Compiler internals are not available in the cited sources.
* Goose `939062aadc8cc6665e9947b2eaf7f3f89cd00f36`: [package design](https://github.com/aardappel/goose/blob/939062aadc8cc6665e9947b2eaf7f3f89cd00f36/docs/design/packages.md), [package docs](https://github.com/aardappel/goose/blob/939062aadc8cc6665e9947b2eaf7f3f89/docs/packages.md).
* Blood `475733cb98e38395983ef814b797115f84c195d4`: [repository](https://github.com/anomalyco/blood/tree/475733cb98e38395983ef814b797115f84c195d4), [package/build tooling](https://github.com/anomalyco/blood/tree/475733cb98e38395983ef814b797115f84c195d4/apps/bdev).
* Rattle `3237c1496bb7566637d2bacf51c67d8c984d4e56`: [repository](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56), [incremental block-cache tests](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-elab/src/tests/blocks_cache.rs).

## Test evidence

The complete list of pre-existing controls remains in the tests themselves. U4 adds focused cases for `intersected_roots_do_not_let_a_request_authorize_a_transitive_manifest`, a chain of internal manifest symlinks, source-read revocation on the next loader request, denial of a transitive graph with no `LoadedProject` or generated callback, denial by a generated-module provider under the same request policy, fresh snapshots after input edits, and retry after a prior semantic failure. Existing package and loader tests additionally observe that denied manifest/source bytes, denied discovery metadata and denied generated-module inputs do not reach their readers/providers; they check sanitized diagnostics, path-component containment, permissive external local dependencies, and no partial graph/project output.

The request-lifetime contract is intentionally two-sided: the old in-memory snapshot remains stable for its original request; a new request must load under its own current policy and cannot receive an old result from a process-wide query cache. Since no such cache exists, U4 adds no cache storage or invalidation machinery.

Final local validation after synchronizing the branch to `29c5d76040ced2d6300bb9c93d878c26643663dd` ran `CARGO_INCREMENTAL=0 PATH=/opt/homebrew/opt/llvm@22/bin:$PATH cargo +1.100.1 test --workspace --locked --all-targets` to completion with exit status 0. `cargo +1.100.1 clippy --workspace --all-targets --locked -- -D warnings`, workspace formatting, and the standalone benchmark's formatting and Clippy checks passed. The supported toolchain was Rust `1.100.1 (20ddd0171 2026-11-25)` and Clang `22.1.8` on macOS 27.3.1 ARM64. Hosted Ubuntu/Fedora/fuzzer and GitGuardian results are tracked on the pull request checks; they are not inferred from this local run.

## Performance measurement

Run the standalone harness with `CARGO_INCREMENTAL=0 PATH=/opt/homebrew/opt/llvm@22/bin:$PATH cargo +1.100.1 build --release --locked --manifest-path benchmarks/u4-access-policy/Cargo.toml`, then execute `benchmarks/u4-access-policy/target/release/ashe-u4-access-policy-bench`. It has no third-party dependencies, uses 5 warmups and 30 paired samples, verifies equal module path/identity/content between loader modes and equal symbol results before timing query reuse. It is a manual local measurement and is not a CI gate.

Recorded on macOS 27.3.1 ARM64, Rust `1.100.1 (20ddd0171 2026-11-25)`, Clang `22.1.8`, with 100 source files:

| Measurement | p50 | p95 |
|---|---:|---:|
| Permissive loader, one load | 1.869 ms | 6.762 ms |
| Restrictive allow loader, one load | 7.275 ms | 17.090 ms |
| Reuse one snapshot for 10 symbol questions | 0.386 ms | 1.351 ms |
| Run 10 fresh package-symbol queries | 29.770 ms | 77.254 ms |

The raw 30-round paired samples, command, tool versions, source/lockfile hashes and binary hash are retained in [`u4-access-policy-macos-arm64-2026-12-29.txt`](../../benchmarks/results/u4-access-policy-macos-arm64-2026-12-29.txt). The paired median delta for restrictive minus permissive loading was 5.233 ms, with a 95% percentile bootstrap interval of 5.197–5.400 ms (10,000 resamples, seed 20261229). For ten fresh queries minus one snapshot's ten questions, the median delta was 28.917 ms, interval 26.350–35.626 ms (10,000 resamples, seed 20261230). The fixture and hot filesystem showed large p95 tails, so these results are local observations only; they do not establish general user latency or a budget. The fixture does not measure cold storage, denied requests, concurrent requests, or a restrictive query API.

## Residual limits and next boundary

1. Path canonicalization remains vulnerable to TOCTOU races; no kernel handle-relative open or sandbox was added.
2. Generated providers remain responsible for their own filesystem reads and must consult the passed policy before any input operation.
3. A held `Snapshot` is immutable and can still return its original request's data. The type does not encode an end-of-request lifetime or a new policy on each query call.
4. `ashe-query` package wrappers currently use the permissive CLI-compatible path. No MCP/LSP adapter or restricted user-facing mode exists in this U4 change.
5. Future cross-request reuse requires complete input provenance and authorization checks for positive, negative, metadata, fact, and diagnostic entries. Integrity hashes or freshness checks alone are insufficient.
6. macOS ARM64 and Linux x86_64 evidence does not establish Windows path semantics or protection against filesystem races.
