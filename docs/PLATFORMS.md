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
- Fedora 44.
- Need to collect:
  - `rustc --version`
  - `cargo --version`
  - `llvm-config --version`
  - `llvm-config --host-target`
  - `clang --version`
  - `git --version`
  - `uname -m`

## Cross-platform rules
- Do not hardcode Homebrew paths in shared project files.
- Do not hardcode Fedora system paths in shared project files.
- Use `llvm-config` or a documented LLVM discovery mechanism.
- Keep frontend crates platform-independent.
- Use conditional compilation only in platform-specific runtime/codegen portions.
- Test on both macOS and Fedora.
- Keep line endings, path handling, and filesystem assumptions portable.
- Do not assume that a host-native binary can run on another OS or architecture.

## Initial target matrix
Development hosts:
- macOS ARM64.
- Fedora 44 (architecture to verify).

Potential compilation targets, subject to support and toolchain validation:
- macOS ARM64.
- macOS x86_64.
- Linux x86_64.
- Linux ARM64.

## Environment checks

Run on each host:

```bash
rustc --version
cargo --version
llvm-config --version
llvm-config --host-target
clang --version
git --version
uname -m
```

## LLVM version policy
LLVM 22.1.x is the intended common initial line because macOS has 22.1.8 installed and Fedora 44 is expected to provide LLVM 22. Verify the exact Fedora package version before pinning dependencies or writing CI. Do not assume a Fedora package version without checking the machine.
