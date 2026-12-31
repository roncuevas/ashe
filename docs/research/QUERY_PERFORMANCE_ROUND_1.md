# Query Performance: First Optimization Round

## Scope and status

This round measures the integrated `origin/main` snapshot `6acadc2fdc3764f802edc572542e6d1a6ee8f6f0` on macOS ARM64. The only production change is lazy tokenization of declaration-name locations in `ashe-query` reference queries. It keeps the existing snapshot, policy, query and semantic contracts. No authorization check is skipped, cached across requests, or made permanent.

The benchmark uses three package roots in a transitive dependency graph, one tiny source module per generated file, three explicitly authorized roots, and reference queries for top-level declarations in the root package. It validates each answer's symbol id, name, file, byte span, empty reference set and source digest. The query asks only for reference facts. The benchmark's filesystem cache is warm or mixed; it does not claim cold-disk measurements.

Reproduce the optimized comparison from a clean checkout of the recorded baseline and candidate using the same Rust toolchain:

```sh
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/tmp/ashe-query-baseline \
  cargo build --release --locked --manifest-path benchmarks/query-infra/Cargo.toml
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/tmp/ashe-query-candidate \
  cargo build --release --locked --manifest-path benchmarks/query-infra/Cargo.toml
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
  --baseline /tmp/ashe-query-baseline/release/ashe-query-infra-bench \
  --candidate /tmp/ashe-query-candidate/release/ashe-query-infra-bench \
  --baseline-revision <main-sha> --candidate-revision <candidate-sha> \
  --mode restrictive --pairs 15 \
  --output benchmarks/results/query-reference-lazy-tokens-restrictive-paired.json
```

Repeat with `--mode permissive` and a separate output path. Both modes use the same fixture, facts and correctness assertions.

The JSON artifact records every ordered pair, binary hashes, host, toolchain, fixture description and correctness checks. It also records the filesystem-state and sample-size limits. The companion benchmark prints raw load, single-query, ten-query and fresh-request samples.

## Measured result

Values are per ten independent `Snapshot::references` calls against one retained snapshot. They are not a grouped-query API and do not reuse an index across calls.

| Mode | Source files | Main p50 / p95 (ms) | Candidate p50 / p95 (ms) | Median paired delta (ms) | Pairs favoring candidate |
| --- | ---: | ---: | ---: | ---: | ---: |
| Restrictive | 100 | 1.227 / 1.267 | 0.951 / 1.108 | -0.270 | 15 / 15 |
| Restrictive | 1,000 | 12.373 / 18.794 | 9.708 / 14.302 | -2.847 | 14 / 15 |
| Restrictive | 10,000 | 151.454 / 259.542 | 115.082 / 244.420 | -34.486 | 14 / 15 |
| Permissive | 100 | 1.247 / 1.289 | 0.943 / 0.988 | -0.297 | 15 / 15 |
| Permissive | 1,000 | 12.604 / 14.053 | 9.614 / 11.523 | -2.956 | 14 / 15 |
| Permissive | 10,000 | 146.911 / 182.235 | 114.543 / 120.026 | -33.809 | 14 / 15 |

The restrictive-mode bootstrap 95% intervals for median paired delta are `[-0.280, -0.230]`, `[-4.058, -2.502]` and `[-56.080, -33.166]` ms. The permissive-mode intervals are `[-0.327, -0.273]`, `[-3.264, -2.530]` and `[-40.660, -31.907]` ms. Each uses 20,000 paired resamples with seed `20261230`. These are exploratory intervals on one host, not service-level guarantees. p95 has only 15 paired samples.

Raw interleaved samples, executable hashes, and SHA-256 values for the baseline/candidate production file and shared harness are in [`restrictive results`](../../benchmarks/results/query-reference-lazy-tokens-restrictive-paired.json) and [`permissive results`](../../benchmarks/results/query-reference-lazy-tokens-permissive-paired.json). The benchmark source and commands are checked in with those results.

The full phase logs use one warmup, ten measured iterations and one fresh request per iteration: [main restrictive](../../benchmarks/results/query-infra-main-restrictive-phases-6acadc2.txt), [candidate restrictive](../../benchmarks/results/query-infra-candidate-restrictive-phases.txt), [main permissive](../../benchmarks/results/query-infra-main-permissive-phases-6acadc2.txt), and [candidate permissive](../../benchmarks/results/query-infra-candidate-permissive-phases.txt). Their snapshot-load and fresh-request p50/p95 values are useful scale observations, but the runs were sequential rather than paired and show host drift. Do not infer a load-time improvement from them; use the interleaved results above for reference-query comparison.

Peak RSS collection with macOS `/usr/bin/time -l` was attempted but the sandbox rejected its `sysctl kern.clockrate` query (`Operation not permitted`), so this round has no trustworthy RSS or allocation count.

## Implemented optimization

`references::Index` previously lexed every loaded module in full to locate declaration-name tokens, even when the requested symbol was declared in only one module. The index now holds an empty `OnceCell` per module and lexes a module only when a declaration location in that module is requested. Existing span-local lexing for use sites is unchanged.

An internal test verifies that asking for one declaration's range lexes its module and leaves an unrelated module unlexed. The optimization does not alter symbol identity, ranges, provenance, digests, filesystem access, policy decisions or snapshot lifetime. Its memory effect is expected from removing unused token vectors; RSS and allocation counts are not yet measured in this round.

## Profile interpretation and next opportunities

The lazy-token change targets an observed hot path in repeated top-level reference queries. It is intentionally per-call: `Snapshot::references` builds an index for each question, so several questions over one snapshot still rebuild the index. Sharing that work safely inside one authority is a separate grouped-query design (#197) and is not part of this change. Reusing it across requests would require the snapshot-authority work tracked in #199 and is not proposed here.

Snapshot loading remains distinct from query latency. Current construction resolves and analyzes once, and `Facts` allows callers to request only the records they need. Benchmarks must therefore compare the same facts. Existing source loading performs canonicalization, metadata and enumeration checks under `AccessPolicy`; no filesystem check is removed in this round. This benchmark does not identify which filesystem operation dominates snapshot load.

Source inspection found no `AccessPolicy` clone in the per-file authorization path or `ashe-query` query call. Root intersection and grant copying occur when a narrower policy is constructed. The loader still performs effective-path canonicalization and the required metadata/discovery checks; without filesystem counters, repeated calls are not evidence that any of those checks are redundant. `Index::new` and the uses scan are rebuilt for each reference call, which motivates measuring a request-scoped grouped design separately.

No cache, parallel traversal, persistent index, cross-request reuse or new public API is introduced. Consider any such work only after phase-level and memory measurements demonstrate a bottleneck and the authorization lifecycle is explicit.

## Prioritized follow-up

| Opportunity | Expected impact | Cost | Risk | Dependency / decision |
| --- | --- | --- | --- | --- |
| Keep lazy declaration-token lexing | Medium for top-level reference queries; measured above | Low | Low; confined to name-location lookup | Included in this round. |
| Measure symbols, locals/members, and type-selection queries | Unknown until measured | Low to medium | Low | Extend the same exact-output harness; compare equal `Facts` and authority. |
| Profile resolver, source discovery, and snapshot phases | Potentially high, currently unproven | Medium | Low if observation-only | Need an environment where CPU, RSS, allocation, and filesystem counters are available. |
| Group several questions under one immutable request snapshot | High potential when clients ask repeated questions; repeated Index construction is visible in the current per-call structure | Medium to high | Medium; API and failure atomicity need review | Separate proposal for #197; no grouped API is added here. |
| Reuse a semantic index across requests | Potentially high | High | High; authority changes and stale provenance can leak results | Requires a design tied to #199 and explicit authorization before implementation. |
| Optimize root checks, canonicalization, metadata, or enumeration | Unknown | Medium | High if checks are combined, cached, reordered, or removed | No change until syscall evidence identifies repetition and security review proves equivalence. |
| Parallelize graph or fact traversal | Unknown | Medium to high | Medium; determinism and memory pressure | Defer until a profile shows independent work dominates and representative projects benefit. |

The ten-question measurement is a sequence of public calls on one retained snapshot, not a prototype for a future batch API. It demonstrates the repeated per-call cost and can inform a proposal; it does not establish grouped-query semantics or safety by itself.

## Reference tools and transferable ideas

The revisions below identify the exact source inspected. These projects solve related compiler or editor problems; their caching/incremental behavior is not an access-control guarantee.

| Project | Source evidence and relevant mechanism | Ashe takeaway and limit |
| --- | --- | --- |
| Rust / rustc | [rustc query incremental-compilation details](https://github.com/rust-lang/rust/blob/16c1e12ad7d2c99998ff054021b22fd862b4ec96/src/doc/rustc-dev-guide/src/queries/incremental-compilation-in-detail.md) describe dependency fingerprints and also warn that fingerprinting itself has cost. | Dependency-tracked work can avoid recomputation. It does not authorize files for an editor request. No rustc query cache is copied here. |
| Cargo | [`Resolve`](https://github.com/rust-lang/cargo/blob/e4d304db377255ba788b36341c383f1539092d33/src/resolver/resolve.rs) stores a package dependency graph and feature set. | Keep graph resolution separate from semantic facts. Cargo's package graph is not a filesystem sandbox or request policy. |
| rust-analyzer | [`RootDatabase`](https://github.com/rust-lang/rust-analyzer/blob/fbe7817207cf3e3163db4a1255bd5fad30cf91bd/crates/ide-db/src/lib.rs) is a Salsa database used by IDE queries. | Demand-driven queries and explicit input dependencies are useful design references. Ashe must still bind every result to the current request authority. |
| Swift / SwiftPM | Swift's [incremental request evaluator](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/Generics/chapters/compilation-model.tex) records dependencies; SwiftPM's [`ResolverPrecomputationProvider`](https://github.com/swiftlang/swift-package-manager/blob/899df27cf122f654fb6114632d8b48500afcb72c/Sources/Workspace/ResolverPrecomputationProvider.swift) exposes graph inputs to dependency resolution. Its [`Workspace`](https://github.com/swiftlang/swift-package-manager/blob/899df27cf122f654fb6114632d8b48500afcb72c/Sources/Workspace/Workspace.swift) explicitly says concurrent operations are unsupported. | Dependency-driven invalidation is distinct from authorization. SwiftPM's workspace lifecycle is not a concurrency template for Ashe. |
| SourceKit-LSP | [`DocumentSnapshot`](https://github.com/swiftlang/sourcekit-lsp/blob/ec580f05f35ade009ce7d89e7174c2e771d48a21/Sources/SourceKitLSP/DocumentManager.swift) represents one document version for a request. | Immutable request inputs avoid mixing document versions. This is editor consistency, not a permission grant or protection from filesystem races. |
| Go / gopls | gopls [`Snapshot`](https://github.com/golang/tools/blob/d3fd47c1e4b75c1f31b7ad4d6a25205015615446/gopls/internal/cache/snapshot.go) owns view-scoped bookkeeping and invalidation; gopls queries use package loading and type-checking snapshots. | View-scoped snapshots and memoized dependencies are a useful lifecycle model. They do not enforce an AccessPolicy. |
| Zig | [`Compilation`](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/Compilation.zig) and [`Module`](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/Module.zig) model compilation state and modules. | Explicit compilation ownership and cache state can inform profiling. This is a compiler/build cache, not a semantic editor service or access-control layer. |
| Nim | [`compiler/modules.nim`](https://github.com/nim-lang/Nim/blob/79b1dcbf0cb21991cbf950c68dfb10da9d609054/compiler/modules.nim) describes module handling and module caching. | Cache module work only with clear inputs and invalidation. It does not provide the request-authority behavior Ashe needs. |
| Mojo | [Official Mojo documentation](https://docs.modular.com/mojo/) is public, but no compiler source repository was available for this review. | Treat implementation details and cache/security guarantees as unverified; no Mojo mechanism is claimed as implemented or adopted. |
| Goose | [Goose README and memory model](https://github.com/aardappel/goose/blob/d836a85f46c9ef2b4b7fbd181f6e024bb6452b26/README.md) describe data stacks and scope-based storage. | Useful only as a data-layout contrast. Its no-heap language model does not map to Ashe's heap or query-snapshot lifecycle. |
| Blood | [Blood README](https://github.com/anomalyco/blood/blob/a2c4cf2b9a7daf6d9e1e2d197cea78031e427027/README.md) describes incremental checks and replaceable services, and warns the project is early pre-alpha with known ownership-checker gaps. | Replaceable file services and deterministic tests are relevant future research. The README is not proof that every guarantee is implemented; no provider abstraction is added. |
| Rattle | [Rattle README](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/README.md) calls it a research preview, not maintained, and not security-audited. | Its explicit assumptions and proof obligations are useful review ideas only. It is not evidence for production caching or security guarantees. |

## Limitations

- Results are from one macOS ARM64 host and are exploratory, not cross-platform performance guarantees.
- The p95 sample count is too small for service-level budgets.
- The fixture uses tiny files and a fixed three-root graph; it does not represent large source files, broad dependency fan-out, generated providers, or real editor workloads.
- Warm/mixed OS file cache means these are not cold-storage results; cache eviction is not controllable in this environment.
- No syscall counts, allocator profiles or reliable peak-RSS comparison are included yet.
- Apple Instruments Time Profiler was attempted; `xctrace` could not connect to `DTServiceHub` in this environment. `/usr/bin/time -l` also failed its sandboxed `sysctl` query, so system profiling is currently unavailable here.
- The benchmark covers top-level reference queries, not symbols, member/local references or type selection.
- The benchmark's ten calls are sequential calls on one snapshot, not one grouped query.
- Path authorization remains logical containment with the existing canonicalization/TOCTOU limitations; performance results do not strengthen those guarantees.
