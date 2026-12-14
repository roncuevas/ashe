# Roadmap

This is a proposed order of work, not a delivery schedule. Keep each milestone small, tested, and supported by a written language rule. The current compiler can build and run an initial native subset on macOS; passing `ashe check` alone does not guarantee the backend supports every accepted construct.

## Current implementation

- Cargo workspace in Rust Edition 2024 with AST, lexer, parser, semantics, CLI, typed IR, and LLVM text-emitter crates.
- Lexer/parser and semantic checker support a tested slice of functions, primitive values (including Unicode scalar character literals), optional types and interpolation, control flow, type checking, and the v0.1 `fn main()` entry-point shape.
- `ashe check <file>`, `ashe build <file> [-o output]`, and `ashe run <file>` are implemented. Build emits LLVM IR and calls `clang`; no LLVM binding dependency is used.
- The documented `main`/`print` sample runs natively on macOS, including interpolation, multiline strings, optional binding/coalescing, and UTF-8 output for `Char` values. Constant `Int` overflow is diagnosed at compile time; runtime overflow and invalid `Float64`-to-`Int` conversion are checked and propagate or are caught with typed errors. Interpolated strings work as values and in direct `print` calls.
- Integer division truncates toward zero and uses catchable `DivisionError` for zero divisors and unrepresentable quotients; constant zero division is diagnosed at compile time. `Float64` division uses IEEE 754.
- A provisional read-only `Array<T>` subset is parsed, type-checked, lowered, and run natively: homogeneous literals, typed empty literals, `.count`, and bounds-checked indexing with `BoundsError` propagation/catching. Array-returning functions are rejected until storage can safely outlive the creating stack frame.
- The first v0.2 tuple slice is implemented: structural positional tuple types, zero-based element access, function arguments and returns, optionals, array elements, and formatted printing. Labels, destructuring, and tuple member assignment remain deferred.
- Comparisons `==`, `!=`, `<`, `<=`, `>`, and `>=` are parsed and lowered; native tests cover integer, floating-point, Boolean, character, and string equality plus mutable comparison-driven loops.
- Functions with declared return values are checked for fallthrough; exhaustive `if`, `if let`, and `do/catch` return paths compile to native code, while loops are not assumed to run.
- Integer `for` range loops support half-open `..<` and inclusive `...` bounds with scoped immutable iteration variables. Collection iteration and `break`/`continue` remain deferred.
- macOS Apple Silicon and Fedora 44 x86_64 are verified in local development and GitHub Actions respectively. The last published baseline, `872e2ed`, passed formatting, all workspace tests, and Clippy on both jobs in CI run `49191366061`; Fedora reported Rust/Cargo 1.100.1, Clang 22.1.8, and Git 2.56.1. A local Fedora host remains untested.

## Proposed release sequence

These version labels are planning only. They do not commit dates, guarantees, or a stable feature set.

### v0.1 — Compiler Foundation
- Complete and specify a small executable subset: entry point, core types, functions, bindings, and diagnostics.
- Define a backend-independent Ashe IR and lower the supported frontend subset into it.
- Generate and run native executables on macOS and Fedora, including the minimal `print` runtime.
- Implement and test half-open and inclusive integer-range `for` loops as the initial iteration form.
- Add end-to-end positive and negative compiler tests and CI for both platforms.

### v0.2 — Core Language
- Grow the useful value model with structs, enums, tuples, collections, and pattern matching.
- Continue tuples with member mutation and destructuring, then design and implement enums with exhaustive matching.
- Add protocols and generics only with explicit type-checking and monomorphization rules.
- Finalize property, initializer, subscript, conversion, and operator rules before implementing them.
- Resolve the release placement of optionals and collections: current design decisions include v0.1 optional syntax, while this proposed sequence groups broader support in v0.2.

### v0.3 — Memory Safety
- Specify and implement ownership, borrowing, lifetimes, deterministic destruction, and `Copyable` behavior.
- Decide shared class/reference ownership and cycle handling; do not assume a garbage collector or universal Copy-on-Write.
- Test dangling-reference prevention and safe foreign-memory boundaries.

### v0.4 — Runtime
- Add error propagation and handling, then asynchronous tasks, actors, threads, and parallel execution as independently specified slices.
- Separate the minimal runtime needed by v0.1 executables from this later concurrency/runtime milestone.

### v0.5 — Ecosystem
- Build standard library modules and package resolution around actual language/runtime needs.
- Add `ashe test`, formatter, linter, documentation generation, and package publishing incrementally.
- Treat queues, networking, filesystem, time, processes, and security as library modules, not compiler features.

### v0.6 — Interoperability
- Establish and test a C ABI first, then add C/C++ integration, Swift/XCFramework, and Kotlin/JNI adapters.
- Define error, async, and ownership mapping at each boundary.

### v1.0 — Stable Language
- Publish a complete specification, compatibility policy, stable ABI policy, migration guidance, and production-ready tooling.

## Cross-cutting engineering work

- Consider local Fedora host verification in addition to the passing Fedora 44 x86_64 container CI.
- Derive target triple and data layout from the requested target before adding cross-compilation.
- Add CI, debug symbols, useful diagnostics, and reproducible debug/release builds before claiming platform support.
- Defer incremental compilation, LTO, cross-compilation, debugger, macros, and advanced optimization until the basic native pipeline is reliable.
- Expand the initial stable-code JSON diagnostics, then develop deterministic formatting, tokenizer-informed evaluation, and context-generation tooling as tested features rather than assuming these capabilities from the AI-native design principles.
- Revisit temporary string allocation lifetimes when the ownership/borrowing runtime is implemented; the v0.1 backend currently releases generated strings at process exit.
