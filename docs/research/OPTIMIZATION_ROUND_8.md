# Infrastructure optimization: round 8

## Scope and baseline

The candidate starts at clean `main@64213d19bb282b90f2afc6e0da0e10e57314f8fe`
(the merge of #240). This pass measures package dependency graph construction
with wide and deep local graphs, then changes only the internal edge collector
in `ashe-package`. The policy, package identity, public `PackageGraph` shape,
loader, query layer, and compiler are unchanged.

Measurements ran on macOS 27.3.1 ARM64 with Rust/Cargo 1.100.1. The harness
builds both variants from the same base commit and runs seven randomized
baseline/candidate process pairs per workload, one warmup and five timed graph
resolutions per process. Fixture creation is outside the timer. A process
resolves a graph from the filesystem, fingerprints the package manifests,
edges, direct dependencies, and lock contents, then measures graph destruction
separately. Filesystem caches are warm after the process warmup; these are not
cold-disk measurements. Each table p95 uses 35 timed resolutions and is
descriptive. Paired intervals use seven process-level medians and are not
service guarantees.

Raw results, commands' parameters, source and fixture hashes, binary hashes,
toolchain, host, pair order, RSS samples, and output fingerprints are retained:

- [Wide graph results](../../benchmarks/results/round8-package-edges-wide-rust11001.json), SHA-256 `20e58615898a2b81ff8f27c05c443cfa91b6bd17e7c145c44bcbdd7ac6ba4f81`.
- [Deep graph results](../../benchmarks/results/round8-package-edges-deep-rust11001.json), SHA-256 `04697568784730b320046aa6df86d189fd799050482d065fdc0a9037c3e4cf63`.
- [Rejected active-cycle-index experiment](../../benchmarks/results/round8-cycle-index-rejected-rust11001.json), SHA-256 `d2be41db7e5ac7db3901c5e0a71508203c25c031d3ee524c3a55f6769d2d22ca`.

Both variants produced the fixture's independently computed expected
fingerprint. The benchmark pairing code now keys deltas by round ID. A review
of the round 7 raw data confirmed that its previous per-variant filtered lists
also preserved round order; this makes the invariant explicit and tested, but
does not invalidate round 7 measurements.

The `graph-sizes` value counts dependency packages; the fixture also contains
one root package.

## Edge collector

`Resolver` previously inserted every `DependencyEdge` into a `BTreeSet`, then
collected the sorted set into the public vector. It now appends edges to a
`Vec`, sorts once with the same derived ordering, and deduplicates before
building the lockfile. The complexity remains `O(E log E)` for sorting (plus
linear append and dedup); this does not change the asymptotic bound. The
candidate avoids tree-node allocations and keeps temporary edges contiguous.
The final edge order and duplicate handling remain the same. Manifest parsing
already rejects duplicate dependency names before graph construction.

### Wide graphs

| Packages | Baseline p50 / p95 | Candidate p50 / p95 | Median paired delta (95% bootstrap interval) | Peak RSS median, baseline → candidate |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 5.60 / 11.11 ms | 5.76 / 11.09 ms | +0.23 ms [−1.06, +1.01] | 2.28 → 2.25 MiB |
| 500 | 34.80 / 100.75 ms | 37.94 / 84.06 ms | +1.59 ms [−1.02, +6.64] | 3.14 → 3.03 MiB |
| 1,000 | 73.44 / 172.03 ms | 79.06 / 237.01 ms | +4.39 ms [−5.79, +25.41] | 3.92 → 3.70 MiB |
| 2,000 | 111.80 / 241.01 ms | 108.65 / 208.00 ms | −4.28 ms [−17.41, +1.23] | 5.44 → 5.17 MiB |
| 5,000 | 340.88 / 795.82 ms | 310.94 / 645.87 ms | −19.03 ms [−138.13, +17.09] | 9.78 → 9.55 MiB |

Latency intervals include zero at every size, so this pass makes no latency
improvement claim. RSS medians were lower at every size. Paired bootstrap
intervals for maximum RSS excluded zero at 500 packages (median −80 KiB,
interval −160 to −32 KiB) and 1,000 packages (median −224 KiB, interval −304
to −96 KiB). At 2,000 and 5,000 packages the paired intervals crossed zero.
The measured reduction is host- and workload-specific. Exact allocation count
and bytes allocated were not available on this macOS host.

### Deep graphs

| Packages | Baseline p50 / p95 | Candidate p50 / p95 | Median paired delta (95% bootstrap interval) | Peak RSS median, baseline → candidate |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 7.15 / 14.24 ms | 7.25 / 14.26 ms | −0.66 ms [−2.11, +0.53] | 2.39 → 2.34 MiB |
| 1,000 | 109.56 / 247.96 ms | 102.45 / 271.35 ms | +9.21 ms [−82.29, +44.86] | 5.29 → 5.36 MiB |
| 2,000 | 275.52 / 422.67 ms | 266.81 / 383.52 ms | −13.87 ms [−82.96, +38.42] | 8.64 → 8.24 MiB |

Deep-graph latency is noisy and inconclusive. The edge vector is retained for
the narrower peak-RSS evidence on wide graphs; no end-to-end speedup is
claimed. Teardown p50 remained within the run-to-run noise at all measured
sizes. The graph probe measures its resolver and drop separately, but the RSS
value is process maximum and cannot isolate retained versus transient bytes.

## Rejected cycle-index hypothesis

`Resolver::visit` still uses `stack.contains` to check whether a package is
active. A temporary `HashSet` after depth 16 changed the cycle-membership cost
from linear in active depth to expected constant time after promotion, but it
also retained another package-name set. Under Rust 1.100.1, the 1,000- and
2,000-package deep fixtures had large run-to-run dispersion; paired latency
intervals crossed zero and peak RSS increased by about 224–384 KiB. The
end-to-end evidence did not justify the extra state, so this implementation
was discarded. The raw exploratory samples remain linked above. Cycle
diagnostics are covered by a regression test at depth 20.

## Other measurements and boundaries

The host provides `/usr/bin/time` through the benchmark's isolated child
measurement wrapper; it does not provide Linux `strace`, `perf`, Heaptrack, or
Valgrind. The harness records process maximum RSS, not allocator calls,
filesystem syscalls, or per-phase resident memory. No production
instrumentation was added. Canonicalization, manifest reads, parse work, and
package traversal remain inside the timed graph resolution; fixture creation
and graph destruction are separate. The benchmark does not isolate each of
those internal phases, and it does not compare cold filesystem cache behavior.

The implementation uses standard-library `Vec::sort_unstable` and
`Vec::dedup`; no upstream code, dependencies, caches, or APIs were added. This
is a local representation change, not an adoption of Cargo or rust-analyzer's
incremental architecture. Query snapshot cloning and repeated package reads
were left unchanged because their contracts and authorization implications
need separate measurements.

## Reproduction

Create a clean detached baseline at the recorded main commit. From the
candidate checkout, run:

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/package-probes/run.py \
  --baseline /path/to/clean-main-64213d1 \
  --candidate "$PWD" \
  --manifest-sizes 10 \
  --graph-sizes 100,500,1000,2000,5000 \
  --graph-shapes wide \
  --pairs 15 --warmups 1 --samples 5 --seed 20270113 \
  --output benchmarks/results/round8-package-edges-wide-rust11001.json

RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/package-probes/run.py \
  --baseline /path/to/clean-main-64213d1 \
  --candidate "$PWD" \
  --manifest-sizes 10 \
  --graph-sizes 100,1000,2000 \
  --graph-shapes deep \
  --pairs 7 --warmups 1 --samples 5 --seed 20270113 \
  --output benchmarks/results/round8-package-edges-deep-rust11001.json
```

The checked-in confirmation run used 15 pairs for wide graphs and 7 pairs for
deep graphs. Both process variants were built with Rust/Cargo 1.100.1 from the
same base. Candidate binary SHA-256 is recorded in each raw JSON artifact.

## Validation and scope

Package tests cover sorted edge order and unchanged deep-cycle diagnostics.
The full workspace, platform validation, fuzzing, and PR review results are
recorded in the PR once they finish. No authorization checks, `AccessPolicy`,
source provenance, or request/snapshot lifetimes changed. #102 remains open,
AI-8 remains blocked, and non-trusted-client exposure remains NO-GO.
