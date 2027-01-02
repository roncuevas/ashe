# Optimization round 9: loader ownership transfer

## Change

`load_sources` no longer deep-clones `PackageGraph::direct_dependencies` before
returning a `LoadedProject`. The graph is no longer needed at that point, so
the loader moves its map. When bundled `Std` modules are requested, the same
map is still extended, sorted and deduplicated before it is stored.

Before the change, preparing the returned map added `O(P + E)` clone work and
temporary storage, where `P` is package count and `E` is the number of direct
dependency names. After the change, transferring the map is `O(1)`; the final
map and the graph-resolution work still require `O(P + E)` storage and work.
This removes a duplicate representation without changing graph contents,
ordering, authorization checks, or public APIs.

## Allocation and RSS evidence

The baseline is `main@573c61f4fbfa313a37661f3f66df8ab82e0a84a0`; the candidate
is `c847a683d2aba0f034ebf4bdc37f48f5db0f767b`. Both trees were clean when the
reports were produced. Host: macOS 27.3.1 ARM64, Python 3.14.7,
rustc 1.100.1 (`20ddd0171`), Cargo 1.100.1 (`3acc79c0c`). Fixtures were written
before measurement. Standard imports add the bundled `Std.Math` source.

The counting allocator is installed only in the benchmark's child executable.
It counts allocation calls, cumulatively requested bytes including `realloc`
requests, time around `load_project_sources`, and process maximum RSS. Allocated
bytes are not live memory, and RSS is not retained snapshot memory. The load
timer includes allocator-counter overhead. No production instrumentation or
filesystem syscall tracing was added.

| Fixture | Allocations, baseline → candidate | Requested bytes, baseline → candidate | RSS p50, baseline → candidate | Paired load median, 95% bootstrap CI |
| --- | ---: | ---: | ---: | ---: |
| 10 direct dependencies (11 packages), no `Std` | 690 → 667 | 75,114 → 74,246 | 2.00 → 2.00 MiB | −0.02 ms [−0.37, 0.15] |
| 100 direct dependencies (101 packages), no `Std` | 6,426 → 6,208 | 752,568 → 740,192 | 2.50 → 2.50 MiB | −1.25 ms [−2.83, −0.06] |
| 1,000 direct dependencies (1,001 packages), no `Std` | 63,561 → 61,404 | 7,227,102 → 7,104,886 | 5.34 → 5.16 MiB | −1.89 ms [−3.69, 1.77] |
| 10,000 direct dependencies (10,001 packages), no `Std` | 652,763 → 631,213 | 80,997,900 → 79,757,364 | 33.58 → 32.30 MiB | −1.36 ms [−121.74, 76.82] |
| 10 direct dependencies (11 packages), `Std.Math` | 783 → 759 | 94,724 → 93,376 | 2.02 → 2.02 MiB | +0.01 ms [−0.05, 0.04] |
| 1,000 direct dependencies (1,001 packages), `Std.Math` | 65,635 → 63,477 | 7,416,570 → 7,246,354 | 5.44 → 5.27 MiB | −0.81 ms [−2.94, 1.80] |

The allocation count and requested-byte reductions are deterministic for each
fixture: about 3.3–3.4% fewer allocation calls and 0.9–2.3% fewer requested
bytes. At 10,000 packages, process maximum RSS is lower by a median 1,296 KiB;
the paired 95% bootstrap interval is [−1,344, −1,104] KiB. At 1,000 packages,
the corresponding reduction is 176 KiB [−192, −160]. The small fixtures show
no stable RSS difference.

Latency is not claimed as a benefit. Paired confidence intervals include zero
for the 1,000-package, 10,000-package, and `Std.Math` cases. The uninstrumented
CLI A/B trial also had high dispersion. Although the code removes work and the
memory signals are consistent, this host does not establish a general latency
improvement or guarantee.

Raw reports preserve all samples, exact-output checks, pair order, toolchain,
fixture hashes, binary hashes, source hashes, and parameters:

- [`round9-loader-allocations-small-medium-rust11001.json`](../../benchmarks/results/round9-loader-allocations-small-medium-rust11001.json), SHA-256 `fa30411eb2a61a035c4db860325d64fdb3619e3baf891dca977c0572a85c68e7`.
- [`round9-loader-allocations-10000-rust11001.json`](../../benchmarks/results/round9-loader-allocations-10000-rust11001.json), SHA-256 `c3c818280b0237f8d7bea24b3e2616328216d08079cf30e1b967e3b6a9b48c76`.
- [`round9-loader-allocations-std-rust11001.json`](../../benchmarks/results/round9-loader-allocations-std-rust11001.json), SHA-256 `587d02ae9a152e3d3a732e34a629a80f65f017627c5f0c876eba9488c8317e75`.

The p95 values in these reports describe the recorded samples only. The 10,000
package report has 21 pairs; it is not enough to establish a tail-latency
budget.

## Equivalence and validation

The move preserves the existing map value and does not change policy or
provenance. Loader tests passed (32 tests), and the CLI package-project suite
passed (8 tests), including compilation of bundled standard-module imports.
The benchmark validates the root name, module count, successful exit and empty
stderr for every sample. The workspace suite and hosted Ubuntu/Fedora gates for
the final PR head are recorded in the PR checks.

## Findings not changed

- `LoadedProject::resolve` and `resolve_recording` clone all modules to retain
  unresolved source data for `LoadError::Resolve`, even when resolution
  succeeds. This may be a larger allocation opportunity, but `LoadError` is a
  public contract and the resolver consumes its inputs. Changing the ownership
  path needs a separate API/diagnostic design; it is not folded into this
  optimization.
- Source paths and modules are sorted at separate points to preserve stable
  module and diagnostic ordering. This audit did not find evidence that those
  sorts can be removed without changing observable behavior.
- A cycle-membership index was already measured and rejected in round 8 due to
  added memory and inconclusive latency; it was not repeated here.
- No cache, interning, persistent state, new dependency, query API, or protocol
  adapter was added. #197 remains research; #102 remains open; AI-8 remains
  blocked; exposure to untrusted clients remains NO-GO.
- #237 remains a separate HTTP issue; this round did not modify HTTP code.

## Backlog

| Opportunity | Impact | Cost and risk | Dependency |
| --- | --- | --- | --- |
| Revisit diagnostic-source cloning with an explicit ownership/error contract | Potentially high memory reduction on large projects | High; public `LoadError` shape and cross-crate resolver behavior | Separate design approval |
| Profile multi-root, shared-transitive and larger-source loader fixtures on Linux as well as macOS | Better evidence for filesystem and graph costs | Low to medium; benchmark coverage only | Fedora benchmark execution |
| Evaluate query batches under one immutable request authority | Potentially avoids repeated query setup | Medium; request lifecycle and snapshot provenance | #197 research, with #198/#199 contracts |
| Add filesystem syscall tracing to the loader harness | Separates logical calls from kernel I/O | Low on Linux, unavailable in this macOS run | Linux host/tooling |
