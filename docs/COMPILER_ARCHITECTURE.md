# Compiler architecture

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
LLVM optimization
    |
    v
Native object / executable
```

The frontend and language semantics must remain independent of LLVM.

## Current implementation

The workspace has `ashe-ast`, `ashe-lexer`, `ashe-parser`, `ashe-semantics`, `ashe-ir`, `ashe-codegen-llvm`, and `ashe-cli`. The codegen crate currently writes textual LLVM IR; the CLI asks `clang` to compile and link it. This prototype uses no Rust LLVM binding. Native compilation is verified on macOS Apple Silicon and Fedora 44 x86_64 in GitHub Actions; a local Fedora host remains untested.

## Planned Cargo workspace

```text
ashe/
├── Cargo.toml
├── crates/
│   ├── ashe-cli/
│   ├── ashe-lexer/
│   ├── ashe-parser/
│   ├── ashe-ast/
│   ├── ashe-semantics/
│   ├── ashe-ir/
│   ├── ashe-codegen-llvm/
│   └── ashe-runtime/
├── std/
├── tests/
├── examples/
└── docs/
```

This is a proposed initial decomposition. Adjust crate boundaries if implementation experience shows that a smaller workspace is clearer.

## Responsibilities

### `ashe-cli`
- Parse CLI commands.
- Load source/package inputs.
- Invoke compiler pipeline.
- Display diagnostics.
- Eventually implement `init`, `add`, `remove`, `build`, `run`, `test`, and `publish`.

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
- Target triples, data layouts, optimization, and object emission are future work.

### `ashe-runtime`
- Runtime support required by generated programs.
- Keep host-specific code behind platform abstractions.

## Build strategy
- Frontend tests must run without LLVM.
- LLVM should only be required by the codegen crate and compiler builds that enable it.
- Prefer feature-gating or build configuration that makes frontend-only development possible.
- Target triple and data layout must be derived from the requested compilation target, not hardcoded to the host.
- Cross-compilation requires target-specific linker/sysroot support and must be treated separately from host compilation.

## LLVM integration
- LLVM 22.x is the current target line, not yet fully verified across both development machines.
- Inkwell is a candidate binding; exact version, features, and LLVM discovery strategy must be tested.
- Do not mix LLVM major versions between build environments without an explicit compatibility decision.
