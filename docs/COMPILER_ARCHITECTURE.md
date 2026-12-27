# Compiler architecture

Which components may be replaced, the coupling audit, and the conformance contract are in [`SUBSTITUTABLE_COMPONENTS.md`](SUBSTITUTABLE_COMPONENTS.md). No component is declared substitutable yet.

## High-level pipeline

```text
.ashe source
    |
    v
Lexer
    |
    v
Parser
    |
    v
AST
    |
    v
Semantic analysis / type checking
    |
    v
Ashe IR
    |
    v
LLVM IR
    |
    v
Clang (LLVM code generation, optimization, assembly and linking)
    |
    v
Native executable
```

The frontend and language semantics must remain independent of LLVM.

## Current implementation

The workspace has `ashe-ast`, `ashe-lexer`, `ashe-parser`, `ashe-semantics`, `ashe-ir`, `ashe-codegen-llvm`, and `ashe-cli`. The codegen crate emits textual LLVM IR; the CLI invokes `clang` to compile and link it. Ashe currently uses no Rust LLVM binding and does not expose LLVM as a language-level dependency. macOS Apple Silicon passes local checks. Linux-only GitHub Actions run 49594865626 passed the Fedora 44 container checks on commit ab73a45, and fuzz run 49594864170 passed both Linux targets. The user reports that `bash scripts/test-fedora.sh` passed natively on Fedora Linux 45 Workstation Edition x86_64 for the current `feat/v0.3-memory-safety` tree; the evidence is recorded in [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md). See [`PLATFORMS.md`](PLATFORMS.md) for scope and limits.

## Current and planned workspace

```text
ashe/
├── Cargo.toml
├── crates/
│   ├── ashe-cli/
│   ├── ashe-lexer/
│   ├── ashe-parser/
│   ├── ashe-ast/
│   ├── ashe-loader/
│   ├── ashe-semantics/
│   ├── ashe-ir/
│   ├── ashe-codegen-llvm/
│   └── ashe-runtime/
├── tests/
├── examples/
└── docs/
```

The compiler crates listed above are implemented. The v0.5 bundled standard-library sources live under `crates/ashe-loader/std/`, and `ashe-loader` loads package and module sources without printing; the CLI maps its errors to diagnostics; `ashe-runtime` and broader examples remain planned. Keep this sketch aligned with the actual workspace as it evolves.

## Responsibilities

### `ashe-cli`
- Parse CLI commands.
- Load source files.
- Invoke compiler pipeline.
- Display diagnostics.
- `check`, `build`, and `run` are implemented; `init`, package management, `test`, and `publish` remain future commands.

### `ashe-lexer`
- Convert source text to tokens.
- Track byte offsets and line/column spans.
- Report lexical errors.
- Have no LLVM dependency.

### `ashe-parser`
- Parse tokens into syntax structures.
- Report recoverable parse diagnostics.
- Have no LLVM dependency.

### `ashe-ast`
- Define source-level AST types.
- Avoid embedding backend-specific LLVM types.

### `ashe-semantics`
- Name resolution.
- Scope handling.
- Type checking and inference.
- Later ownership/borrowing analysis.
- Visibility and module validation.

### `ashe-ir`
- Define an internal, backend-independent representation.
- Lower typed AST into IR.
- Keep room for ownership and concurrency semantics.

### `ashe-codegen-llvm`
- Convert Ashe IR to LLVM IR.
- Currently emit textual LLVM IR for a tested initial subset.
- The CLI currently invokes `clang` for native assembly/linking.
- Native host compilation and release/debug optimization flags are implemented through Clang. Cross-compilation and a stable object/ABI interface remain future work.
- Generated programs call a small internal C runtime surface for allocation, strings, and output. Its supported signatures, layouts, ownership rules, and limits are recorded in [`C_RUNTIME_BOUNDARY.md`](C_RUNTIME_BOUNDARY.md); this is not Ashe's public or stable ABI.

### `ashe-runtime`
- Runtime support required by generated programs.
- Keep host-specific code behind platform abstractions.

## Source organization

- `ashe-semantics/src/lib.rs` defines the public semantic types and entry point. Diagnostics and generic type inference live in `diagnostics.rs` and `generic_inference.rs`; declaration collection, signatures, statements, expressions, calls, protocols, generics, and type resolution are grouped under `src/analyzer/`. Semantic regression tests are grouped by feature under `src/tests/`.
- `ashe-codegen-llvm/src/lib.rs` owns module setup and shared IR types. DWARF metadata, generated runtime text, and module-level emission helpers live in `debug.rs`, `runtime.rs`, and `module_emitter.rs`. `function_*.rs` files divide function emission by expressions, arrays, aggregates, strings, control flow, error paths, and cleanup. Backend tests are grouped under `src/tests/`.
- CLI integration tests under `crates/ashe-cli/tests/` are split by compiler behavior, language feature, diagnostics, and runtime ownership. Shared temporary-file, fixture, and ASan/UBSan execution helpers live in `tests/common/mod.rs`; broader sanitizer probes and focused checked-result paths are kept in separate test files.
- Keep these boundaries aligned with code ownership. Split further when a file grows past roughly 1,000 lines or combines responsibilities; prefer cohesive 200–500 line modules where reasonable, and avoid one-use forwarding layers.

## Build strategy
- Frontend crates remain independent of LLVM and can be tested without LLVM-specific Rust bindings.
- Native compilation discovers `clang` on `PATH`; do not add host-specific executable paths to shared configuration.
- Cross-compilation requires target-specific Clang, linker, and sysroot support and must be validated separately from host compilation.

## LLVM integration
- LLVM/Clang 22.1.8 is used on macOS ARM64 and Fedora 44 CI. Native Fedora 45 provides Clang 23.1.6; its full functional validation passes. Performance reports record the exact Clang version, and comparisons require matching toolchains.
- LLVM integration is through textual IR and the Clang executable; Inkwell is not selected or required.
- Keep Clang/LLVM versions consistent within a comparison and record the exact version in every benchmark report. Fedora's native release toolchain may differ from the CI toolchain.
