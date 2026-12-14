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
- VS Code and IntelliJ IDEA Ultimate available.
- Codex is intended as the primary coding agent.
- The current worktree passed formatting, all 123 workspace tests, Clippy with warnings denied, and `git diff --check` natively on macOS ARM64. CLI integration tests verify source line tables, bundle replacement, byte-identical repeated executables and DWARF, matching executable/dSYM UUIDs, and native monomorphized generic functions.

### Fedora
- Fedora 44 x86_64 current-worktree container verification passed formatting, all 123 workspace tests, and Clippy with warnings denied, including source-level DWARF line-table inspection, rebuilding over an existing executable, byte-identical repeat builds, and native generic-function specializations. It ran under x86_64 emulation on Docker Desktop hosted by an ARM64 Mac; this does not verify native x86_64 hardware or a Fedora host.
- Fedora 44 x86_64 also passed hosted GitHub Actions CI at baseline `0d3811e` (run `49228946928`). The current worktree has not yet run in hosted CI.
- An earlier local Fedora 44 aarch64 container run passed formatting, 110 workspace tests, and Clippy before tuple-member mutation was added.
- Rust 1.100.1 and Cargo 1.100.1 were used in the Fedora containers (`x86_64-unknown-linux-gnu` for the current emulated run and `aarch64-unknown-linux-gnu` for the earlier local run).
- Clang/LLVM 22.1.8 is installed from Fedora 44 (`22.1.8-4.fc44`); targets are `x86_64-redhat-linux-gnu` and `aarch64-redhat-linux-gnu`, respectively.
- Git 2.56.1.
- The current backend emits textual LLVM IR and invokes `clang`; it does not require `llvm-config` or a Rust LLVM binding.
- A current struct-mutation sample was passed through `ashe build` with Clang configured for `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`; `file` identified both outputs as ELF relocatable objects. Clang used `-c`, so neither object was linked or executed. This checks target code generation for the current IR sample but does not replace Fedora CI or a native Fedora run.

## Cross-platform rules
- Do not hardcode Homebrew paths in shared project files.
- Do not hardcode Fedora system paths in shared project files.
- Find `clang` on `PATH` for native builds; the current text-IR backend does not require `llvm-config`.
- Array interpolation uses the POSIX `open_memstream` API; native targets must provide it. The current macOS ARM64 implementation was verified natively, and the current Fedora 44 x86_64 userland passed under emulation. The earlier aarch64 container run predates tuple-member mutation.
- Keep frontend crates platform-independent.
- Use conditional compilation only in platform-specific runtime/codegen portions.
- Test on both macOS and Fedora.
- Keep line endings, path handling, and filesystem assumptions portable.
- Do not assume that a host-native binary can run on another OS or architecture.

## Initial target matrix
Verified development/test environments:
- macOS ARM64.
- Fedora 44 x86_64 in an emulated local Docker container with the current worktree; Fedora 44 x86_64 hosted CI at baseline `0d3811e`; Fedora 44 aarch64 local container at the earlier 110-test checkpoint. Native Fedora and x86_64 hardware runs remain untested.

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

## LLVM version policy
LLVM/Clang 22.1.8 is verified on macOS ARM64 and Fedora 44 x86_64 CI. The current backend invokes the system `clang` directly, so LLVM is a platform toolchain requirement rather than a Rust crate dependency. Recheck the installed version when changing the backend or CI image.
