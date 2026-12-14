# Ashe project status

This document distinguishes confirmed decisions from proposals and unanswered questions.

## Current implementation snapshot

The native compilation path supports `ashe check`, `ashe build`, and `ashe run` through the AST, semantic analysis, typed Ashe IR, LLVM text, and `clang`. `build` and `run` default to Clang `-O0 -g` and accept `--release` for `-O2 -g`. Source-level DWARF line entries map functions and statements to Ashe files; variable/type entries are not emitted. The compile unit uses the provisional DWARF user-defined language code `0x8000`, because LLVM 22 rejects the textual `DW_LANG_lo_user` spelling. macOS builds compile and link through stable object basenames and strip their unique staging path from linker debug maps; repeated builds of the same source and output path produce byte-identical executables and dSYM bundle contents with matching UUIDs. The current worktree passes formatting, all 188 workspace tests, Clippy with warnings denied, and `git diff --check` on macOS ARM64. A temporary native array copy-on-write sample also passed AddressSanitizer and LeakSanitizer with leak detection enabled. Fedora 44 aarch64 in Docker and Fedora 44 x86_64 under Docker emulation both pass formatting, all 188 workspace tests, and Clippy with warnings denied on the current string-lifecycle slice. Both used Rust/Cargo 1.100.1 and Clang 22.1.8; hosted x86_64 CI and native Fedora hardware remain unverified. A struct-mutation sample compiled to ELF relocatable objects for x86_64 and aarch64, but those objects were not linked or executed. Dynamic strings now use reference-counted immutable descriptors, and static string literals are not freed; string references remain non-atomic, and broader temporary-expression cleanup is still being audited. Error-route tests also verify cleanup of an owned string argument when a later argument throws; replacement tests cover mutable bindings and struct fields. JSON diagnostics use a versioned schema and stable codes. The backend remains an early subset. See `docs/ROADMAP.md` for the proposed, non-binding version sequence.

The first v0.2 struct slice is implemented provisionally: nominal value types with typed fields, named complete initialization, field mutation through `var` roots, and function arguments and returns. Parser, semantic, CLI diagnostic, and native execution tests cover the slice. Custom initializers, equality, whole-struct printing, and copy semantics for reference-backed fields are not implemented; see `docs/OPEN_QUESTIONS.md`.

The generic-function slice is implemented provisionally: bare function type parameters are inferred from arguments and monomorphized per distinct concrete type tuple. Generic functions can call other generic functions; specialization expands transitively from concrete call sites. Same-type recursion reuses one specialization, finite changes that reach an existing instance are allowed, and recursive structural type growth is rejected. Nested type substitution works for arrays, optionals, and tuples, with native integration coverage for scalar, string, struct, tuple, and array uses. Explicit type arguments, protocol constraints, and generic structs remain unimplemented.

## Confirmed project decisions

### Identity and purpose
- The language and ecosystem are provisionally named **Ashe**.
- Ashe is AI-native by design: prioritize human-readable code and predictable semantics while reducing the full cost of AI-assisted development. Follow [`AI_NATIVE_DESIGN.md`](AI_NATIVE_DESIGN.md) when evaluating syntax and tooling proposals; these principles do not imply unimplemented features.
- Syntax draws on Ruby's expressiveness and readability, Swift's clarity and ergonomics, and Rust's safety and performance. These are influences, not compatibility guarantees.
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
- Expression-bodied functions with `= expression` infer their return type, including through forward calls and generic functions. Returning functions with block bodies continue to require an explicit `-> Type`.
- Throwing functions declare one error type with `throws`; callers use `try` to propagate errors or handle them in `do/catch`. Multiple failure cases are grouped in an error enum.
- `print()` is the standard console output function; it renders Booleans as `true` or `false` both directly and in string interpolation.
- v0.1 uses only `fn main()` as its entry-point form, with no parameters and no return value; `@main` is out of scope.
- Numeric type family includes `Int`, `UInt`, fixed-width signed/unsigned integers, `Float32`, and `Float64`; `Float` is intended as an alias of `Float64`.
- `Int` and `UInt` are pointer-sized for the compilation target.
- Integer arithmetic is checked. Constant overflow is a compile-time diagnostic; runtime overflow raises the typed `OverflowError`, which must be caught or propagated. The initial native backend implements and integration-tests propagation and catching.
- Integer division truncates toward zero. Division by zero is a compile-time error for constant operands; otherwise it, and an unrepresentable quotient, raise catchable or propagatable `DivisionError`. `Float64` division follows IEEE 754 and does not throw.
- Integer literals infer `Int`, fractional literals infer `Float64`, and implicit numeric conversions are not allowed. Explicit conversions use the destination type as a constructor, such as `Float64(value)`.
- Converting `Float64` to `Int` with `Int(value)` raises `ConversionError` if the value is fractional or out of range.
- Explicit `Float64(value)` conversion from an integer uses IEEE 754 round-to-nearest, ties-to-even.
- Primitive types include `Bool`, `Char`, and `String`.
- `Char` represents one Unicode scalar value, not a grapheme cluster.
- Character literals use single quotes and contain exactly one Unicode scalar after escape processing, e.g. `'A'` or `'\n'`. Supported escapes are `\n`, `\r`, `\t`, `\\`, and `\'`; character interpolation is not supported.
- Multiline strings use triple quotes (`"""..."""`); ordinary double-quoted strings are single-line. Interpolation uses `\(expression)` and accepts any v0.1 expression, but interpolated strings cannot be nested. Recognized escapes are `\n`, `\r`, `\t`, `\\`, and `\"`; unknown escapes are rejected.
- Strings use UTF-8 storage with an explicit byte length in the native backend, preserve U+0000, do not support integer subscripting, and iterate by Unicode scalar `Char` values. Equality compares the exact Unicode scalar sequence without automatic normalization.
- Collections selected: `Array<T>`, `Set<T>`, and `Dictionary<K, V>` are intended as value types; `var` permits mutation and `const` does not. Array copies provisionally use value semantics with copy-on-write as an internal optimization. The native array backend supports `try values[index] = replacement` and `values.append(value)` through mutable local roots. Shared buffers detach on write; the hidden allocation header stores capacity, and append grows geometrically. Nested array elements are retained while cloning shared storage and transferred while moving unique storage. Typed IR emits explicit retains and drops at copy boundaries and normal lexical exits; `try` operations carry cleanup lists for active local owners. LLVM recursively retains/releases arrays nested in tuples, structs, optionals, and enum payloads, evaluates return values before dropping locals, cleans locals and active owned call arguments before error propagation/catch transfer, releases replaced bindings or aggregate members after evaluating the replacement, drops owned values discarded as expression statements or pattern entries, releases owned arrays after `.count`, printing, or interpolation, transfers array-backed fields/elements before releasing owned structs, tuples, or subscript bases, and releases owned array-containing arguments after calls. While building arrays, tuples, structs, and enum cases, it cleans earlier owned children if a later child throws; arrays evaluate all children before allocating their final buffer. It also cleans owned optional values on `??`/`or` and `if let` branches, releases owned enum temporaries on wildcard switch branches, and keeps owned subscript bases alive while evaluating a possibly throwing index. Other ownership cases remain incomplete, so process tracking remains a safety net. `Set` and `Dictionary` copy behavior is open.
- Tuples are positional value types with structural type identity, at least two elements, and zero-based access. Provisional member mutation follows the mutable root binding rule; whole-tuple rebinding follows the same `var`/`const` rule. Nested tuple destructuring is implemented provisionally with exact shape and arity; labels and broader pattern matching remain open.
- v0.1 optionals include `T?`, `nil`, `??` or `or` for nil coalescing, and `if let name = value { ... }` with an optional `else` branch. Both coalescing spellings are lazy, right-associative aliases. A value of type `T` can be safely lifted to `T?` where an optional is expected; this does not permit implicit numeric conversion. The bound name is visible only in the true branch; optional chaining is deferred.
- Intended control flow includes `if`, `else`, `for`, `while`, `do while`, and `switch`; the compiler implements `if`/`else`, `while`, provisional `do while`, integer range loops, and provisional array iteration over `Array<T>`; iteration over other collection types remains deferred. Unlabeled `break` and `continue` are provisionally supported for the innermost loop.
- Conditions require `Bool`; there is no implicit truthiness.
- Boolean logic uses `!`, `&&`, and `||`; binary operators short-circuit, while `or` remains a nil-coalescing alias alongside `??`.
- Integer ranges use `a..<b` for a half-open range and `a...b` for an inclusive range; both endpoints are `Int`. Strided ranges are deferred.
- Nominal enums support payload-free cases and positional associated values such as `case success(String)` and `Result.success("ok")`. Exhaustive switches bind associated values immutably with `case .success(value) { ... }`; `_` may discard an individual payload and a provisional final `case _` covers remaining enum cases. Duplicate, unknown, missing, arity, and payload-type errors are diagnosed. There is no `default`, fallthrough, or nested enum-case, literal, or range pattern. Inline recursive layouts across structs and enums are rejected; arrays break inline layout cycles, but enum values containing heap-backed arrays can be returned. The LLVM product aggregate reserves storage for every case and may use more space than a compact union; its layout is internal and not a stable ABI. Payload ownership and general pattern matching remain open.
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
- Initial implementation uses inferred, unconstrained function type parameters such as `fn identity<T>(value: T) -> T`; the first slice is provisional and does not settle protocol constraints or generic types.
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
- Final LLVM integration/link strategy; the prototype emits textual LLVM IR and calls `clang`, with no Rust LLVM binding dependency.
- Final crate boundaries and LLVM integration strategy.
- Exact v0.1 feature list and implementation order.
- Exact syntax for closure capture modifiers.
- Exact syntax and behavior of `extension`.
- Exact runtime `OverflowError` reporting details.
- Exact comparison operand rules beyond the provisional primitive subset.
- Conversion range/failure rules for fixed-width integers and floating-point special values.
- Grapheme-cluster operations for strings.
- Whether WASM is a future target.
- Exact class reference management and cycle strategy.
- Catch patterns and exact placement of `throws` in function signatures.

## Current development and CI environments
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
- Fedora 44 x86_64 container in GitHub Actions.
- Rust 1.100.1, Cargo 1.100.1, Clang/LLVM 22.1.8, Git 2.56.1.
- Native workspace format, tests, Clippy, build, and run checks passed in CI at the recorded x86_64 baseline. Fedora 44 aarch64 Docker and Fedora 44 x86_64 under Docker emulation pass format, all 188 tests, and Clippy with warnings denied on the current dynamic-string lifecycle slice. Hosted CI on current code and native Fedora hardware remain unverified.

## Immediate next actions
1. Run the current worktree in Fedora 44 x86_64 hosted CI; local validation covers both aarch64 and emulated x86_64 containers.
2. Verify on native Fedora hardware when available.
3. Expand features only as end-to-end tested slices.
