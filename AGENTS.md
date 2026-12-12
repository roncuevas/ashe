# Instructions for Codex and coding agents

## Project context
You are working on **Ashe**, an experimental compiled language. Read these files before making architectural or language-level changes:

1. `README.md`
2. `docs/STATUS.md`
3. `docs/V0.1_SCOPE.md`
4. The relevant design document for the task.

## How to work
- Work incrementally. Do not generate the entire compiler in one pass.
- Prefer compiling, tested vertical slices over speculative scaffolding.
- Keep lexer, parser, AST, semantic analysis, and language rules independent of LLVM.
- Keep host-specific paths and assumptions out of shared crates.
- Do not add a dependency without explaining why it is needed.
- Pin or constrain toolchain dependencies deliberately and document platform requirements.
- Add unit tests for lexer/parser/semantic behavior and integration tests for language programs.
- Run formatting, linting, and tests after changes when feasible.
- Do not claim a feature works until a test demonstrates it.
- Do not silently change syntax or semantics already marked confirmed.
- If a language feature is only a proposal, do not treat it as finalized. Ask for a decision or isolate it behind an explicitly provisional implementation.
- Keep error messages useful, deterministic, and source-located.
- Avoid unnecessary unsafe Rust. Any `unsafe` code requires a clear safety explanation.
- Avoid global mutable compiler state.
- Preserve cross-platform support for macOS Apple Silicon and Fedora Linux.

## Current technical direction
- Compiler implementation: Rust Edition 2024.
- Workspace: Cargo workspace.
- Backend: LLVM, intended LLVM 22.x initially.
- LLVM integration: Inkwell was considered, but exact dependency/version/configuration is not yet locked.
- Initial target hosts: macOS ARM64 and Fedora Linux (Fedora machine architecture still needs confirmation).
- Frontend must not require LLVM to run its unit tests.

## Language design principles
- Readable, Swift-inspired syntax.
- Static, strong typing with type inference.
- Rust-inspired ownership and borrowing.
- Composition over class inheritance.
- Native performance.
- Future Swift and Kotlin interoperability, especially iOS and Android.
- The design is incremental; do not pull future features into v0.1 without an explicit scope decision.

## Before editing
State briefly:
- What files will change.
- Which confirmed decision the change relies on.
- Any open design assumption.

## After editing
Report:
- What was implemented.
- Tests run and their results.
- Platform(s) tested.
- Known limitations and follow-up work.

## Commit practices
- When asked to commit, split independent, reviewable changes into multiple atomic commits.
- Use Conventional Commit subjects, such as `feat(parser): add tuple expressions` or `docs: clarify v0.1 scope`.
- Never add an AI or assistant co-author trailer.
