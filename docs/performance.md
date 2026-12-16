# Performance and AI benchmarks

Measure cold/warm compilation, incremental builds, peak RSS, runtime, startup, binary size, and memory usage. Compare equivalent programs with Rust and Swift. Record hardware, OS, toolchain, flags, workload, repetitions and variability.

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
