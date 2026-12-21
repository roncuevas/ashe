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

The baseline is integrated `main` at `11f53bc9b94a22f2fd0dbec818a70a1ea278b37c`; the candidate is `415fa513748349c3ffbc8c0bf6f4383ee2ea0dc0`. Host: macOS ARM64, Rust/Cargo 1.100.1, Clang 22.1.8. Existing `benchmarks/measure_cli.py` verified exact output and empty stderr before and during measurements. Native consumer builds used 2 warmups and 10 measured samples; executable runs used 2 warmups and 31 samples. The Cargo harness used 3 cold, 3 no-op warm, and 3 source-invalidated incremental builds per revision. Cold Cargo targets had warm Cargo registry/OS caches. RSS is the harness's per-child process high-water measurement; it is not summed tree memory or allocation profiling.

| Workload/profile | Baseline p50 / p95 | IO2-1a p50 / p95 | Baseline → IO2-1a output size | Baseline → IO2-1a RSS p50 |
|---|---:|---:|---:|---:|
| Async native build/link, Release | 408.2 / 463.7 ms | 662.9 / 829.2 ms (+62.4% p50) | 55,832 → 1,474,952 B (26.4×) | 62.05 → 77.16 MiB |
| Sync native build/link, Release | 215.1 / 289.6 ms | 218.7 / 236.9 ms (+1.7% p50) | 34,024 → 34,024 B | 44.94 → 44.96 MiB |
| Async native process run, Release | 4.13 / 6.55 ms | 4.85 / 9.00 ms (+17.5% p50) | same artifact as above | 1.64 → 1.69 MiB |
| Sync native process run, Release | 3.96 / 5.94 ms | 3.88 / 7.64 ms (−1.9% p50) | same artifact as above | 1.62 → 1.62 MiB |

The Ashe CLI Release executable grows from 4.1 MiB to 22.3 MiB because it embeds the 18 MiB target `staticlib`; `cargo package` source archive for `ashe-cli` is 189.2 KiB compressed and the archive is built at installation time. Cargo workspace cold-build p50 was 6.358 s / 396.8 MiB baseline and 6.017 s / 434.1 MiB candidate; source-invalidated incremental p50 was 0.804 s / 185.3 MiB and 0.955 s / 239.2 MiB. Three samples are insufficient to attribute the small cold/warm timing differences; the candidate incremental and RSS deltas are visible but should be rechecked on a host with lower variance. No general performance improvement is claimed.

The sync fixture proves no consumer bridge symbols, dependencies, or runtime cost were introduced. The async size and build/link regressions are real tradeoffs of the selected installation mechanism and remain material. The archive hash matched across two independent macOS builds (`064bd03b3cf9f90a7aac67ba2a8dcc374753cf559a7d63eef03734fe01e6bb1d`). Measurements are platform-specific and do not establish Fedora performance or reproducibility across different Rust toolchains. Raw reports: [async build baseline](../benchmarks/results/macos-arm64-io2-1a-main-async-release-build.json), [async build candidate](../benchmarks/results/macos-arm64-io2-1a-worktree-async-release-build.json), [sync build baseline](../benchmarks/results/macos-arm64-io2-1a-main-sync-release-build.json), [sync build candidate](../benchmarks/results/macos-arm64-io2-1a-worktree-sync-release-build.json), [async run baseline](../benchmarks/results/macos-arm64-io2-1a-main-async-release-run.json), [async run candidate](../benchmarks/results/macos-arm64-io2-1a-worktree-async-release-run.json), [sync run baseline](../benchmarks/results/macos-arm64-io2-1a-main-sync-release-run.json), [sync run candidate](../benchmarks/results/macos-arm64-io2-1a-worktree-sync-release-run.json), [Cargo baseline](../benchmarks/results/macos-arm64-io2-1a-main-cargo-build.json), and [Cargo candidate](../benchmarks/results/macos-arm64-io2-1a-bridge-cargo-build.json).
