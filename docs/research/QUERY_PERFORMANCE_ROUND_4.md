# Query infrastructure: optimization round 4

## Scope and base

The base is the merge of #217, `6e545d7612cef3e50f33468ae95a383bb7e93d73`.
The candidate code commit is `1c852f1e74a26da03a8ebf9ec30700aa67e293a8`.
This round adds a lazy span index for repeated type queries. It does not change
`ashe-package`, `ashe-loader`, access checks, semantic analysis, public APIs, or
the snapshot's source data. A snapshot owns its index and drops it with the
snapshot.

## Change

Before this change, every `Snapshot::types(file, selection)` filtered the full
`Analysis::expression_types` map, with `E` recorded expression spans. For `Q`
queries, that part of the work was `O(Q*E)`. After the first 15 calls, call 16
sorts the span keys once. Each later call uses two partition-point searches and
visits the selected file's `K` spans: `O(15*E + E log E + Q log E + sum(K))`
for a request that crosses the threshold. The index retains `O(E)` additional
span storage. Requests that stop before call 16 keep the previous scan path.

The index stores no type values, source text, filesystem state, authorization
decision, or result. It is a `OnceLock` on one immutable `Snapshot`, and its
publication is safe for concurrent readers. Each new snapshot starts without
an index, including one loaded from the same package under another request.

## Reproducible query benchmark

The baseline source is `6e545d7612cef3e50f33468ae95a383bb7e93d73`; the
candidate binary was built from this round's working tree. The benchmark
fixture has three packages in a transitive graph and ten generic initializer
expressions in each source file. It queries up to 100 root-package files from
one snapshot. The permissive and restrictive runs use the same files and
query order; the restrictive policy grants the fixture's roots and required
file operations. Both binaries use the same changed benchmark harness.

Host: macOS ARM64, Rust/Cargo 1.100.1, Clang 22.1.8 installed (the query
benchmark does not invoke Clang). There are ten randomized interleaved pairs
per size and policy mode, zero warmups, and the OS filesystem cache is not
forced cold. Every child creates its fixture before the measured load and
checks file identity and type-result consistency. The JSON retains each child
stdout, sample order, binary and benchmark-source hashes, p50/p95, paired
deltas, seeded 20,000-resample intervals, and process peak RSS.

| Files | Mode | p50 baseline → candidate | p95 baseline → candidate | Paired median delta (95% bootstrap interval) |
| ---: | --- | ---: | ---: | ---: |
| 100 | permissive | 0.378 → 0.328 ms | 0.600 → 0.958 ms | -0.053 ms [-0.071, -0.048] |
| 1,000 | permissive | 5.575 → 1.966 ms | 5.643 → 2.055 ms | -3.613 ms [-3.709, -3.466] |
| 10,000 | permissive | 47.741 → 15.108 ms | 54.685 → 21.657 ms | -33.884 ms [-37.947, -32.633] |
| 100 | restrictive | 0.363 → 0.320 ms | 0.608 → 0.388 ms | -0.043 ms [-0.117, -0.034] |
| 1,000 | restrictive | 7.342 → 2.119 ms | 35.825 → 6.234 ms | -5.866 ms [-16.396, -3.634] |
| 10,000 | restrictive | 63.290 → 16.364 ms | 281.818 → 54.318 ms | -52.498 ms [-139.988, -33.684] |

The paired median improvement is repeatable in this synthetic repeated-query
workload, strongest at 1,000 and 10,000 files. p95 is descriptive only: there
are ten pairs, and restrictive samples show substantial host noise. This is
not an end-to-end editor latency claim or a general performance budget.

### Threshold and initialization cost

The harness measures one initial query separately, then the reported batch.
That first query counts toward the 16-call index threshold. Ten paired runs at
1,000 files, restrictive mode, gave:

| Batch queries | Total calls on the snapshot | p50 baseline → candidate | Observation |
| ---: | ---: | ---: | --- |
| 1 | 2 | 0.061 → 0.062 ms | No index; indistinguishable from noise. |
| 14 | 15 | 0.797 → 0.792 ms | No index; indistinguishable from noise. |
| 15 | 16 | 0.831 → 1.253 ms | Index initializes on the last query; +0.424 ms median. |

For the 100-query workload, candidate per-query medians were:

| Files | First 14 batch queries (scan) | Index initialization | Indexed query |
| ---: | ---: | ---: | ---: |
| 100 | 0.011 ms | 0.045 ms | 0.0059 ms |
| 1,000 | 0.053 ms | 0.439 ms | 0.0077 ms |
| 10,000 | 0.451 ms | 4.919 ms | 0.0242 ms |

These include answer construction, not just lookup. The index begins paying
back its initialization cost only after enough later queries. A batch that
lands exactly on the threshold can be slower, as the 15-query sample shows.
The threshold remains a small internal heuristic, not an API promise.

### Memory and limits

Peak RSS is measured with `wait4` for each child. It includes process startup,
fixture creation, loading, semantic facts, and the query. Paired RSS deltas are
noisy: at 10,000 files the restrictive paired candidate-minus-baseline median
was +28.2 MiB with individual pair deltas from -34.5 to +40.0 MiB; permissive
was +2.0 MiB with a -2.2 to +40.3 MiB range. These inconsistent deltas do not
isolate retained index bytes. No allocation count, exact index capacity, or
retained-snapshot heap size is claimed. The full raw samples are kept for
review rather than reporting one of these values as the index's memory cost.

The prior profiler investigation found `xctrace` recording unavailable on
this host due to a `DTServiceHub` connection failure; heaptrack and Valgrind
were not installed. This round did not rerun that failed profiler. Syscall
counts for canonicalization, metadata, enumeration, open, and read remain
unavailable, and no logical call count is presented as a syscall count.

## Loader and phase findings

Fresh five-sample phase probes used the current base and candidate harness at
10,000 files. The table shows descriptive medians in milliseconds; each
process also ran the type workload before its phase probe. These runs were not
paired within a process and host variation was large, so the differences do
not establish a load regression or improvement.

| Mode | Variant | Graph | Loader/discovery/read/lex/parse | Project clone | Resolver | Semantic | Snapshot |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| permissive | baseline | 0.528 | 394.648 | 15.621 | 82.695 | 427.632 | 812.326 |
| permissive | candidate | 0.408 | 588.951 | 17.071 | 85.858 | 464.418 | 1,374.023 |
| restrictive | baseline | 0.862 | 1,135.498 | 17.862 | 89.722 | 476.289 | 2,119.977 |
| restrictive | candidate | 0.692 | 1,077.267 | 16.546 | 85.337 | 435.821 | 1,551.510 |

The raw outputs are [permissive baseline](../../benchmarks/results/query-infra-round4-phase-permissive-baseline.txt), [permissive candidate](../../benchmarks/results/query-infra-round4-phase-permissive-candidate.txt), [restrictive baseline](../../benchmarks/results/query-infra-round4-phase-restrictive-baseline.txt), and [restrictive candidate](../../benchmarks/results/query-infra-round4-phase-restrictive-candidate.txt).
The 10,000-file query A/B samples are interleaved and show a strong repeated
type-query reduction, while these five-sample load phases vary in both
directions. The type index is not initialized during the phase probe itself;
the candidate only adds an empty atomic counter and `OnceLock` during snapshot
construction. This data cannot attribute phase differences to those small
fields.

The combined loader phase is still large, but discovery, filesystem calls,
lexing, and parsing remain joined because the loader exposes no benchmark-only
boundaries for them. The old p50 reference was 224.9 ms permissive and 894.2
ms restrictive from the round-3 five-sample run; its workload and run
conditions are not directly comparable to this round's generic type fixture.
No logical call count is reported as a syscall count. An in-loader change is
not justified until a benchmark-only operation recorder or a working external
profiler separates the cost.

Phase-log SHA-256 values:

| Artifact | SHA-256 |
| --- | --- |
| [permissive baseline](../../benchmarks/results/query-infra-round4-phase-permissive-baseline.txt) | `7f7928cdba51115c93e4a4082eea43cce542329a3b7ed4eeefeecca1e68c76f8` |
| [permissive candidate](../../benchmarks/results/query-infra-round4-phase-permissive-candidate.txt) | `c3773f2fc5fe470617f59717e6c9f0c3eb4a5220e4f40b7679efe7099b572a23` |
| [restrictive baseline](../../benchmarks/results/query-infra-round4-phase-restrictive-baseline.txt) | `838e08ce1397fa949edd710e8333a066818c7fbea25b5de9b0290dd859d8216c` |
| [restrictive candidate](../../benchmarks/results/query-infra-round4-phase-restrictive-candidate.txt) | `b5d509bd5a1d6163e395d0157f26207e371c8517d5f769f892cc208adb8085b9` |

## Correctness and authorization

The differential test queries three root files, including a nested file,
before and after index construction. It checks both whole-file and position
selection outputs, including order, ranges, locations, type text, symbols,
totals, and file digests. A concurrent test triggers the `OnceLock` from
multiple readers and compares every result. A newly loaded snapshot remains
unindexed after another snapshot has initialized its own index.

The fast path still reads the same `Analysis::expression_types` values and
uses the same `SourceFile::local_offset` and downstream formatting code. It
does no filesystem work and makes no access decision. Authorization is
completed before snapshot construction; no result is reused across snapshots
or request authorities. This is not a change to revocation or TOCTOU guarantees.

## Accumulated optimization evidence

- **#204** lazily tokenizes declaration names for reference lookups. Its
  15-pair results showed p50 reductions of roughly 0.27–34.5 ms for ten
  reference questions, depending on policy and project size.
- **#211** resolves top-level targets directly and avoids building the global
  reference index for missing symbols. Reported p50 reductions ranged from
  55% to 99% by workload and size; position/local/member queries remain on the
  general path.
- **#217** lazily indexes snapshot module paths for `text`/`digest`. Dense
  10,000-file reference batches improved about 61–62%; load time did not
  improve demonstrably. Its extra index is one module index per loaded module.
- **Round 4** adds the type-span lookup above. These optimizations apply to
  distinct query preparation/lookup costs; none removes loader authorization
  or enables cross-request reuse.

## Relevant reference techniques

No architecture was copied. The exact pinned references below were already
reviewed in round 3 and remain the relevant comparisons for this narrow change:

| Reference | Useful technique | Ashe decision |
| --- | --- | --- |
| rust-analyzer, `fbe7817207cf3e3163db4a1255bd5fad30cf91bd` | Stable file identity and snapshot-local query data. | Adopt only a snapshot-local sorted span lookup; no VFS or incremental engine. |
| gopls, `c4f9459170b3f2cbd9f3e870c48d7404a7d316ac` | Snapshot owns a consistent view and derived state. | Keep derived index with one snapshot; do not reuse under another authority. |
| SourceKit-LSP, `ec580f05f35ade009ce7d89e7174c2e771d48a21` | Workspace-scoped realpath memoization. | Not applicable: memoized canonicalization could outlive an access check. |
| Cargo / SwiftPM / Zig / Nim | Fingerprints and dependency/build graphs reduce rebuild work. | Not authorization. No persistent cache or incremental processing added. |
| Goose / Blood / Rattle / Mojo | Prior U4 audit found no directly applicable measured span-lookup primitive. | No new dependency or architecture adopted. |

The broader source links and licensing notes remain in the U4 research. This
round did not repeat those audits because the measured issue is an in-memory
span scan, not package freshness or filesystem resolution.

Raw query JSON SHA-256 values:

| Artifact | SHA-256 |
| --- | --- |
| [permissive A/B](../../benchmarks/results/query-infra-round4-types-permissive.json) | `a7c76b04d97a0507f6b8a2a10beb970081e96377497c4688cbb9f7d8618da79e` |
| [restrictive A/B](../../benchmarks/results/query-infra-round4-types-restrictive.json) | `3557955517d80d758a07d71d5866f290c31c0279011f6fb62719c4f5396341d0` |
| [1,000 files, 1 question](../../benchmarks/results/query-infra-round4-types-q1.json) | `cd7ce02f13a321abfd4e3e9b2d9bc90a7c12a9a271e9aca3be5d408dd3670829` |
| [1,000 files, 14 questions](../../benchmarks/results/query-infra-round4-types-q14.json) | `49ffccbef3694a7b8614864a3c8409e9f2ccdbbcf95e4a2197390a927b371abc` |
| [1,000 files, 15 questions](../../benchmarks/results/query-infra-round4-types-q15.json) | `4b217ab0b3ad9a163594be20a6495ebd9a6de964e7e04d040b88047bf14b87d7` |

## Grouped queries (#197)

The current measurements are repeated single type queries on one snapshot,
not a grouped-query API. A concrete internal design for approval is:

1. A request creates one snapshot under its immutable policy. A batch borrows
   only that snapshot and cannot accept a replacement policy per item.
2. Inputs are an ordered, bounded list of semantic questions. Outputs retain
   input order and current source/file provenance.
3. Reuse is limited to existing snapshot-local indices and temporary indices
   built for the duration of that batch. Nothing is retained by a process-wide
   cache or reused by a later snapshot.
4. Unknown symbols or positions can be represented as per-item semantic
   errors. Snapshot-load authorization denial, cancellation, or a work/response
   limit aborts the whole batch without returning partial results.
5. Cancellation is checked between questions in the first prototype. It does
   not interrupt synchronous semantic analysis already completed while
   building the snapshot.
6. Limits must cap question count, visited facts, and serialized response
   size. Their values need workload evidence and a consumer contract.

The existing `references` path still creates its query-local index per call;
that is the next candidate to prototype. A mixed symbols/references/types
batch has not been measured. Public API work should wait for #199 snapshot to
authority binding and #198 active-request lifecycle decisions, then receive a
separate approval. This round does not start either issue.

## Backlog

1. **Profile loader subphases** with benchmark-only counters or an available
   external profiler before modifying `ashe-loader`; separate logical calls
   from actual syscalls.
2. **Quantify index memory** with a supported allocator/heap profiler or a
   benchmark-only exact structure-size report. Current process RSS is too noisy
   to attribute retained bytes.
3. **Prototype grouped reference queries** against independent calls on the
   same snapshot, including mixed query types and strict response limits; do
   not add a public API yet.
4. Revisit the type-index threshold only if representative agent/editor
   traces show typical batches near 15 calls or memory is constrained. The
   measured 15-query threshold crossing is a known short-batch latency risk.
5. Defer persistent caching, inter-request reuse, broad loader parallelism,
   interning, arenas, and incremental semantics until specific profiles
   justify their complexity and security model.

#102 remains open; AI-8 remains blocked; exposure to untrusted clients remains
NO-GO. No MCP/LSP integration or follow-up issue implementation is included.
