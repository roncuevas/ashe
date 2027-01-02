# Infrastructure optimization: round 11

## Scope and baseline

The baseline is integrated `main@156266f3717d6c61cfc6bca944e2be4357419ad6`,
the merge of #256. The candidate is `a8491af6295b86e886820df8c8dab0535873252d`.
The only production change consumes the already-loaded project while listing
package symbols. The benchmark harness adds that end-to-end operation and
records the loader source hash. It adds no production instrumentation or
dependency.

The controlled comparison ran on macOS 27.3.1 ARM64, Python 3.14.7,
Rust/Cargo 1.100.1, with 21 randomized pairs, two warmups, four declarations
per file, and 10, 100, 1,000 and 10,000 files. Fixture creation was outside
measurement. Every sample ran in an isolated process and checked the full
result fingerprint, expected item count, successful exit, and empty stderr.
The package-symbol operation's timer and allocation counter cover loading,
resolution, analysis and result construction. RSS is child-process peak,
including process startup and loading; it is not retained snapshot memory.

## Measured change: consume the loaded project

`package_symbols` previously cloned the complete `LoadedProject` before
calling its consuming `resolve` method. It now resolves the original value.
This removes one deep copy of modules, ASTs, source text and names from this
path. It does not remove the separate diagnostic-source copy inside
`LoadedProject::resolve`, which is required by the current error payload.

For `S` source bytes and `A` AST/name storage, the removed work and temporary
storage are `O(S + A)` per listing. Resolution and its existing diagnostic
copy retain their previous costs; asymptotic total resolution complexity is
unchanged. The number of avoided allocations and bytes grows linearly with the
fixture.

| Files | Allocation calls, before → after | Cumulative requested bytes | Process RSS p50 | Latency p50 |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 2,596 → 2,372 (−8.6%) | 414,147 → 383,365 (−7.4%) | 3.23 → 3.16 MiB | 0.721 → 0.844 ms |
| 100 | 25,748 → 23,544 (−8.6%) | 3,885,494 → 3,582,642 (−7.8%) | 5.89 → 5.53 MiB | 5.069 → 4.977 ms |
| 1,000 | 264,069 → 242,065 (−8.3%) | 39,082,965 → 36,059,413 (−7.7%) | 30.02 → 26.81 MiB | 48.83 → 47.40 ms |
| 10,000 | 2,707,525 → 2,487,521 (−8.1%) | 425,754,884 → 395,524,332 (−7.1%) | 262.64 → 230.03 MiB | 595.18 → 533.69 ms |

Allocation and requested-byte reductions are deterministic for these exact
fixtures. The paired 95% bootstrap intervals for RSS deltas exclude zero at
all sizes. Latency is not claimed as an improvement: the paired median
intervals include zero at every size. At 10,000 files the p95 was 1.31 s
before and 1.23 s after, but this small sample does not establish a tail-latency
benefit. These process measurements do not establish live, retained or
per-phase memory.

## Updated baseline and phase profile

The CLI `check` baseline uses real repository examples `core.ashe`,
`collections.ashe` and `errors.ashe`, 30 runs per fixture, at the baseline
commit and the same Rust toolchain. CLI wall p50 was 7.86, 10.30 and 9.53 ms;
process RSS p50 was 6.17, 5.93 and 6.03 MiB. Internal stage timers on those
small files put semantic analysis between 0.23 and 0.35 ms, LLVM text emission
between 0.23 and 0.32 ms, and source reading between 0.18 and 0.25 ms. The CLI
wall time includes startup and exceeds the sum of these stage timers. The
profile used Apple Clang 21.0.0 metadata, but `check` does not invoke Clang;
this is not evidence for emitted-program build time.

The scaling profile also includes synthetic assignments and generic-call
fixtures at 16, 64, 256 and 1,024 calls. At 1,024 unique generic calls, p50
stage times were 41.8 ms semantic, 22.1 ms IR lowering, 43.0 ms LLVM emission,
7.0 ms lexing and 4.0 ms parsing. With one repeatedly reused generic
instantiation, the corresponding semantic/lowering/emission medians were
19.1/3.8/14.1 ms. This points to specialization and downstream work as current
large-fixture costs; the profile does not prove a particular algorithmic
defect. Fixture and binary hashes, raw samples and stage records are retained.

Package graph baselines cover deep and wide graphs of 100, 500 and 1,000
packages, plus manifest parsing at 100, 1,000 and 5,000 dependencies. They
measure graph construction and destruction separately, but filesystem,
canonicalization and parsing subphases remain combined. Warm-cache timings
are noisy; they are exploratory and do not set latency budgets.

## Hypotheses tested and rejected

### Active-cycle membership map

The resolver's cycle check scans the active stack before its existing package
map lookup. A private `Visiting/Complete` state in that map would change the
membership test from `O(depth)` per visit to `O(log P)` and avoid a separate
set, while the stack would remain for cycle diagnostics. A temporary candidate
preserved exact fingerprints for empty, wide and deep fixtures. Across 10
pairs, the 1,000-deep graph p50 was 75.8 ms baseline and 81.5 ms candidate;
the paired interval was [−14.7, +22.5] ms. The 1,000-wide case was 159.8 ms
and 146.8 ms, with interval [−42.1, +2.5] ms. Neither establishes a benefit,
and both RSS and teardown differences are small/noisy. The production change
and regression test were removed. The raw report records the prototype source
hash; the final branch does not contain that implementation.

### Reserving the loader module vector

Reserving from the discovered path count reduced cumulative requests by about
6.9 MB at 10,000 files but increased process RSS p50 by about 1 MiB and did
not improve paired latency. It was removed because the retained-capacity
tradeoff was not favorable enough to keep.

### Diagnostic-source clone

`LoadedProject::resolve` clones complete modules so a resolution error retains
the unresolved text for the public `LoadError::Resolve` payload. Removing that
copy on success could save more memory, but the current resolver consumes and
rewrites modules and the error type is public across crates. A safe transfer
needs a separate ownership/error design. No API or diagnostic contract was
changed in this round.

## Accumulated evaluation and boundaries

The earlier query rounds measured demand-driven reference work and the
request/snapshot-local indexes (#204, #211, #217 and #222); rounds 8–10
measured graph edges, dependency-map ownership transfer, comparator
allocations, lazy name cells and query symbol/reference allocations. The
round reports remain the evidence for those specific workloads:
[`QUERY_PERFORMANCE_ROUND_5.md`](QUERY_PERFORMANCE_ROUND_5.md),
[`OPTIMIZATION_ROUND_8.md`](OPTIMIZATION_ROUND_8.md),
[`OPTIMIZATION_ROUND_9.md`](OPTIMIZATION_ROUND_9.md) and
[`OPTIMIZATION_ROUND_10.md`](OPTIMIZATION_ROUND_10.md). Their percentages are
not added: baselines, workloads, scopes and toolchains differ. This round's
only controlled historical comparison is #256 versus its parent on the same
synthetic package-symbol fixtures.

No allocator counter reports live bytes or retained snapshot bytes. RSS is a
process high-water mark, not a direct conversion from allocator requests.
Filesystem calls were not traced on this macOS host. The Linux-only `strace`,
`perf`, Fedora allocator and hosted gates remain platform validation targets;
no Linux performance result is claimed. The stage profile measures compiler
timers inside the process and does not split filesystem syscalls or destruction
by subsystem.

No access check, provenance field, ownership rule, snapshot isolation or
authorization behavior changed. No result is reused across snapshots or
authorities. Existing permissive and restrictive query suites are part of the
final workspace validation.

## Reproduction and artifacts

Exact query-allocation command, run from the candidate worktree (baseline and
candidate binaries were built in separate release target directories from the
two revisions):

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/allocations.py \
  --baseline-bin /private/tmp/ashe-u11-before-target/release/allocation_probe \
  --candidate-bin /private/tmp/ashe-u11-after-target/release/allocation_probe \
  --baseline-tree /private/tmp/Ashe-U11-baseline \
  --candidate-tree /private/tmp/Ashe-U11-package-before \
  --baseline-revision 156266f3717d6c61cfc6bca944e2be4357419ad6 \
  --candidate-revision a8491af6295b86e886820df8c8dab0535873252d \
  --sizes 10,100,1000,10000 --declarations 4 --operations package-symbols \
  --pairs 21 --warmups 2 --seed 10103 \
  --output benchmarks/results/round11-package-symbols-rust11001.json
```

Graph prototype command:

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/package-probes/run.py \
  --baseline /private/tmp/Ashe-U11-baseline --candidate /private/tmp/Ashe-U11 \
  --manifest-sizes 1000 --graph-sizes 100,500,1000 --graph-shapes deep,wide \
  --pairs 10 --warmups 2 --samples 5 --seed 11114 \
  --output benchmarks/results/round11-cycle-state-rust11001.json
```

| Artifact | SHA-256 |
| --- | --- |
| [`round11-package-symbols-rust11001.json`](../../benchmarks/results/round11-package-symbols-rust11001.json) | `57c89ab48843105c53b7692230625509a724a623b70ea53bd070e17f926a47ad` |
| [`round11-cycle-state-rust11001.json`](../../benchmarks/results/round11-cycle-state-rust11001.json) | `a9e16cf8a3b09a45f6c594e9fa7f75a3597fd2461d1917f313ac478d96d5f8f8` |
| [`round11-package-graph-baseline-rust11001.json`](../../benchmarks/results/round11-package-graph-baseline-rust11001.json) | `7ddc0a053add681265a92ff3459bc53d768b0e53c819a87ce6ad1d5ff00c47ea` |
| [`round11-loader-reserve-rejected-rust11001.json`](../../benchmarks/results/round11-loader-reserve-rejected-rust11001.json) | `4a70d18f895b548c97397d8fc3a30a3ee3d7e7b9b40084063c75fccb0e1021a6` |
| [`round11-main-cli-check-core-macos.json`](../../benchmarks/results/round11-main-cli-check-core-macos.json) | `b54cf970dcf27a901d515abd5ebe103ec21c033dc87d991a25e907f1bf47b5ed` |
| [`round11-main-scaling-profile-rust11001.json`](../../benchmarks/results/round11-main-scaling-profile-rust11001.json) | `6cd5c035c167c0fd7b63fc5e8044485c7cb54ae34f329a95f9c8a9679a8f39be` |

## Backlog

| Priority | Opportunity | Impact | Cost/risk |
| --- | --- | --- | --- |
| 1 | Benchmark real multi-package `check`/`build` and allocation lifecycle on Fedora | High evidence value; current scaling cases are synthetic | Medium; requires pinned Linux runner and separate syscall/allocator metrics |
| 2 | Isolate the success-path diagnostic clone without changing the public error contract | Potentially large memory reduction | High; cross-crate ownership and error-flow design |
| 3 | Measure retained query-index memory on real Ashe and mixed snapshots | Clarifies cumulative #204–#222 tradeoffs | Medium; allocator-lifecycle harness, no production counters |
| 4 | Continue profiling semantic and IR lowering for unique generic calls | Large-project latency | High; preserve generic semantics and avoid architecture changes |
| 5 | Revisit shared transitive-manifest reads only with same-request authorization and filesystem-race semantics specified | Potential I/O reduction | High security/consistency risk |

#197 remains research. #102 stays open, AI-8 remains blocked, and exposure to
untrusted clients remains NO-GO. #237 remains separate.
