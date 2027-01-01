# Query infrastructure performance: round 7

## Scope and baseline

This round starts from `main@e78806df781c0cb6e95b34b96cfea7041d5812aa`,
which already contains #236. It targets two package-layer costs identified by
inspection: repeated linear duplicate-name checks while parsing a manifest,
and a full clone of a package's dependency vector before graph traversal.
There are no public API, language, query-authority, or snapshot changes.
PR #236 had already merged at `8a7d0c40494d32cf7539a332965380f9c7387368`;
its post-merge Ubuntu, Fedora 44, and four-target fuzz run succeeded
(`53170349119` and `53170349138`).

The baseline is a clean detached worktree at that exact main commit. The
candidate was built from the same commit with only this round's diff. Rust and
Cargo are 1.100.1. The host is macOS 27.3.1 ARM64. The raw, interleaved report
is [`round7-package-probes-final.json`](../../benchmarks/results/round7-package-probes-final.json),
SHA-256 `aad0393eac765c9e29f7417fa112ffd78e19bc1ff9cb3f1cf965d05abfeac272`.
Every manifest and graph fixture produced byte-identical rendered output and
the same baseline/candidate fingerprint. The harness retains the exact-output
SHA-256, raw samples, pair order, fingerprints, peak RSS samples, tool
versions, fixture hashes, and working-tree metadata.

The harness creates fixtures outside measurement. Each probe process performs
two warmups and five timed operations. Seven paired rounds randomize whether
baseline or candidate runs first. Manifest parsing measures an already-read
string; graph resolution measures repeated filesystem-backed resolution after
fixture creation. Filesystem caches are warm, so these are not cold-disk
measurements. p95 and bootstrap intervals are descriptive for seven paired
processes, not general service guarantees.

| Workload | Baseline p50 / p95 | Candidate p50 / p95 | Median paired delta and 95% bootstrap interval | Peak RSS median, baseline → candidate |
| --- | ---: | ---: | ---: | ---: |
| Parse manifest, 100 dependencies | 0.040 / 0.048 ms | 0.033 / 0.036 ms | −0.007 ms [−0.007, −0.006] | 1.80 → 1.81 MiB |
| Parse manifest, 1,000 dependencies | 1.272 / 1.284 ms | 0.304 / 0.333 ms | −0.965 ms [−0.980, −0.935] | 2.14 → 2.17 MiB |
| Parse manifest, 5,000 dependencies | 23.875 / 24.884 ms | 1.523 / 1.532 ms | −22.348 ms [−22.368, −22.344] | 3.09 → 3.17 MiB |
| Resolve graph, 100 packages | 4.238 / 4.337 ms | 4.226 / 4.256 ms | −0.012 ms [−0.021, −0.006] | 2.28 → 2.23 MiB |
| Resolve graph, 500 packages | 21.327 / 23.684 ms | 21.134 / 23.368 ms | −0.174 ms [−0.439, +1.149] | 2.83 → 2.84 MiB |
| Resolve graph, 1,000 packages | 43.928 / 47.160 ms | 42.989 / 48.577 ms | −0.743 ms [−1.143, −0.693] | 3.42 → 3.41 MiB |

The data support a stable parser improvement at 1,000 and 5,000 dependencies.
The 100-dependency improvement is only 0.007 ms. Graph timing shows at most a
small improvement (under 3%) at 1,000 packages on this host; the 500-package
paired interval crosses zero. The latest 5,000-dependency parse peak is 0.08 MiB higher,
and 100 and 1,000 dependencies are each about 0.03 MiB higher. An earlier
unreserved-table experiment raised the 5,000-dependency RSS median by over
1 MiB; reserving once from the remaining dependency tokens removed most of
that transient growth. No general memory reduction is claimed. The index is
temporary and is released when parsing returns. `getrusage` reports process
high-water RSS including the harness and allocator; it does not report live
allocations or retained heap bytes.

## Changes

Duplicate checking remains a direct linear scan through 32 dependencies. Once
the next dependency is parsed, the parser creates a request-local `HashSet`
of randomized 64-bit name hashes, reserving for the remaining dependency
tokens. A repeated hash triggers an exact comparison against parsed names, so
distinct names with a hash collision are accepted and exact duplicates keep
the original diagnostic span and wording. The normal expected complexity
changes from O(n²) name comparisons to O(n) hashing and expected O(1) table
operations; pathological hash collisions can still require O(n²) exact
comparisons. Temporary space is O(n) hashes only after the threshold. Small
manifests keep the prior allocation-free path.

The resolver now moves the parsed dependency vector out of the package record
while visiting children and restores it before successful return. This
removes the prior O(d) deep clone of dependency names and paths, while
preserving the vector and its order in the returned `ResolvedPackage`. Graph
traversal remains O(V + E) apart from the existing ordered collections and
filesystem work. Benchmarks did not isolate a stable graph latency benefit,
so this change is justified by eliminating an unnecessary O(d) copy, not by a
claimed end-to-end speedup.

Regression tests exercise duplicate diagnostics immediately below, at, and
above the 32-entry transition, verify a forced hash collision against exact
names, and assert that dependency metadata remains present in the returned
graph. The benchmark fingerprints manifests, spans, packages, edges, direct
dependencies, and lockfile contents for every sample.

## Reproduction

From the candidate checkout, with a clean baseline worktree at the recorded
main commit:

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/package-probes/run.py \
  --baseline /path/to/clean-main-e78806d \
  --candidate "$PWD" \
  --manifest-sizes 100,1000,5000 \
  --graph-sizes 100,500,1000 \
  --pairs 7 --warmups 2 --samples 5 --seed 20270113 \
  --output benchmarks/results/round7-package-probes-final.json
```

The macOS probe uses an isolated Python wrapper and `getrusage(RUSAGE_CHILDREN)`
for child peak RSS because `/usr/bin/time -l` could not read `kern.clockrate`
in the sandbox. The Fedora path uses `/usr/bin/time -v`. No allocator counts
or exact bytes allocated were collected.

## Validation note

The documented `cargo clippy --workspace --all-targets --locked -- -D
warnings` gate passes. `--all-features` fails with the same 20 HTTP test-module
diagnostics on clean `main@e78806d` and this candidate; issue [#237](https://github.com/roncuevas/Ashe/issues/237)
records the unchanged failure on pre-#236 main and the #236 head as well. This
round does not modify the HTTP code.

## Other investigations

No query, CLI serialization, semantic analysis, or filesystem authorization
path was changed. A broad query redesign, cross-request cache, and API for
grouped queries remain out of scope. Rust and Go source-position/index
techniques documented in round 6 remain the relevant precedent; this round
uses only the standard library's randomized hash builder and adds no upstream
code or dependencies. Graph-size timing was too noisy to justify parallelism
or a specialized graph representation.

Earlier source-backed comparisons in [round 1](QUERY_PERFORMANCE_ROUND_1.md)
and [round 4](QUERY_PERFORMANCE_ROUND_4.md) covered Cargo, rust-analyzer,
SwiftPM, SourceKit-LSP, Go/gopls, Zig, Nim, Mojo, Goose, Blood, and Rattle.
For this workload, the only concrete transfer is to keep ordered manifest
data as the source of truth and add a temporary membership index for large
inputs. No incremental query engine, persistent fingerprint cache, or graph
representation from those projects fits this measured duplicate-name path.
