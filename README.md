# Ashe — Project Context

**Status:** early design / implementation preparation
**Current target:** Ashe v0.1
**Compiler implementation language:** Rust Edition 2024
**Code generation backend:** LLVM 22.x (planned)
**Primary development platforms:** macOS Apple Silicon and Fedora Linux
**Project language name:** Ashe (provisional; trademark/domain/project-name checks remain outstanding)

Ashe is a general-purpose compiled programming language intended to combine:
- Swift-like readability and approachable syntax.
- Rust-inspired memory safety and ownership/borrowing.
- Native performance through LLVM.
- A future interoperability layer, especially for Swift/iOS and Kotlin/Android.

This repository context is the source of truth for the current design. Read `docs/STATUS.md` first. Decisions explicitly marked **confirmed** should be treated as current project decisions. Items marked **proposal** or **open** must not be silently treated as finalized.

## Current goals

1. Build a working compiler incrementally, starting with a small, testable frontend.
2. Keep the language frontend independent of LLVM and host operating system.
3. Compile natively on macOS and Fedora.
4. Establish a clear language specification before implementing each feature.
5. Keep advanced language features and mobile bindings in the architecture, but do not attempt to implement everything in v0.1.

## Suggested first milestone

Compile and run:

```ashe
fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1

    print("Hello, \(language)!")
    print(version)
}
```

The initial compiler should eventually support:

```bash
ashe build main.ashe
ashe run main.ashe
ashe test
```

## Documentation map

- `docs/STATUS.md` — confirmed decisions, proposals, open questions, and current status.
- `docs/VISION.md` — project goals and non-goals.
- `docs/LANGUAGE_OVERVIEW.md` — current language design.
- `docs/V0.1_SCOPE.md` — proposed first release scope.
- `docs/SYNTAX.md` — syntax examples and conventions.
- `docs/MEMORY_MODEL.md` — ownership, borrowing, copying, and lifetimes.
- `docs/CONCURRENCY.md` — concurrency and parallelism design.
- `docs/COMPILER_ARCHITECTURE.md` — compiler architecture and crate responsibilities.
- `docs/PLATFORMS.md` — macOS/Fedora development and portability.
- `docs/INTEROPERABILITY.md` — future C/C++/Rust/Swift/Kotlin bindings.
- `docs/PACKAGES_AND_MODULES.md` — modules, packages, dependencies, and CLI.
- `docs/ROADMAP.md` — incremental implementation roadmap.
- `docs/OPEN_QUESTIONS.md` — decisions still required.
- `AGENTS.md` — instructions for coding agents such as Codex.

## Important implementation rule

Do not implement a speculative feature as if its semantics were settled. If a decision is open, propose alternatives, explain trade-offs, and ask before committing to a language-level design. Prefer small vertical slices with tests over broad unfinished scaffolding.
