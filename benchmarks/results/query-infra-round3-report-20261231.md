# Query infrastructure: optimization round 3

## Result

On the `d29a84a11f1508c5e56e22e06b87030548e4cfd7` base, `Snapshot::text` and
`Snapshot::digest` found a module by scanning the whole loaded module vector on
every call. Dense reference answers call those methods for each result file,
repeating the scan thousands of times over a large snapshot.

The snapshot now lazily builds a sorted vector of module indices on the first
text or digest lookup. The vector is scoped to that immutable `Snapshot`; paths
and source text remain in `LoadedProject`. The lookup returns the first matching
display path, preserving the old `iter().find()` behavior if a provider supplies
duplicate display paths. Missing paths still return `None`.

The index stores one `usize` per loaded module (about 80 KB for 10,000 modules on
64-bit targets), plus the small `OnceLock`. It is not initialized by loading a
snapshot, and a missing-symbol query that returns before requesting text or a
digest does not initialize it. It caches no policy, grant, filesystem result,
symbol result, or source content. Each snapshot and each authority gets its own
index.

## Measurements

The paired comparisons use 10 randomized, interleaved baseline/candidate rounds
for each size. Each child process creates a three-package fixture and loads one
snapshot before timing ten query answers. The `references` workload has dense
cross-file results; exact target identity, definition paths, spans, reference
counts, source excerpts and digests are checked on every run. Baseline and
candidate were built with Rust/Cargo 1.100.1 on the same macOS ARM64 host. The
JSON files retain every sample, binary SHA-256, benchmark source hashes, host,
toolchain, paired deltas and seeded bootstrap intervals.

The deterministic fixture has a fixed three-package dependency topology and
small source modules. It covers 100, 1,000 and 10,000 modules, but not a deeper
or wider graph, representative Ashe repository files, or a distribution of
medium/large source sizes. The `symbols` and `references` cases exercise
top-level lookups; there is no separate member/type-query workload. These
results justify this specific file lookup change, not a general end-to-end
latency claim for all editor or agent workloads.

| Files | Mode/workload | Baseline p50 | Candidate p50 | Paired median delta | 95% bootstrap interval |
| ---: | --- | ---: | ---: | ---: | ---: |
| 100 | permissive references | 0.439 ms | 0.439 ms | +0.001 ms | [-0.007, +0.008] ms |
| 1,000 | permissive references | 3.556 ms | 3.273 ms | -0.282 ms | [-0.315, -0.218] ms |
| 10,000 | permissive references | 84.041 ms | 32.417 ms | -51.403 ms | [-53.186, -50.278] ms |
| 100 | restrictive references | 0.440 ms | 0.441 ms | 0.000 ms | [-0.015, +0.010] ms |
| 1,000 | restrictive references | 3.510 ms | 3.260 ms | -0.253 ms | [-0.300, -0.237] ms |
| 10,000 | restrictive references | 83.962 ms | 32.102 ms | -52.395 ms | [-52.968, -51.283] ms |

The 10,000-file median drops by about 61% in permissive mode and 62% in
restrictive mode. At 1,000 files the savings are smaller but repeatable. At 100
files the measured difference is indistinguishable from noise.
The sparse `symbols` workload showed no material change at 100, 1,000 or 10,000
files (paired median deltas -0.003, -0.025 and +0.153 ms; each interval includes
zero). The missing-symbol path returns before text/digest lookup and therefore
does not build the index.

At 10,000 files the p95s were noisy: the ten-sample restrictive baseline had a
271 ms p95 and the candidate 53 ms. These p95 values are descriptive only. The
paired median intervals support the direction of the large-workload result, but
ten rounds are not a distribution guarantee. Exact data are in:

- [Permissive dense references](query-infra-round3-lazy-index-permissive-20261231.json)
- [Restrictive dense references](query-infra-round3-lazy-index-restrictive-20261231.json)
- [Sparse top-level symbols](query-infra-round3-lazy-index-sparse-20261231.json)

Process maximum RSS was effectively flat: the 10,000-file medians were about
141.3 MB versus 143.3 MB (permissive) and 140.8 MB versus 141.5 MB (restrictive).
This metric includes fixture creation, loading and queries, so it does not
measure memory retained by the snapshot. It does not establish a memory saving.

## Rejected snapshot-memory experiment

An experiment cleared `SourceFile.source` in the snapshot's span map while
keeping text in `LoadedProject`. With 512 padding bytes per file, p50 snapshot
load increased by 9.43 ms at 10,000 files in permissive mode and 19.81 ms in
restrictive mode. Peak RSS increased from 141.5 to 160.3 MB and 141.5 to 160.7
MB respectively. The experiment was removed from the implementation. Its
samples remain in the two `source-release` JSON artifacts; the padding is
synthetic and is not a production workload.

`xcrun xctrace` exposes an Allocations template on this host but recording failed
with a `DTServiceHub` connection error. `heaptrack` and Valgrind are not
installed. The benchmark's `wait4` maximum RSS remains available, but no
allocation count, allocated-byte total, per-phase RSS, or retained-snapshot heap
measurement is claimed. System-call counts for metadata, enumeration,
canonicalization, opens and reads are also unavailable: the accessible
`xctrace` recording service failed, and the loader's internal event recorder is
test-only.

## Loader profile and limits

Fresh baseline and candidate phase runs used the same benchmark source, five
phase samples, and 10,000 small files on macOS ARM64. Snapshot preparation is
dominated by the combined loader phase: its p50 was 224.9 ms permissive and
894.2 ms restrictive on baseline, versus 233.2 and 889.4 ms on candidate. The
other measured p50s were graph resolution 0.27/0.39 ms baseline, project clone
3.33/3.25 ms, module resolution 55.3/53.7 ms, semantic recording 9.4/9.6 ms,
and snapshot end-to-end 293.7/980.8 ms. Candidate values were 0.27/0.40 ms,
4.05/3.67 ms, 54.2/53.5 ms, 9.6/9.4 ms, and 290.5/989.0 ms respectively.
These five-sample phase medians are descriptive; they do not show a repeatable
load-time improvement from the query index. Raw outputs:

- [Permissive phase baseline](query-infra-round3-baseline-permissive-20261231.txt)
- [Restrictive phase baseline](query-infra-round3-baseline-restrictive-20261231.txt)
- [Permissive candidate phase](query-infra-round3-phase-permissive-20261231.txt)
- [Restrictive candidate phase](query-infra-round3-phase-restrictive-20261231.txt)

The current public boundaries do not expose separate timers for manifest
parsing, dependency traversal inside the loader, discovery, symlink resolution,
canonicalization, metadata, directory enumeration, reads, authorization,
lexing or parsing. `loader_discovery_read_lex_parse_ms` is one combined
`load_project_sources_with_policy` call, which resolves the graph again; its
number is not additive with the separately timed graph call. No phase-specific
filesystem cost is inferred from these measurements.

The phase harness separately times `LoadedProject::clone`. It took roughly
3.3–4.1 ms for about 621 KB of source at 10,000 files. The existing resolver
consumes the clone while the snapshot keeps the original project for symbols
and source text. Sharing these values would change ownership across loader and
query boundaries; the measured clone is small relative to loading, so that
change is not justified by this run.

## Complexity and safety

For `M` loaded modules and `L` text/digest lookups, the old module resolution
work was `O(L*M)`. The new path is `O(M log M + L log M)` after first use, with
`O(M)` index storage. Calls that never request text/digests remain on the
original path and allocate no index. The data is immutable after snapshot
creation, and the standard-library `OnceLock` safely initializes it once even
when a snapshot is queried concurrently.

This change performs no filesystem operation and does not bypass `AccessPolicy`.
All source reads and authorization checks still happen in the loader before
snapshot creation. It does not reuse results across requests, clients,
workspaces or authorities. Existing differential tests compare the optimized
top-level query path against the global index under permissive and restrictive
policies, including homonymous declarations, aliases, cross-module references,
shadowing, supported generics, missing symbols, order and deduplication. A new
snapshot test covers the lazy lookup with root/dependency paths whose sorted
display-path order differs from the loaded module order, and an absent path.

## Relevant comparison evidence

The earlier pinned research in
[`ISSUE_102_U4_CACHE_ACCESS_CONFORMANCE.md`](../../docs/research/ISSUE_102_U4_CACHE_ACCESS_CONFORMANCE.md)
remains applicable. The useful pattern here is demand-driven, snapshot-local
lookup—not reuse of permission decisions:

- rust-analyzer's VFS/FileId and query model (`fbe7817207cf3e3163db4a1255bd5fad30cf91bd`)
  separates stable file identity from changing contents. Ashe adopts only a
  local lookup index; VFS and incremental query reuse remain out of scope.
- gopls snapshots own a consistent view and derived state
  (`c4f9459170b3f2cbd9f3e870c48d7404a7d316ac`). This supports snapshot-local
  lifetime boundaries, not cross-authority reuse or access control.
- SourceKit-LSP's workspace realpath memoization (`ec580f05f35ade009ce7d89e7174c2e771d48a21`)
  is a bounded performance mechanism, not authorization evidence; no path
  canonicalization was cached here.
- Cargo fingerprints, Zig's build cache and Nim dependency tracking address
  freshness/rebuild work, not authorization. No persistent cache or incremental
  engine was added.
- SwiftPM's workspace, Goose package loading, Blood service injection and
  Rattle's incremental block cache offer no directly applicable file-lookup
  data structure for this measured hot path. Mojo internals remain unavailable
  in the cited official material.

The pinned URLs and source paths for Cargo, SwiftPM, Zig, Nim, Goose, Blood and
Rattle are listed in the linked U4 research report. They were not re-audited for
this round because the measured optimization concerns only an in-memory module
lookup.

## Grouped-query proposal and backlog

This benchmark's ten-query loop is an experiment, not a new public API. It
shows that consumers can hold one immutable snapshot and amortize its per-file
lookup index. Each `Snapshot::references` call still builds a reference `Index`
and walks recorded uses independently. A later #197 proposal should evaluate a
bounded batch that builds that semantic index once per snapshot/request, keeps
input/output order, reports per-question errors without returning denied or
partial snapshot data, and remains scoped to one `AccessPolicy`. Cancellation
and response-size limits need an approved consumer contract; they are not
implemented here. There is no cross-request cache.

Priorities from this round:

1. **Measure before changing loader phases:** add benchmark-only counters/timers
   for metadata, enumeration, canonicalization, reads, lexing and parsing, or
   use a working system profiler. Keep authorization checks intact.
2. **Prototype grouped semantic references:** test reuse of `references::Index`
   within one immutable snapshot; seek approval before a new public API.
3. **Measure clone/live-memory cost:** run Allocations or DHAT on a supported
   host before changing `LoadedProject`/`ResolvedModules` ownership.
4. **Defer** persistent caches, inter-request reuse, incremental semantics,
   generic interning and parallel loader work. Current evidence does not justify
   their security and maintenance costs.

#102 remains open; AI-8 remains blocked; exposure to untrusted clients remains
NO-GO. No MCP/LSP integration or other follow-up issue is implemented here.
