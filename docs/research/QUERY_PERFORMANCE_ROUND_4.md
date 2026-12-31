# Query infrastructure: optimization round 4

## Scope and base

The initial implementation was based on the merge of #217,
`6e545d7612cef3e50f33468ae95a383bb7e93d73`; its code commit is
`1c852f1e74a26da03a8ebf9ec30700aa67e293a8`. The branch was then synchronized
with `origin/main` twice. The final benchmark baseline is
`3d8c27c6d634c589d46b15498a7e11399a5eb47a`, and the merged validation head is
`3f1352c710958fac0971f009e77da016b797aff2`. The later main changes concern
AI-5.1 query response formats and tests; they do not touch `ashe-query`,
`ashe-loader`, `ashe-package`, or this benchmark harness.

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

## Pre-sync benchmark record (historical)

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

### Original threshold and initialization cost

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

### Original memory and limits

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

## Original loader and phase findings (historical)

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

## Refreshed measurements after syncing current main

The final comparison uses baseline `3d8c27c6d634c589d46b15498a7e11399a5eb47a`
and candidate `3f1352c710958fac0971f009e77da016b797aff2`, Rust/Cargo 1.100.1,
macOS ARM64, ten randomized interleaved pairs, zero warmups, and a non-forced
filesystem cache. Both binaries use the same candidate benchmark harness; the
baseline harness source was copied into its temporary worktree before build.
The harness fixture contains three packages, transitive dependencies, and ten
generic typed initializers per source file. Every run validates the requested
file and type-result consistency. The query excludes fixture creation and
snapshot loading; process RSS still includes both.

| Files | Mode | p50 baseline → candidate | p95 baseline → candidate | Paired median delta (95% bootstrap interval) |
| ---: | --- | ---: | ---: | ---: |
| 100 | permissive | 0.378 → 0.345 ms | 0.397 → 1.833 ms | -0.027 ms [-0.054, 0.102] |
| 1,000 | permissive | 5.578 → 1.983 ms | 10.225 → 3.962 ms | -3.612 ms [-5.202, -3.527] |
| 10,000 | permissive | 53.680 → 15.243 ms | 174.909 → 47.200 ms | -41.488 ms [-93.228, -32.951] |
| 100 | restrictive | 0.382 → 0.333 ms | 1.572 → 0.543 ms | -0.052 ms [-0.065, -0.041] |
| 1,000 | restrictive | 5.520 → 1.997 ms | 12.025 → 37.733 ms | -3.492 ms [-7.803, -1.100] |
| 10,000 | restrictive | 49.352 → 14.732 ms | 142.109 → 20.120 ms | -34.149 ms [-102.436, -32.340] |

The 1,000- and 10,000-file p50 reductions are repeatable in this synthetic
100-query workload. At 100 permissive files the paired interval includes zero.
Several p95 values are dominated by outliers and are descriptive only at ten
pairs; the wide bootstrap intervals at 10,000 files also show substantial
host noise.

### Threshold probes

At 1,000 restrictive files, one separately timed query precedes the batch, so
14 batch questions finish at 15 calls and 15 batch questions cross the index
threshold on call 16.

| Batch questions | Calls on snapshot | p50 baseline → candidate | Paired median delta (95% interval) | Result |
| ---: | ---: | ---: | ---: | --- |
| 1 | 2 | 0.059 → 0.059 ms | -0.002 ms [-0.006, 0.003] | No measurable difference. |
| 14 | 15 | 0.789 → 0.800 ms | +0.013 ms [-0.011, 0.043] | No measurable difference. |
| 15 | 16 | 0.833 → 1.242 ms | +0.399 ms [+0.365, +0.444] | Initialization cost is visible on the threshold-crossing call. |

The last row is a short-batch latency cost, not a general regression: batches
that remain below the threshold do not build the index. The 100-query wins
show payback on larger repeated workloads. The threshold is a heuristic, not
an API promise.

### Loader and construction phases

The final 10,000-file phase probes collected five samples inside one child
process per mode and variant. They were not interleaved or paired; the ranges
are noisy and do not establish baseline-to-candidate changes.

| Mode | Variant | Graph | Loader: discovery/read/lex/parse | Project clone | Resolver | Semantic | Snapshot load |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| permissive | baseline | 0.519 | 609.621 | 34.807 | 146.005 | 614.652 | 1,026.815 |
| permissive | candidate | 0.513 | 452.326 | 26.000 | 119.164 | 682.128 | 1,423.220 |
| restrictive | baseline | 0.615 | 986.466 | 18.300 | 84.971 | 441.729 | 1,582.495 |
| restrictive | candidate | 0.634 | 1,997.408 | 58.354 | 117.121 | 711.827 | 2,157.792 |

Times are medians in milliseconds from the five raw samples. The restrictive
loader and snapshot samples vary by multiples between repetitions, so these
figures only locate expensive combined phases. Discovery, metadata, content
reads, authorization checks, lexing, and parsing are not individually timed.
The phase path does not initialize the new type index: it creates and drops a
fresh snapshot without type queries. No loader optimization is justified by
these measurements.

The current harness reports logical phase boundaries, not filesystem syscalls.
`xctrace` lists the Allocations template but recording failed again with a
`DTServiceHub` connection error and a kernel policy error. `heaptrack` and
Valgrind are not installed. `heap`, `vmmap`, and `fs_usage` exist on this macOS
host, but this run did not establish isolated per-process allocation or syscall
counts with them. RSS below remains a whole-process high-water mark, not
retained snapshot memory or allocated-byte counts.

| Size and mode | RSS p50 baseline → candidate | Paired interpretation |
| --- | ---: | --- |
| 10,000 permissive | 410.1 → 406.4 MiB | -3.66 MiB; process-level noise, not an index-size estimate. |
| 10,000 restrictive | 413.1 → 406.8 MiB | -6.28 MiB; process-level noise, not an index-size estimate. |

### Raw artifacts and hashes

| Artifact | SHA-256 |
| --- | --- |
| [permissive A/B](../../benchmarks/results/query-infra-round4-types-main-3d8c27c-permissive.json) | `1203d2d4a8290bde74bbaaf787ae46aed1b65e08800de3bc1f16a09e421ed13f` |
| [restrictive A/B](../../benchmarks/results/query-infra-round4-types-main-3d8c27c-restrictive.json) | `7f125aa3f2759e0e242db075314564adf488c1aae60dd2763dc62bb3825e5b6e` |
| [1,000 files, one question](../../benchmarks/results/query-infra-round4-types-main-3d8c27c-q1.json) | `5e9d10d73b49ec583a2e5f17b2ecbf990f3caa704d59057d1918b0dba5f30a0d` |
| [1,000 files, 14 questions](../../benchmarks/results/query-infra-round4-types-main-3d8c27c-q14.json) | `33b76fac380d3efec5a6386717b3db5462abd01a4cd7a3e62f718c2d8b557dbf` |
| [1,000 files, 15 questions](../../benchmarks/results/query-infra-round4-types-main-3d8c27c-q15.json) | `6597d5f61c180c95de8673e98e6f3cbba3da01415b1851041124170bba29c672` |
| [permissive phase baseline](../../benchmarks/results/query-infra-round4-phase-main-3d8c27c-permissive-baseline.txt) | `f8841bb77b4f58c5a4e8409a6accd250e992185a8e977befa57647fd7ead6267` |
| [permissive phase candidate](../../benchmarks/results/query-infra-round4-phase-main-3d8c27c-permissive-candidate.txt) | `943716e4fe2fcabacb8b220673a3e8af65f831993dccbb34684414961f7e1906` |
| [restrictive phase baseline](../../benchmarks/results/query-infra-round4-phase-main-3d8c27c-restrictive-baseline.txt) | `85d2c72de86efe09db763326824ff2990a2ed8cd3d8e66ac639c1dbd0ac8248e` |
| [restrictive phase candidate](../../benchmarks/results/query-infra-round4-phase-main-3d8c27c-restrictive-candidate.txt) | `baeb697f93d7a73787e03111e41122507d670de871e152cefdcd4363d2e18822` |

### Test-count reconciliation

These counts are not interchangeable. The recorded 811 passed, 4 ignored,
57-suite local run has no retained exact command, toolchain, or commit log and
was explicitly incomplete. The earlier local attempt in this session also
reproduced an `llvm.coro.end` failure when Apple Clang 21 was selected; that
attempt stopped early and is not evidence of complete workspace coverage. The
failure disappeared when the supported Clang 22.1.8 was selected, without a
backend change.

The historical count is itself inconsistent: PR #204's body at
`d72d252be600200ce9aac990fe9286f14c53ba2b` reports 1,355 passed and 5 ignored
before its final merge of main; the later #217 reconciliation calls the older
1,362/5/90 figure historical. The exact command and commit explaining those
seven tests are not preserved in either report. After #217, the recorded full
workspace result on `445835355a5b3da959d98b5d0d02df30beea5f94` was 1,433
passed, 5 ignored, and 96 suites. Since that HEAD, main added AI-5.1 CLI
response tests and the unsafe-block ownership regressions, so the final
workspace count must be read from the exact command and final HEAD below.

Both an all-target run and the default workspace test run were performed at
the pre-final-sync base. They reported the same 1,451 passed and 5 ignored but
different suite totals: `--all-targets` had 92 result groups and the default
workspace command had 85 executable groups plus 12 doctest groups. This is a
target-selection/reporting difference, not missing test cases. The final
locked workspace run is the authoritative coverage check for this PR.

The full workspace run used the code working tree later committed as
`7623e6af18bd68d9f82f795d81dd0f64f0a026de`, after normal merge
`53989a64964b09422a064b06f54cf74afe090f01`. The published HEAD
`bb39f0adeb3443287236e956690b17c64597077e` adds only the evidence document
and raw benchmark artifacts on top of that tested code. The command was
`PATH=/opt/homebrew/opt/llvm@22/bin:$PATH cargo +1.100.1 test --workspace
--locked --quiet` completed with 1,460 passed, 5 ignored, and 0 failed. The
matching `cargo test --workspace --locked -- --list` inventory has 1,465
registered cases across 85 executable groups and 12 doc-test groups. The
earlier 811/4/57 count therefore reflects an incomplete local invocation; it
does not describe the current full workspace suite. The older 1,362/5/90
count is from a different main revision and its exact invocation was not
preserved, so it remains historical rather than a directly comparable gate.

#102 remains open; AI-8 remains blocked; exposure to untrusted clients remains
NO-GO. No MCP/LSP integration or follow-up issue implementation is included.
