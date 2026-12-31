# Ashe

<p align="center">
  <img src="assets/ashe-readme-banner.png" alt="Ashe — a compiled language for clear, safe, native software" width="960">
</p>

Ashe is an experimental, general-purpose compiled language with readable, Swift-inspired syntax, static typing, Rust-inspired ownership, and native code generation through LLVM. The project explores safe systems programming and gradual interoperability with existing ecosystems.

> **Project status:** v0.1–v0.8 have bounded technical GO decisions recorded in the project docs. v0.9 work is in progress; individual slices have limited GO, but v0.9 does not have global technical GO. No stable language or ABI guarantees are made. See [`docs/STATUS.md`](docs/STATUS.md) and [`docs/ROADMAP.md`](docs/ROADMAP.md).

## What is in the repository

The Cargo workspace contains Ashe's lexer, parser, AST, semantic analysis, typed IR, textual LLVM IR backend, and CLI. The CLI supports checking, building, and running standalone programs, plus local package projects, tests, diagnostics, and selected C/Rust/Swift interoperability paths.

The language and compiler are still evolving. Implemented behavior and known limits are documented in [`docs/STATUS.md`](docs/STATUS.md), [`docs/LANGUAGE_OVERVIEW.md`](docs/LANGUAGE_OVERVIEW.md), and [`docs/CLI.md`](docs/CLI.md). Roadmap proposals are not automatically supported features.

## Example

```ashe
fn main() {
    const language = "Ashe"
    print("Hello, \(language)!")
}
```

With the Ashe CLI installed, compile and run a file:

```bash
ashe build main.ashe
ashe run main.ashe
```

For a local package project, the supported commands include:

```bash
ashe check
ashe build --locked
ashe run --locked
ashe test
```

Package sources live under `Sources/`; see [`docs/PACKAGES_AND_MODULES.md`](docs/PACKAGES_AND_MODULES.md). On Fedora, [`scripts/test-fedora.sh`](scripts/test-fedora.sh) installs the required toolchain and runs the project checks. Platform requirements are in [`docs/PLATFORMS.md`](docs/PLATFORMS.md).

## Start here

- [`docs/LANGUAGE_OVERVIEW.md`](docs/LANGUAGE_OVERVIEW.md) — language syntax and implemented subsets.
- [`docs/STATUS.md`](docs/STATUS.md) — confirmed decisions, current progress, and limitations.
- [`docs/ROADMAP.md`](docs/ROADMAP.md) — staged project direction.
- [`docs/CLI.md`](docs/CLI.md) — command-line usage.
- [`docs/COMPILER_ARCHITECTURE.md`](docs/COMPILER_ARCHITECTURE.md) — compiler structure.
- [`docs/INTEROPERABILITY.md`](docs/INTEROPERABILITY.md) — C, Rust, and Swift interoperability status.
- [`benchmarks/README.md`](benchmarks/README.md) — benchmark methods and evidence.

## License

Ashe-authored code and documentation are available under MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [`docs/LICENSES.md`](docs/LICENSES.md). Third-party dependencies and benchmark assets retain their own terms.
