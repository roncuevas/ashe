# Ashe — Project Context

**Status:** v0.1 through v0.7 and bounded v0.8 interoperability slices have technical GO for their recorded scopes. The global v0.8 acceptance decision remains open; no release or tag is claimed. Ashe has bounded async functions, `await`, and structured taskgroups, but no external I/O wakeup provider. See `docs/STATUS.md` and the release reports for evidence and limits.
**Current development stage:** the v0.8-A String bridge, bounded serde_json integration, C1 scalar adapter, and C2 discovery/wrapper slices are integrated. A global v0.8 evidence audit is recorded at [`docs/releases/v0.8.0-global-audit-2026-12-20.md`](docs/releases/v0.8.0-global-audit-2026-12-20.md), pending the owner's acceptance decision. v0.9 Tokio/Reqwest remains a proposal; the provider contract is documented in [`docs/V0.9_IO0_PROVIDER_CONTRACT.md`](docs/V0.9_IO0_PROVIDER_CONTRACT.md) and has not been approved for implementation. See [`docs/STATUS.md`](docs/STATUS.md) and [`docs/ROADMAP.md`](docs/ROADMAP.md).
**Compiler implementation language:** Rust Edition 2024
**Code generation backend:** textual LLVM IR compiled and linked with Clang 22.x
**Primary development platforms:** macOS Apple Silicon and Fedora Linux
**Project language name:** Ashe (provisional; trademark/domain/project-name checks remain outstanding)
**License:** MIT OR Apache-2.0; see [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [`docs/LICENSES.md`](docs/LICENSES.md)

Ashe is a general-purpose compiled programming language intended to combine:
- Ruby-inspired expressiveness and readability with Swift-like clarity and ergonomics.
- Rust-inspired memory safety and ownership/borrowing.
- Mojo and other systems languages are comparative references for selected implementation and performance trade-offs, not compatibility targets.
- Native performance through LLVM.
- A future interoperability layer, especially for Swift/iOS and Kotlin/Android.
- AI-native tooling and source design that reduce development effort while preserving readability and safety.

This repository context is the source of truth for the current design. Read `docs/STATUS.md` first. Decisions explicitly marked **confirmed** should be treated as current project decisions. Items marked **proposal** or **open** must not be silently treated as finalized.

## Current goals

1. Build a working compiler incrementally, starting with a small, testable frontend.
2. Keep the language frontend independent of LLVM and host operating system.
3. Compile natively on macOS and Fedora.
4. Establish a clear language specification before implementing each feature.
5. Keep advanced language features and mobile bindings in the architecture, but do not attempt to implement everything in v0.1.

## Current implementation

The workspace includes an AST, lexer, parser, semantic checker, typed core IR, LLVM text emitter, and the `ashe check`, `ashe build`, and `ashe run` commands. v0.6 added scalar C imports and exports through Clang, `unsafe`-gated foreign calls, shared libraries, bidirectional Rust wrappers through `extern "C"`, and one tested Rust-owned UTF-8 buffer protocol using opaque integer handles. Supported scalar ABI values are `Int`, `Float64`, and no-result functions (C `void`); the handle protocol is an explicitly unsafe wrapper contract. This is not a stable ABI or general library importer. See [`docs/STATUS.md`](docs/STATUS.md) for evidence and limits, and [`docs/ROADMAP.md`](docs/ROADMAP.md) for the release sequence.

Compiler errors can be requested as structured JSON with `ashe check <source-file> --diagnostics json`; see [`docs/CLI.md`](docs/CLI.md) for the diagnostic schema.

On Fedora, run `bash scripts/test-fedora.sh` from the downloaded repository to install the required toolchain and execute the project checks. See [`docs/PLATFORMS.md`](docs/PLATFORMS.md) for details.

## Local package projects

The v0.5 package workflow supports native `Package.ashe`, local path dependencies, deterministic `Package.lock`, multiple source modules, `ashe init`, isolated `ashe test`, and bundled source libraries. Import the initial standard library as follows:

```bash
ashe check
ashe build --locked
ashe run --locked
```

```text
import Std.Math
import Std.Text
import Std.Collections
```

Package sources live under `Sources/`. Existing commands such as `ashe run main.ashe` continue to compile standalone files. Local dependency source files remain mutable; the lockfile records the dependency graph and manifest versions, not source checksums.

## First executable sample

Compile and run:

```ashe
fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1

    print("Hello, \(language)!")
    print(version)
}
```

These standalone commands are implemented; package-mode `ashe test` runs tests from a package root:

```bash
ashe build main.ashe
ashe build main.ashe --release
ashe run main.ashe
ashe test
```

## License

Ashe-authored code and documentation are available under MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [the third-party licensing notes](docs/LICENSES.md). Third-party dependencies and benchmark assets retain their own terms.

## Documentation map

- `docs/STATUS.md` — confirmed decisions, proposals, open questions, and current status.
- `docs/VISION.md` — project goals and non-goals.
- `docs/AI_NATIVE_DESIGN.md` — AI-native design goals and evaluation principles.
- `docs/AGENT_OPTIMIZATION.md` — reuse-first engineering, performance measurement, and AI tooling guidance.
- `docs/reuse-decisions.md` — evaluated compiler component reuse and dependency decisions.
- `docs/DIAGNOSTICS.md` — machine-readable diagnostic schema and code registry.
- `docs/CLI.md` — command behavior and diagnostic output.
- `docs/LANGUAGE_OVERVIEW.md` — current language design.
- `docs/V0.1_SCOPE.md` — proposed first release scope.
- `docs/SYNTAX.md` — syntax examples and conventions.
- `docs/SEMANTICS.md` — implemented language behavior and known limits.
- `docs/ARGUMENT_LABELS.md` — confirmed function argument-label and overload rules.
- `docs/LEXER.md` — lexical rules and source spans.
- `docs/PARSER.md` — grammar and parser design.
- `docs/MEMORY_MODEL.md` — ownership, borrowing, copying, and lifetimes.
- `docs/CONCURRENCY.md` — concurrency and parallelism design.
- `docs/COMPILER_ARCHITECTURE.md` — compiler architecture and crate responsibilities.
- `docs/PLATFORMS.md` — macOS/Fedora development and portability.
- `docs/INTEROPERABILITY.md` — C/Rust/Swift/Kotlin interoperability status and staged import feasibility.
- `docs/V0.8_A_DATA_BOUNDARY.md` — proposed UTF-8 and byte-buffer FFI contract for review before implementation.
- `docs/V0.8_B_GENERATOR.md` — approved bounded serde_json recipe format and generated-adapter contract.
- `docs/V0.8_C_RUST_API_DISCOVERY.md` — proposal-only comparison and capability classification for future Rust adapter generation.
- `docs/PACKAGES_AND_MODULES.md` — modules, packages, dependencies, and CLI.
- `docs/ROADMAP.md` — incremental implementation roadmap.
- `docs/OPEN_QUESTIONS.md` — decisions still required.
- `benchmarks/README.md` — validated starter fixtures and benchmark limitations.
- `AGENTS.md` — instructions for coding agents such as Codex.

## Important implementation rule

Do not implement a speculative feature as if its semantics were settled. If a decision is open, propose alternatives, explain trade-offs, and ask before committing to a language-level design. Prefer small vertical slices with tests over broad unfinished scaffolding.
