# Performance and AI benchmarks

## v0.5 Ecosystem Foundation package baseline (macOS ARM64, 2026-12-18)

The package fixture in [`benchmarks/fixtures/packages/v0.5-foundation/`](../benchmarks/fixtures/packages/v0.5-foundation/) compiles one module importing all three bundled `Std` modules and runs two isolated integration tests. Exact stdout, empty stderr, successful status, and lockfile consistency were checked on every warmup and sample. Measurements used 2 warmups and 15 samples with the existing [`measure_cli.py`](../benchmarks/measure_cli.py) for package `build` and [`measure_package_test.py`](../benchmarks/measure_package_test.py) for `ashe test --locked`.

Host: macOS 27.2.1 ARM64; Rust/Cargo 1.99.1; Clang 22.1.8; Python 3.14.7. These reports were captured from the in-progress v0.5 worktree based on HEAD `e357696`, before its changes could be committed. The binary SHA-256 and fixture/source hashes are recorded in each report.

| Operation | p50 | p95 | p50 peak child RSS | Artifact |
| --- | ---: | ---: | ---: | ---: |
| Package `build` Debug | 238.95 ms | 244.37 ms | 45.00 MiB | 34,968 bytes |
| `ashe test --locked` (2 cases) | 596.92 ms | 629.14 ms | 45.06 MiB | — |

Reports: [`package build`](../benchmarks/results/macos-arm64-v0.5-package-build.json) and [`package test`](../benchmarks/results/macos-arm64-v0.5-package-test.json). RSS is the peak child process usage reported by POSIX `RUSAGE_CHILDREN`; it is not an aggregate of simultaneously live parent and descendants. This is a reproducible first package baseline, not a comparison against a previous ecosystem implementation or a performance release gate. No Fedora performance numbers were collected; Fedora container evidence covers functional validation only. A matched cross-platform performance comparison is outside the v0.5 checklist.

Measure cold/warm compilation, incremental builds, peak RSS, runtime, startup, binary size, and memory usage. Compare equivalent programs with Rust and Swift. Record hardware, OS, toolchain, flags, workload, repetitions and variability.

The nine-layer compilation and optimization strategy audit is in [`COMPILATION_OPTIMIZATION_STRATEGY.md`](COMPILATION_OPTIMIZATION_STRATEGY.md). Its benchmark identities remain historical to IO2-1a `985a904`; its status was reconciled after IO2-1b integration. It does not commit new compiler profiles or optimizations.

## Post-v0.4 optimization audit (2026-12-17)

The first audit baseline used reference commit `ae0ec307` on macOS 27.2 ARM64, Rust/Cargo 1.99.1, Clang 22.1.8, and Python 3.14.7. Stage measurements covered source read, lexer, parser, semantics, ownership, IR lowering, monomorphization, LLVM text emission, and Clang/link where applicable. Separate Cargo cold, warm, and parser-invalidation measurements are retained in [`macOS ARM64 baseline artifacts`](../benchmarks/results/). The machine had no allocation profiler available: `xctrace` was rejected by system policy, so this audit does not claim an allocation-count result.

Two measured changes are retained. A `HashMap` index avoids linear scans when reusing generic specializations, while the source-ordered vector remains authoritative for deterministic output. On the 1,024-specialization fixture, semantic p50 improved from 37.515 to 25.411 ms (-32.3%) and full `check` from 124.356 to 112.379 ms (-9.6%); the 64-specialization case regressed slightly, so this is not a universal small-input win. Separately, metadata-free LLVM emission for `check` reduced `llvm_emission` p50 from 0.273 to 0.199 ms (-27.1%) on one fixture. Repeated controls varied from 5.19 to 6.28 ms total process latency, compared with 5.92 ms for the latest metadata-free run; the data does not establish a user-visible latency improvement. RSS was 32 KiB lower than the first baseline, which is too small to claim as a meaningful memory reduction. `build` and `run` retain debug metadata. Raw check samples: [`before`](../benchmarks/results/macos-arm64-post-v0.4-check-dwarf-baseline-20261217.json) and [`after`](../benchmarks/results/macos-arm64-post-v0.4-check-no-dwarf-20261217.json).

The token baseline counts five task families across Ashe, Julia, Kotlin, Lua, Python, Ruby, Rust, and Swift with pinned tiktoken 0.14.0 (`cl100k_base`, `o200k_base`) and Hugging Face Tokenizers 0.23.3/Qwen2.5-Coder vocabulary. In un-commented canonical variants, the mean `cl100k_base` count per task was Ashe 94, Julia 58, Kotlin 75, Lua 82, Python 67, Ruby 55, Rust 83, and Swift 69. Mean source sizes ranged from 187 to 329 bytes, and mean code lines from 6.4 to 12. These are generated task samples, not proof of productivity or a language ranking; only Ashe, Python, Ruby, Rust, and Swift had locally validated executable outputs. Preserve this baseline and do not change public syntax from token counts alone. See [`token count baseline`](../benchmarks/results/token-counts-v0.4-reference-baseline-20261217.json) and [`execution validation`](../benchmarks/results/tokenizer-validation-v0.4-reference-baseline-20261217.json).

The full finding classification, runtime/LLVM review, interoperability gaps, limits, and gate closure are in [`POST_V0.4_AUDIT.md`](POST_V0.4_AUDIT.md). Native Fedora results supplied by the user close prior release checks, but this new branch's final source was not run on native Fedora hardware; distinguish container validation from physical-host performance evidence.

## v0.1 release threshold

Because v0.1 is the first Ashe release stage, its performance gate establishes a reproducible baseline; it does not compare against a nonexistent Ashe release or impose an unapproved regression threshold. On native Fedora 45 x86_64, run `bash scripts/close-v0.1-fedora.sh`. It reruns full Fedora validation, collects CLI and Cargo baselines into timestamped paths, then commits only those generated reports. It never pushes; push the resulting commit when ready. Preserve host, OS, tool versions, source hash, correctness output, samples, p50/p95, peak RSS, and executable size. The CLI script runs 2 warmups, then 30 check/run samples and 10 build samples per fixture/profile. The Cargo script collects five samples each for empty-target, warm no-op, and parser-source invalidation builds. CLI JSON records the current commit, compiler and fixture hashes, and installed Clang version (Fedora 45 uses 23.1.6); the Cargo report includes the commit and source-tree hash. Compare results only for matching toolchains. Docker and VM data verify portability only; they do not satisfy the native Fedora performance gate. The v0.1 gate requires an actual Fedora host run, not an Ashe-versus-Rust/Swift ranking.

## macOS ARM64 CLI baseline (2026-12-15)

Refreshed on the current worktree on macOS 27.2.1 ARM64 with Rust 1.99.1, Python 3.14.7, and Clang 22.1.8. It uses four small single-file fixtures, two warmups, 30 samples for `check`/`run`, and 10 samples for full `build`. These are warm-host smoke measurements, not comparisons against Rust/Swift or a previous Ashe release.

| Mode / profile | p50 latency across fixtures | p50 peak RSS | Binary size |
| --- | --- | --- | --- |
| `check` | 4.83–5.08 ms | 3.50–3.84 MiB | — |
| `build` debug | 172.86–178.52 ms | 44.91–45.11 MiB | 35.8–36.0 kB |
| `build --release` | 174.70–188.11 ms | 44.97–45.12 MiB | 34.0–34.3 kB |
| native `run` debug | 3.17–3.64 ms | 1.61–1.64 MiB | 35.8–36.0 kB (build setup) |
| native `run --release` | 3.22–3.40 ms | 1.61–1.64 MiB | 34.0–34.3 kB (build setup) |

The timing reports retain all per-fixture samples, hashes, p95, toolchain metadata, RSS samples, and executable sizes in [`benchmarks/results/`](../benchmarks/results/). `check` now includes lowering and LLVM IR emission, and this measurement was refreshed for that pipeline. RSS uses POSIX child resource accounting: it reports the largest resident set observed for the command/children, not the sum of their simultaneous memory. The 100,000-iteration fixture checks native loop execution and result correctness; process startup still dominates these short runs. Ashe CLI compilation, allocation counts, native Fedora measurements, and broad equivalent Rust/Swift workloads remain outstanding; one checked-sum comparison is recorded below.

## macOS ARM64 Cargo build baseline (2026-12-16)

The workspace build baseline was refreshed on commit `3f9ac5c` on macOS 27.2.1 ARM64 with Rust/Cargo 1.99.1. The harness made five builds with empty Cargo target directories, then two warmups and five no-op rebuilds, followed by five rebuilds after touching `crates/ashe-parser/src/expressions.rs` in a temporary workspace copy. The source content was unchanged. Raw samples, peak RSS, source hash, commit, and tool versions are in [`macos-arm64-cargo-build.json`](../benchmarks/results/macos-arm64-cargo-build.json).

| Build state | p50 wall time | p95 wall time | p50 peak RSS |
| --- | ---: | ---: | ---: |
| Cold Cargo target | 1.92 s | 2.87 s | 240.9 MiB |
| Warm no-op | 30.0 ms | 31.4 ms | 21.5 MiB |
| Parser source invalidated | 332 ms | 334 ms | 97.4 MiB |

“Cold” means an empty Cargo target directory while Cargo registry and OS file caches are warm. One cold sample took 2.87 s while the remaining four were 1.89–1.93 s, so the reported p95 reflects that outlier. The incremental result covers this one parser-file invalidation graph, not an IDE query engine or arbitrary edit distribution. RSS is the Cargo process measurement from POSIX `RUSAGE_CHILDREN`; it does not sum concurrent Cargo and rustc memory. At collection time this was a macOS-only baseline; native Fedora data is now recorded below. Clean-machine cold-cache measurements remain outstanding.

The same harness also passes in Fedora 44 aarch64 Docker on the ARM64 macOS host with Rust/Cargo 1.100.1. Five samples give p50/p95 1.67/1.77 s for empty Cargo targets, 15.7/16.1 ms for no-op builds, and 381/414 ms after parser-source invalidation. The shared source hash matches the macOS report. These container timings validate portability and are retained in [`fedora44-docker-aarch64-cargo-build.json`](../benchmarks/results/fedora44-docker-aarch64-cargo-build.json); they are not native Fedora performance evidence and should not be compared directly with the macOS measurements.

The harness also completes on Fedora 44 x86_64 Docker under ARM64 emulation with Rust/Cargo 1.100.1 (three samples per state). Its source hash matches the macOS and aarch64 artifacts. The measurements are retained in [`fedora44-docker-x86_64-cargo-build.json`](../benchmarks/results/fedora44-docker-x86_64-cargo-build.json) as an architecture/portability check only; emulation makes its timings unsuitable for performance comparison, and it is not native x86_64 Fedora evidence.

## Current v0.1 closure baseline — macOS ARM64 (2026-12-16)

The baseline was refreshed after the ownership and temporary-tracking changes using the existing benchmark harnesses, macOS 27.2.1 ARM64, Rust/Cargo 1.99.1, Clang 22.1.8, and Python 3.14.7. Each CLI report uses 2 warmups, 30 `check`/`run` samples or 10 `build` samples per fixture. Cargo build measurement uses five samples per state. Raw samples and binary hashes are in the six linked JSON files below.

| Mode / profile | p50 latency across fixtures | p95 latency across fixtures | p50 peak RSS | Executable size |
| --- | ---: | ---: | ---: | ---: |
| `check` | 4.11–4.55 ms | 4.44–5.32 ms | 3.58–3.88 MiB | — |
| `build` Debug | 169.46–175.03 ms | 173.60–177.61 ms | 44.86–45.06 MiB | 35,432–35,640 B |
| `build --release` | 179.59–186.93 ms | 183.97–191.41 ms | 44.93–45.04 MiB | 33,960–34,072 B |
| `run` Debug | 3.47–4.22 ms | 5.71–8.19 ms | 1.62 MiB | 35,432–35,640 B (build setup) |
| `run --release` | 3.16–3.66 ms | 3.50–5.52 ms | 1.61–1.62 MiB | 33,960–34,072 B (build setup) |

The separate Rust workspace build harness reports:

| Build state | p50 / p95 | p50 peak RSS |
| --- | ---: | ---: |
| Empty target | 1.924 / 2.609 s | 241.4 MiB |
| Warm no-op | 30 / 33 ms | 21.4 MiB |
| Parser-source invalidated | 332 / 337 ms | 97.5 MiB |

Reports: [`check`](../benchmarks/results/macos-arm64-v0.1-closure-check.json), [`build Debug`](../benchmarks/results/macos-arm64-v0.1-closure-build-debug.json), [`run Debug`](../benchmarks/results/macos-arm64-v0.1-closure-run-debug.json), [`build Release`](../benchmarks/results/macos-arm64-v0.1-closure-build-release.json), [`run Release`](../benchmarks/results/macos-arm64-v0.1-closure-run-release.json), and [`Cargo builds`](../benchmarks/results/macos-arm64-v0.1-closure-cargo-build.json). This is a first-release baseline, not a previous-release comparison. Native Fedora measurements remain open.

## v0.2 investigation and proposed regression budget

The investigation used macOS 27.2.1 ARM64, Rust/Cargo 1.99.1, Clang 22.1.8, and identical `collections` and `performance` source fixtures for both compiler versions. The v0.1.0 tag (`c3d647e`) was extracted into a temporary tree and given measurement-only timers; the tag and v0.2 source semantics were not changed for the baseline. Raw reports preserve binary hashes, fixture hashes, source hashes, tool versions, samples, and phase timings: [v0.1 check](../benchmarks/results/macos-arm64-v0.1.0tag-instrumented-check-20261216.json), [v0.2 check](../benchmarks/results/macos-arm64-v0.2-matched-check-20261216.json), [v0.1 build](../benchmarks/results/macos-arm64-v0.1.0tag-instrumented-build-20261216.json), [v0.2 build](../benchmarks/results/macos-arm64-v0.2-matched-build-20261216.json), [v0.1 run](../benchmarks/results/macos-arm64-v0.1.0tag-instrumented-run-20261216.json), and [v0.2 run](../benchmarks/results/macos-arm64-v0.2-matched-run-20261216.json).

The earlier +17–27% CLI comparison did not reproduce with these matched fixtures and instrumentation. `check` p50 was 5.03/5.00 ms for v0.1 and 5.03/4.96 ms for v0.2; bootstrap 95% intervals for the v0.2 median delta were [-0.16, +0.12] ms and [-0.19, +0.12] ms. Native `run` p50 was 3.86/4.26 ms and 3.78/3.94 ms; its intervals were [-0.23, +0.08] ms and [-0.45, -0.22] ms. These short runs include process startup. Debug `build` p50 was 214.68/214.74 ms and 214.95/218.74 ms. The first fixture's median delta was +0.1% (95% interval [-3.11, +3.31] ms); the second was +1.9% ([-0.08, +6.40] ms). Clang/link accounts for about 207 ms of each build; Ashe lexing, parsing, semantic analysis, lowering, and LLVM emission together are below 1 ms for these small programs. The evidence does not support a 17–27% Ashe compilation regression on these shared workloads.

### Phase and scaling findings

The compiler timers separate source reading, lexing, parsing, semantic analysis, IR lowering, LLVM emission, Clang/linking, artifact promotion, and native execution. `semantic` includes type resolution, generic inference, and instance registration; it is not currently split into finer timers. A second family creates distinct struct types and generic `identity<T>` instances: 5-sample semantic p50 rose from 0.47 ms at 16 specializations to 1.51 ms at 64, 6.20 ms at 256, and 35.29 ms at 1024. The 4× increase from 256 to 1024 was 5.7×, not the 16× expected from quadratic scaling. This profile did not demonstrate a generic-resolution blocker, though it does not replace a deeper CPU/allocation profile. LLVM emission in that same workload fell from 1.30/10.57/140.13 ms on v0.1 to 0.80/2.50/9.29 ms on v0.2 at 16/64/256 specializations. The [v0.1 scaling](../benchmarks/results/macos-arm64-v0.1.0tag-instrumented-generic-scaling-20261216.json), [v0.2 scaling through 256](../benchmarks/results/macos-arm64-v0.2-scaling-mixed-20261216.json), and [v0.2 scaling at 1024](../benchmarks/results/macos-arm64-v0.2-scaling-generic-1024-20261216.json) reports retain the samples.

The cause was a demonstrated quadratic debug-location lookup in LLVM emission: each source offset rescanned the source prefix to count lines and Unicode columns. The one-pass source-position table in [`debug.rs`](../crates/ashe-codegen-llvm/src/debug.rs) fixes the repeated scan and has a Unicode line/column test. Assignment-only scaling confirms the change: at 256 bindings, LLVM emission dropped from 50.87 ms to 6.45 ms; at 1024 it dropped from 759.38 ms to 25.33 ms. This is an improvement to a pre-existing v0.1 path, not the cause of the initial v0.2 regression report.

The earlier Cargo report compared commit `f7a14b6` with v0.2, not the final v0.1.0 tag. The new `--revision` option reran the same five-sample harness against exact tag `c3d647e` and v0.2 commit `45857df`, with isolated targets, identical Cargo configuration, and Rust/Cargo 1.99.1. Cold-target p50 was 2.416 s for v0.1.0 and 2.396 s for v0.2 (-0.9%); warm no-op was 36.0 and 37.4 ms (+3.9%); parser invalidation was 401.2 and 403.2 ms (+0.5%). The p95 values were 2.877/2.469 s, 36.5/37.7 ms, and 404.5/407.8 ms respectively. Raw reports: [v0.1.0 tag](../benchmarks/results/macos-arm64-v0.1.0tag-cargo-build-20261216.json) and [v0.2 commit](../benchmarks/results/macos-arm64-v0.2head-cargo-build-20261216.json). These results do not reproduce the previous 20–25% delta. Cargo build time is the Rust compiler workspace build, separate from Ashe CLI latency and generated executable runtime; continue collecting it, but it is not a current regression blocker.

Exact stdout and stderr are checked by the measurement harness before results are recorded; `benchmark_fixtures` independently validates the checked-in programs. No v0.2 native Fedora performance comparison is claimed. This performance investigation alone does not establish a release blocker or close the other v0.2 gates.

### Proposed measurement and regression budget (not approved)

For each later stage, use at least 30 CLI samples per workload and 5 Cargo samples per build state, with warmups and matching host/toolchain/source fixtures. Report p50, p95, and a 95% bootstrap interval for median deltas. Flag a CLI regression for review when p50 rises at least 10%, its interval excludes zero, and the signal appears in at least two representative workloads; separately flag p95 increases above 15% or peak RSS above 10%. Normalize scaling results by source bytes or AST-node count when functional features add work. Keep build-time, source compilation, runtime, and artifact-size budgets separate. These numbers are proposals for future approval, not current v0.2 pass/fail gates; update the baseline when a stage adds measurable language work and explain its cost rather than silently widening limits.

## Current v0.1 closure baseline — Fedora 45 x86_64 native (2026-12-16)

Collected on physical Fedora Linux 45 Workstation Edition x86_64 with kernel 7.3.8, glibc 2.44, Rust/Cargo 1.100.1, Clang 23.1.6, and Python 3.15.2. The CLI reports measure commit `7e71afc`; Cargo's recorded source hash `bdb0740cc62474e7fb77815b0017dc7f6aff9886a2664cc2ab05f60b64cc4d41` matches that commit's archived workspace tree. CLI measurements use 2 warmups, 30 `check`/`run` samples and 10 `build` samples per fixture/profile. Cargo measurements use five cold-target, warm no-op, and parser-invalidation samples.

| Mode / profile | p50 latency across fixtures | p95 latency across fixtures | p50 peak RSS | Executable size |
| --- | ---: | ---: | ---: | ---: |
| `check` | 3.58–4.49 ms | 5.05–7.16 ms | 12.66 MiB | — |
| `build` Debug | 84.43–87.39 ms | 93.85–111.24 ms | 69.65–72.85 MiB | 14.80–15.06 kB |
| `build --release` | 90.47–95.28 ms | 97.80–109.62 ms | 78.60–79.42 MiB | 14.16–14.47 kB |
| `run` Debug | 1.73–2.09 ms | 1.99–2.52 ms | 12.64–12.67 MiB | 14.80–15.06 kB (build setup) |
| `run --release` | 1.67–1.92 ms | 1.90–2.38 ms | 12.64–12.73 MiB | 14.16–14.47 kB (build setup) |

| Cargo build state | p50 / p95 | p50 peak RSS |
| --- | ---: | ---: |
| Empty target | 4.293 / 4.341 s | 250.2 MiB |
| Warm no-op | 29.8 / 34.8 ms | 19.1 MiB |
| Parser source invalidated | 335 / 345 ms | 119.7 MiB |

Raw reports: [`CLI JSON`](../benchmarks/results/fedora45-x86_64-native-20261216T090816Z-38602/) and [`Cargo JSON`](../benchmarks/results/fedora45-x86_64-native-cargo-build-20261216T090816Z-38602.json). Outputs were checked by the harness. This establishes the first native Fedora baseline; no prior Ashe release or arbitrary regression threshold exists.

## Checked-sum runtime comparison

A matched checked-integer loop was measured on macOS 27.2.1 ARM64 with 5 warmups and 30 process samples per language. Each version performs 100,000,000 iterations, checks both the sum and index increment for overflow, and prints `4999999950000000`. Ashe used Clang 22.1.8 `-O2`; Rust used rustc 1.100.1 `-O` with overflow checks enabled; Swift used Swift 6.4.4 `-O`. The source fixtures are under [`benchmarks/fixtures/performance/`](../benchmarks/fixtures/performance/), and raw samples, hashes, toolchain data, peak RSS and binary sizes are in [`checked-sum-runtime-macos-arm64.json`](../benchmarks/results/checked-sum-runtime-macos-arm64.json).

| Language | p50 runtime | p95 runtime | p50 peak RSS | Binary bytes |
| --- | ---: | ---: | ---: | ---: |
| Ashe | 33.93 ms | 36.19 ms | 1,736,704 | 34,344 |
| Rust | 34.23 ms | 35.95 ms | 1,900,544 | 472,296 |
| Swift | 34.38 ms | 36.74 ms | 1,982,464 | 54,568 |

The p50 differences among all three languages are smaller than the sample-to-sample standard deviation in each series. This single loop is evidence that the tested optimized integer path is in the same range on this host; it does not establish general performance parity or an overall language ranking. Samples include process startup and stdout. Binary sizes are raw outputs built with different toolchains and debug/link settings, so they are not directly comparable. Compilation time, allocations, and broader workloads remain unmeasured.

## Fedora 44 Docker baseline (emulated)

The same four fixtures were measured in Fedora 44 x86_64 Docker under emulation on macOS ARM64 with Rust/Cargo 1.100.1, Python 3.14.10, and Clang 22.1.8. It uses the same warmup/sample counts as the macOS baseline. These numbers include container and emulation costs and must not be compared directly with native macOS or treated as native Fedora performance.

The reproducible native Fedora collection command is `bash scripts/measure-fedora-performance.sh`. It writes timestamped JSON results for all four CLI modes/profiles to `benchmarks/results/`, using the same fixtures and repetitions as the macOS baseline. It rejects containers and VMs so those results cannot be mistaken for physical Fedora measurements. The current native result is recorded above; the historical Docker measurements below remain portability data only.

| Mode / profile | p50 latency across fixtures | p50 peak RSS | Binary size |
| --- | --- | --- | --- |
| `check` | 35.8–40.8 ms | 14.24 MiB | — |
| `build` debug | 613–655 ms | 92.60–95.87 MiB | 14.78–14.98 kB |
| `build --release` | 1.059–1.127 s | 117.89–121.09 MiB | 14.13–14.72 kB |
| native `run` debug | 15.0–15.1 ms | 14.23–14.24 MiB | 14.78–14.98 kB (build setup) |
| native `run --release` | 14.9–15.1 ms | 14.23 MiB | 14.13–14.72 kB (build setup) |

Reports: [`check`](../benchmarks/results/fedora44-docker-x86_64-check.json), [`build debug`](../benchmarks/results/fedora44-docker-x86_64-build-debug.json), [`run debug`](../benchmarks/results/fedora44-docker-x86_64-run-debug.json), [`build release`](../benchmarks/results/fedora44-docker-x86_64-build-release.json), and [`run release`](../benchmarks/results/fedora44-docker-x86_64-run-release.json). Fedora ARM64 workspace and benchmark checks pass in Docker on Apple Silicon. These older container artifacts do not substitute for the native reports above.

For AI, reuse tiktoken and Hugging Face Tokenizers; compare Ruby, Julia, Lua, Python, Swift, Rust and Kotlin. Measure formatted and compact source, input/output tokens, total agent tokens, first-attempt correctness and repair cycles. Use identical tasks and model settings. Never claim savings without evidence. Set regression thresholds after establishing baselines; justify exceptions. Do not weaken safety for speed.

## v0.4 taskgroup polling baseline

The approved single-thread async slice now has a suspended-child benchmark for fanout 1/8/32 across 1,000 taskgroups, with Debug/Release p50/p95 latency, process RSS, executable size, exact-output checks, and separate frontend/LLVM, Clang/link, and native-run measurements. It uses a test-only LLVM suspension to exercise the scheduler's resume path; throughput includes process startup and is not a pure scheduler rate. See the raw [`macOS ARM64 samples`](../benchmarks/results/macos-arm64-v0.4-suspended-polling-20261217.json), the [`reproduction harness`](../benchmarks/measure_async_polling.py), and the [v0.4 interpretation and values](V0.4_RUNTIME_DESIGN.md#suspended-taskgroup-polling-baseline--2026-12-17). These samples establish a bounded baseline, not a performance budget or an external-wakeup/multicore claim.

The v0.4 AI-source baseline uses five exact-output fixture tasks across Ashe, Julia, Kotlin, Lua, Python, Ruby, Rust, and Swift with pinned tokenizer identities. Per-file JSON/CSV records include token count, Unicode characters, physical lines, non-comment code lines, and source hashes: [`JSON`](../benchmarks/results/token-counts-v0.4-reference-baseline-20261217.json) and [`CSV`](../benchmarks/results/token-counts-v0.4-reference-baseline-20261217.csv). The async-only Ashe report is separate. Keep these as descriptive comparison data; the small corpus does not measure model generation quality, repair cycles, total development cost, or equivalent safety guarantees. Interpretation and reproduction steps are in the [v0.4 design record](V0.4_RUNTIME_DESIGN.md#async-source-token-counts--2026-12-17).

## Post-v0.4 specialization index comparison (2026-12-17)

The macOS ARM64 comparison used Rust/Cargo 1.99.1, Clang 22.1.8, Python 3.14.7, 15 exact-output fixtures, three warmups, and 30 randomized interleaved rounds per variant and fixture. It compared linear lookup, a permanent `HashMap`, adaptive promotion after 64 unique instances, and adaptive promotion after 128. A separate 20-round exploration also tested thresholds 32 and 256. The fixtures recorded source bytes/lines and represented unique specializations, one repeatedly reused specialization, and 10% unique specializations. Paired deltas are computed within the same round; process startup remains included in CLI wall time.

| Workload | Variant | `check` p50 | Semantic p50 | Peak RSS p50 |
| --- | --- | ---: | ---: | ---: |
| 16 calls, 16 unique | Vector | 6.329 ms | 0.574 ms | 4.52 MiB |
|  | Permanent hash | 6.546 ms | 0.608 ms | 4.45 MiB |
|  | Adaptive 64 | 6.520 ms | 0.577 ms | 4.44 MiB |
| 1,024 calls, 1,024 unique | Vector | 107.455 ms | 38.777 ms | 12.16 MiB |
|  | Permanent hash | 94.543 ms | 26.140 ms | 12.20 MiB |
|  | Adaptive 64 | 94.247 ms | 25.970 ms | 12.15 MiB |
| 1,024 calls, 1 unique | Vector | 43.010 ms | 14.387 ms | 7.98 MiB |
|  | Permanent hash | 43.611 ms | 14.977 ms | 7.99 MiB |
|  | Adaptive 64 | 43.158 ms | 14.244 ms | 7.89 MiB |
| 1,024 calls, 102 unique | Vector | 48.384 ms | 16.561 ms | 8.59 MiB |
|  | Permanent hash | 47.741 ms | 15.739 ms | 8.58 MiB |
|  | Adaptive 64 | 47.845 ms | 15.549 ms | 8.44 MiB |
|  | Adaptive 128 | 48.461 ms | 16.572 ms | 8.56 MiB |

At 1,024 unique instances, adaptive64's paired whole-check delta versus vector was −12.681 ms (95% CI −13.927 to −11.515); semantic p50 fell 33.0%. At 16 unique instances, adaptive64 was statistically indistinguishable from vector. With 102 unique instances, adaptive64 beat adaptive128 by a paired median 1.086 ms (95% CI 0.315 to 1.443). Threshold32 did not show a reliable benefit over64; threshold256 delayed the index. These results select promotion on the 65th distinct specialization. The source-ordered vector continues to determine output order.

Peak RSS differed by at most about 0.15 MiB between adaptive64 and the comparison variants on the large fixtures. This is process high-water memory, not an allocation counter. External Valgrind DHAT profiling of the 1,024-unique fixture in a Fedora 45 aarch64 Docker guest on macOS ARM64 recorded 19.78 MB allocated across 229,606 blocks and 5.96 MB maximum live heap. It attributed about 219 KB cumulative bucket growth to generic-index insertion; lexer, AST, and IR vector growth also appeared prominently. The result locates costs for future profiling, but a single synthetic fixture does not justify general token preallocation or interning. See the [DHAT summary](../benchmarks/results/fedora45-aarch64-container-dhat-ashe-check-generic-unique-1024-20261217.json) and [raw profile](../benchmarks/results/fedora45-aarch64-container-dhat-ashe-check-generic-unique-1024-20261217.raw.json).

Raw timing records: [30-round comparison](../benchmarks/results/macos-arm64-post-v0.4-generic-index-threshold-final-20261217.json) and [threshold exploration](../benchmarks/results/macos-arm64-post-v0.4-generic-index-threshold-interleaved-20261217.json). The profiles include compiler-stage p50/p95, source and binary hashes, sample RSS, and exact expected-output hashes. The memory profile is virtualized Fedora and is not native Fedora latency data.

## Ownership rewrite fast path and predicate reuse (2026-12-17)

Lowering now accumulates a conservative per-function `requires_owned_rewrite` bit while it already lowers parameters, bindings, control flow, task captures, errors, and Futures. It calls the existing recursive `type_contains_owned_storage` predicate; it does not infer destruction from `Copyable` and does not add a whole-function scan. When false, the owned-drop rewrite is skipped. Ownership analysis, retain insertion, temporary disposition checks, and LLVM cleanup remain active. The visitation `HashSet` is cleared and reused across predicate calls.

The macOS ARM64 test compared the previous fast path with fresh per-query visitation sets against the reused set. It ran three warmups and 30 randomized paired rounds on unique nominal types that have no owned storage; both binaries built and ran each fixture to its exact expected output, and every timed `check` output matched. Negative paired deltas favor the reused set.

| Unique specializations | `check` p50, fresh → reused | Paired `check` delta (95% CI) | Lowering p50, fresh → reused | Peak RSS p50, fresh → reused |
| --- | ---: | ---: | ---: | ---: |
| 64 | 9.626 → 9.498 ms | −0.056 ms (−0.211 to +0.082) | 0.640 → 0.628 ms | 4.94 → 5.03 MiB |
| 256 | 22.648 → 22.481 ms | −0.116 ms (−0.257 to −0.012) | 2.728 → 2.647 ms | 6.44 → 6.58 MiB |
| 1,024 | 92.768 → 91.598 ms | −1.257 ms (−1.635 to −0.362) | 18.077 → 17.549 ms | 11.88 → 11.89 MiB |

The paired stage delta for lowering was −17.8 µs at 64, −81.8 µs at 256, and −432.8 µs at 1,024. Fedora 45 x86_64 Docker on a macOS ARM64 host, Rust/Cargo 1.100.1 and Valgrind 3.28.1, isolated scratch reuse on the same 88,840-byte fixture: total allocation fell 19,274,590 → 19,155,922 bytes (−118,668; −0.62%), blocks fell 228,590 → 227,567 (−1,023; −0.45%), and maximum live heap stayed 5,956,586 bytes. The process RSS p50 rose by about 96/160 KiB at 64/256 and was statistically unchanged at 1,024; DHAT showed no peak-live increase, so this is not a peak-memory reduction claim. Keep the change for the measured lowering and allocation improvements, while retaining the reported small-workload RSS cost. See the [paired raw timing report](../benchmarks/results/macos-arm64-ownership-visit-set-interleaved-20261217.json), [DHAT comparison summary](../benchmarks/results/fedora45-x86_64-container-dhat-owned-storage-visiting-set-20261217.json), and both [DHAT profiles](../benchmarks/results/fedora45-x86_64-container-dhat-owned-storage-per-query-20261217.raw.json) and [reused-set profile](../benchmarks/results/fedora45-x86_64-container-dhat-owned-storage-reused-20261217.raw.json).

## LLVM owned-storage predicate scratch reuse (2026-12-17)

`ModuleEmitter::contains_owned_storage` now clears and reuses one private `HashSet<Type>` instead of allocating a fresh set per query. The recursive classification and cycle guard are unchanged. The interleaved macOS ARM64 comparison used three warmups and 30 paired rounds at 16, 256, and 1,024 unique specializations. Both binaries were checked for the same exact program output before timing; source and binary hashes are stored in the raw report.

| Specializations | `check` p50 before → after | Paired delta (95% CI) | LLVM emission p50 before → after | Peak RSS p50 before → after |
| ---: | ---: | ---: | ---: | ---: |
| 16 | 5.015 → 5.000 ms | +0.002 ms (−0.082 to +0.071) | 0.409 → 0.402 ms | 4.48 → 4.45 MiB |
| 256 | 17.700 → 17.533 ms | −0.217 ms (−0.341 to −0.051) | 3.811 → 3.737 ms | 6.56 → 6.63 MiB |
| 1,024 | 72.038 → 70.450 ms | −0.573 ms (−1.795 to −0.261) | 15.229 → 14.512 ms | 11.93 → 12.06 MiB |

Fedora 45 x86_64 DHAT on the same 88,840-byte fixture measured total process allocations of 19,155,942 → 18,852,689 bytes (−303,253; −1.58%) and 227,567 → 225,518 blocks (−2,049; −0.90%). Maximum live heap changed 5,956,582 → 5,956,730 bytes (+148) and 62,538 → 62,539 blocks (+1), consistent with retaining the small recursion scratch capacity until module emission ends. This container ran under x86_64 emulation on an ARM64 Mac; it is allocation evidence, not native Fedora latency. Keep the change: the measured large-workload backend/check improvements and allocation reduction outweigh the negligible live-heap delta, with no small-workload regression established. Exact fixture, toolchain, source hashes, paired samples, and raw DHAT profiles are recorded in [`timings`](../benchmarks/results/macos-arm64-codegen-owned-storage-scratch-interleaved-20261217.json), [`DHAT summary`](../benchmarks/results/fedora45-x86_64-container-dhat-codegen-owned-storage-20261217.json), [before profile](../benchmarks/results/fedora45-x86_64-container-dhat-codegen-owned-storage-before-20261217.raw.json), and [after profile](../benchmarks/results/fedora45-x86_64-container-dhat-codegen-owned-storage-after-20261217.raw.json).


## LLVM per-function output capacity (2026-12-17)

`FunctionEmitter` now makes one conservative, saturating capacity estimate from the function name, parameter count, and body statement count. It keeps the current function-local string buffer, since a shared buffer prototype invalidated retroactive insertion offsets.

On macOS ARM64, 30 interleaved rounds compared identical output on fixtures with 16/64/1,024 unique specializations and 16/64/1,024 calls reusing one specialization. For 1,024 unique specializations, `llvm_emission` p50 fell 0.396 ms (14.690→14.294 ms; paired bootstrap 95% CI −0.766 to −0.019 ms). Whole `check` latency was inconclusive (+0.00036 ms; 95% CI −0.00020 to +0.00077 ms). At the 16/64 fixtures and the 1,024-call reuse fixture, whole-command paired intervals included zero. RSS p50 was mixed and does not establish a general memory improvement.

A matched Fedora 45 x86_64-container DHAT run on an Apple Silicon host measured 18,852,695→18,075,678 cumulative bytes (−4.12%), 225,518→220,384 allocation blocks (−2.28%), and 5,956,734→5,762,896 peak-live bytes (−3.25%), with peak-live block count unchanged. The container is emulated; these are allocation measurements, not native Fedora timing. Keep the reservation based on the aligned large-fixture emission and allocation improvements, without claiming broad CLI gains. See [interleaved timings](../benchmarks/results/macos-arm64-emission-capacity-interleaved-20261217.json), [DHAT summary](../benchmarks/results/fedora45-x86_64-container-dhat-emission-capacity-20261217.json), and the [before](../benchmarks/results/fedora45-x86_64-container-dhat-emission-capacity-before-20261217.raw.json) / [after](../benchmarks/results/fedora45-x86_64-container-dhat-emission-capacity-after-20261217.raw.json) profiles.


## Rejected module-level LLVM output reserve (2026-12-17)

A candidate reserved the combined function-text length before appending function strings to the module IR and preallocated the function-output vector from the known function count. Six interleaved macOS ARM64 fixtures (64/256/1,024 calls, unique and one-specialization reuse) showed no significant whole-`check` change; the 1,024-unique emission p50 worsened by 0.131 ms. Matched Fedora 45 x86_64-container DHAT measured 435,786 more cumulative bytes (+2.41%) and 228,562 more peak-live bytes (+3.97%). Since the two capacity changes were bundled and the result was worse, discard the candidate and keep current module string assembly. See the [interleaved timing report](../benchmarks/results/macos-arm64-module-reserve-interleaved-20261217.json), [DHAT summary](../benchmarks/results/fedora45-x86_64-container-dhat-module-reserve-20261217.json), and [before](../benchmarks/results/fedora45-x86_64-container-dhat-module-reserve-before-20261217.raw.json) / [after](../benchmarks/results/fedora45-x86_64-container-dhat-module-reserve-after-20261217.raw.json) raw profiles. The container ran under x86_64 emulation on Apple Silicon.

## v0.6 C ABI boundary-call baseline (2026-12-18)

The output-checked Debug benchmark compares 30 interleaved runs of a five-million-iteration native Ashe function call against an imported C `int64_t` call. On macOS 27.2.1 ARM64, the native p50/p95 were 28.924/29.572 ms and the C boundary p50/p95 were 28.244/28.791 ms. The paired median delta was −0.539 ms with a 95% bootstrap interval of −0.689 to −0.444 ms. This small difference is not interpreted as a C ABI speedup: the measurement includes process startup and generated code, uses one Debug workload, and is not a Release or per-call guarantee. The initial Release comparison was discarded after disassembly showed that Clang inlined the native identity call. The [raw report](../benchmarks/results/macos-arm64-v0.6-ffi-call-debug-20261218.json) records the checked-in fixtures, all samples, hashes, and tool versions; [the harness](../benchmarks/measure_ffi_boundary.py) reruns the matched C and Ashe programs.

## IO2-1a Rust static bridge distribution (2026-12-21)

The baseline is integrated `main` at `11f53bc9b94a22f2fd0dbec818a70a1ea278b37c`; the candidate source is `fa606c48ff3fea4d25a12db264db8417c6b13bb5`. This replaces the earlier batch-separated timing comparison in this section: those reports did not preserve paired rounds and are not used to infer performance deltas. Host: macOS 27.2.1 ARM64, Rust/Cargo 1.100.1, Homebrew Clang 22.1.8, Python 3.14.7. Each baseline/candidate pair ran in the same round with alternating order; native builds used 2 warmups and 10 measured pairs, native runs used 2 warmups and 31 measured pairs, and Cargo used 5 cold, 5 no-op warm, and 5 source-invalidated incremental pairs after 2 warmup builds. The report retains samples, order, per-round deltas, and seeded 20,000-resample bootstrap intervals. Cold Cargo targets had warm registry and OS file caches. RSS is per-child high-water RSS, not summed process-tree memory or allocation profiling.

| Workload/profile | Baseline p50 / p95 | Candidate p50 / p95 | Paired median delta (95% bootstrap CI) | Consumer size | RSS p50 baseline → candidate |
|---|---:|---:|---:|---:|---:|
| Async native build/link, Release | 407.9 / 435.1 ms | 625.3 / 770.2 ms | +206.5 ms (+194.4, +240.6) | 55,856 → 1,474,944 B | 61.8 → 77.1 MiB |
| Sync native build/link, Release | 504.8 / 1,073.2 ms | 392.4 / 2,608.7 ms | +38.6 ms (−235.3, +109.7) | 34,048 → 34,016 B | 44.9 → 45.0 MiB |
| Async process startup and run, Release | 4.00 / 7.62 ms | 4.62 / 8.69 ms | +0.74 ms (+0.11, +0.90) | same artifact as above | 1.64 → 1.70 MiB |
| Sync process startup and run, Release | 3.93 / 5.91 ms | 3.89 / 6.20 ms | +0.01 ms (−0.32, +0.27) | same artifact as above | 1.61 → 1.62 MiB |

The candidate CLI Release executable is 23,342,336 B versus 4,271,152 B on baseline (+19,071,184 B; 5.47× total size). The target `staticlib` is embedded in that compiler so consumers need no Cargo or rustc. `cargo package --workspace --no-verify --offline --allow-dirty` produced an `ashe-cli` source archive of 191,240 B (baseline) and 194,084 B (candidate), a 2,844 B increase; the archive is built at installation time. The async consumer build/link cost is a clear material tradeoff. The measured async run delta includes process startup and is for one small fixture, so it is not a throughput claim. Sync consumers have no bridge symbol/dependency; their measured differences are small and are not treated as a bridge performance gain.

Cargo workspace p50 cold-build time was 6.069 s baseline and 6.172 s candidate (paired delta −0.106 s, 95% CI −0.731 to +0.508 s); warm no-op was 57.3 and 57.2 ms (+2.772 ms, CI −2.779 to +3.500 ms); parser-invalidated incremental was 751.5 and 833.6 ms (+66.4 ms, CI −24.6 to +159.4 ms). Their p50 peak-child RSS was 390.2→435.0 MiB cold, 37.5→37.6 MiB warm no-op, and 182.9→237.4 MiB incremental. These timing intervals include zero and do not establish a Cargo build-time change. Ten native build pairs make p95 the maximum observed sample, which is especially sensitive to host scheduling; the wide sync p95 and paired interval show no attributable synchronous build change. The [paired raw report](../benchmarks/results/macos-arm64-io2-1a-paired-2026-12-21.json) records exact rounds, binary hashes, package archive hashes, samples, and tool versions. Results are one macOS ARM64 host and do not establish Fedora performance or cross-host reproducibility.

### Bridge size and ThinLTO experiment (macOS ARM64, 2026-12-21)

The paired report above has a Release CLI of 23,342,336 B and an embedded Rust archive of 18,914,096 B (SHA-256 `064bd03b…e6bb1d`). `llvm-size -m` attributes 19,316,056 B of the CLI to Mach-O `__TEXT,__const`; that section holds the archive embedded by `include_bytes!` in `crates/ashe-cli/src/commands/native.rs`. This explains nearly all of the 19,071,184 B CLI growth. The archive reproduces byte-for-byte when built again with Rust/Cargo 1.100.1. `llvm-ar t` lists 411 members. A final-link map for the small async consumer shows members from `std`, `core`, `alloc`, `compiler_builtins`, `panic_abort`, `object`, `addr2line`, `gimli`, and `rustc_demangle`, in addition to the two bridge objects and the Ashe C runtime. The linked consumer has only the OS `libSystem` dynamic dependency on macOS; Rust code is statically linked. The archive is compiled with `-Cdebuginfo=0`, but prebuilt standard-library members still carry DWARF: `llvm-strip --strip-debug` reduced the unoptimized archive from 18,914,096 to 12,365,304 B (−34.6%) and it still linked and ran. This is separate from executable memory use. The Release CLI itself has no usable DWARF payload in the measured binary. The async consumer's 1.47 MB file size and its roughly 1.70 MiB peak-child RSS are also different quantities.

Temporary isolated experiments kept source and target fixed. The adopted Release build-script flag is exactly `-Clto=thin`, appended to the bridge rustc invocation only when Cargo sets `PROFILE=release`; the existing `-Copt-level=2 -Cdebuginfo=0 -Cpanic=abort` remain. Rust performs ThinLTO while producing its `staticlib`; the final Clang command does not receive `-flto` and does not run LTO over the Rust archive. Extracting a member with `ar` and inspecting it with `file` confirmed a native Mach-O arm64 object. This keeps the final-link input native and avoids requiring Rust and Clang to use identical LLVM versions. On this host Rust 1.100.1 uses LLVM 23.1.5 and Clang is LLVM 22.1.8; the mixed toolchain build, link, and execution passed. This is evidence for that exact macOS combination, not a claim for other versions or platforms.

Against the same pre-bridge main build (A), the ThinLTO Release CLI (C) is 10,661,120 B versus 4,271,152 B (+6,389,968 B, 2.50×); the original bridge CLI (B) was 23,342,336 B. The embedded archive fell from 18,914,096 B in B to 6,329,992 B in C (−66.5%). The async consumer fell from 1,474,944 B to 447,616 B (−69.7%); the baseline consumer was 55,856 B. The synchronous executable remained 34,016 B for B and C versus 34,048 B for A, and it has no bridge symbol or runtime dependency. The archive is embedded in the CLI, so disk size grows even though sync native outputs do not link it.

The paired A/C async build/link delta was +60.75 ms (10 pairs; bootstrap 95% CI +51.07 to +73.23 ms). The async run delta was +0.077 ms (31 pairs; CI −0.621 to +0.253 ms), so no runtime change is established. A/C sync build and run intervals include zero. B/C async build/link changed by −117.26 ms (CI −137.13 to −98.21 ms); run changed by −0.279 ms (CI −0.506 to −0.124 ms), measured on one short fixture and including startup. Median peak-child RSS for the async build was 80.9 MB in B and 65.3 MB in C; run RSS was 1.71 and 1.66 MiB. These are process high-water observations, not allocation counts. All samples, hashes, exact output checks, and tool versions are retained in the [three-configuration report](../benchmarks/results/macos-arm64-io2-1a-three-config-thinlto-2026-12-21.json). The A/B evidence remains in the [original paired report](../benchmarks/results/macos-arm64-io2-1a-paired-2026-12-21.json) and was not repeated because those artifacts and toolchain are unchanged.

`llvm-strip --strip-debug` was tested on the archive as a separate Release-only experiment: it reduced the ThinLTO archive from 6,329,992 to 2,617,120 B, the CLI from 10,661,120 to 7,077,832 B, and the async executable from 447,616 to 415,672 B. It also removes DWARF carried by prebuilt Rust standard-library archive members. The incremental consumer saving is 31,944 B, while unwind/backtrace diagnostics lose useful source information. We therefore retain DWARF and do not add stripping. ThinLTO alone reproduces byte-for-byte across repeated builds and passed the macOS consumer link/run. The experiment did not validate Fedora 45 x86_64 native TSan, nor does it establish the outcome for a Tokio dependency graph.

For panics, `panic=unwind` plus `catch_unwind` contained a Rust panic inside a Rust FFI wrapper and ran its cleanup guard; `panic=abort` cannot be caught and terminates the process. An unwind escaping a non-unwind `extern "C"` boundary aborts rather than crossing into C. The existing generated adapters already catch inside the Rust wrapper and return a status, but this static bridge is currently built with `-Cpanic=abort`. Keep that prototype setting for now and do not treat it as an approved future-provider policy. Before IO2-1b, evaluate unwind-enabled bridge builds with `catch_unwind` around every Rust-exported C entry point and translate panic to an internal failure status. `catch_unwind` only catches an unwinding Rust panic: it cannot catch `panic=abort`, does not roll back partially changed state, and the panic hook may still run; producer callbacks must not let panic unwind across C. Tokio can represent task panics as join errors when unwind is enabled, while abort semantics are process-fatal; neither behavior is yet part of Ashe's public error semantics. References: [Rust FFI and unwinding](https://doc.rust-lang.org/nomicon/ffi.html#ffi-and-unwinding), [Rust `catch_unwind`](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html), and [Tokio task spawning](https://docs.rs/tokio/latest/tokio/task/fn.spawn.html).

For the paired Release consumer comparison, 10 build/link pairs and 31 execution pairs alternated order and checked success, exact stdout, and empty stderr on every sample. ThinLTO plus debug-section stripping changed async build/link p50 from 609.4 to 412.7 ms (paired median −196.1 ms, bootstrap 95% CI −210.1 to −152.6 ms); p50 peak-child RSS changed 81.2 to 65.1 MB. Consumer run p50 changed 4.31 to 3.67 ms (paired median −0.605 ms, CI −0.668 to −0.569 ms); p50 peak-child RSS changed 1.70 to 1.66 MiB. These figures use one short CPU-only async fixture and include process startup. They do not establish general runtime speedup. All raw samples, hashes, flags, and tool versions are in the [ThinLTO experiment report](../benchmarks/results/macos-arm64-io2-1a-thinlto-experiment-2026-12-21.json).

## IO2 Tokio timer provider — post-merge evidence (2026-12-23)

The integrated provider at `6c2979f872ec5f3bcf3172426aa02158db4ab2aa` uses the IO2-1a embedded archive plus Tokio 1.54.2 (`rt`, `sync`, `time`). A fresh local Release workspace build using Rust/Cargo 1.99.1 produced an Ashe CLI of 11,304,496 B and bridge archive of 6,967,344 B. These are absolute artifacts, not paired against IO2-1b. The earlier async/sync consumer sizes in the IO2 report are historical single-install measurements on their recorded toolchain; no current matched consumer pair was produced. The existing two 300 ms operations completed in under 500 ms, observed four provider polls and no active polling while waiting. Those are correctness observations, not a latency or throughput comparison.

The existing `measure_cargo_build.py` harness ran five cold workspace builds with empty target directories, two warmups, five no-op builds and five parser-source invalidation builds. On this macOS ARM64 host with a warm Cargo registry and OS cache, cold build p50/p95 was 9.93/12.84 s and p50 peak child RSS was 455.7 MB; warm no-op was 55.3/60.5 ms and 40.6 MB; parser invalidation was 763/790 ms and 254.8 MB. The report is [`macOS ARM64 IO2 workspace build`](../benchmarks/results/macos-arm64-io2-tokio-workspace-build-2026-12-23.json). It measures the whole workspace build in Debug, not an isolated Tokio compile or final consumer link time.

The direct Tokio `current_thread` scale probe covered 1, 10, 100, 1,000, and 10,000 timer tasks per batch in three runs with alternating load order. At 10,000, wake-lag p50 ranged 3.32–3.80 ms, p95 5.13–8.34 ms, and throughput 1.33–1.54 million tasks/s including the common 2 ms wait, task creation and join. At 1, the corresponding ranges were 2.52–2.54 ms, 2.65–4.02 ms, and 208–219 tasks/s. The runtime object was reused across batches; create/drop microbenchmarks do not include the actual provider's dedicated thread or handshake. This is scheduler reference data only: it does not pass through Ashe's runtime, wake sink, unbounded command channel or FFI. It has one host and 25 batches per load per run; high p95 dispersion and correlated in-batch task samples do not support confidence intervals or a useful p99 conclusion. The raw summarized values and reproduction source are linked from the [IO2 report](releases/v0.9-IO2-tokio-report.md).

The separate [IO2.5 end-to-end scale study](IO2.5_SCALE_STUDY.md) measures consumers through Ashe-generated LLVM, the existing C executor/ready queue, the real embedded Rust bridge and Tokio provider on the `6c2979f` IO2 baseline. Its final fingerprinted macOS ARM64 campaign compiled all consumers first and interleaved three execution rounds in forward/reverse workload order. At 10,000 concurrent timers, owner-span p50 was 4.26 s, queue-depth maximum 63 for this batch (132 at 1,000), peak RSS p50 11.95 MiB, and wake-to-Ashe p50/p95/p99 3.050/3.295/3.306 s; at 10,000 sequential timers, owner-span p50 was 38.24 s, queue maximum 2, and peak RSS p50 3.83 MiB. The concurrent run peaked at 9,918 active operations and used one runtime/driver thread per sink. Each process finished with zero pending operations, commands, handles, resume timestamps, runtimes, or driver threads. The evidence demonstrates these timer workloads, not cancellation pressure, a hard bound for the unbounded channel, or equivalent performance against the simulated provider. Raw samples and limits are in the linked study.

IO2.5-B established the profiling baseline; IO2.5-C removes its measured frame-slot scans with a private owner-only generational hash index. Five paired production-equivalent runs at each requested load reduced owner span from 2.949 s to 38.5 ms at 10,000 operations and from 34.2 to 6.18 ms at 1,000. The candidate's 10× load increase from 1,000 to 10,000 grew owner span 6.2× in this workload; this is observed scaling, not a formal linear-complexity guarantee. Peak RSS increased from 11.56 to 14.23 MiB at 10,000, and consumer binary size/link rose modestly. A separate diagnostic campaign counted 314,316,867 baseline frame-slot inspections at 10,000 versus zero candidate slot scans and 312,663 hash probes. See the [IO2.5-C evidence, raw paired reports and limits](IO2.5_SCALE_STUDY.md#io25-c--frame-lookup-optimization). Candidate results are local to the IO2.5-C branch; Linux/Fedora CI and review of its final head remain required.

The current embed strategy adds bytes to the CLI but requires no extra installed file, Cargo, or rustc when an Ashe consumer is built. The measured `cargo package` delta is only 2,844 B because the source archive builds the bridge during installation. Compressing the archive was not adopted because it would add decompression, temporary extraction, integrity, and cleanup paths. A sidecar still needs an install/resource contract not present in `cargo install`. ThinLTO alone remains Release-only based on the measured size reduction and successful consumer link/run; Debug and sanitizer bridge builds keep their existing non-LTO configuration and DWARF remains intact. Fedora 45 native IO2-1a TSan evidence was reconciled before this merge; it concerns the IO2-1a stub and does not validate the IO2-1b bridge or Tokio provider. See the IO2-1a report for its exact coverage and historical hashes.

## IO2.5-D — bounded Tokio provider candidate (macOS ARM64, 2026-12-24)

The local candidate `85e8d9b321288c5b7ad3daf31a9754ae7ccb351f` replaces the unbounded command path with `mpsc(C)` for work and `mpsc(2*C+1)` for Cancel/Retire/Shutdown, plus one `Semaphore` permit per admitted operation. Sends never wait for channel space; admission occurs before work enqueue or Tokio task creation. Full admission returns private `STATUS_SATURATED`; a failed Start releases its provisional permit and flag. Permits live through task join/cancel acknowledgement and Retire. The bounded control formula relies on one coalesced Cancel and one Retire per admitted operation; Shutdown has one extra slot. `C=16,384` preserves the 10,000 concurrent timer workload, not an HTTP limit.

The paired production-equivalent campaign used five alternating pairs per size, Rust/Cargo 1.100.1 and Homebrew Clang 22.1.8. At 100, 1,000 and 10,000 timers, owner-span p50 changed 5.150→5.186 ms, 7.383→7.188 ms and 44.038→45.819 ms. At 10,000, paired delta was +1.582 ms (95% bootstrap CI +0.525 to +2.475 ms). Process CPU p50 was 1.639→2.198 ms, 8.276→10.417 ms and 62.981→71.590 ms; at 10,000 the paired delta +8.959 ms has CI +7.089 to +12.518 ms. Peak whole-process RSS was 2.20→2.27, 3.95→4.11 and 13.77→14.58 MiB. The archive grew 122,000 B and the 10,000-operation consumer 54,304 B; link p50 delta was +3.966 ms with a CI including zero. These are measured costs of the bounded provider; no allocator-level attribution or absolute RSS bound is claimed.

The separate diagnostic campaign reports 10,000-operation wake→resume p50/p95/p99 48.994/53.196/53.880 ms from five batches (50,000 correlated timers); these are not independent process-level replicates. Capacity diagnostics with 500 ms timers admitted all 10,000 operations at C=16,384 and rejected 5,904 at C=4,096, with no rejected control sends and all measured resources released. No byte budget applies to the current scalar-only timer operation. The final paired artifacts and exact source hashes are listed in [`benchmarks/README.md`](../benchmarks/README.md#io25-d-bounded-provider). Evidence is macOS ARM64 only; CI and other sanitizer platforms remain pending for this candidate.

### Platform evidence for the ThinLTO build-script change

| Environment | Toolchain | Evidence | Limit |
|---|---|---|---|
| macOS ARM64 | Rust/Cargo 1.100.1 (Rust LLVM 23.1.5), Homebrew Clang 22.1.8 | Release CLI archive and installed async consumer link/run; paired benchmark report above. Debug/sanitizer checks use their existing non-LTO path. This audit also reran the three focused Tokio consumer tests with Homebrew Clang 22.1.8. | One macOS host. Older paired artifact measurements remain tied to their recorded source/toolchain; this audit does not remeasure that three-configuration comparison. |
| Fedora 44 aarch64 container on macOS ARM64 | Rust/Cargo 1.100.1, Clang 22.1.8 | `bash scripts/test-fedora.sh` passed, including workspace, Clippy, ASan/UBSan, package verification, clean install, and installed async Debug/Release consumers with Cargo/rustc removed from consumer `PATH`. | Container evidence; not Fedora 44 physical x86_64. |
| Fedora 45 aarch64 container on macOS ARM64 | Rust/Cargo 1.100.1, Clang 23.1.8 | `bash scripts/test-fedora.sh` passed against this tree, including workspace, Clippy, ASan/UBSan, package verification, fresh install, installed async Debug/Release consumers with Cargo/rustc removed from consumer `PATH`, and both focused TSan cases. Rust LLVM was 23.1.5; system Clang was 23.1.8. | Container evidence on the ARM64 Docker guest; it does not close native Fedora 45 x86_64 TSan. |
| Fedora 45 x86_64 native, historical pre-fix helpers | Rust/Cargo 1.100.1 (Rust LLVM 23.1.5), Clang 23.1.8 (`Fedora 23.1.8-2.fc45`); kernel `7.3.8-300.fc45.x86_64` | Both exact targeted TSan cases passed at functional source `9ec0841`; their ASan/UBSan consumers passed in Debug/Release. Full host/toolchain and logs: [`historical native evidence`](../benchmarks/results/fedora45-x86_64-native-io2-1a-tsan-2026-12-22/). | system/container/VM detection `none`; ASLR remained `2`. C runtime and fixture were instrumented; generated LLVM lacked sanitizer attributes. Rust harness and bridge were not linked/instrumented. Corrected native rerun is pending; this is not generated-frame coverage or a general safety proof. |
| Fedora 45 x86_64 native, corrected generated-LLVM helpers | Rust/Cargo 1.100.1 (Rust LLVM 23.1.5), Clang 23.1.8; kernel `7.3.9-300.fc45.x86_64` | Both exact targeted TSan cases passed at functional source `b19ef24`; 1 passed/17 filtered each, exit 0. Full environment, outputs, exit files, and checksums: [`corrected native evidence`](../benchmarks/results/fedora45-x86_64-native-io2-1a-tsan-2026-12-22-corrected/). | Physical Fedora 45 x86_64 (`systemd-detect-virt` none); ASLR remained `2`. Generated consumer LLVM, C runtime, fixture, and test stub carry sanitizer instrumentation as documented in the IO2-1a report. Rust harness/compiler and real bridge are not instrumented or linked. Two interleavings only; no general safety proof. |
| Fedora 45 x86_64 under emulation | Earlier Clang/TSan environment | Two existing TSan cases failed during sanitizer initialization with incompatible layout / denied ASLR personality, before test bodies. | Historical environment failure only; it is not a code race report and does not substitute for the corrected native rerun. |

## IO3-B1 private Reqwest GET probe — candidate evidence (2026-12-24)

On macOS ARM64 with Rust/Cargo 1.100.1 and Clang/LLVM 22.1.8, a real Ashe consumer exercised the existing executor, C runtime, Rust wake sink, Tokio `current_thread`, Reqwest 0.13.5 and a loopback HTTP server. Five serial samples each measured 1, 10 and 32 concurrent requests with output checks. The HTTP/1 debug archive was 37,435,680 B (SHA-256 `2502f6acf16690d23cb4df0c4b5116c8833d9077d05171ad2012fb15a4bc5f3e`); base timer archive was 21,041,088 B (`7d5693d570e61e57c21d0a2eb172cdb4735b4fc85fb76c03b29ca71907c7d626`). `compile+link` includes Clang compilation of generated LLVM/C and final link. At 1/10/32 requests the p50 compile+link was 742.376/1,185.076/11,982.478 ms; internal request wall p50 was 7.122/7.672/6.428 ms (ranges 4.140–29.871/3.998–20.196/5.232–9.317 ms); process CPU p50 was 3.026/3.915/5.793 ms. With five samples only p50 and observed ranges are reported; p95/p99, RSS, allocations, direct Reqwest comparison and Release archive budget are unavailable. The first benchmark attempt exposed a 60 s test-server timeout shorter than its compile campaign; after extending only that harness timeout to 300 s, all 15 samples and exact-output checks passed. Details and commands are in the [IO3-B1 report](releases/v0.9-IO3-B1-report.md). These are candidate measurements, not a release budget or a scaling claim.

## IO3 async compilation scaling — diagnostic baseline (2026-12-25)

The isolated provider-free fanout shape confirms quadratic cleanup emission in this workload before Clang: at 16→64 operations, raw LLVM grows 1.129→16.354 MB and blocks 5,775→81,135 while source grows 1,085→3,965 B; median LLVM emission rises 8.196→110.608 ms. One static await inside a loop stays at 25.8 KB / 132 blocks for dynamic bounds 1→64. The source path emits taskgroup and owned cleanup separately at every await. Clang 22.1.8 then spends most of its measured 64-operation pass time in `JumpThreadingPass` and `LoopRotatePass`; two runs on the same input varied from 178.0 to 119.7 s but emitted identical optimized IR. This is measured only on macOS ARM64 and is not a stable Clang budget. No functional optimization was implemented. Samples, hashes, raw pass reports and complete limitations are in the [IO3 async compilation scaling study](IO3_ASYNC_COMPILATION_SCALING.md) and [compressed artifact](../benchmarks/results/macos-arm64-io3-async-compilation-scale-2026-12-25.json.gz).

## Async cleanup with DWARF — post-fix paired full builds (2026-12-26)

Three alternating pairs historically compared `main@c5e8c07` with the pre-integration stacked #81 candidate `77777d1` on the 64-child fallible fixture. The candidate includes #74 and #81; the result is combined and cannot be assigned to #81 alone. Debug (`-O0 -g`) p50 was 41.638 s → 1.213 s; Release (`-O2 -g`) p50 was 253.435 s → 3.086 s. Direct CLI-child RSS p50 was 2,711 MB → 135 MB Debug and 2,773 MB → 211 MB Release; Clang descendant RSS is not summed. All samples exited 0, emitted exact `0\n`, and had empty stderr. Host/toolchain, each sample, and source/CLI hashes are in the [raw paired artifact](../benchmarks/results/async-cleanup-dwarf-postfix-paired-2026-12-26.json); these three samples do not support p95/p99 or general workload claims.

The post-fix artifact now records nearest-rank p95 and round-paired bootstrap intervals for both build time and direct-child RSS; the three-sample p95 is the maximum, not a stable tail estimate. The multi-size sweep has equivalent per-size summaries. Full tables, methods, seeds, and small-sample limits are in the [DWARF research report](ASYNC_CLEANUP_DWARF_RESEARCH.md) and the linked raw JSON artifacts. The measurement does not isolate PR #81 from PR #74. PR #71 alone had separate no-DWARF evidence; PR #81 later integrated the DWARF-compatible path. This three-pair measurement predates the final #81 HEAD and does not describe current-main performance. PR #86's cancellation helper is not included or measured here. See the [DWARF cleanup report](ASYNC_CLEANUP_DWARF_RESEARCH.md) for current debug validation limits and the storage-management proposal. No global Cargo/Docker settings changed.


## Async cleanup plus cancellation helper — isolated follow-up (2026-12-27)

An isolated local comparison used the same 64-child fallible fixture and six alternating full-build pairs per profile. The #81-era candidate (`cd7ae9b`) compared with local #81+#86 (`40fa7fe`) reduced Debug `ashe build` p50 from 1.985 s to 1.024 s (p95 12.087 to 7.016 s) and Release p50 from 3.756 s to 1.793 s (p95 33.093 to 8.833 s). Direct CLI-child RSS p50 / p95 changed from 138.1 / 140.0 to 84.6 / 88.4 MB Debug and from 215.7 / 223.0 to 122.7 / 125.6 MB Release; executable median size changed from 2,917,272 to 2,785,176 B Debug and from 2,832,096 to 2,716,512 B Release. All outputs were checked outside the build interval. Raw samples, hashes, and the paired bootstrap intervals are in [`paired results`](../benchmarks/results/async-cleanup-dwarf-cancel-helper-paired-2026-12-27.json); the Debug build-time paired median-delta interval includes zero, so that point estimate alone does not establish a robust effect. See the [research report](ASYNC_CLEANUP_DWARF_RESEARCH.md#cancellation-helper-comparison-with-pr-86-2026-12-27) for the uncertainty analysis.

This experiment predates #81's synchronization to `main` at `42d11ee`, which already contained #86. It is not a current-head comparison and does not isolate #86's standalone production effect. With DWARF, LLVM changed from 1,468,252 B / 6,248 blocks / 21,348 instructions to 513,308 B / 2,094 blocks / 8,885 instructions in the local combined candidate. `opt -passes=verify` and `llvm-dwarfdump --verify` passed. The one-run cancellation timings and wide compile-time outliers are documented in the [research report](ASYNC_CLEANUP_DWARF_RESEARCH.md); they are not general performance claims. The macOS LLDB host remains unable to launch `/bin/echo`; dynamic checks later passed for the documented Fedora 44 ARM64 Docker workloads, with their exact limits recorded in the [research report](ASYNC_CLEANUP_DWARF_RESEARCH.md). #86 is integrated in `main`; these measurements remain historical and are not assigned to the final integrated HEAD.

## Async cleanup with DWARF — incremental #81 structural validation (2026-12-27)

After #74, #86, and #83 were integrated, a deterministic structural comparison isolated #81's incremental effect: `main@bf8cbdf` versus #81 reviewed head `42d11ee` (same tree as merge `84c733e`) on the canonical 64-child fallible fixture (`benchmarks/fixtures/async-throws-cleanup-64.ashe`, SHA-256 `2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`). DWARF LLVM changed from 7,721,984 to 513,304 B (-93.35%), basic blocks from 34,410 to 2,094 (-93.91%), and instructions from 146,276 to 8,885 (-93.93%); shared `await.cleanup` labels went from 64 to 1, implicit cleanup `DILocation` nodes from 0 to 2, and `!dbg` references from 145,304 to 7,910. The nodebug modules are byte-identical at 425,666 B / 2,094 blocks / 8,885 instructions (SHA-256 `6221481fb447a3759ed3261fe4f5967f213a6fce9ea5bdacc57bbbb57ad1e9e1`). All four modules passed `opt -passes=verify` with exit 0 and empty stderr. Raw counts, hashes, host/toolchain, and method limits are in [`async-cleanup-dwarf-incremental-structure-2026-12-27.json`](../benchmarks/results/async-cleanup-dwarf-incremental-structure-2026-12-27.json). This is a structural module measurement, not a build-time or runtime benchmark; timing samples taken under unrelated heavy host load were excluded. See the [research report](ASYNC_CLEANUP_DWARF_RESEARCH.md) for hosted merged-PR evidence, Fedora 44 ARM64 Docker LLDB validation, and limits. No release tag or global v0.9 GO follows.

## Parser cost in files with structs (issue #171): budgets

Fixed on 2026-12-29, before the fix was written, and not changed afterwards. Baseline `main` at `acd6fc5`; release builds, toolchain 1.100.1. Harness: [`parser_cost.py`](../benchmarks/ai-native/parser_cost.py) with the `parse_cost` example of `ashe-parser`.

Inputs have `n` declarations of each kind named, for `n` = 1,000 (1×), 10,000 (10×) and 100,000 (100×): `structs-interp` (structs and interpolations), `structs-calls` (structs and calls), `mixed` (all three) and `control` (calls and interpolations, no struct). The baseline is not run where it would take hours (100× with structs and interpolations).

| # | Subject | Budget |
|---|---|---|
| Q1 | Parse time, after | ten times the input takes at most 12 times the time, 1×→10× and 10×→100×, on all four inputs |
| Q2 | Allocations, after | ten times the input makes at most 11 times the allocations and allocated bytes; never more than `main` on the same input |
| Q3 | Peak memory | at most `main` + 0.25 MiB on the same input, and `ashe check` on small, medium, large and large ×10 likewise |
| Q4 | Nothing else slows | parse time on `control`, and `ashe check` on small, medium, large and large ×10, at most +2 % of `main` |

A latency budget is judged only if the A/A 95 % interval is narrower than the budget, and a memory budget only if the A/A difference is within it; otherwise it is inconclusive, neither met nor evidence of no regression.

### Issue #171: cause, change and results

**Cause.** One defect with two symptoms. The struct names were a `Vec<String>`: every interpolation copied it (structs × interpolations, allocating one string per struct each time), and every `Name(` call scanned it (structs × calls).

**Change.** One sorted `Vec<&str>` per file, borrowed by the interpolation parsers and searched by bisection. No grammar, diagnostic, span or public API changes.

**What others do** (sources read on 2026-12-29). None copies a name table per interpolation: Swift lexes the interpolated range with a temporary lexer and parses it with the same parser (`swiftlang/swift@6228f6664b`, `lib/Parse/ParseExpr.cpp`); Mojo makes a lexer over the same buffer (`modular/modular@15ef3b795b`, `Mojo/lib/MojoParser/ParserExprs.cpp`). Where the syntax alone cannot decide, Rust restricts where a struct literal may appear (`NO_STRUCT_LITERAL`) and Go tracks the expression nesting level (`xnest`); compilers that do consult names keep them in hash tables (Clang's identifier lookup, Goose's `unordered_map`). Zig, Nim, Ruby, Blood and Rattle were consulted or listed for comparison and need no change of design here; Ashe keeps its confirmed rule that a struct declared anywhere in the file can be constructed.

**Results** (`issue171-*`; macOS ARM64, shared host, load 15 to 27 during this run). `issue171-hashset-*` keep the first version of the fix (a shared `HashSet`), which allocated slightly more than `main` and was replaced.

| # | Result |
|---|---|
| Q1 | 10×→100×: met (×9.7 to ×10.4). 1×→10×: **not met** on three inputs with structs (×12.3, ×13.5, ×12.4; control ×11.99) |
| Q2 | Allocations grow ×10.0 and never exceed `main`'s. Bytes grow ×13.4 on `structs-calls` 1×→10×, **over** ×11; `main` grows the same there |
| Q3 | Met, except `check` large ×10: inconclusive (A/A differs by 0.41 MiB) |
| Q4 | `control` 1×: met. `control` 10× and 100× and every `check` latency: **inconclusive** (A/A wider than 2 %) |

`structs-interp` 10× parses in 12.3 ms against 3.3 s before (−99.6 %), with 130,066 allocations against 100,150,066. The regression test `crates/ashe-parser/tests/scaling.rs` counts allocations and fails on `main` (43,035 → 4,030,047 for ten times the input). It guards the copy, not the linear scan, which only the harness measures.

#### On the head merged with `main` at `fb7b17b` (`issue171-merged-*`)

Parser: the second run (`-rerun`) repeats the probes at lower load; the first is kept. In the rerun 10×→100× is met (×10.15 to ×10.72); the first gave ×19.6 on `mixed` while the load rose to 45. 1×→10× stays **over** ×12 on inputs with structs (×12.4 to ×12.7). `control` time is judged met at 1× only; 10× and 100× are inconclusive.

`check` memory, pooled over UUIDs: small +0.125, medium +0.062, large +0.148 MiB (within 0.25), large ×10 +0.805 with an A/A of −0.49, **inconclusive**. These are higher than on the earlier base, and the interleaved run shows +0.27 (large) and +1.44 (large ×10). The fix requests the same allocations as `main`, and inert code changes move memory as much or more: [diagnosis](../benchmarks/ai-native/results/issue171-merged-memory-diagnosis.txt). `check` latency is inconclusive.

**A test against a return of the linear scan** was evaluated and not added: a scan allocates nothing, so a deterministic test would need comparison counting inside the parser, and a timing test would be unreliable in CI. The `structs-calls` input of the harness is the check.
