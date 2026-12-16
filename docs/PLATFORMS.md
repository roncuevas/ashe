# Platforms and development environments

## Development hosts

### macOS
Verified user environment:
- Apple Silicon (ARM64).
- Rust 1.99.1.
- Cargo 1.99.1.
- LLVM 22.1.8.
- Clang 22.1.8.
- LLVM host target: `arm64-apple-darwin27.0.0`.
- Git 2.54.0 (Apple Git).
- Homebrew LLVM path observed: `/opt/homebrew/Cellar/llvm@22/22.1.8/bin`.
- Earlier validation at commit `d917a5f` (2026-12-16): the ASan/UBSan ownership integration test, all 262 workspace tests, formatting, Clippy with warnings denied, and 13 benchmark harness tests pass on macOS 27.2.1 ARM64 with Rust/Cargo 1.99.1 and Clang 22.1.8. The sanitizer fixture runs generated programs at `-O0` and `-O2` and checks that no tracked allocations remain before runtime cleanup.
- v0.2 candidate worktree based on `45857df` (2026-12-16): formatting, Clippy with warnings denied, all 266 locked workspace tests, 24 benchmark harness tests, archive/license verification, and fresh offline install/check/run of the v0.2 sample pass on macOS 27.2.1 ARM64 with Rust/Cargo 1.99.1 and Clang 22.1.8. Changes were uncommitted at validation time; no main CI result is available for this worktree.
- VS Code and IntelliJ IDEA Ultimate available.
- Codex is intended as the primary coding agent.
- An earlier macOS ARM64 fixture passed formatting and all 254 workspace tests, Clippy with warnings denied, the 8 Python benchmark harness tests, and `git diff --check` natively on macOS ARM64 with Rust/Cargo 1.99.1; the full suite with CI-pinned Rust/Cargo 1.100.1 passed on the preceding fixture snapshot. An earlier Fedora validation script passed in Fedora 44 aarch64 and x86_64 Docker with Rust/Cargo 1.100.1 and Clang 22.1.8; x86_64 runs under emulation on the ARM64 Docker host. CLI integration tests cover dynamic string aliases and returned values, optional and array nesting, repeated loop temporaries, cleanup when a later call argument throws, replacement of dynamic strings in mutable bindings and struct fields, caught errors inside interpolated string values, nested dynamic-string tuple destructuring while preserving a borrowed source, array-owning loop exits, enum construction cleanup when a later payload throws, recursive enum and struct formatting, enum payload, struct, and optional equality, generic reads of get-only protocol properties, and dynamic String iteration over 1-, 2-, 3-, and 4-byte UTF-8 scalars with a stable snapshot, empty input, `break`, `continue`, early `return`, and caught error propagation. The ASan/UBSan fixture also discards dynamic `String`, `Array<String>`, tuple, struct, enum, and optional results in a 16-iteration loop and checks that the allocation registry is empty before process cleanup. Codegen/IR unit tests check recursive drops for owned tuple fields discarded by `_`, loop-local owners dropped before loop control, and generated array/string refcount guards against nonpositive counts and `i64::MAX`. Invalid UTF-8 and incomplete UTF-8 sequences are checked across `ashe check`, `ashe build`, and `ashe run`.

### Fedora
- v0.2 main validation at commit `91f581a` (2026-12-16): GitHub Actions Fedora 44 x86_64 checks passed in run [49852683794](https://github.com/roncuevas/Ashe/actions/runs/49852683794), including formatting, all locked workspace tests, Clippy, package/archive/license checks, all 24 benchmark harness tests, ASan/UBSan, and offline CLI installation/check/run. Frontend fuzzing passed lexer and parser jobs in run [49852685065](https://github.com/roncuevas/Ashe/actions/runs/49852685065). Native Fedora 45 v0.2 performance is not claimed.
- Fresh validation at commit `f6d6916` (2026-12-15): `bash scripts/test-fedora.sh` passes in a Fedora 44 aarch64 Docker container on the ARM64 macOS host with Rust/Cargo 1.100.1 and Clang 22.1.8. It passes formatting, the complete workspace suite, Clippy, packaging and archive/license verification, all 8 benchmark harness tests, ASan/UBSan ownership coverage, sample execution, and offline CLI install/check/run. `CARGO_TARGET_DIR` was set to a container-local `/tmp` directory so macOS build artifacts were not reused. This is container evidence, not native Fedora hardware validation; the x86_64 container was not rerun for this update.
- Fresh x86_64 validation at commit `2cdd036` (2026-12-15): the same complete script passes in Fedora 44 x86_64 Docker under emulation on the ARM64 macOS host, using Rust/Cargo 1.100.1 and Clang 22.1.8 with a container-local `CARGO_TARGET_DIR`. All workspace tests, Clippy, packaging/archive/license checks, 8 benchmark tests, ASan/UBSan, sample execution, and offline CLI install/check/run pass. This does not replace native x86_64 Fedora validation.
- Current validation at commit `4ee789c` (2026-12-16): the complete `bash scripts/test-fedora.sh` passes in a Fedora 44 aarch64 container on the Apple Silicon host, with Rust/Cargo 1.100.1 and Clang 22.1.8. It includes workspace tests, formatting, Clippy, archive/license checks, 13 benchmark harness tests, ASan/UBSan, sample execution, and fresh offline CLI install/check/run. `CARGO_TARGET_DIR` is container-local; this does not claim Fedora 45 or native Fedora performance for this commit.
- Current worktree validation (2026-12-16): `docker run --rm --platform linux/arm64 -v "$PWD:/workspace" -w /workspace fedora:44 bash scripts/test-fedora.sh` passes with the nested tuple-field/call-error and owned array-iteration error/catch regressions. Formatting, the source-size gate, the full workspace suite, Clippy, package/archive/license verification, all 13 benchmark tests, ASan/UBSan, sample execution, and fresh offline CLI install/check/run pass. The container ran on the Apple Silicon host; this is Fedora 44 aarch64 container evidence, not native Fedora hardware or Fedora 45 evidence.
- v0.3 `copy` matrix expansion (2026-12-16): after adding sanitizer runtime coverage for scalar, string, optional, tuple, struct, enum payload, and nested-array copies (including reassignment, `own` forwarding, return, and later-argument failure), the full `scripts/test-fedora.sh` passed in Fedora 44 aarch64 Docker. Workspace tests, Clippy, archive/license checks, 24 benchmark tests, ASan/UBSan, sample execution, and offline CLI install/check/run passed. This validates the expanded worktree on the Fedora container; native Fedora 45 validation is still required for the current v0.3 stage.
- v0.3 conditional copy transfer (2026-12-16): the full Fedora script passed again after adding a `copy` parameter that conditionally moves into `own`, covering both the transfer and callee-drop branch under the allocation sanitizer. The 286-test workspace, Clippy, package/archive/license checks, 24 benchmark tests, ASan/UBSan, sample, and offline CLI install/check/run passed in Fedora 44 aarch64 Docker. This is container evidence; Fedora 45 native validation remains outstanding.
- v0.3 copy callee-error cleanup (2026-12-16): the full Fedora script passed again after adding a `copy` parameter whose callee propagates a conversion error. The sanitizer confirms cleanup after control has entered the callee. The 286-test workspace, Clippy, package/archive/license checks, 24 benchmark tests, ASan/UBSan, sample, and offline CLI install/check/run passed in Fedora 44 aarch64 Docker. Fedora 45 native validation remains outstanding.
- v0.2 candidate worktree based on `45857df` (2026-12-16): the same full `scripts/test-fedora.sh` passes in a Fedora 44 aarch64 container on Docker Desktop ARM64. It includes the v0.2 acceptance integration test, formatting, workspace tests, Clippy, archive/license checks, 24 benchmark tests, ASan/UBSan, and fresh offline CLI installation/check/run. This is container evidence; native Fedora 45 testing and Fedora performance measurements for v0.2 are not claimed.
- v0.1 closure (2026-12-16): after central temporary tracking moved into `function_temporaries.rs`, macOS ARM64 passed 263 workspace tests, formatting, Clippy, 13 benchmark harness tests, and `git diff --check`; Fedora 44 aarch64 Docker passed the full `scripts/test-fedora.sh`, including workspace tests, archive/license verification, ASan/UBSan, sample, and fresh CLI install/check/run. Fedora 45 Workstation Edition x86_64 native checks and performance collection completed through `scripts/close-v0.1-fedora.sh`; six timestamped reports record the measured commit, source hash, tool versions, outputs, and measurements. The evidence closes the v0.1 platform/performance gates; see [`releases/v0.1.0-report.md`](releases/v0.1.0-report.md).
- Earlier check/build pipeline validation on the `f643d57` snapshot: Fedora 44 aarch64 Docker passed the full `bash scripts/test-fedora.sh` on the worktree based on `f643d57`, including all 254 workspace tests. `ashe check` now validates lowering and LLVM IR emission through the same shared path as `build`/`run` without invoking Clang; a CLI integration test also succeeds with an empty `PATH`.
- An earlier sanitizer probe covered an owned `Array<String>` interpolated before a later expression throws; ASan/UBSan and the empty-allocation assertion pass on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation on the ARM64 host. Both full Fedora scripts pass all 254 workspace tests and the release validation checks.
- The full `bash scripts/test-fedora.sh` workflow passed at commit `80bdb04` in Fedora 44 aarch64 Docker and x86_64 Docker under emulation on the ARM64 host, using Rust/Cargo 1.100.1 and Clang 22.1.8. Each run passed formatting, workspace tests, Clippy, packaging and license checks for all seven crates, benchmark harness tests, ASan/UBSan with both Clang `-O0` and `-O2`, native sample execution, and fresh offline CLI install/check/run. These are historical container results; the Fedora 45 native closure uses commit `7e71afc`, detailed in the v0.1 report.
- The current sanitizer fixture also verifies cleanup when a later tuple element throws after an owned `String` and `Bag` were constructed, and when the same owned tuple is an earlier call argument before a later argument throws. The allocation registry is empty on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation on an ARM64 host.
- The sanitizer probe additionally passes a dynamic `String` from optional coalescing into a partially initialized `Struct` before a later field throws; ASan/UBSan report no live allocations on macOS ARM64 or Fedora 44 aarch64 Docker.
- An earlier Fedora 44 aarch64 Docker run passed the full `bash scripts/test-fedora.sh` workflow on its fixture with Rust/Cargo 1.100.1 and Clang 22.1.8. It covers formatting, 254 workspace tests, Clippy, packaging/license checks, 8 Python benchmark tests, sanitizer paths, sample execution, and fresh offline CLI installation. The container runs on an ARM64 Docker host; the later user-reported native Fedora validation ran on Fedora Linux 45 Workstation Edition x86_64.
- An earlier Fedora 44 x86_64 Docker run under emulation passed the same full script and its fixture with Rust/Cargo 1.100.1 and Clang 22.1.8. The container ran under emulation on an aarch64 Docker host; see [`performance.md`](performance.md#fedora-44-docker-baseline-emulated).
- The stdout-failure regression passes on macOS ARM64, Fedora 44 aarch64, and Fedora 44 x86_64 under emulation. It confirms each host's libc stdout symbol and verifies exit status 1 after a successful build when the output reader closes.
- The latest ASan/UBSan run on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation confirms that appending a borrowed `String` subscript value to another array retains it before the source element is replaced, replacing an element with another borrowed element from the same array—including exact self-assignment—preserves the values, and switching over an owned temporary enum transfers its `String` and `Array<String>` payloads into case bindings and drops them when a `try` in the case body throws. The allocation registry is empty before process cleanup.
- The sanitizer fixture now also checks chained member extraction from a temporary nested tuple containing dynamic strings; the extended test passes on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation, with an empty allocation registry. The x86_64 container ran on the ARM64 Docker host.
- The sanitizer fixture also checks heap-backed `for-in` snapshots across early `return`, `break`, `continue`, and caught error exits. The expanded probe passes on macOS ARM64 and Fedora 44 aarch64 Docker with no live allocations left before cleanup.
- ASan/UBSan also verifies cleanup of a dynamic `String` replacement when an array write raises a caught out-of-bounds error; the allocation registry is empty on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation.
- Fedora 44 x86_64 also passed hosted GitHub Actions CI at baseline `0d3811e` (run `49228946928`). Run `49571489776` tested commit `4f26874`: Fedora passed; macOS failed only in the sanitizer test because the runner rejects `ASAN_OPTIONS=detect_leaks=1` as unsupported. The macOS-local fix omits leak detection on Apple hosts while retaining the explicit allocation-registry assertion; its targeted sanitizer test passes locally. Later Linux-only run 49594865626 passed the Fedora 44 validation script on commit ab73a45; GitHub Actions no longer runs a macOS job.
- GitHub Actions installs Rust/Cargo 1.100.1 and Python 3.13 in both jobs, runs tests and Clippy with `--locked`, and runs the standard-library benchmark harness tests. The macOS baseline uses Rust/Cargo 1.99.1. The Fedora full script passes under Rust/Cargo 1.100.1 in aarch64 and x86_64 Docker; the native Fedora 45 closure report also records Rust/Cargo 1.100.1.
- Clang/LLVM 22.1.8 is installed from Fedora 44 (`22.1.8-4.fc44`); targets are `x86_64-redhat-linux-gnu` and `aarch64-redhat-linux-gnu`, respectively.
- Git 2.56.1.
- The current backend emits textual LLVM IR and invokes `clang`; it does not require `llvm-config` or a Rust LLVM binding.
- A current struct-mutation sample was passed through `ashe build` with Clang configured for `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`; `file` identified both outputs as ELF relocatable objects. Clang used `-c`, so neither object was linked or executed. This checks target code generation for the current IR sample but does not replace Fedora CI or the separately user-reported native Fedora Linux 45 x86_64 run.

## Cross-platform rules
- Do not hardcode Homebrew paths in shared project files.
- Do not hardcode Fedora system paths in shared project files.
- Find `clang` on `PATH` for native builds; the current text-IR backend does not require `llvm-config`.
- Array interpolation uses the POSIX `open_memstream` API; native targets must provide it. Current Rust workspace gates pass on macOS ARM64 and Fedora 44 Docker for both aarch64 and x86_64; the x86_64 container ran under emulation on macOS Apple Silicon.
- Keep frontend crates platform-independent.
- Use conditional compilation only in platform-specific runtime/codegen portions.
- Test on both macOS and Fedora.
- Keep line endings, path handling, and filesystem assumptions portable.
- Do not assume that a host-native binary can run on another OS or architecture.

## Initial target matrix
Verified development/test environments:
- macOS ARM64 with the current worktree.
- The recorded v0.1 source passed Rust workspace gates and benchmark harness tests in Fedora 44 aarch64 and x86_64 Docker; x86_64 ran under emulation on macOS Apple Silicon. The Fedora 45 native closure report records commit `7e71afc`. Linux-only hosted CI run 49594865626 passed on commit ab73a45; no macOS runner is configured.

Potential compilation targets, subject to support and toolchain validation:
- macOS ARM64.
- macOS x86_64.
- Linux x86_64.
- Linux ARM64.

## Environment checks

Run on a development host to record its environment:

```bash
rustc --version
cargo --version
clang --version
git --version
uname -m
```

## One-command Fedora check

After downloading and extracting the repository, run `bash scripts/test-fedora.sh` from its root. On first run it uses `sudo dnf` to install Git, rustup-init, Clang, compiler-rt, GCC, and Python 3, bootstraps rustup, installs Rust 1.100.1 for the current user, then runs formatting, workspace tests, Clippy, offline packaging and archive checks for all workspace crates, benchmark harness tests, the sanitizer ownership test, a native Ashe sample, and a fresh offline CLI install in a temporary root with version/check/run verification. It needs network access for Fedora packages and the Rust toolchain; no SSH setup or GitHub Actions run is required. The full script passes in Fedora 44 aarch64 Docker and x86_64 Docker under emulation on the ARM64 host. Native Fedora 45 checks and performance measurements are recorded for v0.1 closure in the release report.

The v0.1 native performance gate is closed. For a deliberate repeat of its validation/baseline procedure on physical Fedora 45 x86_64, run `bash scripts/close-v0.1-fedora.sh`. It reruns the full checks, collects CLI and Cargo build baselines, and commits the new reports locally without pushing. It rejects other OS versions, architectures, containers, and virtual machines so the recorded numbers cannot be mistaken for physical-host results.

## LLVM version policy
LLVM/Clang 22.1.8 is verified on macOS ARM64 and Fedora 44 x86_64 CI. Native Fedora 45 reports Clang 23.1.6 (`23.1.6-1.fc45`), and the full Fedora validation passed with that toolchain. The backend invokes the system `clang` directly, so LLVM is a platform toolchain requirement rather than a Rust crate dependency. Benchmark reports record the installed version; compare results only when toolchain versions match.
