# Instructions for Codex and coding agents

## Project context
You are working on **Ashe**, an experimental compiled language. Read these files before making architectural or language-level changes:

1. `README.md`
2. `docs/STATUS.md`
3. `docs/V0.1_SCOPE.md`
4. The relevant design document for the task.

For compiler reuse, performance, tokenizer, or AI-facing tooling work, also read [`docs/AGENT_OPTIMIZATION.md`](docs/AGENT_OPTIMIZATION.md), consult [`docs/reuse-decisions.md`](docs/reuse-decisions.md), and use [`benchmarks/README.md`](benchmarks/README.md) for benchmark commands and interpretation. Its reuse-first constraints apply to implementation choices; measurements must support optimization claims.

## Documentation map
- Product direction: [`docs/VISION.md`](docs/VISION.md), [`docs/AI_NATIVE_DESIGN.md`](docs/AI_NATIVE_DESIGN.md), and [`docs/ROADMAP.md`](docs/ROADMAP.md).
- Language rules: [`docs/LANGUAGE_OVERVIEW.md`](docs/LANGUAGE_OVERVIEW.md), [`docs/SYNTAX.md`](docs/SYNTAX.md), [`docs/SEMANTICS.md`](docs/SEMANTICS.md), [`docs/LEXER.md`](docs/LEXER.md), and [`docs/PARSER.md`](docs/PARSER.md).
- Compiler and tools: [`docs/COMPILER_ARCHITECTURE.md`](docs/COMPILER_ARCHITECTURE.md), [`docs/CLI.md`](docs/CLI.md), and [`docs/DIAGNOSTICS.md`](docs/DIAGNOSTICS.md).
- Runtime and boundaries: [`docs/MEMORY_MODEL.md`](docs/MEMORY_MODEL.md), [`docs/CONCURRENCY.md`](docs/CONCURRENCY.md), [`docs/PLATFORMS.md`](docs/PLATFORMS.md), [`docs/INTEROPERABILITY.md`](docs/INTEROPERABILITY.md), and [`docs/PACKAGES_AND_MODULES.md`](docs/PACKAGES_AND_MODULES.md).
- Scope and status: [`docs/STATUS.md`](docs/STATUS.md), [`docs/V0.1_SCOPE.md`](docs/V0.1_SCOPE.md), and [`docs/OPEN_QUESTIONS.md`](docs/OPEN_QUESTIONS.md).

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
- Do not change public grammar, ABI, safety rules, or licensing policy without explicit user approval. If prior delegation specifically covers the decision, record the provisional choice and limits in the design docs.
- If a language feature is only a proposal, do not treat it as finalized. Ask for a decision or isolate it behind an explicitly provisional implementation.
- Keep error messages useful, deterministic, and source-located.
- Avoid unnecessary unsafe Rust. Any `unsafe` code requires a clear safety explanation.
- Avoid global mutable compiler state.
- Preserve cross-platform support for macOS Apple Silicon and Fedora Linux.

## Mandatory reuse-first policy
- Before building a non-trivial component, search the existing codebase, established open-source implementations, and relevant reference language repositories.
- Prefer mature libraries when they meet Ashe's correctness, safety, portability, and maintenance needs. Reuse existing algorithms only after checking their exact source, license, compatibility, and maintenance status.
- Implement from scratch only when existing solutions cannot meet an Ashe-specific requirement. Record the reason and measurable tradeoff in [`docs/reuse-decisions.md`](docs/reuse-decisions.md); do not reinvent commodity infrastructure.
- Focus custom engineering on Ashe's semantics, safety, interoperability, and developer experience. Apply [`docs/AGENT_OPTIMIZATION.md`](docs/AGENT_OPTIMIZATION.md) for the audit and measurement process.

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
