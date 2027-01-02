# Benchmark Fixtures

## Package and semantic query infrastructure

The request-scoped query benchmark and comparison commands are documented in [`QUERY_PERFORMANCE_ROUND_2.md`](../docs/research/QUERY_PERFORMANCE_ROUND_2.md). It covers 100, 1,000 and 10,000 source modules, permissive/restrictive policies, symbols with and without uses, and missing symbols. It records interleaved raw samples, p50/p95, paired bootstrap intervals and process peak RSS. Its loader phases are public-API boundaries; discovery, filesystem calls, lexing and parsing are not individually instrumented.

### Loader allocation probe

`loader-allocations/` builds an isolated executable against each supplied
worktree. Its counting allocator is linked only into that benchmark executable;
fixture creation is outside the timed load. It checks process success, empty
stderr, the root identity and module count before storing samples. Allocation
counts include `alloc`, `alloc_zeroed` and `realloc`; requested bytes are
cumulative request sizes, not live or retained bytes. RSS is the child process
maximum and cannot be attributed to a specific loader phase. The reported load
timer surrounds `load_project_sources` while the counting allocator is active,
so it is diagnostic and not production latency.

Run from the candidate worktree with two clean worktrees built using the same
toolchain:

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/loader-allocations/run.py \
  --baseline /path/to/main-worktree \
  --candidate /path/to/candidate-worktree \
  --sizes 10,100,1000 --pairs 21 --warmups 2 --seed 9103 \
  --output benchmarks/results/loader-allocations-small-medium.json

RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/loader-allocations/run.py \
  --baseline /path/to/main-worktree \
  --candidate /path/to/candidate-worktree \
  --sizes 10000 --pairs 21 --warmups 2 --seed 9106 \
  --output benchmarks/results/loader-allocations-10000.json

RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/loader-allocations/run.py \
  --baseline /path/to/main-worktree \
  --candidate /path/to/candidate-worktree \
  --sizes 10,1000 --pairs 21 --warmups 2 --seed 9105 \
  --standard-import --output benchmarks/results/loader-allocations-std.json
```

Each raw report records worktree revisions and source hashes, binary hashes,
fixture hashes, raw paired samples, p50/p95, RSS, and seeded bootstrap intervals
for paired median latency and RSS deltas. These are single-host descriptive
measurements, not universal budgets. See
[`OPTIMIZATION_ROUND_9.md`](../docs/research/OPTIMIZATION_ROUND_9.md) for the
round's results and limitations.

### Repeated query lookups

`query-infra/` compares package query snapshots and repeated semantic reference
queries. Each child process builds a deterministic three-package fixture before
timing. `snapshot-load` includes loading, resolution and semantic analysis;
`query-batch` times ten answers on one loaded snapshot. The latter checks target
identity, definition paths, text spans, reference counts and file digests before
recording a sample. OS filesystem caches are warm; these are not cold-disk
measurements.

Build baseline and candidate with the same toolchain and separate target
directories, then interleave pairs:

```sh
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/tmp/ashe-query-before \
  cargo build --locked --release --manifest-path /path/to/baseline/benchmarks/query-infra/Cargo.toml
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/tmp/ashe-query-after \
  cargo build --locked --release --manifest-path benchmarks/query-infra/Cargo.toml
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
  --baseline /tmp/ashe-query-before/release/ashe-query-infra-bench \
  --candidate /tmp/ashe-query-after/release/ashe-query-infra-bench \
  --baseline-revision BASE_SHA --candidate-revision CANDIDATE_SHA \
  --sizes 100,1000,10000 --mode restrictive --workload references \
  --metric query-batch --pairs 10 --output benchmarks/results/query-infra-comparison.json
```

Reports preserve paired samples, p50/p95, paired median deltas, a seeded
bootstrap interval, binary hashes, benchmark source hashes, toolchain, host and
per-process maximum RSS. RSS includes fixture generation and snapshot loading;
it is not retained-snapshot memory or an allocation count. Use
`--source-padding-bytes` only for controlled sensitivity experiments and report
it separately from ordinary fixtures. See the dated raw reports and conclusions
in [`query-infra-round3-report-20261231.md`](results/query-infra-round3-report-20261231.md).
Round 4's threshold probes and raw type-query A/B samples are documented in
[`QUERY_PERFORMANCE_ROUND_4.md`](../docs/research/QUERY_PERFORMANCE_ROUND_4.md)
and the `query-infra-round4-types-*.json` files under `results/`.
Round 5 adds mixed-query and threshold-boundary samples, with the cumulative
assessment in [`QUERY_PERFORMANCE_ROUND_5.md`](../docs/research/QUERY_PERFORMANCE_ROUND_5.md).

Round 10 adds an allocator-counting probe for isolated symbol enumeration and
reference lookup. It builds each project fixture before timing, starts the
counter only around the query, fingerprints the complete result, and times
answer and snapshot destruction separately. The probe is a separate benchmark
binary with its own `System` forwarding allocator; production binaries have no
instrumentation. Requested bytes are cumulative successful allocation and
reallocation requests, not live or retained memory. Process RSS includes
snapshot loading and is reported separately. See
[`OPTIMIZATION_ROUND_10.md`](../docs/research/OPTIMIZATION_ROUND_10.md) for
the controlled comparison, raw results, and limits.

To reproduce, copy the candidate probe source into the baseline worktree so
both binaries use the same probe source, then build into separate target
directories:

```sh
mkdir -p /path/to/baseline/benchmarks/query-infra/src/bin
cp benchmarks/query-infra/src/bin/allocation_probe.rs \
  /path/to/baseline/benchmarks/query-infra/src/bin/allocation_probe.rs
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/tmp/ashe-u10-before \
  cargo build --locked --release --manifest-path /path/to/baseline/benchmarks/query-infra/Cargo.toml \
  --bin allocation_probe
RUSTUP_TOOLCHAIN=1.100.1 CARGO_TARGET_DIR=/tmp/ashe-u10-after \
  cargo build --locked --release --manifest-path benchmarks/query-infra/Cargo.toml \
  --bin allocation_probe
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/allocations.py \
  --baseline-bin /tmp/ashe-u10-before/release/allocation_probe \
  --candidate-bin /tmp/ashe-u10-after/release/allocation_probe \
  --baseline-tree /path/to/baseline --candidate-tree . \
  --baseline-revision BASE_SHA --candidate-revision CANDIDATE_SHA \
  --sizes 100,1000,10000 --declarations 4 --operations symbols,references \
  --pairs 7 --warmups 2 --output benchmarks/results/round10-query-allocations.json
```

The fixture is written before each operation's samples. Every isolated process
loads a fresh snapshot before allocation counters start; therefore query
allocation counts exclude loading, while RSS includes it. The recorded
destruction timers are descriptive wall-clock samples and do not include
allocator counters. `resource.getrusage` reports process maximum RSS, not
snapshot-retained memory. These distinctions prevent comparing the metrics as
though they described the same interval.

Round 11 adds `package-symbols`, whose counters include project loading,
resolution and analysis. It also records the source hash for
`ashe-loader/src/graph_sources.rs`. The controlled comparison, phase-profile
baseline, discarded resolver hypotheses and raw SHA-256 values are in
[`OPTIMIZATION_ROUND_11.md`](../docs/research/OPTIMIZATION_ROUND_11.md).

The `types` workload uses typed generic initializers and `--metric type-batch`
to compare repeated `Snapshot::types` queries. `--questions` selects how many
files are queried in each batch (bounded by the root package's fixture files).
The harness records each query duration in child output, process peak RSS, and
the paired batch samples. The first separately timed query runs before the
batch on the same snapshot, so an index threshold of 16 is reached by a batch
of 15 questions. Small-query reports are needed to assess index construction
cost; RSS remains a whole-process peak and does not isolate retained index
bytes.

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
  --baseline /tmp/ashe-query-before/release/ashe-query-infra-bench \
  --candidate /tmp/ashe-query-after/release/ashe-query-infra-bench \
  --baseline-revision BASE_SHA --candidate-revision CANDIDATE_SHA \
  --sizes 100,1000,10000 --mode restrictive --workload types \
  --metric type-batch --questions 100 --pairs 10 \
  --output benchmarks/results/query-infra-types-comparison.json
```

The `mixed` workload alternates type queries, top-level reference queries, and
full root symbol-list enumerations against one snapshot with both type and
reference facts recorded. Each enumeration calls `Snapshot::symbols()`, which
rebuilds the complete symbol vector; it is not a point lookup. Every child
checks type counts, reference identities and use counts, and the expected root
symbol in the enumeration. This workload exposes an interaction with repeated
symbol-list cost; it does not model a real editor or agent trace. The first
type query is timed separately before the batch, so `--questions 48` produces
17 type queries in total. The index initializes on the 15th type query in the
batch and can accelerate only the final type query; this is not a long-batch
index benchmark.

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/query-infra/compare.py \
  --baseline /tmp/ashe-query-before/release/ashe-query-infra-bench \
  --candidate /tmp/ashe-query-after/release/ashe-query-infra-bench \
  --baseline-revision BASE_SHA --candidate-revision CANDIDATE_SHA \
  --sizes 1000,10000 --mode restrictive --workload mixed \
  --metric type-batch --questions 48 --pairs 8 \
  --output benchmarks/results/query-infra-mixed-comparison.json
```

`fixtures/ashe/` holds small, deterministic, compilable programs covering the current language frontend:

- `core.ashe`: enum construction and exhaustive switching, tuples, optionals, and interpolation.
- `collections.ashe`: array literals, count, and ordinary bounds-checked subscripting.
- `errors.ashe`: checked division returning `Result` values for success and failure.
- `performance.ashe`: a 100,000-iteration safe integer loop for a short native-runtime smoke check.
- `async_cold.ashe`: calls an `async fn` with an owned string, verifies that a cold future does not execute its body, and destroys the unstarted frame on scope exit. `async_cold_sync_baseline.ashe` provides matching synchronous output for a first artifact/startup comparison; this fixture does not test `await` or task scheduling.
- `async_await.ashe`: compiles a non-throwing async child and parent containing `await`, then constructs the parent without running it. It measures frontend/codegen cost for await syntax, not async runtime or scheduler performance.
- `async_await_sync_baseline.ashe`: matching synchronous functions and arithmetic with the same printed output, for an approximate compiler-cost comparison. The async and sync sources have different semantics and generated IR, so interpret the delta as a feature-size signal rather than an isolated await-operation cost.
- `async_taskgroup.ashe`: starts one direct `async const` child in a linear `taskgroup` and verifies it runs before normal group exit. `async_taskgroup_sync_baseline.ashe` prints the same output synchronously for a small startup/runtime comparison; the async case currently uses a CPU-only polling loop and does not measure I/O wakeups or cancellation.
- `async_taskgroup_8.ashe` and `async_taskgroup_32.ashe`: start 8 or 32 direct children returning `Void`, then rely on implicit join and print `joined`. Matching synchronous fixtures call a no-op function the same number of times. These estimate fixed-size future creation/join process cost and generated-code growth; they do not measure suspension with external wakeups, dynamic task creation, parallel speedup, or native multicore scaling.
- `async_taskgroup_work.ashe`: starts eight children that each run a 50,000-iteration checked integer loop, await an immediately completing async operation, and print the result. Its synchronous baseline performs the same loop work and prints identical output. This measures eager Future creation, CPU work, and an immediately completing await in the current single-threaded executor; it does not model external suspension or parallel execution.
- `measure_async_polling.py`: generates 1, 8, or 32 direct children inside a taskgroup loop, emits normal Ashe LLVM, and inserts one test-only `llvm.coro.suspend` before each child body so joining exercises the resume path. It validates exact output, empty stderr, and process success on every warmup and sample, then records p50/p95 latency, peak RSS, executable size, and raw samples separately for Debug and Release. The measured throughput includes process startup; synthetic suspension does not model I/O wakeups or add a public `yield` feature. See [`V0.4_RUNTIME_DESIGN.md`](../docs/V0.4_RUNTIME_DESIGN.md#suspended-taskgroup-polling-baseline--2026-12-17) for the baseline and limitations.
- `async_task.ashe`: starts a capture-free `task` child that awaits one async function in a linear group. `async_task_sync_baseline.ashe` prints the same output synchronously. This pair measures only this small task-block workload and does not cover captures, cancellation, errors, I/O wakeups, or throughput.
- `async_group_return.ashe`: starts a task in a linear group and returns after its current CPU-only child completes; `async_group_return_sync_baseline.ashe` prints identical output synchronously. This measures return-path code generation and startup, not cleanup of a pending child; the latter is covered by the sanitizer integration test, which inserts a suspension into generated LLVM IR.
- `async_group_break.ashe` and `async_group_continue.ashe`: exit a linear group through a surrounding loop's `break` or `continue`; each has an exact-output synchronous baseline. These small CPU-only fixtures measure early-loop-exit codegen and process cost, not cancellation of a pending child. Pending-frame cleanup is verified by sanitizer integration tests that insert a suspension into generated LLVM IR.
- `async_caught_error.ashe`: propagates a failure through `try await`, catches it inside a taskgroup, and verifies a sibling still joins; `async_caught_error_sync_baseline.ashe` prints identical output synchronously. This compares a small handled-error async path against matching output, not a general async overhead guarantee.
- `async_replay_failure.ashe`: awaits the same failing `Future<Int, Failure>` twice and catches both errors; `async_replay_failure_sync_baseline.ashe` prints the same output synchronously. This checks repeatable error ownership and gives a small output-matched compilation/runtime signal, not an isolated estimate of the retain cost or a general async overhead guarantee.
- `async_group_throw.ashe`: throws from a linear taskgroup while a direct child owns a `String`; the sync baseline prints the same output. Normal fixture execution lets the CPU-only child finish before the throw, so it measures throw-exit lowering and cost, not cancellation latency. The integration sanitizer test injects a suspension to cover cancellation and cleanup.
- `async_join_error.ashe`: an unawaited fallible child fails at implicit join, is caught by the enclosing `do/catch`, and exits after frame cleanup. Its synchronous baseline prints the same output. This is a small typed-join check/build/run signal, not a general cancellation or throughput benchmark.

The CLI integration suite checks these fixtures so later measurements cannot silently use invalid Ashe programs. Run them directly with `cargo run -p ashe-cli -- check <path>`.

Reproduce the suspended polling baseline on macOS ARM64 or Fedora x86_64/aarch64 with the checked-in Rust/Clang toolchains and Python 3.10+:

```sh
python3 benchmarks/measure_async_polling.py --output benchmarks/results/<host>-v0.4-suspended-polling.json
```

The harness builds a small internal example emitter, times Ashe frontend/LLVM emission and Clang compile/link separately from native process execution, and verifies stdout/stderr/status on all samples. The injected suspension is for measurement only. Keep its synthetic nature and process-startup costs visible when comparing results.

The integrated async compiler matrix at [`async-final-main-matrix-20261227.json`](results/async-final-main-matrix-20261227.json) uses `profile_async_codegen.py` on the historical `main@fa2cb96b8ece89ad3f5fc66377aa83a917481f30` snapshot. It covers 1, 8, 16, 32, and 64 source operations across all nine checked-in workload shapes. It verifies each combination's exact output before timing, records three interleaved `ashe check` stage samples, and records one emitted LLVM module per combination. Its companion `.clang-time-report.txt.gz` is the raw Clang report for the 64-child simulated-provider case. This is a profile of that integrated snapshot, not a profile of current main or a paired baseline comparison; the report links the historical paired cleanup studies separately. The artifact records `working_tree_dirty=true`, so the commit SHA alone does not reconstruct the complete measured tree; preserve its recorded hashes and metadata when comparing it. Running the command now creates new evidence, not a reproduction of the historical values. On a matching macOS ARM64 toolchain, run:

```sh
CARGO_TARGET_DIR=/private/tmp/ashe-final-target cargo build --locked -p ashe-cli --bin ashe --example emit_llvm_fixture
CARGO_TARGET_DIR=/private/tmp/ashe-final-target python3 benchmarks/profile_async_codegen.py \
  --binary /private/tmp/ashe-final-target/debug/ashe \
  --emitter /private/tmp/ashe-final-target/debug/examples/emit_llvm_fixture \
  --sizes 1,8,16,32,64 --repeats 3 --clang-profile-size 64 --clang clang-22 \
  --output benchmarks/results/async-final-main-matrix-20261227.json
```

[`async-distribution-main-20261227.json`](results/async-distribution-main-20261227.json) records one exact-output build/run for sync, async without networking, timer, and private HTTP/1 GET consumers in Debug and Release. It records Mach-O executable bytes and checks bridge/HTTP/TLS symbols and strings. It is a link/size audit, not a latency comparison; the HTTP consumer uses the private C test adapter and loopback fixture.

SHA-256: matrix JSON `1063cf95f8828cfe6f5e895168b0689f0082c0834f30e17e10ba045cfb49e51e`; Clang report gzip `cec04111c6486553a4e2c778b30199eb5e8566e0e2be9b4683052a7e468604a2`; distribution JSON `586eb3d36367a06738b2f210337afb184527df458560b1d54c50041cbabfcacb`.

The taskgroup work pair prints `1250025001` through `1250375001` in increments of `50000`, followed by `joined`; both fixtures are checked for exact output by `benchmark_fixtures` and the measurement harness.

## IO2-1a Rust bridge comparison

`compare_io2_bridge.py` reuses `measure_cli.py` and `measure_cargo_build.py` to compare baseline and candidate executables with alternating paired rounds. It checks exact stdout, empty stderr, and process success on every sample, and retains round order, paired deltas, seeded bootstrap intervals, RSS, and artifact sizes. Native builds use 10 pairs, native consumer runs use 31 pairs, and Cargo cold/no-op/incremental builds use 5 pairs. Build both CLI binaries with Rust 1.100.1 and the same Clang 22 toolchain before running:

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/compare_io2_bridge.py \
  --baseline /path/to/baseline/ashe \
  --candidate /path/to/candidate/ashe \
  --output benchmarks/results/<host>-io2-1a-paired.json
```

The checked-in [macOS ARM64 paired report](results/macos-arm64-io2-1a-paired-2026-12-21.json) is one host/toolchain measurement, not Fedora performance evidence. The older IO2-1a files with separately batched baseline and candidate timings are retained as historical raw data but must not be used to infer paired performance deltas.

## Tokio current-thread provider scale reference

`io2-tokio-scale/` is a standalone Rust probe pinned to the same Tokio version and features as the Ashe bridge. It runs 25 batches for each fan-out, makes `N` timer tasks share a 2 ms deadline, waits for every task, and reports batch duration, wake lag, throughput, pending task count, and current-thread count. It also repeats runtime creation/drop 25 times. This isolates Tokio's scheduler/timer path; it does **not** measure Ashe FFI, its C/LLVM executor, the wake sink, the provider command channel, the dedicated provider thread, or idle CPU.

Build and run on the target host with Rust/Cargo installed:

```sh
CARGO_TARGET_DIR=/tmp/ashe-tokio-scale-target cargo build \
  --manifest-path benchmarks/io2-tokio-scale/Cargo.toml \
  --release --locked
for n in 1 10 100 1000 10000; do
  /tmp/ashe-tokio-scale-target/release/ashe-tokio-scale-probe "$n" 25
done
```

The [macOS ARM64 result](results/macos-arm64-io2-tokio-direct-scale-2026-12-23.json) records the toolchain and outputs. Percentiles are descriptive for that run. Task samples from one batch are correlated, so do not interpret p99 as an independent-tail estimate. Do not compare this reference directly with Ashe consumer latency or infer the integrated `unbounded_channel` depth from `max_pending_tasks`.

## IO2.5 Ashe-to-Tokio end-to-end scale

`io2-tokio-scale/run_ashe_e2e.py` drives the real integrated path from generated Ashe source through LLVM, the C executor, the embedded Rust bridge and wake sink, Tokio timers, and owner-thread resumption. The test-only provider instrumentation is enabled only for this benchmark build. It compiles all consumer variants before timing execution, then alternates forward/reverse workload order each round. Every run validates exact deterministic Ashe output, one metrics report, empty stderr, and successful completion.

Run on a host with the repository's compatible Clang (the recorded macOS run used Homebrew Clang 22.1.8):

```sh
python3 benchmarks/io2-tokio-scale/run_ashe_e2e.py \
  --runs 3 --bridge-profile release \
  --output benchmarks/results/<host>-io2-5-ashe-e2e-release.json
```

The consumer is generated without grammar changes. Concurrent fanout uses nested taskgroups; sequential fanout awaits one timer at a time. The [fingerprinted interleaved macOS ARM64 report](results/macos-arm64-io2-5-ashe-e2e-scale-release-fingerprinted-2026-12-23.json) and [`IO2.5_SCALE_STUDY.md`](../docs/IO2.5_SCALE_STUDY.md) document measured latency, queue depth, CPU/RSS and shutdown cleanup. Raw samples contain SHA-256 values for the linked bridge archive and each executable. This benchmark does not cover mass cancellation, shutdown under pressure, multiple simultaneous sinks, or a comparable simulated-provider workload.

`compare_io2_frame_lookup.py` reuses that end-to-end harness for five alternating paired runs at each of 100, 250, 500, 1,000, 2,000, 5,000 and 10,000 concurrent timers. Run it from the candidate worktree with a clean baseline worktree at the integrated IO2.5-B commit and the candidate worktree:

```sh
PATH=/path/to/compatible/llvm-22/bin:$PATH \
python3 benchmarks/compare_io2_frame_lookup.py \
  --baseline /path/to/ashe-io25c-baseline \
  --candidate /path/to/ashe-io25c-frame-lookup \
  --runs 5 \
  --output benchmarks/results/<host>-io2-5c-frame-lookup-production-paired.json

PATH=/path/to/compatible/llvm-22/bin:$PATH \
python3 benchmarks/compare_io2_frame_lookup.py \
  --baseline /path/to/ashe-io25c-baseline \
  --candidate /path/to/ashe-io25c-frame-lookup \
  --runs 5 --diagnostic \
  --output benchmarks/results/<host>-io2-5c-frame-lookup-diagnostic-paired.json
```

Production-equivalent mode disables bridge metrics, C runtime diagnostics and allocation tracking. Diagnostic mode enables bridge/runtime counters and still disables allocation tracking; it is for counts and hotspots, not production latency. The wrapper alternates the first variant by round, records baseline/candidate commit and dirty status, sample/source/artifact hashes, host/toolchain and the raw per-process reports. The paired reports [production](results/macos-arm64-io2-5c-frame-lookup-production-paired.json.gz) and [diagnostic](results/macos-arm64-io2-5c-frame-lookup-diagnostic-paired.json.gz) are macOS ARM64 only. Baseline is `7e4967518024812af904603fdd5bdd19a246e5f1`; candidate source and executable hashes in the JSON identify its local diff. Per-timer percentiles within one batch are correlated. For compact PR evidence, gzip the raw JSON with `gzip -9`; inspect it with `gzip -dc <file.json.gz> | jq .`.

## IO2.5-D bounded provider

The paired harness above was reused with IO2.5-C as baseline and IO2.5-D as candidate. The final five-pair production report is [`macOS ARM64 IO2.5-D production`](results/macos-arm64-io25d-final-io25c-paired-20261224.json.gz); the separate five-pair diagnostic report is [`macOS ARM64 IO2.5-D diagnostics`](results/macos-arm64-io25d-final-diagnostic-paired-20261224.json.gz). Both contain the original JSON stream compressed losslessly and record per-sample source hashes, exact commits, toolchains, process metrics and output checks. `gzip -dc <artifact.json.gz> | jq .` inspects the original JSON structure. The 13-case admission matrix remains [`macOS ARM64 capacity matrix`](results/macos-arm64-io25d-capacity-matrix-final-20261224.json). Older IO2.5-D experiment files remain local history and are not the final comparison.

The raw JSON bytes are retained exactly in the gzip streams. Reproducible compression uses `gzip -n -9 -c <raw.json> > <raw.json.gz>`. The original and compressed SHA-256 values are:

| Artifact | Uncompressed bytes / SHA-256 | Gzip bytes / SHA-256 |
|---|---:|---:|
| Production | 4,300,153 / `ccaa4e8409ce28c749b1b72902468cb4b370ade8f8448e4867bf3b780ca2aadc` | 470,869 / `d4c84bcae31cc9d2571223369d04368780f72b4364aa198c5a6b2257732ca770` |
| Diagnostics | 7,410,906 / `8cf3d5e6dcb7cfffeff9de64847859cf1c433f3d86a966de267035b2059608d4` | 1,033,635 / `408289d363c340bb58ccebb66ac8d3f123b4135d3a40647f3ca25cfe5ba3b5d0` |

For each file, `gzip -dc <file.json.gz> | cmp - <original.json>` passed before deleting the uncompressed working-tree copy. The original JSON blobs remain available in the preceding PR commit for direct Git history inspection.

Reproduce the paired measurement with worktrees at IO2.5-C `067aa600f7aeb87d37b5e7b603bc82d5ab2f7c10` and the candidate under review:

```sh
PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
python3 benchmarks/compare_io2_frame_lookup.py \
  --baseline /path/to/ashe-io25c-baseline \
  --candidate /path/to/ashe-io25d-candidate \
  --runs 5 \
  --output benchmarks/results/<host>-io25d-production-paired.json

PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
python3 benchmarks/compare_io2_frame_lookup.py \
  --baseline /path/to/ashe-io25c-baseline \
  --candidate /path/to/ashe-io25d-candidate \
  --runs 5 --diagnostic \
  --output benchmarks/results/<host>-io25d-diagnostic-paired.json
```

Capacity diagnostics reuse `run_ashe_e2e.py` with `--operation-capacity`, `--timer-delay-ms`, and `--only concurrent:<N>`. For example:

```sh
PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
python3 benchmarks/io2-tokio-scale/run_ashe_e2e.py \
  --runs 3 --operation-capacity 16384 --timer-delay-ms 500 \
  --only concurrent:10000 --bridge-metrics on \
  --runtime-diagnostics off --allocation-tracking off \
  --output benchmarks/results/<host>-io25d-capacity-16384-10000.json
```

The capacity override is diagnostic-only; normal builds keep 16,384. Capacity is a per-sink operation bound, not a byte/RSS budget. `getrusage` measures total process peak RSS; timer operations retain no variable payload. Per-timer latency observations within a batch are correlated and do not give independent process-level p99 evidence.

## C ABI call baseline

`fixtures/ffi/` compares a 5,000,000-iteration loop calling an Ashe `identity(Int)` function with the same loop calling C `int64_t c_identity(int64_t)` through `foreign` and `unsafe`. The harness builds a temporary shared library and both Debug executables, validates exact stdout, empty stderr, and success for warmups and every timed run, and alternates measurement order. It records raw samples, p50/p95, a paired bootstrap interval, toolchain/host metadata, and source/artifact hashes:

```sh
cargo build -p ashe-cli
python3 benchmarks/measure_ffi_boundary.py --repeats 30 --output benchmarks/results/<host>-ffi-call-debug.json
```

The checked-in [macOS ARM64 baseline](results/macos-arm64-v0.6-ffi-call-debug-20261218.json) is a Debug process-level sample, not a per-call cost or a Release guarantee. The first optimized native-call comparison was discarded because Clang inlined the Ashe identity call. Treat small differences as measurements of this workload only; they do not establish that C ABI calls outperform native calls.

## Synchronous Ashe-to-Rust String adapter

`measure_rust_string_adapter.py` compares 5,000 Ashe-to-Rust adapter calls with direct Rust for 0, 16, 1,024, and 65,536 UTF-8 payload bytes. Each process performs one untimed warmup and reads a monotonic timer immediately around the measured call loop, so process startup and compilation are excluded from per-call latency. A benchmark-only `GlobalAlloc` counts Rust `alloc`/`realloc` operations; the successful Ashe return path's two `malloc` calls are counted separately by the instrumented LLVM allocation test. The exact normalized payload is checked on stdout; stderr must be empty and the process must exit successfully. Thirty interleaved, seeded rounds are the default. The JSON contains raw timing and allocation samples, p50/p95, process peak RSS, hashes, host, and toolchain.

```sh
python3 benchmarks/measure_rust_string_adapter.py --repeats 30 --output benchmarks/results/<host>-rust-string-adapter.json
```

The checked-in [macOS ARM64 run](results/rust-string-adapter-macos-arm64-2026-12-18.json) is a single-host Release workload. It records per-call latency, allocation operations for this exact fixture, and peak process RSS; it is not a general FFI performance guarantee. The Ashe path validates/copies/releases adapter output; direct Rust does not cross that boundary. Compare only matching host, architecture, compiler, profile, and fixture hashes.

## Generated `serde_json` bridge

`measure_serde_json_bridge.py` compares the generated Ashe String adapter's parse → `serde_json::Value` → compact serialization path with direct Rust using the same pinned `serde_json` crate, version, feature set, and lockfile. Each sample runs 5,000 calls after one warmup; monotonic timing is inside each process, so process startup is excluded. The harness verifies exact normalized stdout and empty stderr, counts Rust allocator operations in benchmark-only builds, records the two Ashe String return allocations, and records per-process peak RSS. It reports input/output sizes, raw samples, p50/p95, and CLI, sidecar, Ashe-program, and direct-Rust build times separately.

```sh
python3 benchmarks/measure_serde_json_bridge.py --repeats 10 --output benchmarks/results/<host>-serde-json-bridge.json
```

The [macOS ARM64 sample](results/serde-json-bridge-macos-arm64-2026-12-18.json) uses Release binaries and ten interleaved samples per size. It was recorded on macOS 27.2.1 ARM64 with Rust/Cargo 1.99.1 and Clang 22.1.8; the 5,000-call loop is timed inside each process, excluding startup. Input and verified output sizes match for these JSON string/null fixtures:

| Payload | Ashe bridge p50 / p95 ns per call | Direct Rust p50 / p95 ns per call | Allocations per call, Ashe / Rust | Peak RSS, Ashe / Rust |
| ---: | ---: | ---: | ---: | ---: |
| 4 B | 157.0 / 510.8 | 36.5 / 37.4 | 4 / 1 | 1.86 / 1.88 MiB |
| 16 B | 212.0 / 234.2 | 94.6 / 96.5 | 5 / 2 | 1.88 / 1.89 MiB |
| 1 KiB | 1,854.8 / 1,868.2 | 856.9 / 1,759.4 | 7 / 4 | 1.89 / 1.94 MiB |
| 64 KiB | 96,645.3 / 97,739.6 | 38,537.8 / 38,927.1 | 7 / 4 | 2.47 / 2.75 MiB |

In this workload, bridge time includes UTF-8 checks, ABI transfer, copying into Ashe storage, and the same JSON parse/serialization operation. The added boundary cost grows with payload size; this is a bounded measurement, not a general performance claim. This rerun's warm CLI Release build took 371 ms and sidecar resolution/build took 3.80 s. Ashe consumer builds took 271–331 ms, while direct Rust executable builds took 3.23–3.27 s; these build numbers are reported separately and are not part of per-call timing. The benchmark adapter has a benchmark-only counting allocator kept separate from the generated source. The measurement is one operation and one host/toolchain and does not imply a general performance budget or import capability.

## Generated Rust API bridge (v0.8-C2 G4)

`measure_generated_rust_api_bridge.py` compares real Ashe consumers calling generated `add(i64, i64) -> i64`, `scale(f64, f64) -> f64`, and synchronous `normalize(&str) -> String` adapters with direct Rust calls to the same unmodified fixture. String inputs and outputs are 0, 16, 1,024, and 65,536 ASCII UTF-8 bytes. Each consumer executes one untimed warmup and 5,000 measured calls; 15 seeded interleaved samples are collected per case and executable profile. Every sample verifies exact result, empty stderr, and process success. The call-loop timer excludes startup and compilation.

```sh
python3 benchmarks/measure_generated_rust_api_bridge.py --repeats 15 --output benchmarks/results/c2-generated-api-bridge-macos-arm64-2026-12-19.json
```

The [macOS ARM64 report](results/c2-generated-api-bridge-macos-arm64-2026-12-19.json) records raw samples, p50/p95, process peak RSS, executable and sidecar sizes, cold/first and warm/repeat plan, metadata, rustdoc, generation, sidecar and consumer builds, actual loaded-library profiles and SHA-256 values for executables and libraries. The load trace confirms that both Ashe executable profiles load the generated Debug sidecar; the current CLI does not select a Release sidecar. Direct Rust statically links a profile-matched fixture `.rlib`. Ashe Release uses Clang `-O2`; direct Rust Release uses Cargo's optimized profile. The sample uses macOS 27.2.1, Rust/Cargo 1.100.1 for Ashe, pinned `nightly-2026-12-16` (Rust/Cargo 1.102.0-nightly) for discovery and sidecar, and Clang 22.1.8.

Allocation counts and isolated normalizer timing are marked N/A for this bounded G4 and were formally accepted by the user. macOS `xctrace Allocations` could not connect to DTServiceHub and Valgrind/Heaptrack are unavailable; a direct Rust counting allocator cannot observe the generated `cdylib`, while a custom shim would change the measured adapter. The CLI exposes normalization only within the end-to-end plan timing; metadata and rustdoc are separate, but subtraction would not isolate it. Follow-up items are Release-sidecar selection, bridge allocation measurement, and an isolated normalizer timing when an appropriate boundary exists. Peak RSS is per child and includes loader/runtime overhead. This is one fixture and one macOS host, not a general bridge cost or performance budget; it does not measure serde_json, Unicode payload performance, or native Fedora performance. The Fedora 44 AArch64 container result is portability evidence only.

Before recording a CLI timing sample, the harness requires a sibling `.stdout` file, builds and runs the fixture, checks exact stdout, requires empty stderr, and confirms success. `run` also checks every warmup and measured execution; `check` and `build` validate fixture output before timing. The integration suite independently checks the checked-in fixtures with `cargo test --locked -p ashe-cli --test benchmark_fixtures`. Expected outputs are `core`: `sample`, `position: 12, 7`, `west`; `collections`: `count=4`, `selected=8`; `errors`: `success 7`, `failure divisionByZero`; `performance`: `4999950000`; async cold/await fixtures: `sync body ran`; taskgroup/task fixtures plus their synchronous baselines: `child`, `body`, `done` on separate lines; the 8-child and 32-child taskgroup fixtures plus baselines print `joined`; the group-return fixture and baseline: `child`, `returning`; group-break fixtures and baseline: `7`, `leaving`, `done`; group-continue fixtures and baseline: `0` through `11`, then `done`; handled async-error fixtures and baseline: `1`, `sibling completed`, `caught`, `group continues`; repeated-failure fixtures and baseline: `body once`, `caught first`, `caught second`, `group continues`; group-throw fixtures and baseline: `checkpoint`, `child after await`, `owned by child`, `caught`, `done`; join-error fixtures and baseline: `child failed`, `caught`, `done`. The cold pair measures unstarted future construction/destruction; `async_await` measures compilation of await lowering without executing it; taskgroup and task-block fixtures measure small normal-exit joining workloads in the supported CPU-only subset.

After building the debug CLI binary, collect process-latency and peak-RSS samples with the Python 3.10+ standard-library harness. `check` measures frontend work, `build` includes Clang and linking and records executable size, and `run` records native startup/runtime after a separately measured build. `--release` selects the CLI's optimized build path for `build` and `run`. Pass the async fixture and its matching sync baseline together with repeated `--fixture` arguments to get paired output-validated reports.

```sh
cargo build -p ashe-cli
python3 benchmarks/measure_cli.py --mode check --repeats 30 --output benchmarks/results/macos-arm64-check.json
python3 benchmarks/measure_cli.py --mode build --repeats 10 --output benchmarks/results/macos-arm64-build-debug.json
python3 benchmarks/measure_cli.py --mode run --repeats 30 --output benchmarks/results/macos-arm64-run-debug.json
python3 benchmarks/measure_cli.py --mode build --release --repeats 10 --output benchmarks/results/macos-arm64-build-release.json
python3 benchmarks/measure_cli.py --mode run --release --repeats 30 --output benchmarks/results/macos-arm64-run-release.json
```

Each JSON records fixture hashes, source sizes, samples, p50/p95, peak RSS, host, and Rust/Clang versions. Peak RSS comes from POSIX child resource accounting and is not the summed simultaneous memory of the whole process tree. These CLI fixtures are smoke workloads, not isolated lexer throughput or broad native-performance benchmarks. They do not establish allocation counts or tokenizer cost. One matched checked-sum runtime comparison is documented below; it is a single-task design signal, not broad cross-language equivalence.

To collect internal compiler timings, add `--profile-stages` to a `check`, `build`, or `run` command. The profile separates source read, lex, parse, semantic analysis (including type resolution and generic inference/instance registration), IR lowering, LLVM emission, Clang compile/link, and native execution where applicable. Run `python3 benchmarks/profile_scaling.py --sizes 16,64,256,1024 --repeats 15 --output benchmarks/results/<host>-scaling.json` to compare increasing assignment fixtures with fixtures that create distinct generic specializations. The report records source size, number of bindings or specializations, expected output, stage samples, and process latency. Keep Cargo compilation separate and use `cargo build --timings` when crate-level compile attribution is needed.

For generic-instance lookup experiments, use `compare_generic_index.py` with one `--binary NAME=PATH` and matching `--source-hash NAME=SHA256` per implementation. It verifies each binary's exact stdout on the same fixtures, randomizes the order within each round, records the round order and per-stage/RSS samples, and bootstraps paired differences from those same rounds. The post-v0.4 finite matrix compared linear vector lookup, permanent hash indexing, and adaptive thresholds on 15 fixtures covering 16/64/128/256/1,024 calls and three specialization-reuse patterns. `--sizes`, `--workloads`, `--warmup`, and `--repeats` allow another bounded matrix; do not compare reports without matching host, toolchain, source hashes, and fixture hashes. The recorded adaptive variants change only `GENERIC_INSTANCE_INDEX_THRESHOLD` in disposable source copies. See the [30-round result](results/macos-arm64-post-v0.4-generic-index-threshold-final-20261217.json), [20-round threshold exploration](results/macos-arm64-post-v0.4-generic-index-threshold-interleaved-20261217.json), and [decision](../docs/reuse-decisions.md).

For allocation call stacks without adding compiler instrumentation or dependencies, use an external profiler such as Valgrind DHAT on Linux or Heaptrack where supported. Record the exact fixture, compiler source/binary hash, tool version, host/container architecture, and whether the environment is native or virtualized. Do not present container memory or latency as native platform results. The post-v0.4 [`DHAT summary`](results/fedora45-aarch64-container-dhat-ashe-check-generic-unique-1024-20261217.json) and [raw profile](results/fedora45-aarch64-container-dhat-ashe-check-generic-unique-1024-20261217.raw.json) are allocation evidence for one synthetic generic workload, not a general allocation baseline.

The post-v0.4 ownership rewrite comparison uses the existing `type_contains_owned_storage` predicate during lowering, so there is no separate post-lowering classification scan. It skips only the drop rewrite for functions proven to contain no managed storage; it does not bypass semantic checks or temporary cleanup verification. To profile a 1,024-specialization fixture, use the same generated source for both variants:

```sh
PYTHONPATH=benchmarks python3 - <<'PY'
from pathlib import Path
from profile_scaling import generic_fixture

source, expected = generic_fixture(1024, "generic_unique")
fixture = Path("target/dhat/generic_unique-1024.ashe")
fixture.parent.mkdir(parents=True, exist_ok=True)
fixture.write_text(source, encoding="utf-8")
fixture.with_suffix(".stdout").write_text(expected, encoding="utf-8")
PY
cargo build --locked -p ashe-cli
valgrind --tool=dhat --dhat-out-file=benchmarks/results/<variant>.raw.json target/debug/ashe check target/dhat/generic_unique-1024.ashe
```

Run this in matched Fedora containers/toolchains for each source variant, preserve each raw profile, and summarize DHAT's total bytes/blocks and maximum live heap. The checked-in [same-container visiting-set comparison](results/fedora45-x86_64-container-dhat-owned-storage-visiting-set-20261217.json) found 118,668 fewer bytes and 1,023 fewer blocks after reusing the existing predicate's scratch set; maximum live heap was unchanged. The accompanying [macOS ARM64 interleaved report](results/macos-arm64-ownership-visit-set-interleaved-20261217.json) records exact output hashes, randomized paired order, latency, stage times, and RSS. It does not establish native Fedora latency or lower peak RSS. The [`ownership drop-rewrite fast path DHAT comparison`](results/fedora45-x86_64-container-dhat-ownership-fastpath-20261217.json) uses matching Fedora 45 x86_64 container builds for the pre-fast-path parent and `a33eced`; it measures the marker and visitation-scratch changes together, not as separately attributable effects.

For the separate LLVM text-buffer capacity experiment, see the [macOS interleaved comparison](results/macos-arm64-emission-capacity-interleaved-20261217.json) and [Fedora container DHAT summary](results/fedora45-x86_64-container-dhat-emission-capacity-20261217.json) with its before/after raw profiles. The Linux container ran under x86_64 emulation on Apple Silicon. A different module-level reserve candidate was discarded after six interleaved workloads showed no significant CLI change and DHAT reported higher allocation traffic and peak live heap; see the [timing](results/macos-arm64-module-reserve-interleaved-20261217.json) and [DHAT summary](results/fedora45-x86_64-container-dhat-module-reserve-20261217.json).

The LLVM codegen predicate uses an emitter-local visiting set, cleared and reused for each managed-storage query. Its bounded comparison uses the same 1,024-specialization fixture as [`macOS ARM64 timings`](results/macos-arm64-codegen-owned-storage-scratch-interleaved-20261217.json) and the [`Fedora 45 x86_64 DHAT summary`](results/fedora45-x86_64-container-dhat-codegen-owned-storage-20261217.json), with both [before](results/fedora45-x86_64-container-dhat-codegen-owned-storage-before-20261217.raw.json) and [after](results/fedora45-x86_64-container-dhat-codegen-owned-storage-after-20261217.raw.json) profiles. The container is x86_64 emulation on Apple Silicon and is not native Fedora performance evidence.

For version comparisons, run both versions on the same host, source fixtures, tool versions, and profile. Keep raw samples and report medians, p95, and a 95% bootstrap interval for median differences; do not treat overlapping/noisy measurements as a confirmed regression. See [`../docs/performance.md`](../docs/performance.md#v02-investigation-and-proposed-regression-budget) for the current investigation and a proposed, not yet approved, budget.

Measure Rust workspace compilation separately from Ashe source compilation. The Cargo harness builds a temporary copy of the workspace with isolated target directories, records empty-target cold builds, no-op warm builds, and rebuilds after touching one parser source file without changing its contents:

```sh
python3 benchmarks/measure_cargo_build.py --repeats 5 --output benchmarks/results/macos-arm64-cargo-build.json
# Compare a tagged release with the current committed workspace:
python3 benchmarks/measure_cargo_build.py --revision v0.1.0 --repeats 5 --output benchmarks/results/macos-arm64-v0.1.0-cargo-build.json
```

Cold means Cargo artifacts are absent; registry and operating-system caches remain warm. The parser invalidation sample measures the rebuild graph from `ashe-parser` through its dependents. RSS reports Cargo process usage and does not sum concurrent `rustc` processes. The source hash covers workspace manifests and crate files copied from the recorded Git commit; uncommitted and ignored files cannot silently enter the measured workspace. A workspace-local `.cargo/config.toml` is fingerprinted separately because it is host configuration, not compiler source. The script does not modify source files in the checkout. Compare reports only with matching source hashes, Cargo configuration fingerprints, host class, and toolchain versions.

## Experimental LLVM coroutine probe

The v0.4 architecture probe uses [`fixtures/runtime/llvm_coroutine_probe.cpp`](fixtures/runtime/llvm_coroutine_probe.cpp) to inspect LLVM coroutine lowering and [`fixtures/runtime/explicit_state_machine_probe.c`](fixtures/runtime/explicit_state_machine_probe.c) to compare a hand-written frame/state/drop shape. Both Debug and Release runs must print `dropped`, `resumed`, `dropped`. Run `bash scripts/probe-llvm-coroutines.sh`; it requires `clang++`, `clang`, and `opt` from a compatible LLVM installation. These probes inform the lowering design only; they are not Ashe feature tests or v0.3 release gates.

## Checked-sum runtime comparison

`fixtures/performance/{ashe,rust,swift}/checked_sum.*` implements the same 100,000,000-iteration integer sum in all three languages. Ashe ordinary arithmetic is checked by the compiler and traps on overflow; rebuild optimized programs before comparing after source changes. Historical measurements in [`checked-sum-runtime-macos-arm64.json`](results/checked-sum-runtime-macos-arm64.json) predate the current source fixture. Run measurements with five warmups and 30 samples per installed binary. All versions must print `4999999950000000`. The report includes per-sample timings, peak RSS, toolchain data, source and binary hashes. It does not measure compile time, allocations, or native Fedora performance.

## Tokenizer comparison

`fixtures/tokenizer/` contains five single-file tasks in Ashe, Julia, Kotlin, Lua, Python, Ruby, Rust, and Swift. `summary` is a scalar arithmetic baseline; `invoice` sums line-item tuples and applies an optional coupon fallback, using ordinary checked array subscripting and optionals in Ashe; `generics` passes integer and string arrays through one inferred generic identity function; `array_copy` appends to a copied array and checks that the original value is preserved; `protocols` reads a required identifier through a protocol-constrained generic function. Each task has canonical, compact, and commented forms. `validate_tokenizer_fixtures.py` runs every installed toolchain and requires identical output per task. Missing toolchains are recorded as skipped. Its report includes task and source hashes, tool versions, the Ashe CLI version, and the Ashe binary hash for exact build identification.

The counter reuses pinned `tiktoken` and Hugging Face `tokenizers` implementations. The first run needs network access to fetch tokenizer assets; downloaded assets are cached and hash-verified. Versions, licenses, tokenizer revision, and asset hash are in `tokenizer-lock.json`; Python dependency hashes are in `requirements-tokenizers.txt`. Reproduce on macOS or Linux with Python 3.10+:

```sh
python3 -m venv /tmp/ashe-tokenizer-venv
/tmp/ashe-tokenizer-venv/bin/python -m pip install --require-hashes -r benchmarks/requirements-tokenizers.txt
cargo build -p ashe-cli
/tmp/ashe-tokenizer-venv/bin/python benchmarks/validate_tokenizer_fixtures.py --output benchmarks/results/tokenizer-validation.json
/tmp/ashe-tokenizer-venv/bin/python benchmarks/count_tokens.py --output-json benchmarks/results/token-counts.json --output-csv benchmarks/results/token-counts.csv
/tmp/ashe-tokenizer-venv/bin/python benchmarks/count_async_tokens.py --output benchmarks/results/token-counts-v0.4-async.json
```

The v0.4 cross-language snapshot is reproducible with `python benchmarks/count_tokens.py --no-cache --output-json benchmarks/results/token-counts-v0.4-reference-baseline-20261217.json --output-csv benchmarks/results/token-counts-v0.4-reference-baseline-20261217.csv` using the pinned virtual environment and tokenizer asset cache. The five manifest tasks share exact expected stdout; the [validation report](results/tokenizer-validation-v0.4-reference-baseline-20261217.json) records executable evidence and source hashes. On this macOS ARM64 host, Ashe, Python, Ruby, Rust, and Swift passed all 20 variants each; Julia, Kotlin, and Lua were skipped because their toolchains were unavailable. Each token record includes token count, Unicode source characters, physical lines, nonblank non-comment code lines, source hash, and tokenizer identity. Compare matching task and variant records; the finite fixture corpus does not establish general language capability or total development cost.

The async-specific report counts the approved async fixtures individually using the same pinned tokenizer assets and identities. It does not measure generation quality or repair cycles.

The validator checks output equivalence, not performance. A shared manifest defines recognized languages, tasks, output, variants, and file extensions; both validation and token counting reject unknown or missing fixtures, wrong extensions, and invalid UTF-8 so malformed names cannot silently disappear from results. Run fixture-manifest unit tests with `python3 -m unittest discover -s benchmarks -p 'test_*.py'`. On macOS ARM64, Ashe, Python, Ruby, Rust, and Swift passed all 20 variants each; Julia, Kotlin, and Lua were unavailable. Token counts are one record per file and pinned tokenizer identity, with source and vocabulary hashes. The report contains 480 records (160 files × three tokenizer identities). For the canonical `generics` task, `cl100k_base` counts are Ashe 120 (the Qwen Hugging Face tokenizer gives Ashe 122), Julia 55, Kotlin 73, Lua 64, Python 54, Ruby 53, Rust 80, and Swift 64. For canonical `protocols`, they are Ashe 69, Julia 45, Kotlin 69, Lua 66, Python 82, Ruby 57, Rust 95, and Swift 64. These are syntax comparisons, not equivalent static guarantees: Python expresses a structural `Protocol` in annotations but does not enforce it at runtime; Julia's abstract type constraint does not check a required property; Ruby and Lua use dynamic conventions without static conformance checks. The `array_copy` task checks only one shallow scalar-array copy and append; Ashe and Swift use copy-on-write, Rust clones its vector, and other examples copy explicitly. It does not measure those strategies' speed or memory use, nor establish general ownership or nested-value correctness. Fixture results are design signals, not evidence of an overall language advantage or a complete AI-development cost. The task set still does not measure HTTP/JSON, async, modules, or multi-file projects. Counts are not summed across file boundaries.

Recorded performance artifacts: macOS ARM64 [`check`](results/macos-arm64-check.json), [`build debug`](results/macos-arm64-build-debug.json), [`run debug`](results/macos-arm64-run-debug.json), [`build release`](results/macos-arm64-build-release.json), and [`run release`](results/macos-arm64-run-release.json); Fedora 44 x86_64 Docker under emulation [`check`](results/fedora44-docker-x86_64-check.json), [`build debug`](results/fedora44-docker-x86_64-build-debug.json), [`run debug`](results/fedora44-docker-x86_64-run-debug.json), [`build release`](results/fedora44-docker-x86_64-build-release.json), and [`run release`](results/fedora44-docker-x86_64-run-release.json). Tokenizer artifacts: [`tokenizer-validation-macos-arm64.json`](results/tokenizer-validation-macos-arm64.json), [`token-counts.json`](results/token-counts.json), [`token-counts.csv`](results/token-counts.csv), and the [v0.4 exact-output validation](results/tokenizer-validation-v0.4-reference-baseline-20261217.json), [cross-language source baseline](results/token-counts-v0.4-reference-baseline-20261217.json), and [async Ashe counts](results/token-counts-v0.4-async-20261217.json). Current task-block smoke samples are [`macOS ARM64 Debug`](results/macos-arm64-v0.4-task-block-run-debug-20261216.json) and [`Release`](results/macos-arm64-v0.4-task-block-run-release-20261216.json); they include five warmups, 30 checked executions per fixture, exact output verification, and raw timing/RSS samples. CLI reports use separate files for each mode/profile; compare only matching fixture hashes and toolchain metadata, and do not compare emulated Fedora results directly with native macOS.

To collect native Fedora results with the same fixtures and measurement counts, run `bash scripts/measure-fedora-performance.sh` from any checkout. It builds the CLI locally and writes a timestamped report directory under `benchmarks/results/` containing `check`, debug/release `build`, and debug/release `run` JSON files. The report metadata records the commit, Fedora version, machine architecture, and Rust/Clang versions; it accepts the distribution-provided Clang and records its exact version, so compare only matching toolchains. It refuses to label non-Fedora, container, or virtual-machine runs as physical Fedora; the script's environment checks are validated in Fedora Docker.

For the full v0.1 closure, use `bash scripts/close-v0.1-fedora.sh`. After all Fedora checks and both benchmark harnesses pass, it creates timestamped CLI and Cargo JSON paths and commits only those artifacts; it does not push. The Cargo report records workspace source SHA-256 separately from the optional workspace `.cargo/config.toml` fingerprint.

For the experimental IO2.5-B index comparison and diagnostic counters, see [`docs/IO2.5_SCALE_STUDY.md`](../docs/IO2.5_SCALE_STUDY.md#io25-b--índices-de-identidad-y-perfil-diagnóstico-2026-12-23) and the `macos-arm64-io2-5-*.json` artifacts. These local results identify a remaining quadratic frame lookup and are not a linear-scaling claim or an integrated baseline.

## IO3-B1 diagnostic profile

The IO3-B1 hardening branch recorded [`macos-arm64-io3-b1-hardening-diagnostic-2026-12-24.json.gz`](results/macos-arm64-io3-b1-hardening-diagnostic-2026-12-24.json.gz). Its uncompressed JSON SHA-256 is `645a2f36fcf3d63ad23b71aeb80cdd6dcb80350aae4674cd92a6b36481d3108e`; the deterministic gzip SHA-256 is `f07748d71f77822d2602c28f0459c170fc7a66db6d66799b5a1c6c0d7841fdf1`. Verify the former with `gzip -dc benchmarks/results/macos-arm64-io3-b1-hardening-diagnostic-2026-12-24.json.gz | shasum -a 256`. It is tied to integrated base commit `88f30f3dbd897a669bcc656415b76b41b5398a73` plus hashes of six measured source files and each generated source/LLVM artifact in the JSON. `working_tree_dirty=true` is retained as provenance; this is not a production-build benchmark. Host/toolchain: macOS ARM64, Rust 1.99.1, Homebrew Clang 22.1.8. Three compile samples were collected at each of 1, 2, 4, 8, 16, 32 and 64 generated HTTP tasks.

The compile sweep uses generated source with one task expression per request. It therefore measures program growth as well as the compiler: for 1→64 requests, source is 3,372→17,806 B, emitted LLVM is 44,659→16,394,333 B and LLVM blocks are 193→81,148, while function count remains 23 at both endpoints. Median Ashe LLVM emission is 1.395→155.078 ms. Median Clang optimization/coroutine lowering is 86.2 ms at 1 and 128.1 s at 64; C compilation is 287→299 ms and native linking 176→262 ms. This is a strong measured association with the unrolled fixture shape in this range, not a general compiler complexity claim.

The separate runtime sweep changes requested concurrency in the same compiled 64-task binary and repeats each value 40 times. Provider HTTP admission caps the actual workload at 32: requested 32 and 64 each admit 32 and reject 32. At 32 admitted, internal wall and CPU medians are 3.254 ms and 3.370 ms, process peak RSS median is 10,288 KiB, and positive wake-to-resume samples are p50 11.125 μs/p95 23.583 μs (1,280 events). Zeros from rejected operations are excluded; p99 is omitted because the sample design is 40 rounds and is not a robust tail estimate. This workload includes immediate rejection paths at 64 and is not equivalent to a program declaring only 32 operations.

Phase columns distinguish source generation, parse (which includes the internal lexer), semantic analysis, lowering (which includes specialization), LLVM emission, archive stage, C compilation, Clang optimization/coroutine lowering, native code generation and linking. Do not add overlapping/non-additive phase values. Process peak RSS is a process-level measurement, not provider-owned memory. Provider byte counters measure logical URL plus response reservations and do not include allocator slack, TLS/HTTP parser buffers, socket/kernel memory, or buffers after transfer to the consumer. Instrumentation is diagnostic and may perturb timings. Full interpretation is in the [IO3-B1 report](../docs/releases/v0.9-IO3-B1-report.md).

## IO3 async compiler scaling

[`profile_async_codegen.py`](profile_async_codegen.py) compares synchronous unrolling, async calls without suspension, static and looped awaits, taskgroup fanout/nesting, owned cleanup, and fallible children at sizes 1, 2, 4, 8, 16, 24, 32, 48 and 64. It keeps source/LLVM hashes and samples, runs every selected source with the default CLI profile before measuring it and checks exit status, exact stdout and empty stderr, and records separate frontend, semantic, lowering and LLVM emission times. The historical matrix has three samples per shape and five for the focal case. The [revalidation](results/io3-async-revalidation.json.gz) used five rounds for every case. See the [investigation report](../docs/IO3_ASYNC_COMPILATION_SCALING.md) for root cause, stage curves, Clang per-pass profiles, toolchain limits and the proposed regression.

The final 64-child shared-cleanup rerun for PR #71 is [`async-cleanup-final-64-20261226.json`](results/async-cleanup-final-64-20261226.json). It records three interleaved Clang `-O2` pairs, exact source and LLVM hashes, optimized output hashes, full Debug/Release CLI build size and timing, and the candidate's five compiler-stage samples. Six compressed Clang per-pass reports accompany it. The production CLI emits DWARF in both profiles, so cleanup sharing is disabled there to preserve stepping; the large compile-time reduction applies to the no-DWARF emitter path.

Build the CLI and internal LLVM emitter with the same compiler checkout, then run:

```sh
CARGO_TARGET_DIR=/tmp/ashe-async-scale-target \
  cargo build -p ashe-cli --locked --bin ashe --example emit_llvm_fixture

PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
python3 benchmarks/profile_async_codegen.py \
  --binary /tmp/ashe-async-scale-target/debug/ashe \
  --emitter /tmp/ashe-async-scale-target/debug/examples/emit_llvm_fixture \
  --sizes 1,2,4,8,16,24,32,48,64 --repeats 3 \
  --output /tmp/ashe-async-scale-matrix.json
```

The optional `--clang-profile-size 64` runs one expensive Clang `-O2 -ftime-report=per-pass` diagnostic and captures optimized LLVM counts and a compressed raw report. It is not a repeatable latency benchmark. The compact full sample artifact is [`macOS ARM64 async compilation scale`](results/macos-arm64-io3-async-compilation-scale-2026-12-25.json.gz); inspect it with `gzip -dc <file.json.gz | jq .`.

## Cleanup scaling on Linux (roadmap unit A2)

`measure_cleanup_scaling.py` measures how cleanup code grows with calls, awaits and live
values, `tabulate_cleanup.py` prints the full tables, and `probe_cleanup_cause.py` runs the
follow-up controls. Run them inside a memory-limited Linux cgroup. Method, commands and
results: [`docs/research/A2_CLEANUP_LINUX_BASELINE.md`](../docs/research/A2_CLEANUP_LINUX_BASELINE.md).
