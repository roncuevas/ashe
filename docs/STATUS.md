# Ashe project status

This document distinguishes confirmed decisions from proposals and unanswered questions.

## Confirmed project decisions

### Identity and purpose
- The language and ecosystem are provisionally named **Ashe**.
- CLI command: `ashe`.
- Proposed source extension: `.ashe`.
- Ashe is intended as a general-purpose language, not only a mobile shared-logic language.
- Primary additional strategic use case: shared business logic for iOS (Swift) and Android (Kotlin).
- The name is not legally or commercially cleared yet.

### Compiler and backend
- Compiler implementation language: Rust Edition 2024.
- Cargo workspace architecture.
- Own frontend: lexer, parser, AST, semantic analysis/type checker.
- Own intermediate representation is planned to keep language semantics independent from LLVM.
- LLVM is the intended optimization/code-generation backend.
- Hybrid compilation model: incremental builds during development and stronger optimization for production.
- LLVM does not itself provide Swift/Kotlin bindings; ABI, wrappers, and adapters will be needed.

### Syntax and core language
- `fn` declares functions.
- `const` declares a non-reassignable binding.
- `var` declares a reassignable binding.
- Static, strong typing with type inference when possible.
- Types do not change after declaration.
- No semicolons required.
- Blocks use `{}`.
- Function return arrow: `->`.
- `return` is used in ordinary multi-statement functions.
- Single-expression functions may use `=` and infer the result type.
- Throwing functions declare one error type with `throws`; callers use `try` to propagate errors or handle them in `do/catch`. Multiple failure cases are grouped in an error enum.
- `print()` is the standard console output function.
- v0.1 uses only `fn main()` as its entry-point form, with no parameters and no return value; `@main` is out of scope.
- Numeric type family includes `Int`, `UInt`, fixed-width signed/unsigned integers, `Float32`, and `Float64`; `Float` is intended as an alias of `Float64`.
- `Int` and `UInt` are pointer-sized for the compilation target.
- Integer arithmetic is checked. Constant overflow is a compile-time diagnostic; runtime overflow raises the typed `OverflowError`, which must be caught or propagated.
- Integer literals infer `Int`, fractional literals infer `Float64`, and implicit numeric conversions are not allowed. Explicit conversions use the destination type as a constructor, such as `Float64(value)`.
- Converting `Float64` to `Int` with `Int(value)` raises `ConversionError` if the value is fractional or out of range.
- Explicit `Float64(value)` conversion from an integer uses IEEE 754 round-to-nearest, ties-to-even.
- Primitive types include `Bool`, `Char`, and `String`.
- `Char` represents one Unicode scalar value, not a grapheme cluster.
- Character literals use single quotes and contain exactly one Unicode scalar after escape processing, e.g. `'A'` or `'\n'`. Supported escapes are `\n`, `\r`, `\t`, `\\`, and `\'`; character interpolation is not supported.
- Multiline strings use triple quotes (`"""..."""`); ordinary double-quoted strings are single-line. Interpolation uses `\(expression)` and accepts any v0.1 expression, but interpolated strings cannot be nested. Recognized escapes are `\n`, `\r`, `\t`, `\\`, and `\"`; unknown escapes are rejected.
- Strings use UTF-8 storage, do not support integer subscripting, and iterate by Unicode scalar `Char` values. Equality compares the exact Unicode scalar sequence without automatic normalization.
- Collections selected: `Array<T>`, `Set<T>`, and `Dictionary<K, V>`. They are value types; `var` permits mutation and `const` does not. The copying strategy is deferred.
- v0.1 optionals include `T?`, `nil`, `??`, and `if let name = value { ... }` with an optional `else` branch. The bound name is visible only in the true branch; optional chaining is deferred.
- Control flow includes `if`, `else`, `for`, `while`, `do while`, and `switch`; v0.1 includes only `if`/`else` and `while`.
- Conditions require `Bool`; there is no implicit truthiness.
- Integer ranges use `a..<b` for a half-open range and `a...b` for an inclusive range; both endpoints are `Int`. Strided ranges are deferred.
- `switch` should have Swift-like pattern matching, exhaustive checking, and no mandatory `break`.
- Closures should combine Swift-like syntax with Rust/Mojo-inspired safe capture and ownership semantics.
- `extension` is part of the intended language.
- Imports use a custom module system, e.g. `import Networking.Client` and `import Foundation`.
- Import aliases are desired, e.g. `import Rust.Tokio as Tokio`.
- Visibility defaults to private. Supported visibility levels: `private`, `package`, `public`.
- A package may contain multiple independent modules and submodules.
- Project manifest should itself use Ashe syntax, not TOML/YAML/JSON.
- Dependency declaration style selected:
  `package "tokio" from Rust version "1.0"`
- Version syntax should support compatible/range-style declarations and exact declarations such as `version exact "1.0.5"`. Exact range semantics remain open.
- Lockfile name proposed: `Package.lock`.

### Types, protocols, generics
- `struct` is the preferred value type and composition is preferred over inheritance.
- Classes are limited to identity/reference semantics and mutable state; class inheritance is not desired.
- Protocols are preferred over traits, inspired by Swift.
- Protocol composition, explicit conformance, default implementations, and protocol extensions are desired.
- Generic implementation strategy: monomorphization for performance.
- Generic constraints use protocols, e.g. `fn process<T: Copyable>(value: T)`.
- `Copyable` and `Cloneable` were discussed as possible protocols; exact standard protocol definitions remain open.

### Ownership and borrowing
The user supplied and approved the following model:
- Each value has one owner.
- Moving/transferring ownership does not copy.
- Borrowing gives temporary access.
- The compiler checks reference safety and lifetimes.
- No garbage collector.
- Destruction is deterministic when the owning lifetime ends.
- `borrow T`: immutable borrow.
- `borrow mutable T`: exclusive mutable borrow.
- `own T`: ownership transfer.
- `copy T`: independent copy, if the type supports copying.
- Ordinary function parameters `param: T` mean immutable borrow by default.
- `param: borrow T` is the explicit equivalent.
- `param: borrow mutable T` is mutable borrowing.
- `param: own T` transfers ownership.
- `param: copy T` receives a copy.
- Avoid `&` and `&mut` syntax for borrowing.
- Lifetimes should be inferred where possible; explicit lifetime syntax only when necessary.
- `copy` requires the type to support copying; do not assume deep copy.
- Universal copy-on-write behavior has not been decided.

### Concurrency
The selected direction is a hybrid concurrency model:
- `async/await` for asynchronous operations.
- `Task` for concurrent units of work.
- `Actor` for isolated mutable state.
- `parallel` for CPU/GPU parallel work.
- `Thread` for direct thread access.
- `Mutex`, `RWLock`, and `Atomic` for low-level synchronization.
- Runtime scheduler and thread pool; do not create one OS thread per Task/Actor.
- Exact `Sendable`, `Shareable`, and `Syncable` semantics are not finalized.

### Packages and CLI
Desired CLI commands include:
- `ashe init`
- `ashe add`
- `ashe remove`
- `ashe update`
- `ashe build`
- `ashe test`
- `ashe run`
- `ashe publish`

## Proposals, not finalized
- LLVM 22.x as the common initial LLVM line; macOS has LLVM 22.1.8 installed. Fedora needs verification.
- Inkwell as LLVM binding; exact crate version/features are not locked.
- Initial crate layout in `README.md` / compiler architecture.
- Exact v0.1 feature list and implementation order.
- Exact syntax for closure capture modifiers.
- Exact syntax and behavior of `extension`.
- Exact runtime `OverflowError` reporting details.
- Conversion range/failure rules for fixed-width integers and floating-point special values.
- Grapheme-cluster operations for strings.
- Whether WASM is a future target.
- Exact class reference management and cycle strategy.
- Catch patterns and exact placement of `throws` in function signatures.

## Current development environment
### macOS
- Apple Silicon (ARM64).
- Rust 1.99.1.
- Cargo 1.99.1.
- LLVM 22.1.8.
- Clang 22.1.8.
- LLVM target observed: `arm64-apple-darwin27.0.0`.
- Homebrew LLVM path observed under `/opt/homebrew/Cellar/llvm@22/22.1.8/bin`.
- Git 2.54.0 (Apple Git).
- VS Code and IntelliJ IDEA Ultimate available; Codex will be used as the primary coding agent.
- `llvm-config` and `clang` work in the terminal.

### Fedora
- Fedora 44.
- Rust/Cargo/LLVM versions and CPU architecture not yet supplied.
- Must verify `llvm-config --version`, `llvm-config --host-target`, `rustc --version`, `cargo --version`, and `git --version`.

## Immediate next actions
1. Verify Fedora toolchain and architecture.
2. Create root Cargo workspace and crates.
3. Add a minimal CI/test workflow for macOS and Linux.
4. Design token inventory and lexer behavior.
5. Implement lexer with unit tests.
6. Only then proceed to parser and AST.
