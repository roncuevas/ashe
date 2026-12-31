# Query Infrastructure Performance: Second Round

## Scope and measured revisions

The baseline is `main` after PR #204, commit `d8343bace10e941c046d03d6792d62eab547e811`. The optimization is commit `921780a463c931746a293f571ebee2c264802b81`. The only production change is in `ashe-query` reference lookup. Package resolution, loader behavior, `AccessPolicy`, semantic analysis and public query types are unchanged.

The local host was macOS 27.3.1 ARM64. Benchmarks used the configured default Rust/Cargo 1.99.1 toolchain. Clang 22.1.8 was installed and verified, but this query-only benchmark does not invoke Clang. The GitHub Linux gates use the repository's hosted toolchain. Results are from one host and are not cross-platform budgets.

The fixture has 100, 1,000 or 10,000 generated source modules, three local package roots, and a three-package dependency chain. The policy grants the same manifest and source operations over those roots in restrictive mode. OS filesystem caches are warm or mixed. Each timed query batch runs against one fresh in-process snapshot; files are regenerated between child processes.

Three workloads are measured:

| Workload | Query behavior | Correctness checked in every measured process |
| --- | --- | --- |
| `symbols` | Ten top-level functions with no recorded uses | Identity, path, ranges, exact source text, empty references and digests |
| `references` | Ten shared top-level functions, called from source modules across the packages | Identity, path, exact source text, expected use count, related result and digests |
| `missing` | Ten absent top-level IDs in an existing module | Each query returns `UnknownSymbol`; no result is returned |

The ten `references` targets distribute uses across the root package. At 10,000 source modules, each target has about 334 root uses. All scenarios are measured in permissive and restrictive modes. The benchmark records 15 interleaved process pairs per size, mode and workload, raw timings, p50/p95, paired deltas, a 20,000-resample bootstrap interval for the median paired delta, binary hashes and per-process maximum RSS.

## Profile by stage

The checked-in [baseline phase log](../../benchmarks/results/query-infra-main-phases-20261231.txt) separates stages through public APIs. It records five samples per stage. These independent stage timings are not additive: each stage reruns its input work, and the host varied during collection.

| Files | Package graph | Loader discovery, read, lex and parse | Module resolver | Semantic analysis with recording | Snapshot end-to-end | Snapshot destruction |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 0.280 ms | 16.657 ms | 0.563 ms | 0.151 ms | 11.066 ms | 0.093 ms |
| 1,000 | 0.363 ms | 149.502 ms | 5.504 ms | 0.910 ms | 151.502 ms | 1.080 ms |
| 10,000 | 0.455 ms | 1,577.686 ms | 76.850 ms | 11.407 ms | 1,268.422 ms | 4.005 ms |

The loader stage is the dominant measured part of a cold request-state load for this fixture. That public loader boundary combines graph work, source discovery, file reads, lexing and parsing. This run did not add production hooks to split those internal phases. The separate graph timing repeats manifest resolution; it is not a component to add to the loader timing. Stage p95 values and all five samples are in the raw log; they are exploratory and show host outliers.

The query-stage comparison is separate from loading. The optimization reduces one and ten reference-query calls, but ten independent calls still rebuild the per-call module lookup structures. No new grouped-query API or index cache was added.

## Optimization

Before this change, `Snapshot::references` built a complete `Index` for every question. `Index::new` walked every module and declaration, created declaration records and supporting maps. The function also built a tree of canonical IDs and use locations for all top-level references before selecting the requested symbol. This work was repeated for symbol requests that need only one declaration's references.

For a syntactically top-level symbol ID, the new path locates the declaring module, builds that module's declaration record, constructs only the index maps needed to attach locations and provenance, and scans recorded references for the requested target. It builds name ranges and result digests only for matching uses. It does not materialize records or use sets for unrelated declarations. A missing top-level ID returns the same `UnknownSymbol` error without building the global index. Queries by source position, local IDs and member IDs keep the general index path; symbol queries that are not top-level do not build a global use map.

The index and scan are request-local to the existing `Snapshot::references` call. There is no reuse across snapshots, authorities or requests. Authorization and source reads remain in the loader before the snapshot exists. This change does not make an already loaded snapshot suitable for a different authority; the snapshot-authority follow-up remains separate.

## Before and after

Values below are p50 milliseconds for ten independent questions against one snapshot. The full paired samples, p95, RSS and bootstrap intervals are in the six linked JSON files.

| Workload | Mode | 100 files, main → candidate | 1,000 files, main → candidate | 10,000 files, main → candidate |
| --- | --- | ---: | ---: | ---: |
| Symbols, no uses | Restrictive | 0.944 → 0.267 (−71.7%) | 9.681 → 2.084 (−78.5%) | 126.707 → 22.566 (−82.2%) |
| Symbols, no uses | Permissive | 0.948 → 0.269 (−71.6%) | 10.926 → 2.146 (−80.4%) | 125.788 → 23.948 (−81.0%) |
| Many uses | Restrictive | 1.539 → 0.469 (−69.5%) | 19.560 → 3.817 (−80.5%) | 241.631 → 95.089 (−60.6%) |
| Many uses | Permissive | 1.521 → 0.471 (−69.0%) | 13.904 → 3.778 (−72.8%) | 208.883 → 93.594 (−55.2%) |
| Missing symbols | Restrictive | 1.020 → 0.068 (−93.3%) | 11.051 → 0.644 (−94.2%) | 148.362 → 6.901 (−95.3%) |
| Missing symbols | Permissive | 1.047 → 0.072 (−93.1%) | 51.455 → 0.638 (−98.8%) | 300.536 → 6.294 (−97.9%) |

At 10,000 files, p95 also decreased in all six comparisons. It ranged from 64.455 to 210.592 ms for successful symbol/reference workloads and 50.989 to 51.321 ms for misses. The baseline p95 ranged from 266.294 to 544.731 ms. There are only 15 pairs; the p95 is an exploratory tail sample, not a latency guarantee. Several baseline sets had large host outliers. The paired bootstrap intervals are all below zero, but some are wide; use the raw samples rather than interpreting the percentile alone.

The successful `references` workload has the largest output and therefore still spends time finding, locating and hashing returned files. Its 10,000-file p50 fell by 55–61% across these final runs. The `symbols` and `missing` cases show the larger benefit from avoiding work unrelated to one target.

Maximum RSS is measured with the standard-library child-process `wait4` accounting. It includes fixture creation and snapshot loading, not only the timed query. At 10,000 files, median RSS changed by about −3.5–3.8% for the many-use workload, around −0.5–0.1% for misses and no-use symbols. This does not establish an allocation-count reduction or a general memory improvement; load dominates the process high-water mark.

### Reproducible comparison

The comparison requires the **updated harness source** to be built twice against two different production revisions. Do not build the old benchmark crate from the baseline revision: it emits a different measurement label and lacks the workload switches used by this comparison. From a checkout containing the updated harness, create clean worktrees, overlay the same harness directory into each worktree, and build with separate targets:

```sh
git worktree add --detach /tmp/ashe-query-main d8343bace10e941c046d03d6792d62eab547e811
git worktree add --detach /tmp/ashe-query-candidate 921780a463c931746a293f571ebee2c264802b81
rm -rf /tmp/ashe-query-main/benchmarks/query-infra
cp -R benchmarks/query-infra /tmp/ashe-query-main/benchmarks/query-infra
rm -rf /tmp/ashe-query-candidate/benchmarks/query-infra
cp -R benchmarks/query-infra /tmp/ashe-query-candidate/benchmarks/query-infra

CARGO_TARGET_DIR=/tmp/ashe-query-main-target cargo +1.100.1 build --locked --release \
  --manifest-path /tmp/ashe-query-main/benchmarks/query-infra/Cargo.toml
CARGO_TARGET_DIR=/tmp/ashe-query-candidate-target cargo +1.100.1 build --locked --release \
  --manifest-path /tmp/ashe-query-candidate/benchmarks/query-infra/Cargo.toml

python3 benchmarks/query-infra/compare.py \
  --baseline /tmp/ashe-query-main-target/release/ashe-query-infra-bench \
  --candidate /tmp/ashe-query-candidate-target/release/ashe-query-infra-bench \
  --baseline-revision d8343bace10e941c046d03d6792d62eab547e811 \
  --candidate-revision 921780a463c931746a293f571ebee2c264802b81 \
  --sizes 100,1000,10000 --mode restrictive --workload references --pairs 15 \
  --output /tmp/query-references-restrictive.json
```

Run the command again for each other `--mode` and `--workload` combination, using a distinct `--output`. The harness source and lockfile are identical in both worktrees; only the production crates differ. The temporary worktrees and target directories can be removed after collecting the artifacts.

The comparison script uses a fixed seed (`20261230`), randomizes the order within each pair, validates exact query behavior on every child, and records SHA-256 binary hashes. Its bootstrap interval uses 20,000 paired resamples. The six checked-in artifacts are:

- [`references-restrictive.json`](../../benchmarks/results/query-infra-round2/references-restrictive.json)
- [`references-permissive.json`](../../benchmarks/results/query-infra-round2/references-permissive.json)
- [`symbols-restrictive.json`](../../benchmarks/results/query-infra-round2/symbols-restrictive.json)
- [`symbols-permissive.json`](../../benchmarks/results/query-infra-round2/symbols-permissive.json)
- [`missing-restrictive.json`](../../benchmarks/results/query-infra-round2/missing-restrictive.json)
- [`missing-permissive.json`](../../benchmarks/results/query-infra-round2/missing-permissive.json)

## Memory and filesystem instrumentation

The comparison harness obtains process peak RSS with POSIX `wait4`; it does not add counters to production crates. It cannot supply allocation counts or separate directory enumeration, metadata, canonicalization, open and read counts. `dtrace` and `fs_usage` are present on the host, but system-level filesystem tracing is not permitted in this environment. The earlier Instruments/`xctrace` and `/usr/bin/time -l` attempts are recorded in [round one](QUERY_PERFORMANCE_ROUND_1.md). No allocation or syscall counts are inferred from elapsed time.

## Architecture and security checks

`AccessPolicy` is not cloned or rewritten by this query path. The resolver and loader still run under the existing immutable policy when a snapshot is created. This optimization starts only after that load and analysis have succeeded. It does not skip, combine, defer or cache a filesystem authorization check, and it does not extend authorization across snapshots. Existing policy, package graph, loader and query tests continue to exercise restrictive and permissive behavior; the new snapshot regression checks that a target with uses in multiple source modules returns every use and its exact source range. A second regression checks that a missing top-level ID remains an `UnknownSymbol` error.

No filesystem access is added to a query. No dependency, public API, crate, global mutable state, persistent cache or parallel execution is introduced. Filesystem containment and TOCTOU limits remain exactly as documented by U1–U7.

## Reference techniques

The source-backed review from the first round remains the detailed reference table: [QUERY_PERFORMANCE_ROUND_1.md](QUERY_PERFORMANCE_ROUND_1.md#reference-tools-and-transferable-ideas). For this measured bottleneck, the applicable ideas are narrow:

| Reference | Relevant technique | Ashe application and boundary |
| --- | --- | --- |
| rust-analyzer / Salsa; gopls snapshots | Demand-driven queries and memoized work scoped to a snapshot | Avoid building all declaration/use records for one direct-symbol query. Cross-request reuse remains out of scope and would need authority binding. |
| rustc and Cargo | Separate dependency graph work from downstream semantic work | Profile graph and loader boundaries separately. Cargo graph resolution is not a filesystem security guarantee. |
| SourceKit-LSP | Immutable document-version snapshots | Keep query inputs fixed for one result; this is consistency, not permission enforcement. |
| SwiftPM, Zig and Nim | Explicit workspace/compilation-owned state | Useful when measuring a future grouped request; their incremental caches do not grant access. |
| Mojo | Public docs exist; implementation is not available for this audit | No cache, indexing or security implementation claim is made. |
| Goose, Blood and Rattle | Different memory, ownership or verification models; evidence limits are in round one | No architectural machinery is transplanted for this query optimization. |

The direct-symbol fast path is a small local adaptation, not a query engine. It keeps Ashe's current resolver, AST, module identities and result format.

## Grouped-query proposal (#197)

The benchmark shows that ten individual reference calls remain approximately ten times one call for many-use projects: at 10,000 files, the final candidate's median single question was about 9.4 ms and ten questions about 94–95 ms. Every `Snapshot::references` call still constructs module lookup maps and scans recorded references.

Proposal for a separately reviewed design:

1. Accept multiple semantic questions against one already-created immutable snapshot and its original authority.
2. Compute the union of required `Facts` before loading; reject or reload if the snapshot does not cover the request.
3. Build only indices needed by the question set, once for the group, and reuse them only within that group.
4. Preserve each question's current result or error semantics, deterministic ordering, source digests and provenance.
5. Bound question count, work and response size; make cancellation stop work without publishing partial authorization or analysis results.
6. Never reuse the index, snapshot or facts for another authority or request.

This is not an API selection. A proposal must still settle error atomicity, cancellation, limits and snapshot authority before implementation. The existing sequential calls remain unchanged in this round.

## Limits and next measurements

- The fixture has small source files, one generated worker declaration per file and a fixed three-package chain. It does not cover medium/large source files, many declarations in each file, wider/deeper graphs or many independent authorized roots.
- It covers top-level symbol/reference questions and misses, not locals, members, type queries, symbol listing, or AI-Native multi-tool end-to-end latency.
- OS page cache is warm/mixed. No cold-disk claim is made.
- RSS is process peak, not allocator traffic. Filesystem syscall and per-operation counts are unavailable here.
- All timings are one macOS ARM64 host; 15 samples provide exploratory p95 values only. No native Fedora performance result is claimed.

Priority order for additional evidence:

| Work | Impact | Cost | Risk | Decision |
| --- | --- | --- | --- | --- |
| Group several questions under one immutable request (#197) | High when editors/agents issue multiple questions | Medium | Medium: error/cancellation/authority semantics | Design proposal only; request approval before API or implementation |
| Profile loader subphases and filesystem operations on supported Linux tooling | High for load latency, current dominant phase | Medium | Low if observation-only | Obtain Fedora `perf`/syscall/allocation evidence; keep authorization checks intact |
| Expand fixtures across source sizes, declarations and graph shapes | Medium: improves workload coverage | Medium | Low | Add finite A/B workloads before broad performance claims |
| Measure type-query scans and symbol/member queries | Unknown until measured | Low to medium | Low | Do not add indexes without a demonstrated repeated-scan cost |
| Snapshot authority binding (#199) and persistent reuse | Potentially high, security-sensitive | High | High | Separate tracked work; no cache or cross-request reuse here |
| Parallel resolver/query processing | Unknown | High | Medium: determinism and memory pressure | Defer until a representative profile demonstrates independent work |

## Validation status

This document records the local query-focused evidence. The final workspace, architecture script, hosted Ubuntu CI, Fedora manual dispatch, fuzz targets, GitGuardian and Codex review results are recorded in the PR report after those gates finish on the final PR HEAD.
