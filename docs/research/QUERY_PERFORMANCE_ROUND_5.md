# Query infrastructure performance: round 5

## Scope and method

The first baseline after #222 was merge
`072899e640f34d29dbb58b554415950ee2456a8d`. Main then advanced through #223 to
`1bb1b02b2f5b2baaa93a2c20716c925bec31cea1`. #223 changes move analysis for
implicit taskgroup join errors; it does not change the query or loader
contracts, and the synchronous benchmark fixtures do not exercise that path.
The key type and mixed comparisons below were nevertheless repeated on
`1bb1b02`.

For each comparison, the control removes only the production changes from
`types.rs` and `snapshot.rs` introduced by `1c852f1`; every other file comes
from main at `1bb1b02b2f5b2baaa93a2c20716c925bec31cea1`. Both variants use the
same benchmark harness, Rust 1.100.1 (`20ddd0171`, 2026-11-25), Cargo 1.100.1
(`3acc79c0c`, 2026-11-05), Release profile, and macOS ARM64 host. The query
benchmark does not invoke Clang. Fixture creation happens before query timing;
filesystem caches are not forced cold.

Each pair randomizes which binary runs first. The harness checks its result in
each child and retains raw stdout, p50/p95, paired deltas, a seeded bootstrap
interval, peak process RSS, source hashes, and binary hashes. Small batches use
10 pairs for type probes and 8 pairs for mixed probes.
Those p95 values are descriptive and are not service budgets.

The type benchmark times one initial query and then a batch on the same
snapshot. Thus `--questions 15` makes 16 total type calls and crosses the
current index threshold on the last call. The mixed benchmark alternates 16
type queries, 16 reference queries, and 16 full root symbol-list enumerations.
It records both type and reference facts in one snapshot and checks result
identity and counts on every run. The symbol leg is not a point lookup. Neither
synthetic workload is a measured editor or agent trace.

## Lazy type index: initial measurement on 1bb1b02

| Files | Batch questions (+ first query) | Pairs | No index p50 → index p50 | No index p95 → index p95 | Paired median delta |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 1 (+1) | 10 | 0.073 → 0.073 ms | 0.074 → 0.074 ms | 0.000 ms |
| 1,000 | 14 (+1) | 10 | 0.983 → 0.980 ms | 0.994 → 1.071 ms | −0.006 ms |
| 1,000 | 15 (+1) | 10 | 1.051 → 1.566 ms | 1.418 → 1.836 ms | +0.502 ms |
| 1,000 | 20 (+1) | 10 | 1.388 → 1.618 ms | 1.483 → 3.356 ms | +0.224 ms |
| 1,000 | 24 (+1) | 10 | 1.674 → 1.659 ms | 2.207 → 1.687 ms | −0.032 ms |

These threshold calibration runs use main at `1bb1b02` as the control, with only
the type-index change removed. They show the one-time cost at 16 total calls
and approximate break-even between 21 and 25 total calls in this fixture. The
p95 samples contain host outliers and are not stable tail behavior.

### Repeated homogeneous type queries on the initial main base

| Files | Batch questions (+ first query) | Pairs | No index p50 → index p50 | No index p95 → index p95 | Paired median delta | Peak RSS p50, no index → index |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 34 (+1) | 10 | 0.460 → 0.408 ms | 0.495 → 1.506 ms | −0.052 ms | 8.4 → 8.4 MiB |
| 1,000 | 100 (+1) | 10 | 6.826 → 2.413 ms | 18.050 → 6.751 ms | −4.462 ms | 45.5 → 46.2 MiB |
| 10,000 | 100 (+1) | 10 | 73.627 → 23.453 ms | 997.348 → 197.520 ms | −41.990 ms | 379.8 → 379.3 MiB |

The current-main control repeats the same result: a batch of 15 still crosses
the threshold on its last call and costs about 0.50 ms more, while 100
questions are substantially faster at 1,000 and 10,000 files. Peak RSS is
whole-process and noisy; this sample is about 0.7 MiB higher at 1,000 files
and 0.5 MiB lower at 10,000 files, but does not isolate the index allocation.

The type-query harness separately records the threshold call. Its ten-run
median was about 0.06 ms, 0.58 ms, and 10.35 ms at 100, 1,000, and 10,000
files. The 1,000-file threshold batch is about 0.50 ms slower overall; at
10,000 files, repeated batches still win despite initialization. These costs
varied by run, and the phase-only probe was noisier. They do not establish a
universal request-size threshold.

The threshold is left unchanged. A fixed threshold moves the one-time
initialization cost between batch sizes; these measurements do not establish
the real distribution of type-query counts. Raising it would help some
16–24-query batches and delay the measured benefit for longer batches. A
request API that knows its question set could make a better informed choice,
but that API remains out of scope here.

### Threshold 26 prototype: tradeoff, not an adopted change

An isolated build changed only `TYPE_INDEX_AFTER_QUERIES` from 16 to 26 and
compared it with the current threshold-16 binary using identical harness,
fixtures, toolchain and paired order. All query results were checked by the
harness. At 1,000 files, the 26-call threshold removed the initialization
penalty for 15 and 20 total type calls (paired medians −0.504 and −0.224 ms),
and was effectively tied at 25 calls (+0.007 ms). One query was unchanged.
For 100 total type calls it was slower than 16 by +0.050 ms at 100 files,
+0.546 ms at 1,000, and +5.386 ms at 10,000; each paired bootstrap interval
was above zero. Delaying initialization also improved the 48-question mixed
fixture by paired medians of 0.2–4.5 ms across policy/size combinations, but
those eight-pair mixed samples are not representative traces.

This prototype was discarded: it shifts cost from short batches into long
batches, and no real CLI/AI-Native/editor query-count distribution is
available to choose the better tradeoff. The production threshold remains 16.
This is a measured tradeoff, not evidence that either threshold is globally
optimal.

Raw prototype comparisons: [q1](../../benchmarks/results/query-infra-round5-threshold26-q1-1000.json),
[q15](../../benchmarks/results/query-infra-round5-threshold26-q15-1000.json),
[q20](../../benchmarks/results/query-infra-round5-threshold26-q20-1000.json),
[q24](../../benchmarks/results/query-infra-round5-threshold26-q24-1000.json),
[q100](../../benchmarks/results/query-infra-round5-threshold26-q100.json),
[mixed permissive](../../benchmarks/results/query-infra-round5-threshold26-mixed-permissive.json),
and [mixed restrictive](../../benchmarks/results/query-infra-round5-threshold26-mixed-restrictive.json).

The threshold prototype used `types.rs` SHA-256
`5a6aefb1468ab7369f69087703f9203b60b7abbeb3322a9678ec2e92078f3425`; the
threshold-16 and threshold-26 binaries were
`e7b7ff4d59127b53e1d40edac39cc773c82c7877de60cc91ef8cbd51a16c0389` and
`61a2416b3529a9e50bf6cd72fdd232e2ebe28b8e22d8eaf2512af717209c6e12`.
To recreate the prototype, build threshold 16 from the checked-in source,
copy the worktree to a temporary path, replace only the constant with 26,
then build with a separate `CARGO_TARGET_DIR` and run the same comparison
commands above with those two binaries.

Raw results:

- [Initial-main threshold probes at 1,000 files](../../benchmarks/results/query-infra-round5-type-rust1100-q1-1000.json), [14](../../benchmarks/results/query-infra-round5-type-rust1100-q14-1000.json), [15](../../benchmarks/results/query-infra-round5-type-rust1100-q15-1000.json), [20](../../benchmarks/results/query-infra-round5-type-rust1100-q20-1000.json), and [24](../../benchmarks/results/query-infra-round5-type-rust1100-q24-1000.json) batch questions
- [Initial main, 100/1,000/10,000 files, 100 batch questions](../../benchmarks/results/query-infra-round5-type-rust1100-q100.json)

## Mixed workload and #197

The new mixed case executes 48 questions in order against one snapshot: 16
type queries, 16 top-level reference queries, and 16 full root symbol-list
enumerations. Each symbol step calls `Snapshot::symbols()`, which rebuilds and
allocates the complete symbol vector, then checks for the expected record. It
is not a targeted symbol lookup; that enumeration cost can dominate and skew
the mixed result. The initial separately timed type call makes 17 type calls
total. The index initializes on the 15th type query in the batch and can
accelerate only its final type query, so this mixed case is not a long-batch
index benchmark.

| Policy | Files | Pairs | No index p50 → index p50 | No index p95 → index p95 | Paired median delta |
| --- | ---: | ---: | ---: | ---: | ---: |
| Restrictive | 1,000 | 8 | 28.657 → 22.208 ms | 52.481 → 55.412 ms | −3.932 ms |
| Restrictive | 10,000 | 8 | 236.153 → 246.622 ms | 510.327 → 729.409 ms | +16.630 ms |
| Permissive | 1,000 | 8 | 19.665 → 20.085 ms | 95.325 → 23.498 ms | +0.959 ms |
| Permissive | 10,000 | 8 | 3,723.444 → 3,540.871 ms | 4,704.659 → 6,019.628 ms | −2.566 ms |

The mixed results are inconsistent: 1,000-file restrictive improves by 3.9 ms,
while permissive adds 1.0 ms; 10,000-file restrictive adds 16.6 ms and
permissive is nearly flat. Every 95% bootstrap interval includes zero and the
individual paired deltas span both directions. p95 is highly dispersed with
only eight pairs. Repeated full symbol enumeration is a major part of this
workload, so it does not isolate the type-index interaction or stand in for a
targeted symbol lookup. This is not evidence for a general mixed-workload
speedup.
The 3.7-second permissive 10,000-file sample is itself an outlier-prone result
and should not be read as representative user latency.

Raw mixed results: [restrictive](../../benchmarks/results/query-infra-round5-mixed-rust1100-restrictive.json) and [permissive](../../benchmarks/results/query-infra-round5-mixed-rust1100-permissive.json).

The existing lazy indexes cover different work:

- #204 defers parsing names for modules a reference query does not need.
- #211 avoids the full declaration/use index for direct top-level symbol
  questions and for absent targets.
- #217 lazily sorts module positions for repeated text and digest lookup.
- #222 lazily sorts expression spans for repeated type queries.

| Change | Work avoided | Initialization and retained memory | Accumulated reading |
| --- | --- | --- | --- |
| #204 | Declaration-name lexing for modules not needed by a reference answer | Demand-lexed module token state lives in the per-call reference index; no snapshot-retained index | Ten-reference batches at 10,000 files improved by roughly 34 ms in round 1. This is a historical standalone workload. |
| #211 | Full declaration/use index construction for direct top-level or absent symbol questions | Targeted records and maps are request-local and rebuilt for each reference call | Large wins for 10-query symbol and missing-symbol batches in round 2; those percentages do not predict other query mixes. |
| #217 | Repeated linear module lookup for text and digest rendering | First text/digest use sorts one module-index vector, `O(M)` retained; measured about 80 KB at 10,000 modules on 64-bit systems | Dense reference batches at 10,000 files improved by about 51–52 ms in round 3; sparse/no-text paths do not initialize it. |
| #222 | Repeated full expression-span scans for type queries | Call 16 sorts one span vector, `O(E)` retained; measured initialization was 0.06/0.57/6.37 ms at 100/1,000/10,000 files | Long repeated type batches improve; batches landing on initialization can regress. Current evidence puts this fixture's approximate break-even near 25 total calls. |

The rounds use different baselines and workloads, so their speedups cannot be
added into an accumulated percentage. The 48-question mixed case runs on a
snapshot that already has #204, #211 and #217; its A/B comparison toggles only
#222. It therefore measures #222's marginal effect atop the other three, not
the combined benefit of all four. #204 and #211 keep reference-query
structures request-local; #217 and #222 are the only retained indexes here,
with total additional storage `O(M + E)` once both initialize. The measured
RSS is too coarse to give bytes retained by either index. Multiple snapshots
own separate initialized indexes; no index or result is shared across
snapshots or authorities.

The benchmark results still justify a #197 prototype, especially for repeated
reference questions: `Snapshot::references` constructs request-local maps and
scans recorded references on every call, while the existing indexes already
cover repeated module text/digest and type lookup. Evidence does not yet
justify a public batch API for every consumer. A prototype should accept a
known question set, aggregate required `Facts` before loading, keep one
immutable authority and provenance, preserve input order and per-question
results, and bound work and response size. Any batch state must die with that
request. This does not require a persistent cache.

`#199` is a prerequisite before exposing retained snapshots or grouped query
state to consumers that may pass a snapshot between requests: the snapshot
must be structurally tied to the authority that created it. `#198` is needed
for an asynchronous or externally cancellable batch whose permissions may
change while it is active. A synchronous internal batch that cannot outlive
its request does not need active-request revocation semantics, but that
contract would need to be explicit before a public API is approved.

### Initial capture and later main synchronization

The first samples were captured against
`1bb1b02b2f5b2baaa93a2c20716c925bec31cea1`. Main later advanced to
`769e2624239d90cac4cbc0ca03dd1a18e061b2f2` with README and interoperability
test changes, then to `2ca278318fa027caf4f0334ef758902ae39cc95e` with generic
inference and constructor work. Those changes do not alter AccessPolicy,
package loading, `ashe-query`, or the benchmark harness. The generic function
inference path used by the fixture did change, so the later section records a
fresh controlled comparison on `2ca2783`; the original captures remain
historical data for `1bb1b02`.

To rebuild the exact comparison shape on a compatible host, check out the
recorded main revision as the control, copy the same benchmark harness source
from the candidate into it, and restore the two production files to the parent
of the type-index change. Then build both with the same locked toolchain:

```sh
git worktree add --detach /private/tmp/ashe-round5-control 1bb1b02b2f5b2baaa93a2c20716c925bec31cea1
cp benchmarks/query-infra/src/main.rs /private/tmp/ashe-round5-control/benchmarks/query-infra/src/main.rs
git show 1c852f1^:crates/ashe-query/src/types.rs > /private/tmp/ashe-round5-control/crates/ashe-query/src/types.rs
git show 1c852f1^:crates/ashe-query/src/snapshot.rs > /private/tmp/ashe-round5-control/crates/ashe-query/src/snapshot.rs
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/private/tmp/ashe-round5-control-target cargo build --locked --release --manifest-path /private/tmp/ashe-round5-control/benchmarks/query-infra/Cargo.toml
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/private/tmp/ashe-round5-candidate-target cargo build --locked --release --manifest-path benchmarks/query-infra/Cargo.toml
```

Run `compare.py` from the candidate tree using those binary paths. The raw
families use seed `20261230`; these commands reproduce the parameter sets:

```sh
for q in 1 14 15 20 24; do
  RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
    --baseline /private/tmp/ashe-round5-control-target/release/ashe-query-infra-bench \
    --candidate /private/tmp/ashe-round5-candidate-target/release/ashe-query-infra-bench \
    --baseline-revision 1bb1b02-no-type-index --candidate-revision 1bb1b02b2f5b2baaa93a2c20716c925bec31cea1 \
    --sizes 1000 --mode restrictive --workload types --metric type-batch \
    --questions "$q" --pairs 10 --seed 20261230 \
    --output "/private/tmp/type-q${q}.json"
done
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
  --baseline /private/tmp/ashe-round5-control-target/release/ashe-query-infra-bench \
  --candidate /private/tmp/ashe-round5-candidate-target/release/ashe-query-infra-bench \
  --baseline-revision 1bb1b02-no-type-index --candidate-revision 1bb1b02b2f5b2baaa93a2c20716c925bec31cea1 \
  --sizes 100,1000,10000 --mode restrictive --workload types --metric type-batch \
  --questions 100 --pairs 10 --seed 20261230 --output /private/tmp/type-q100.json
for mode in permissive restrictive; do
  RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
    --baseline /private/tmp/ashe-round5-control-target/release/ashe-query-infra-bench \
    --candidate /private/tmp/ashe-round5-candidate-target/release/ashe-query-infra-bench \
    --baseline-revision 1bb1b02-no-type-index --candidate-revision 1bb1b02b2f5b2baaa93a2c20716c925bec31cea1 \
    --sizes 1000,10000 --mode "$mode" --workload mixed --metric type-batch \
    --questions 48 --pairs 8 --seed 20261230 \
    --output "/private/tmp/mixed-${mode}.json"
done
for mode in permissive restrictive; do
  ASHE_QUERY_BENCH_WARMUPS=0 ASHE_QUERY_BENCH_SAMPLES=1 \
  ASHE_QUERY_BENCH_FRESH_REQUESTS=0 ASHE_QUERY_BENCH_PHASE_SAMPLES=5 \
  ASHE_QUERY_BENCH_MODE="$mode" ASHE_QUERY_BENCH_WORKLOAD=types \
    /private/tmp/ashe-round5-candidate-target/release/ashe-query-infra-bench \
    > "/private/tmp/phase-${mode}.txt"
done
```

Phase commands run the 100/1,000/10,000-file fixture sizes. Timings will
differ by host; checked-in JSON and logs are the original samples, not
regenerated output.

Recorded hash anchors:

| Artifact | SHA-256 |
| --- | --- |
| comparison script used for raw captures | `3ac493c535384f9ca72e5c40457c762177df110c800a3ad1361c042e166c1759` |
| final `query-infra/compare.py` description | `5e5632862eede93273f033eeeca68feecacd128316beb5505ac053da5a9b7997` |
| `query-infra/src/main.rs` | `1b45356bfcaa71a71558bfa22c5c0fcbaeda7981d55f63495fe71188d0e8dbc7` |
| benchmark manifest | `40bdca3e30908e6af24500152892cf1f2c65881a67c77cc0145891ebe2bb5cfb` |
| no-index control binary | `5139dbbb55ddf1a900766e9527103d6f483a9fb6d0b4661e3db597049e15bb92` |
| indexed candidate binary | `6247ddb1ab6baa0a6d36cd35d339b8b4768e1d46d5a26a9cbff2e17fcc873b49` |

Each JSON also records toolchain, host, seed, source hashes, binary hashes and
raw samples. Phase logs are preserved verbatim because instrumented intervals
and outliers are part of the evidence.

The raw comparison JSONs were captured before the mixed symbol leg was
explicitly labelled as full enumeration. Their original source hash and raw
measurements are preserved; this report and the current harness description
clarify the semantics without changing the samples.

Raw-file SHA-256 values:

```text
query-infra-round5-mixed-rust1100-permissive.json  dabb1a4fb49c0befe3aebdd64a4bec02ad3e46429cc41e2dc74765fbcf25e7f0
query-infra-round5-mixed-rust1100-restrictive.json 6893947609b94cc99acd5e7f4a46a87b4ae28d8e382f8e086eb3f785a8a0c7fa
query-infra-round5-phase-rust1100-permissive.txt   0b81cc4fc968e9b7a8db4b1ee63bc73d0674eb090954c24aa1f4741c76aec6b3
query-infra-round5-phase-rust1100-restrictive.txt  fa694afd8d40c6978007280353ca3abdd2f8bfedb5872614f0d1176f182aafe0
query-infra-round5-type-rust1100-q1-1000.json     66a5259e631ac0ce5d162916d1d499b561e618768af341f73b5b785b370bc75a
query-infra-round5-type-rust1100-q14-1000.json    179d02f88701830ac3ea43f85ab296e2202725632d79ec23216ee2b6f4781381
query-infra-round5-type-rust1100-q15-1000.json    bd8790edfd96b844740010e2f74947b4d3f93d07998d88b3b1e6550ff74db54c
query-infra-round5-type-rust1100-q20-1000.json    0eced0f786d59946178dcbd441a6577944bbe066045a6b12516c231112111575
query-infra-round5-type-rust1100-q24-1000.json    48000e16ecedfc231946b96e70173f2cbd7b62d0384098839bb1e5b4ecafd14b
query-infra-round5-type-rust1100-q100.json        04cc31501abb9eb04861c282303a2f1375e034f5bcccc134518e18d5054ca541
query-infra-round5-threshold26-mixed-permissive.json  1c169dc8ec0f2fb6638afa84f0728eac6d2190e52146d020ceb5b88f95944f3c
query-infra-round5-threshold26-mixed-restrictive.json e5b68c30adcd3d56d89b1720e2b6d9d4e6f15f2d6a996644a64537c2e7deab5d
query-infra-round5-threshold26-q1-1000.json           dc4801c916e5c7f39e1b51f6465da97b29f564308078b898c602e4886648bb67
query-infra-round5-threshold26-q15-1000.json          a29e512a90781adc2f281c91261380b80e154ec4866c8cf0a6e3808759cd3c7c
query-infra-round5-threshold26-q20-1000.json          70bacf9ca7efa0e9f04cc1d3147a869919cc4170c659e8d5762c60f4fbc319a1
query-infra-round5-threshold26-q24-1000.json          a11bcd302f6a22a1ba2b3c86fa1e6f19b645fd0a75690ae1353746f214af9e53
query-infra-round5-threshold26-q100.json              88f33deede58362cc85fde0de0cd9f7ebfe63731d0a6785ad16533ee5fea0acf
query-infra-round5-main-2ca-type-q15-1000.json         14865c50dc5102c82ad2c060176392eb8ea5c66627bd616b41c782803888713c
query-infra-round5-main-2ca-type-q100.json             e64fe1fef1061c3b1c9725d433877f91eede22e0cda55ce3478862b267d9833f
query-infra-round5-main-2ca-mixed-permissive.json      66b0c7cccc44c699060880e7e13ec8f333850e6d1b5a498043c767e58aecae0f
query-infra-round5-main-2ca-mixed-restrictive.json     2cceb7cb9fa291893a6ce2dfb9d2ea84795f8927535cce73d4d557ad9f123f54
```

### Controlled refresh on current main `2ca2783`

To check the generic-function fixture against current main, the control was
built from `2ca278318fa027caf4f0334ef758902ae39cc95e`; only the `types.rs` and
`snapshot.rs` changes from `1c852f1` were restored to the parent revision to
remove the lazy type index. The candidate used current main plus this PR's
benchmark harness. Both variants therefore use the same updated generic
inference and all current query, package and loader code. Every run passed the
harness's exact result-count, reference-identity and symbol-enumeration
assertions.

| Workload | Policy | Files | Pairs | No index p50 → index p50 | No index p95 → index p95 | Paired median delta |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Types, 15 questions + first call | Restrictive | 1,000 | 10 | 0.847 → 1.264 ms | 0.923 → 2.004 ms | +0.423 ms |
| Types, 100 questions | Restrictive | 100 | 10 | 0.373 → 0.330 ms | 0.583 → 0.405 ms | −0.046 ms |
| Types, 100 questions | Restrictive | 1,000 | 10 | 5.644 → 1.970 ms | 27.593 → 2.216 ms | −4.127 ms |
| Types, 100 questions | Restrictive | 10,000 | 10 | 49.217 → 14.511 ms | 67.859 → 27.947 ms | −42.847 ms |
| Mixed, 48 questions | Permissive | 1,000 | 8 | 15.255 → 15.421 ms | 15.722 → 15.738 ms | +0.367 ms |
| Mixed, 48 questions | Permissive | 10,000 | 8 | 192.332 → 201.912 ms | 201.676 → 225.427 ms | +3.202 ms |
| Mixed, 48 questions | Restrictive | 1,000 | 8 | 15.789 → 15.782 ms | 28.718 → 16.130 ms | +0.341 ms |
| Mixed, 48 questions | Restrictive | 10,000 | 8 | 190.251 → 204.461 ms | 198.348 → 217.491 ms | +16.975 ms |

The refreshed homogeneous results preserve the large-batch type-index benefit
and the short-batch initialization cost. The current-main mixed comparisons
all have positive paired median deltas. The 8-pair bootstrap intervals include
zero in two of four rows; the permissive 1,000-file and restrictive
10,000-file intervals are positive. With only eight pairs, these intervals
are descriptive rather than confirmatory. Because this fixture repeats full
symbol-list enumeration, these mixed numbers remain an interaction probe, not
a targeted symbol lookup benchmark or general request latency claim.

Raw current-main samples: [q15](../../benchmarks/results/query-infra-round5-main-2ca-type-q15-1000.json),
[q100](../../benchmarks/results/query-infra-round5-main-2ca-type-q100.json),
[mixed permissive](../../benchmarks/results/query-infra-round5-main-2ca-mixed-permissive.json),
and [mixed restrictive](../../benchmarks/results/query-infra-round5-main-2ca-mixed-restrictive.json).

The current-main comparison uses the same build steps as the initial capture.
The control worktree was pinned to `2ca278318fa027caf4f0334ef758902ae39cc95e`;
the candidate is PR HEAD `0140eb9845e68c1cbc86c11911d88a85cdf517ec`, whose
merge parent is that main SHA. Use seed `20270101`. Parameters were: q15 / 1,000 files
/ restrictive / 10 pairs; q100 / 100, 1,000, 10,000 files / restrictive /
10 pairs; and mixed q48 / 1,000, 10,000 files / both policies / 8 pairs.

The control build starts from the current main SHA, copies the candidate's
`query-infra/src/main.rs`, and restores only the two type-index files from
`1c852f1^`, as in the first capture. Both binaries use the same locked Rust
toolchain. The JSON files retain command parameters, host, binary hashes,
source hashes and all paired raw samples.

Commands used to create this refresh:

```sh
git worktree add --detach /private/tmp/ashe-perf5-no-index 2ca278318fa027caf4f0334ef758902ae39cc95e
cp benchmarks/query-infra/src/main.rs /private/tmp/ashe-perf5-no-index/benchmarks/query-infra/src/main.rs
git show 1c852f1^:crates/ashe-query/src/types.rs > /private/tmp/ashe-perf5-no-index/crates/ashe-query/src/types.rs
git show 1c852f1^:crates/ashe-query/src/snapshot.rs > /private/tmp/ashe-perf5-no-index/crates/ashe-query/src/snapshot.rs
PATH=/opt/homebrew/opt/llvm@22/bin:$PATH RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/private/tmp/ashe-perf5-main-no-index cargo build --locked --release --manifest-path /private/tmp/ashe-perf5-no-index/benchmarks/query-infra/Cargo.toml
PATH=/opt/homebrew/opt/llvm@22/bin:$PATH RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/private/tmp/ashe-perf5-main-indexed cargo build --locked --release --manifest-path benchmarks/query-infra/Cargo.toml
base=/private/tmp/ashe-perf5-main-no-index/release/ashe-query-infra-bench
candidate=/private/tmp/ashe-perf5-main-indexed/release/ashe-query-infra-bench
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py --baseline "$base" --candidate "$candidate" --baseline-revision 2ca2783-no-type-index --candidate-revision 0140eb9845e68c1cbc86c11911d88a85cdf517ec --sizes 1000 --mode restrictive --workload types --metric type-batch --questions 15 --pairs 10 --seed 20270101 --output benchmarks/results/query-infra-round5-main-2ca-type-q15-1000.json
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py --baseline "$base" --candidate "$candidate" --baseline-revision 2ca2783-no-type-index --candidate-revision 0140eb9845e68c1cbc86c11911d88a85cdf517ec --sizes 100,1000,10000 --mode restrictive --workload types --metric type-batch --questions 100 --pairs 10 --seed 20270101 --output benchmarks/results/query-infra-round5-main-2ca-type-q100.json
for mode in permissive restrictive; do RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py --baseline "$base" --candidate "$candidate" --baseline-revision 2ca2783-no-type-index --candidate-revision 0140eb9845e68c1cbc86c11911d88a85cdf517ec --sizes 1000,10000 --mode "$mode" --workload mixed --metric type-batch --questions 48 --pairs 8 --seed 20270101 --output "benchmarks/results/query-infra-round5-main-2ca-mixed-${mode}.json"; done
```

Current-main raw SHA-256 values:

```text
query-infra-round5-main-2ca-type-q15-1000.json     14865c50dc5102c82ad2c060176392eb8ea5c66627bd616b41c782803888713c
query-infra-round5-main-2ca-type-q100.json         e64fe1fef1061c3b1c9725d433877f91eede22e0cda55ce3478862b267d9833f
query-infra-round5-main-2ca-mixed-permissive.json  66b0c7cccc44c699060880e7e13ec8f333850e6d1b5a498043c767e58aecae0f
query-infra-round5-main-2ca-mixed-restrictive.json 2cceb7cb9fa291893a6ce2dfb9d2ea84795f8927535cce73d4d557ad9f123f54
```

## Historical load-phase probe from `1bb1b02`

Each row is a five-sample p50 from a separate phase probe. The phases rerun
some work and are not additive. The restrictive and permissive commands ran
sequentially on one macOS host, so their values are not a paired estimate of
policy overhead. The 10,000-file runs had large host variation. In both modes,
the loader boundary combines discovery, metadata, content reads, lexing, and
parsing; those subphases are not individually timed.

| Files | Mode | Graph | Combined loader | Loaded-project clone | Module resolver | Semantic recording | Snapshot end-to-end | Snapshot drop* |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | Restrictive | 0.381 | 197.351 | 0.194 | 5.406 | 245.262 | 254.813 | 0.238 |
| 1,000 | Restrictive | 0.459 | 1,133.138 | 3.131 | 150.440 | 472.140 | 1,647.000 | 3.203 |
| 10,000 | Restrictive | 2.020 | 2,919.984 | 29.012 | 203.216 | 931.641 | 2,775.098 | 149.480 |
| 100 | Permissive | 0.218 | 4.294 | 0.174 | 0.904 | 3.341 | 11.993 | 0.215 |
| 1,000 | Permissive | 0.305 | 41.392 | 1.922 | 9.500 | 32.876 | 92.776 | 7.181 |
| 10,000 | Permissive | 1.077 | 2,059.484 | 129.936 | 534.348 | 1,832.965 | 4,798.227 | 15.930 |

All values are milliseconds and are five-sample medians, except `Snapshot
drop*`, which is one timed drop per fixture size. The phases rerun work and
are not additive. This profile is not a stable baseline: at 10,000 files the
five loader samples range from 1.41 to 24.18 seconds in restrictive mode, and
semantic samples range from 0.55 to 8.03 seconds. A prior collection with the
same workload and toolchain had much lower medians. These observations show
host interference and do not support a policy comparison or a reliable
ranking of construction costs. They do not identify whether filesystem calls,
file contents, lexing, or parsing dominate inside the loader. No loader
production change is justified by this profile alone.

Raw logs:

- [Main at `1bb1b02`, restrictive](../../benchmarks/results/query-infra-round5-phase-rust1100-restrictive.txt)
- [Main at `1bb1b02`, permissive](../../benchmarks/results/query-infra-round5-phase-rust1100-permissive.txt)

## Memory and filesystem instrumentation

The query comparison's `wait4` value is per-child process peak RSS. It
includes fixture creation, loading, analysis, and query work; it is not the
snapshot's retained heap. The phase harness separately reports payload byte
counts and clone time, not Rust allocation counts. No logical loader calls are
reported as syscalls.

The host is macOS ARM64. `strace`, Linux `perf`, and `/usr/bin/time` are not
available here. Docker Desktop's Fedora 44 container failed to start because
its containerd metadata database was read-only; the failed environment was
not retried. Hosted Fedora 44 and Ubuntu jobs do not collect profiling
counters. Exact allocation counts, retained heap, and filesystem syscall
counts remain unmeasured. The existing `wait4` RSS is process peak, not
snapshot memory. No claims are made for unavailable metrics.

## Reference techniques and boundaries

The earlier source-backed reviews remain the relevant research for this
question: [round 1](QUERY_PERFORMANCE_ROUND_1.md), [round 2](QUERY_PERFORMANCE_ROUND_2.md),
and [round 4](QUERY_PERFORMANCE_ROUND_4.md). The transferable idea from
rust-analyzer and gopls is demand-driven derived state scoped to a coherent
snapshot. Ashe uses only local `OnceLock` indexes and does not adopt a query
engine, persistent memoization, or an incremental VFS. Their invalidation and
snapshot schemes are not access-control grants. The current measurements
support a future bounded request-local batch, not reuse across authorities.

No additional compiler or query architecture was copied in this round. The
open question is the request-size distribution needed to tune the type-index
threshold, not the choice of a new data structure.

## Backlog

1. Capture real CLI/AI-Native query traces before changing the type-index
   threshold; preserve single-query latency and include short mixed batches.
2. Prototype a request-local grouped reference path and compare it with
   repeated `Snapshot::references` calls; keep it behind an explicit future
   approval for public API work and resolve #199 before allowing snapshots to
   cross request boundaries.
3. Run the phase harness on a working Fedora 44 host with `/usr/bin/time`,
   `strace`, and `perf` where available. Separate logical operations from
   actual syscalls and keep fixture generation outside measured intervals.
4. Add benchmark-only allocation accounting or an external allocator profiler
   when a supported Linux host is available; distinguish bytes allocated from
   retained bytes and RSS.
5. Expand beyond the current three-package narrow chain and small generated
   sources before making broad scalability claims. Include wide/deep graphs,
   larger files, more declarations, and real Ashe modules.

No production optimization was made in this round: the type index wins for
long homogeneous batches, but the threshold's tradeoff is workload-dependent;
mixed results do not show a stable broad gain, and loader internal subphases
remain unobserved. The change adds reproducible mixed-workload checks and
records the evidence needed to decide those questions without changing
semantics, authority, ownership, provenance, or public APIs.
