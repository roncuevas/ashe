# Open design and implementation questions

Do not silently resolve these questions in code. Propose a decision and record the answer.

## Immediate engineering questions
1. Is the textual LLVM IR + `clang` driver sufficient for future compiler needs, or is a Rust LLVM binding needed later?
2. What minimum supported macOS/Linux versions should be used?
3. Which supported v0.1 constructs must be added next to the native backend?

Fedora 44 platform details have been collected from hosted CI: x86_64, Rust/Cargo 1.100.1, Clang/LLVM 22.1.8, and Git 2.56.1. The user also reports the full Fedora script passing on native Fedora Linux 45 Workstation Edition x86_64 for the current v0.3 branch; see [`PLATFORMS.md`](PLATFORMS.md) and [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md). This does not replace CI or separate performance evidence.

## Language specification questions
1. **Release-blocking arithmetic implementation:** the public design and first `Int`/`Array<T>` slice are implemented. `Result<T, E>` has `success`/`failure`; checked APIs are `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`; checked division distinguishes zero from quotient overflow. Wrapping and saturating APIs cover addition, subtraction, and multiplication. Ordinary arithmetic and subscripting trap in every profile. `checkedAt(index)` returns `Result<Element, BoundsError>`. Remaining work is cross-platform release validation and applying equivalent rules as other integer types are added. Stdout write failures provisionally produce process status 1 without a diagnostic; a typed I/O error and final presentation policy remain open.
2. Conversion range/failure rules for fixed-width integers and floating-point special values.
3. Grapheme-cluster operations for strings.
4. Collection ownership and mutation details. The provisional array implementation policy is recorded in [`MEMORY_MODEL.md`](MEMORY_MODEL.md); `Set` and `Dictionary` semantics remain open.
5. Broader enum payload ownership, named payload labels, partial moves from fields/indexes, the eventual protocol/operator model for payload equality, and compact target-aware tagged storage; parameter ownership modes and whole-binding moves are the v0.3 direction in [`MEMORY_MODEL.md`](MEMORY_MODEL.md). Construction-time cleanup, comparable-payload equality, and recursive payload printing are implemented and tested, while current syntax and recursive-layout rejection remain provisional.
6. Closure capture syntax and default capture semantics.
7. `extension` syntax, coherence, and conflicting implementations.
8. Typed catch patterns and the final placement of `throws` in function signatures. The current parser accepts `fn name() throws ErrorType -> ReturnType`, and a generic `catch error` binding receives rendered error text.
9. Protocol method requirements, setters, computed properties, conformance coherence, associated types, and dynamic dispatch. Get-only property requirements, empty marker declarations, explicit struct/enum conformance (enums only to empty protocols), and static generic constraints with provisional `&` composition are implemented. Protocol values and dynamic dispatch are deferred.
10. Stable `Copyable` / `Cloneable` protocol syntax and user-defined conformance remain open. V0.3 implements `Copyable` as a built-in structural constraint for existing value types and supports `copy` parameters as specified in [`MEMORY_MODEL.md`](MEMORY_MODEL.md); adding classes, custom copy implementations, or a second clone operation requires a separate design.
11. Class reference ownership and cycle handling.
12. Copy behavior for `Set` and `Dictionary`, and how collection copies interact with ownership and lifetimes.
13. Explicit lifetime annotation syntax is deferred: the initial v0.3 borrow regions are inferred, call-scoped, and cannot escape as reference values. Revisit named lifetimes only if a later feature allows reference values to be stored or returned.
14. Safe concurrent sharing semantics and whether a public capability analogous to `Sendable`/`Sync` is needed; ownership transfer is inferred from `own` signatures. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md).
15. WASM support and timing.
16. Package version/range semantics, registries, and dependency source resolution.

## Confirmed arithmetic and array-safety design

The approved design keeps failures inspectable with exhaustive `switch`:

```ashe
enum Result<Success, Failure> {
    case success(Success)
    case failure(Failure)
}

enum ArithmeticError {
    case overflow
    case divisionByZero
}

const result = value.checkedAdd(1) // Result<Int, ArithmeticError>
switch result {
case .success(sum) { print(sum) }
case .failure(error) { print(error) }
}
```

The confirmed operations are `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`. Division by zero returns `divisionByZero`; an unrepresentable quotient, including `Int.min / -1`, returns `overflow`. Wrapping and saturating variants cover addition, subtraction, and multiplication. Division and negation are not included in those APIs. Ordinary arithmetic traps in Debug and Release without `try` or `throws`.

For arrays, ordinary reads and writes trap on negative or out-of-range indices in every build profile. `checkedAt(index)` returns `Result<Element, BoundsError>` for recoverable reads. Checked mutation remains out of the initial API until borrowing rules express it safely. `try`/`throws` do not change ordinary bounds behavior.

## Provisional array copy direction

`Array<T>` has value semantics: after copying an array, mutation through one value must not change another value. The implementation should use copy-on-write when safe, sharing storage until a mutation requires unique storage. Sharing is an implementation detail, not observable identity. This keeps read-only copies cheap while preserving predictable value behavior. `Set` and `Dictionary` are not covered by this decision.

This follows Swift `Array`'s documented copy-on-write value semantics, while Rust `Vec` provides a contrasting owned-buffer model with deep `Clone` and cheap ownership moves. Mojo's evolving copy/move initializer design reinforces keeping copy and move behavior in the type and ownership model; Ashe should not expose Mojo's implementation-specific initializer names. References checked at exact revisions: [Swift `Array.swift` at `8053674`](https://github.com/swiftlang/swift/blob/80536744958ecf461e160a9666aefcfc300af9f7/stdlib/public/core/Array.swift) (Apache-2.0 with Runtime Library Exception), [Rust `Vec` at `f25449c`](https://github.com/rust-lang/rust/blob/f25449cec7c301a1bebd93f6acd67df777e9483f/library/alloc/src/vec/mod.rs) (Apache-2.0 or MIT), and [Mojo struct guide at `8339734`](https://github.com/modular/modular/blob/83397341b85f8cdef2a9770f47b7a42aeb239a2b/Mojo/docs/site/manual/tour/structs.mdx) (Mojo repository Apache-2.0 with LLVM Exceptions). No code was copied and no dependency was added.

## v0.4 implicit taskgroup error typing — decided

An unhandled child error escaping implicit join must exactly match the enclosing function's declared `throws E`. A surrounding `do/catch` may handle child errors locally; static analysis must ensure every child error that does not match `E` is caught. Children may have different error types when incompatible errors are handled in the appropriate local scope. This release adds no implicit error conversions, mandatory universal `Error` effect, or union error types. The join selects the lowest creation index among unhandled failures already produced, cancels remaining children cooperatively, ignores secondary cancellation errors, joins every child, and cleans all frames and owned values before propagating the selected error. A failure consumed by a caught `try await` is not reported again by join. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md).

For `task { ... }`, infer one escaping error type into the generated Future. A local `do/catch` removes handled effects. If a single task can escape with distinct error types, reject it until Ashe has an approved union or error aggregation design; distinct child tasks may still use distinct effects when each mismatch is caught in its scope.

This is a provisional direction with an initial implementation. Arrays use heap-backed storage and support returns, checked reads, replacement, and append through mutable local roots with copy-on-write detachment. The hidden header stores reference count and capacity; append grows geometrically and keeps copied values independent. Typed IR and LLVM release owned locals at lexical exits, returns, loop exits, `try` error routes, and replacement of owned bindings or aggregate members. Runtime tests cover copied arrays, nested arrays and structs, returned arrays, branch and loop writes, append growth and nested values, checked bounds results, and ordinary bounds traps. Broader temporary-expression lifetime work and cross-thread safety still need to mature before copy-on-write becomes a stable language guarantee. Atomic counts remain deferred until concurrent sharing is designed.

The initial comparison subset supports equality for matching primitive scalar/string types, enums whose payloads are comparable, provisionally comparable structs, and optionals whose wrapped value is comparable, plus ordering for matching numeric types. Struct and enum equality recursively compare active fields; optional equality compares payloads only when both are present. None of these rules establishes protocol conformance. Equality for collections and the eventual interaction with protocols or user-defined operators remain open. The provisional protocol direction is explicit conformance and compile-time constrained generic calls; see [`LANGUAGE_OVERVIEW.md`](LANGUAGE_OVERVIEW.md).

The initial `for` implementation supports integer ranges and provisional collection loops over `Array<T>` and `String`. Array iteration evaluates its source once, retains a value snapshot, and lends immutable elements to the body; changing the original array detaches from that snapshot. String iteration retains a dynamic string snapshot and binds one Unicode scalar `Char` at a time. Runtime tests cover reassignment of the source, `break`, `continue`, early `return`, and caught error propagation. Iteration over sets, dictionaries, and user-defined sequences remains open. Do-while provisionally executes its body before checking a Bool condition in the outer scope. Unlabeled `break` and `continue` target the innermost loop; labels remain deferred. Whether range values become first-class types remains open.

## Scope questions
- Which language features must be in v0.1 versus later releases?
- Which v0.1 executable subset is required beyond the documented `main`/`print` example?
- Is a small interpreter/reference evaluator useful for testing before LLVM codegen?
- What standard library functionality is required for the first public prototype?

## Core language questions
- Associated enum payload syntax, individual `_` payload discards, tuple destructuring within tuple payloads, and inline layout recursion rules are provisionally implemented with immutable bindings. Nested enum-case, literal, and range patterns remain open, along with payload ownership and explicit move/borrow patterns.
- Tuple labels and destructuring patterns remain open. Positional member mutation is implemented provisionally through mutable root bindings; see `SEMANTICS.md`.
- Struct field mutation rules and copy semantics for reference-backed fields. The current provisional slice is documented below; custom initializers and the long-term protocol or operator model for equality remain open.
- Operator precedence/associativity table and whether user-defined operator overloads are allowed. Function overload identity is confirmed in [`ARGUMENT_LABELS.md`](ARGUMENT_LABELS.md), but function overload resolution remains unimplemented.
- Computed property, initializer/deinitializer, and subscript semantics.
- Generic type aliases and broader inference boundaries remain open. File-level non-generic transparent aliases are implemented provisionally, while unconstrained function generics use type parameters in signatures and transitively monomorphized concrete instances; protocol requirements, generic type declarations, and explicit type arguments remain open. Recursive type-argument growth is provisionally rejected when expansion shows structural growth; finite changes that reach an existing specialization are allowed.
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

Construction must initialize every field exactly once; declaration order does not determine argument order. Unknown, duplicate, missing, and incorrectly typed fields are compile-time errors. Initializer expressions run in source order. Structs are nominal types and lower to backend-independent value types; values can be passed to and returned from functions. A field is mutable only through a `var` root binding; parameters and `const` roots stay immutable, including for nested paths. Struct aggregates copy by value in this slice. A provisional display format prints `Type(field: value, ...)` in declaration order, recursively using existing value formatters; strings are unquoted. Fieldwise equality is implemented provisionally when every field is comparable. Computed properties, user-defined initializers, recursive inline layouts, and copy semantics for reference-backed fields remain deferred. The implementation has parser and semantic tests, structured diagnostic tests, and native execution coverage; this provisional design is not a stable language commitment yet.

This design favors named arguments for readability and predictable initialization. It adapts the useful field naming and value-type ideas in the [Swift Language Guide](https://github.com/swiftlang/swift-book/blob/main/TSPL.docc/LanguageGuide/ClassesAndStructures.md), [Rust Book](https://github.com/rust-lang/book/blob/main/src/ch05-01-defining-structs.md), and [Mojo struct guide](https://github.com/modular/modular/blob/main/Mojo/docs/site/manual/tour/structs.mdx), without copying their initializer or construction syntax wholesale. Ashe owns the final surface syntax and semantics.
