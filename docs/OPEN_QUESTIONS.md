# Open design and implementation questions

Do not silently resolve these questions in code. Propose a decision and record the answer.

## Immediate engineering questions
1. What are the exact Fedora 44 versions of Rust, Cargo, LLVM, Clang, and CPU architecture?
2. Is LLVM 22.1.8 available on Fedora 44, or should the project standardize on another LLVM 22.1.x patch?
3. Is the textual LLVM IR + `clang` driver sufficient on both hosts, or is a Rust LLVM binding needed later?
4. What CI provider and minimum supported macOS/Linux versions should be used?
5. Which supported v0.1 constructs must be added next to the native backend?

## Language specification questions
1. Exact runtime error messages and presentation policy; the prototype currently prints `integer overflow`, `division by zero`, `integer division overflow`, and `conversion error` for its tested built-in errors.
2. Conversion range/failure rules for fixed-width integers and floating-point special values.
3. Grapheme-cluster operations for strings.
4. Collection ownership details and mutation operations, including the deferred copying strategy.
5. Exact enum and associated-value syntax for future `switch` support.
6. Exhaustiveness and unreachable-pattern rules for `switch`.
7. Closure capture syntax and default capture semantics.
8. `extension` syntax, coherence, and conflicting implementations.
9. Catch patterns and exact placement of `throws` in function signatures.
10. Protocol composition syntax and dynamic dispatch rules.
11. `Copyable` / `Cloneable` contracts.
12. Class reference ownership and cycle handling.
13. Collection copying strategy, including whether copy-on-write is used.
14. Lifetime annotation syntax.
15. `Sendable`, `Shareable`, and `Syncable` semantics.
16. WASM support and timing.
17. Package version/range semantics, registries, and dependency source resolution.

The array prototype provisionally uses `BoundsError` for negative or out-of-range subscripts, follows the existing `try`/`throws`/`do/catch` model, and requires callers to handle the error. This choice is implemented and documented, but remains open for confirmation before the language specification is stabilized.

The initial comparison subset supports equality for matching primitive scalar/string types and ordering for matching numeric types. Equality and ordering for optional, collection, enum, and user-defined types remain open and are not inferred from conformance protocols yet.

The initial `for` implementation is limited to integer ranges. Whether range values become first-class types, and how collection iteration and loop control (`break`/`continue`) behave, remains open.

## Scope questions
- Which language features must be in v0.1 versus later releases?
- Should v0.1 include optional syntax/type checking, as currently confirmed, or should full optional support move to v0.2 while v0.1 keeps only its current parser/checker prototype?
- Which v0.1 executable subset is required beyond the documented `main`/`print` example?
- Is a small interpreter/reference evaluator useful for testing before LLVM codegen?
- What standard library functionality is required for the first public prototype?

## Core language questions
- Enum cases, payload syntax, and recursive type rules.
- Tuple syntax, structural typing rules, and destructuring patterns.
- Operator precedence/associativity table and whether user-defined operators or overloads are allowed.
- Computed property, initializer/deinitializer, and subscript semantics.
- Type aliases, inference boundaries, and generic type representation.
- Dynamic type support, if any, and protocol dispatch strategy.
- Typed error representation, exhaustive handling rules, and ABI behavior.
- Macro/metaprogramming scope and compile-time safety model.
