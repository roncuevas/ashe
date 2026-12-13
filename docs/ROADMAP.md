# Roadmap

This roadmap is intentionally incremental. Reorder based on technical findings, but do not skip validation.

## Phase 0 — Environment and repository
- [x] Decide Rust Edition 2024.
- [x] Verify macOS Apple Silicon Rust/Cargo.
- [x] Install and verify macOS LLVM/Clang 22.1.8.
- [ ] Verify Fedora 44 Rust/Cargo/LLVM/Clang and CPU architecture.
- [ ] Create Git repository and Cargo workspace.
- [ ] Add formatting/lint/test conventions.
- [ ] Add CI for macOS and Linux.

## Phase 1 — Lexer
- [ ] Define token inventory.
- [ ] Define source spans and diagnostics.
- [ ] Implement identifiers and keywords.
- [ ] Implement integer/floating literals.
- [ ] Implement string literals and interpolation tokenization.
- [ ] Implement punctuation/operators.
- [ ] Add unit and error tests.

## Phase 2 — Parser and AST
- [ ] Define grammar for v0.1 subset.
- [ ] Parse function declarations and parameters.
- [ ] Parse blocks and bindings.
- [ ] Parse expressions and calls.
- [ ] Parse return statements.
- [ ] Add parser recovery and diagnostics.

## Phase 3 — Semantic analysis
- [ ] Scope and symbol resolution.
- [ ] Primitive types.
- [ ] Type inference for simple bindings.
- [ ] Type checking for functions and calls.
- [ ] Mutability checks.
- [ ] Entry point validation.

## Phase 4 — LLVM backend
- [ ] Verify LLVM 22 compatibility on both hosts.
- [ ] Select and pin Inkwell version/features or alternative binding.
- [ ] Define target triple/data layout handling.
- [ ] Lower minimal typed AST to Ashe IR.
- [ ] Lower Ashe IR to LLVM IR.
- [ ] Generate native object/executable.
- [ ] Implement or link `print` runtime support.

## Phase 5 — language growth
- [ ] `if` / `else`
- [ ] loops
- [ ] arrays and collection operations
- [ ] optional types
- [ ] switch and patterns
- [ ] protocols and generics
- [ ] ownership/borrowing checker
- [ ] closures and capture rules
- [ ] extensions
- [ ] error handling
- [ ] modules and package manager
- [ ] concurrency runtime

## Phase 6 — interoperability
- [ ] Stable ABI design.
- [ ] C exports/imports.
- [ ] Swift wrapper generation.
- [ ] XCFramework packaging.
- [ ] Android native targets.
- [ ] JNI and Kotlin wrappers.
