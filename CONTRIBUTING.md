# Contributing to Ashe

Thank you for your interest in contributing to Ashe! This guide outlines how to report issues, set up your environment, run validation checks, and submit pull requests.

By participating in this project, you agree to abide by our [Code of Conduct](CODE_OF_CONDUCT.md). For security vulnerabilities, please follow our [Security Policy](SECURITY.md) instead of opening a public issue.

## Before You Start

Ashe is an experimental compiled programming language implemented in Rust (Edition 2024) with a textual LLVM IR backend compiled and linked via system Clang.

Before making architectural or language-level changes, review:

- [`README.md`](README.md) — project overview and documentation map
- [`docs/STATUS.md`](docs/STATUS.md) — confirmed decisions, proposals, open questions, and current status
- [`docs/V0.1_SCOPE.md`](docs/V0.1_SCOPE.md) — initial release scope
- [`AGENTS.md`](AGENTS.md) — repository engineering rules and conventions

> **Language design rule:** Treat items marked **confirmed** as settled decisions. Items marked **proposal** or **open** must not be silently implemented as finalized syntax or semantics. Do not change public grammar, ABI, safety rules, or licensing policy without explicit maintainer approval.

## Reporting Bugs and Requesting Features

- Open an issue on [GitHub Issues](https://github.com/roncuevas/Ashe/issues).
- For compiler bugs, include:
  - A minimal `.ashe` reproducer (and `Package.ashe` if package mode is involved)
  - The command run and exact stdout/stderr or diagnostic output (`--diagnostics json` is helpful)
  - Expected vs. actual behavior
  - Your OS, architecture, Rust toolchain version, and Clang version
- For security issues, **do not** open a public issue; see [`SECURITY.md`](SECURITY.md).

## Development Environment

Primary development targets are **macOS Apple Silicon**, **Fedora 44 Linux**, and **Ubuntu 24.04 Linux**.

The CI validation script (`scripts/validate-common.sh`) pins:

- **Rust:** `1.100.1` (with `clippy` and `rustfmt`)
- **Clang:** `22.1.8`
- **Python 3** (for archive verification, architecture checks, and benchmark harness tests)

On Linux, you can run the platform validation script directly:

```bash
# Ubuntu 24.04
bash scripts/test-ubuntu.sh

# Fedora 44
bash scripts/test-fedora.sh
```

## Running Tests and Checks

Run the relevant checks before opening a pull request:

```bash
# Formatting
cargo +1.100.1 fmt --all -- --check

# Workspace unit and integration tests
cargo +1.100.1 test --workspace --locked

# Clippy
cargo +1.100.1 clippy --workspace --all-targets --locked -- -D warnings

# Architecture layering checks
python3 scripts/check_architecture.py --toolchain 1.100.1
```

If you change the frontend lexer, parser, or package manifest parsing, also run the bounded fuzz targets described in [`fuzz/README.md`](fuzz/README.md):

```bash
cd fuzz
cargo fuzz run lexer -- -max_total_time=30 -max_len=4096 -timeout=2 -seed=20261215
cargo fuzz run parser -- -max_total_time=30 -max_len=4096 -timeout=2 -seed=20261215
cargo fuzz run package_manifest -- -max_total_time=30 -max_len=4096 -timeout=2 -seed=20261215
```

CI runs Ubuntu 24.04 checks and frontend fuzzing on pull requests targeting `main`. Fedora 44 checks run on pushes to `main` and manual dispatch.

## Engineering Conventions

- **Incremental, vertical slices:** Prefer small, compiling, tested changes over speculative scaffolding.
- **Layer independence:** Keep lexer, parser, AST, semantic analysis, and language rules independent of LLVM and host-specific assumptions.
- **File size and modularity:** Aim for 200–500 lines per Rust source file where cohesive. CI enforces a 1,000-line review threshold across `crates/**/*.rs`.
- **Reuse first:** Before writing a non-trivial component or adding a dependency, check existing crates and established open-source options, and document tradeoffs in [`docs/reuse-decisions.md`](docs/reuse-decisions.md). Explain why any new dependency is needed.
- **Safety and errors:** Avoid unnecessary `unsafe` Rust; every `unsafe` block requires a clear safety comment. Keep compiler diagnostics deterministic and source-located. Avoid global mutable compiler state.
- **Testing:** Add unit tests for lexer/parser/semantic behavior and integration tests for language programs. Do not claim a feature works until a test demonstrates it.
- **Performance claims:** Back optimization claims with reproducible measurements (see [`benchmarks/README.md`](benchmarks/README.md)).

## Commit and Pull Request Guidelines

- Branch from `main` and keep pull requests focused on a single concern.
- Split independent, reviewable changes into atomic [Conventional Commits](https://www.conventionalcommits.org/) (for example, `feat(parser): add tuple expressions` or `docs: add community health files`).
- Do **not** add AI or assistant co-author trailers to commits.
- Keep behavior-preserving refactors separate from feature or diagnostic changes.
- In your pull request description, summarize:
  - What changed and why
  - Tests and checks run, with their results
  - Platform(s) tested
  - Any known limitations or follow-up work

## Licensing

Ashe-authored code and documentation are dual-licensed under **MIT OR Apache-2.0**. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [`docs/LICENSES.md`](docs/LICENSES.md).

By submitting a contribution to Ashe, you agree that your contribution will be licensed under the same `MIT OR Apache-2.0` terms, unless explicitly stated otherwise.
