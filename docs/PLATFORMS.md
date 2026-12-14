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

### Fedora
- Fedora 44 x86_64 verified in the GitHub Actions container job; no local Fedora host was used.
- Rust 1.100.1 and Cargo 1.100.1 (`x86_64-unknown-linux-gnu`).
- Clang/LLVM 22.1.8 (`x86_64-redhat-linux-gnu`, Fedora package `22.1.8-4.fc44`).
- Git 2.56.1.
- The current backend emits textual LLVM IR and invokes `clang`; it does not require `llvm-config` or a Rust LLVM binding.

## Cross-platform rules
- Do not hardcode Homebrew paths in shared project files.
- Do not hardcode Fedora system paths in shared project files.
- Find `clang` on `PATH` for native builds; the current text-IR backend does not require `llvm-config`.
- Array interpolation uses the POSIX `open_memstream` API; native targets must provide it. The macOS ARM64 implementation was verified locally, and the Fedora x86_64 implementation should be covered by CI.
- Keep frontend crates platform-independent.
- Use conditional compilation only in platform-specific runtime/codegen portions.
- Test on both macOS and Fedora.
- Keep line endings, path handling, and filesystem assumptions portable.
- Do not assume that a host-native binary can run on another OS or architecture.

## Initial target matrix
Verified development/test environments:
- macOS ARM64.
- Fedora 44 x86_64 in hosted CI (a local Fedora host remains untested).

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
