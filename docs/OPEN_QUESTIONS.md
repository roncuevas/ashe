# Open design and implementation questions

Do not silently resolve these questions in code. Propose a decision and record the answer.

## Immediate engineering questions
1. Is the textual LLVM IR + `clang` driver sufficient for future compiler needs, or is a Rust LLVM binding needed later?
2. What minimum supported macOS/Linux versions should be used?
3. Which supported v0.1 constructs must be added next to the native backend?

Fedora 44 platform details have been collected from hosted CI: x86_64, Rust/Cargo 1.100.1, Clang/LLVM 22.1.8, and Git 2.56.1. A local Fedora host has not been tested.

## Language specification questions
1. Exact runtime error messages and presentation policy; the prototype currently prints `integer overflow`, `division by zero`, `integer division overflow`, and `conversion error` for its tested built-in errors.
2. Conversion range/failure rules for fixed-width integers and floating-point special values.
3. Grapheme-cluster operations for strings.
4. Collection ownership details and mutation operations, including the deferred copying strategy.
5. Associated-value enum constructor and pattern-binding syntax, recursive enum layout, and payload ownership.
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

The initial comparison subset supports equality for matching primitive scalar/string and enum types, plus ordering for matching numeric types. Equality and ordering for optional, collection, and user-defined types remain open and are not inferred from conformance protocols yet.

The initial `for` implementation is limited to integer ranges. Whether range values become first-class types, and how collection iteration and loop control (`break`/`continue`) behave, remains open.

## Scope questions
- Which language features must be in v0.1 versus later releases?
- Should v0.1 include optional syntax/type checking, as currently confirmed, or should full optional support move to v0.2 while v0.1 keeps only its current parser/checker prototype?
- Which v0.1 executable subset is required beyond the documented `main`/`print` example?
- Is a small interpreter/reference evaluator useful for testing before LLVM codegen?
- What standard library functionality is required for the first public prototype?

## Core language questions
- Associated enum payload syntax, recursive type rules, and payload ownership; payload-free enum syntax and exhaustive switch behavior are implemented.
- Tuple labels and destructuring patterns remain open. Positional member mutation is implemented provisionally through mutable root bindings; see `SEMANTICS.md`.
- Struct field mutation rules and copy semantics for reference-backed fields. The current provisional slice is documented below; custom initializers and whole-struct synthesized operations remain open.
- Operator precedence/associativity table and whether user-defined operators or overloads are allowed.
- Computed property, initializer/deinitializer, and subscript semantics.
- Type aliases and broader inference boundaries. Unconstrained function generics currently use type parameters in signatures and monomorphized concrete instances; protocol constraints, generic type declarations, explicit type arguments, and generic-to-generic calls remain open.
- Dynamic type support, if any, and protocol dispatch strategy.
- Typed error representation, exhaustive handling rules, and ABI behavior.
- Macro/metaprogramming scope and compile-time safety model.

### Implemented provisional struct slice

The confirmed direction is that `struct` is Ashe's preferred nominal value type. The initial v0.2 slice implements explicitly typed stored fields, named construction, member access, and mutation through a `var` root binding:

```ashe
struct Point {
    x: Int,
    y: Int,
}

fn main() {
    const origin = Point(x: 0, y: 0)
    print(origin.x)
    var point = origin
    point.x = 1
}
```

Construction must initialize every field exactly once; declaration order does not determine argument order. Unknown, duplicate, missing, and incorrectly typed fields are compile-time errors. Initializer expressions run in source order. Structs are nominal types and lower to backend-independent value types; values can be passed to and returned from functions. A field is mutable only through a `var` root binding; parameters and `const` roots stay immutable, including for nested paths. Struct aggregates copy by value in this slice. Computed properties, user-defined initializers, recursive inline layouts, equality, whole-struct printing, and copy semantics for reference-backed fields remain deferred. The implementation has parser and semantic tests, structured diagnostic tests, and native execution coverage; this provisional design is not a stable language commitment yet.

This design favors named arguments for readability and predictable initialization. It adapts the useful field naming and value-type ideas in the [Swift Language Guide](https://github.com/swiftlang/swift-book/blob/main/TSPL.docc/LanguageGuide/ClassesAndStructures.md), [Rust Book](https://github.com/rust-lang/book/blob/main/src/ch05-01-defining-structs.md), and [Mojo struct guide](https://github.com/modular/modular/blob/main/Mojo/docs/site/manual/tour/structs.mdx), without copying their initializer or construction syntax wholesale. Ashe owns the final surface syntax and semantics.
