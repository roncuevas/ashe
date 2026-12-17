# Benchmark Fixtures

`fixtures/ashe/` holds small, deterministic, compilable programs covering the current language frontend:

- `core.ashe`: enum construction and exhaustive switching, tuples, optionals, and interpolation.
- `collections.ashe`: array literals, count, and ordinary bounds-checked subscripting.
- `errors.ashe`: checked division returning `Result` values for success and failure.
- `performance.ashe`: a 100,000-iteration safe integer loop for a short native-runtime smoke check.
- `async_cold.ashe`: calls an `async fn` with an owned string, verifies that a cold future does not execute its body, and destroys the unstarted frame on scope exit. `async_cold_sync_baseline.ashe` provides matching synchronous output for a first artifact/startup comparison; this fixture does not test `await` or task scheduling.
- `async_await.ashe`: compiles a non-throwing async child and parent containing `await`, then constructs the parent without running it. It measures frontend/codegen cost for await syntax, not async runtime or scheduler performance.
- `async_await_sync_baseline.ashe`: matching synchronous functions and arithmetic with the same printed output, for an approximate compiler-cost comparison. The async and sync sources have different semantics and generated IR, so interpret the delta as a feature-size signal rather than an isolated await-operation cost.
- `async_taskgroup.ashe`: starts one direct `async const` child in a linear `taskgroup` and verifies it runs before normal group exit. `async_taskgroup_sync_baseline.ashe` prints the same output synchronously for a small startup/runtime comparison; the async case currently uses a CPU-only polling loop and does not measure I/O wakeups or cancellation.

The CLI integration suite checks these fixtures so later measurements cannot silently use invalid Ashe programs. Run them directly with `cargo run -p ashe-cli -- check <path>`.

Before recording a CLI timing sample, the harness requires a sibling `.stdout` file, builds and runs the fixture, checks exact stdout, requires empty stderr, and confirms success. `run` also checks every warmup and measured execution; `check` and `build` validate fixture output before timing. The integration suite independently checks the checked-in fixtures with `cargo test --locked -p ashe-cli --test benchmark_fixtures`. Expected outputs are `core`: `sample`, `position: 12, 7`, `west`; `collections`: `count=4`, `selected=8`; `errors`: `success 7`, `failure divisionByZero`; `performance`: `4999950000`; async cold/await fixtures: `sync body ran`; and taskgroup plus its sync baseline: `child`, `body`, `done` on separate lines. The cold pair measures unstarted future construction/destruction; `async_await` measures compilation of await lowering without executing it; taskgroup measures normal-exit joining in the supported CPU-only subset.

After building the debug CLI binary, collect process-latency and peak-RSS samples with the Python 3.10+ standard-library harness. `check` measures frontend work, `build` includes Clang and linking and records executable size, and `run` records native startup/runtime after a separately measured build. `--release` selects the CLI's optimized build path for `build` and `run`.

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
```

The validator checks output equivalence, not performance. A shared manifest defines recognized languages, tasks, output, variants, and file extensions; both validation and token counting reject unknown or missing fixtures, wrong extensions, and invalid UTF-8 so malformed names cannot silently disappear from results. Run fixture-manifest unit tests with `python3 -m unittest discover -s benchmarks -p 'test_*.py'`. On macOS ARM64, Ashe, Python, Ruby, Rust, and Swift passed all 20 variants each; Julia, Kotlin, and Lua were unavailable. Token counts are one record per file and pinned tokenizer identity, with source and vocabulary hashes. The report contains 480 records (160 files × three tokenizer identities). For the canonical `generics` task, `cl100k_base` counts are Ashe 122, Julia 55, Kotlin 73, Lua 64, Python 54, Ruby 53, Rust 80, and Swift 64. For canonical `protocols`, they are Ashe 69, Julia 45, Kotlin 69, Lua 66, Python 82, Ruby 57, Rust 95, and Swift 64. These are syntax comparisons, not equivalent static guarantees: Python expresses a structural `Protocol` in annotations but does not enforce it at runtime; Julia's abstract type constraint does not check a required property; Ruby and Lua use dynamic conventions without static conformance checks. The `array_copy` task checks only one shallow scalar-array copy and append; Ashe and Swift use copy-on-write, Rust clones its vector, and other examples copy explicitly. It does not measure those strategies' speed or memory use, nor establish general ownership or nested-value correctness. Fixture results are design signals, not evidence of an overall language advantage or a complete AI-development cost. The task set still does not measure HTTP/JSON, async, modules, or multi-file projects. Counts are not summed across file boundaries.

Recorded performance artifacts: macOS ARM64 [`check`](results/macos-arm64-check.json), [`build debug`](results/macos-arm64-build-debug.json), [`run debug`](results/macos-arm64-run-debug.json), [`build release`](results/macos-arm64-build-release.json), and [`run release`](results/macos-arm64-run-release.json); Fedora 44 x86_64 Docker under emulation [`check`](results/fedora44-docker-x86_64-check.json), [`build debug`](results/fedora44-docker-x86_64-build-debug.json), [`run debug`](results/fedora44-docker-x86_64-run-debug.json), [`build release`](results/fedora44-docker-x86_64-build-release.json), and [`run release`](results/fedora44-docker-x86_64-run-release.json). Tokenizer artifacts: [`tokenizer-validation-macos-arm64.json`](results/tokenizer-validation-macos-arm64.json), [`token-counts.json`](results/token-counts.json), and [`token-counts.csv`](results/token-counts.csv). CLI reports use separate files for each mode/profile; compare only matching fixture hashes and toolchain metadata, and do not compare emulated Fedora results directly with native macOS.

To collect native Fedora results with the same fixtures and measurement counts, run `bash scripts/measure-fedora-performance.sh` from any checkout. It builds the CLI locally and writes a timestamped report directory under `benchmarks/results/` containing `check`, debug/release `build`, and debug/release `run` JSON files. The report metadata records the commit, Fedora version, machine architecture, and Rust/Clang versions; it accepts the distribution-provided Clang and records its exact version, so compare only matching toolchains. It refuses to label non-Fedora, container, or virtual-machine runs as physical Fedora; the script's environment checks are validated in Fedora Docker.

For the full v0.1 closure, use `bash scripts/close-v0.1-fedora.sh`. After all Fedora checks and both benchmark harnesses pass, it creates timestamped CLI and Cargo JSON paths and commits only those artifacts; it does not push. The Cargo report records workspace source SHA-256 separately from the optional workspace `.cargo/config.toml` fingerprint.
