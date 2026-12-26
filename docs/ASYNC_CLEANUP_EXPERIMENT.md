# Sharing cancellation tails in the LLVM emitter

Local prototype based on cd4f5e6d7eebf1314656626e11e989c51b99d5a3, including CORE #66. The separate fallible join change in #70 is absent. No change to error selection, ConversionError, runtime, calling conventions or grammar.

## Safety boundary

Each await still cancels its specific future before branching to the common tail. Only edges with the same registered owners and active groups reuse a label. The label belongs to one FunctionEmitter. New owned bindings (including temporary futures), group push/pop and restoration of the unsafe expression environment discard the cached label. The tail uses existing storage, entry-initialized flags and queue operands that dominate the corresponding await region. Moves update the live flag at runtime. Child cleanup retains reverse order, queue finish and destruction, followed by reverse owned cleanup and final suspension. No new runtime flag, table or raw pointer is stored. A future change that restores bindings or changes a queue must also invalidate the label.

This combines identical block sharing with a shared suffix after edge-specific cancellation. A single universal tail would need new group initialization state. Helper calls would require exposing frame-local storage. A general suffix graph is unnecessary for this fixture. The single cached label deliberately gives up sharing across different registered sets. The 64-child throws shape still emits 16,753,373 bytes versus 32,640,056 initially. Error edges still invoke emit_taskgroup_exit_cleanup through function_errors.rs. Direct sequential awaits introduce new temporary owners. Neither case has a general linear bound. When debug metadata is enabled, both await and error cleanup sharing are disabled so each source location keeps its own cleanup block.

### Cache validity and invalidation audit

`await_cleanup` is reusable only while the generated cancellation suffix has the same ordered owned-binding registry, the same active taskgroup stack and queues, and the same final-suspend destination. Runtime ownership changes are safe within that shape because cleanup branches on the existing per-binding live flags. The particular awaited future is cleaned before branching to the suffix and is therefore not part of the cached state.

The audited mutation paths are `register_owned_binding` in `function_core.rs` (all source bindings, parameters, error bindings, and async future temporaries), taskgroup push/pop in `function_async_taskgroup.rs`, and unsafe-block restoration of locals, ownership flags, binding order, and async children in `function_expressions.rs`. Each clears the cached label. Taskgroup registration also changes its queue and clears it before the push. Ordinary scope exit and `Drop` update runtime live flags without changing the registry or order, so they do not need invalidation. Moves likewise update the live flag dynamically. Partially initialized owned bindings have entry-initialized false flags, and their registered shapes invalidate the cache. Early returns and generated suspension states use the same frame cleanup path and do not change the suffix while it is cached.

No separate invalidation abstraction was added. The three mutation sites are small and explicit. The regression `ownership_changes_between_awaits_get_distinct_cleanup_tails` exercises newly registered arrays, strings, an owned struct, an enum payload, and an initialized optional across three suspension points. It checks each cancellation point through the allocation-tracking execution helper. Uninitialized optional cleanup, partially initialized aggregate failures, and dynamic race/shutdown outcomes are not expressible by this fixture's current language path; they remain covered by existing ownership/provider suites where supported, and unsupported language constructs are not claimed here.

Builds that emit DWARF, including both CLI Debug and Release, do not reuse await or error cleanup tails. The liveness regression verifies one cleanup block per await when debug locations are present, while the non-debug structural fixture verifies reuse. This keeps source stepping tied to the await that owns each cancellation edge. LLDB resolved and stepped the final candidate at the await and following source line, and resolved the `destroy` symbol. The inspected program completed its await before `destroy`; this is not evidence that LLDB dynamically traversed cancellation cleanup.

## Measurements

macOS ARM64, Rust 1.99.1, Clang 22.1.8. Use the taskgroup_async_child_await_all generator from #67. Each row passed native output verification and opt -passes=verify. Sizes above 64 were run only on the prototype. Each module has 20 functions. The parent now has one cancellation tail plus a separate tail in fetch. The regression counts emitted blocks before LLVM optimization and requires less than 3x growth on doubling and one tail in the single-awaiting-function fixture.

| N | Original bytes | Shared bytes | Original blocks | Shared blocks |
|---:|---:|---:|---:|---:|
|1|35183|35277|180|182|
|2|55541|48303|287|251|
|4|118080|74418|615|389|
|8|334299|126676|1727|665|
|16|1129063|232749|5775|1217|
|24|2419397|340547|12255|1769|
|32|4221834|448522|21167|2321|
|48|9303601|664426|46287|3425|
|64|16354554|880410|81135|4529|
|128|—|1748822|—|8945|
|256|—|3526201|—|17777|
|512|—|7092269|—|35441|

At 64, instruction lines fell from 265033 to 14925. Median emission over three runs was 111.95 vs 7.05 ms. Clang -O0 lowered the three frame allocations to 64, 120 and 6768 bytes in both versions. Debug executable size was 6552824 vs 2851320 bytes. Six alternating Debug build pairs gave medians of 10.654 vs 0.736 seconds and peak RSS 2620645376 vs 106872832 bytes. The one-child builds took 582 vs 541 ms. The synchronous 64-statement control took 184 vs 184 ms with identical raw IR. One isolated Clang -O2 IR optimization per variant took 190.716 vs 0.818 seconds at 64. Concurrent machine activity and a single sample preclude a stable speedup estimate. This is a different workload from historical HTTP timings.

### Final HEAD rerun, 2026-12-26

The final HEAD `bf24d2bfa3e86a9b0ff6c0ff7af27e27d63f2440` was compared with main `411995b62d6652314f03ef11a96a269ae54c6f33` on the exact 64-child `taskgroup_async_child_await_all` source generated by `profile_async_codegen.py`. Source SHA-256 is `ecc8b2b621ac6bade013792226846856832b1b922bfd6ec9552b6c442e0249f7`; both `ashe run` commands exited 0, wrote `2080\n`, and left stderr empty. Both input modules passed `opt -passes=verify`.

| Metric | Main baseline | Final #71 | Evidence |
|---|---:|---:|---|
| Text LLVM bytes | 16,354,554 | 880,410 | SHA-256 `42ac9c4f…c9f4397` / `7092aed4…eb8de55b` |
| Basic blocks | 81,135 | 4,529 | 20 functions in each module |
| Instructions | 265,033 | 14,925 | counted before LLVM optimization |
| Clang `-O2` wall time, 3 interleaved samples, p50 | 127.305 s | 1.084 s | each variant's optimized LLVM SHA was stable across its three runs |
| Optimized LLVM bytes | 25,662,254 | 1,793,378 | SHA-256 `67bf6a49…3880a662` / `cba97d94…be59314` |
| Full CLI Debug build, one sample | 13.496 s | 12.802 s | executable 6,552,808 / 6,536,296 bytes |
| Full CLI Release build, one sample | 145.822 s | 145.421 s | executable 3,889,864 bytes in both |

The paired raw Clang reports and exact sample hashes are in [`async-cleanup-final-64-20261226.json`](../benchmarks/results/async-cleanup-final-64-20261226.json); the six per-pass reports are stored alongside it. The candidate also had five output-validated `check` samples with median process RSS 8,929,280 bytes and median LLVM-emission stage 9.45 ms. These `check` samples use the no-DWARF emitter path.

The full CLI build measurements explain the limit: `build` emits DWARF in both profiles, and this prototype deliberately disables sharing there to preserve source stepping. The large Clang improvement is therefore limited to the no-DWARF emitter path and does not reduce full CLI Release build time in this fixture. Debug/Release binaries ran with the same exact output. The final code did not change the runtime; the earlier 100-pair cancellation/runtime results above remain evidence for the non-DWARF cleanup path. This rerun did not repeat that runtime campaign or measure allocator-wide counts or hardware counters. The three Clang samples are enough to report p50, not tail percentiles or a confidence interval.

## Runtime

The Tokio cancellation fixture uses 16 awaited timers, 16 long timers cancelled after one barrier timer, and the same instrumented bridge for both emitters. Every run checked 17 completions, 16 cancellations, 33 handle releases and zero wrong-thread resumes. A first 20-pair pilot had higher pooled wake latency in the candidate. The follow-up added cancellation timestamps and used one warm-up pair and 100 alternating pairs. The interval is the percentile bootstrap of the median paired difference with 5000 resamples and seed 67. Wake is the median within each process. Cancellation includes work from the first cancel callback through release in the catch path. Shutdown uses bridge metric 24. Throughput includes intentional timer delays.

| Metric | Original median | Shared median | Paired delta 95% interval |
|---|---:|---:|---:|
| Wake to resume, µs |58.81|56.77|−7.00 to +0.33|
| Cancellation, µs |219.5|224.5|−10 to +11|
| Shutdown, µs |122.08|125.37|−5.71 to +4.81|
| Process CPU, µs |981.5|970|−37 to +14.5|
| Peak RSS, bytes |2834432|2785280|−49152 to −32768|
| Completed timers/s |132.93|132.80|−0.19 to +0.05|

The measurements do not rule out small regressions. No hardware instruction count, allocator-wide allocation count, dynamic fanout scaling claim or Fedora performance result. The scope is a prototype for review only.

## Validation and sample key

[Raw samples](../benchmarks/results/async-cleanup-prototype.json.gz) use base/clean or 0/1 for baseline/prototype. pair67 contains the structural sweep (em in ns, build in seconds), 20 alternating execution pairs at 1, 16 and 64, and isolated opt timings. buildpair67 contains six fresh output builds per variant per control. timer67 and timer100 contain the pilot and follow-up with round zero excluded from estimates. alloc67 records three additional diagnostic pairs. Replacing only the generated module's malloc/free declarations and uses with counting wrappers produced 68 calls, 6240 requested bytes and 68 non-null frees in each process. This excludes Rust, C runtime and allocator overhead.

To reproduce the structural test run `cargo test -p ashe-cli --locked --test async_frame_liveness`. For full sweeps use the #67 emitter and generator with each compiler build, default Debug CLI, and Clang 22 first on PATH. For runtime pairs use cancellation_source(16,16) from tokio_cancellation_scale.rs, explicitly await completed_0 through completed_15 before leaving the first taskgroup and compile both modules with the same build_real_bridge_consumer fixture at -O2 and ASHE_IO2_BENCH_INSTRUMENT=1. The extra timing probes were local diagnostics.

Local workspace passed 701 tests with five ignored using CARGO_NET_OFFLINE=true after two sidecar tests initially resolved an uncached proc-macro2 version. The expanded six-test frame suite passed separately, including forced cancellation at each of three distinct temporary states and three sites sharing one tail. Workspace Clippy with warnings denied, formatting and diff checks passed. The IO3-B1 report's focused GET metric case passed once each under address and thread sanitizers on the real bridge with 17 tests filtered. UBSan covers Clang's C instrumentation. These runs do not establish exhaustive sanitizer coverage of all state transitions. No production adoption is requested.
