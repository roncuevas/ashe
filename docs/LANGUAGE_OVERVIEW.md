# Language overview

This document describes the intended language surface. Some advanced features are future-facing; consult `STATUS.md` and `V0.1_SCOPE.md` for maturity.

## Example program

```ashe
fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1

    print("Hello, \(language)!")
    print(version)
}
```

An alternative entry point is desired:

```ashe
@main
fn start() {
    print("Hello, Ashe!")
}
```

`fn main()` with no parameters, return type, or thrown error is the only supported entry point in v0.1. `@main` remains a future proposal.

## Bindings

```ashe
const name = "Aaron" // cannot be reassigned
var age = 25         // can be reassigned

age = 26
```

Both bindings have static types. Inference is used when an initializer provides enough information. A binding's type cannot change after declaration.

## Functions

```ashe
fn greet(name: String) -> String {
    return "Hello, \(name)"
}

fn echo(message: String) = message
```

Ordinary function parameters use immutable borrowing by default. Explicit ownership modes are described in `MEMORY_MODEL.md`.

## Numeric types

Intended types:
- `Int`, `UInt`
- `Int8`, `Int16`, `Int32`, `Int64`
- `UInt8`, `UInt16`, `UInt32`, `UInt64`
- `Float32`, `Float64`
- `Float` as an intended alias for `Float64`

The v0.1 compiler supports target-sized `Int` (currently represented as 64-bit on supported hosts) and `Float64`. Integer literals infer `Int`; fractional literals infer `Float64`; integer arithmetic is checked. Integer division truncates toward zero and can raise `DivisionError`; `Float64` division follows IEEE 754. Other fixed-width types remain planned. See `STATUS.md` for the current conversion and overflow rules.

## Other primitive types

```ashe
const enabled: Bool = true
const initial: Char = 'A'
const title: String = "Ashe"
```

`Bool` has `true` and `false`. `Char` represents exactly one Unicode scalar; `String` stores UTF-8 text. The current indexing and normalization rules are in `STATUS.md`.

## Collections

```ashe
const numbers: Array<Int> = [1, 2, 3]
const tags: Set<String> = ["swift", "rust"]
const users: Dictionary<Int, String> = [
    1: "Aaron",
    2: "Alex"
]
```

Collection mutability, literal inference, iteration semantics, and ownership behavior need detailed specification.

The current native compiler implements a provisional `Array<T>` subset: homogeneous literals, `.count`, checked integer indexing, replacement, and `values.append(value)` through a mutable local root. Write replacement with `try values[index] = replacement`; negative and out-of-range indices raise `BoundsError`. Append grows hidden capacity geometrically and detaches shared storage, so copies keep independent values. Handle bounds errors with `do/catch` or propagate them from a matching `throws` function. Owned local arrays are released at normal scope exits and on error routes; process tracking remains a safety net for unfinished temporary expression ownership. Iteration over non-array collections is deferred.

## Structs

The provisional first struct slice supports nominal structs with explicitly typed stored fields, complete named initialization, field access and mutation through a `var` binding, and function arguments and returns. For example, `Point(y: 2, x: 1)` initializes fields by name, while `point.x = 3` mutates a `var` value. Field assignment through `const` values or immutable parameters is rejected. Custom initializers, equality, direct printing of a whole struct, and copy semantics for reference-backed fields remain deferred; see [`SEMANTICS.md`](SEMANTICS.md).

## Tuples

Tuples are ordered, heterogeneous value types with structural types. A tuple has at least two elements; parentheses without a comma group a single expression. Use zero-based member access such as `pair.0`. The initial native implementation supports tuple inference and annotations, function parameters and returns, optionals, array elements, formatted printing, nested tuple destructuring (including tuple payloads in enum switches), and provisional member mutation through `var` roots. `_` can discard a tuple element; array/struct patterns and labels are deferred.

## Enums

The initial implementation supports nominal enums with positional associated values:

```ashe
enum Result {
    case success(String)
    case failure(Int)
}

const result = Result.success("saved")
switch result {
case .success(message) { print(message) }
case .failure(code) { print(code) }
}
```

Cases may also omit payloads. Switches are exhaustive; a provisional final `case _` can cover remaining cases, while associated values bind to immutable names or use `_` to discard a payload. Tuple payloads support recursive tuple destructuring with exact shape and arity checks. Recursive inline value layouts are rejected; ownership rules and patterns beyond tuple destructuring remain open.

## Optionals

```ashe
const name: String? = "Aaron"
const surname: String? = nil
```

The implemented subset includes safe optional binding and nil coalescing (`??` or `or`). These two spellings are equivalent; logical OR uses `||`. Optional chaining remains planned. Example syntax:

```ashe
if let name = user.name {
    print(name)
}

const displayName = user.nickname ?? "Unknown"
const sameDisplayName = user.nickname or "Unknown"
```

This grammar is illustrative pending parser design.

## Control flow

```ashe
if age >= 18 {
    print("Adult")
} else {
    print("Minor")
}

for number in 0..<10 {
    print(number)
}

while isRunning {
    process()
}

The v0.1 slice supports `for` over `Int` ranges using `..<` or `...`; the iteration binding is immutable and local to the loop body. A provisional v0.2 slice also supports `for value in values` for arrays. It iterates an immutable borrowed view of a retained snapshot; changing the original array in the body does not change which elements the loop visits. Other collection types remain deferred. The v0.2 control-flow slice adds `do { ... } while condition`, which checks a `Bool` after the body runs once, plus unlabeled `break` and `continue` for the innermost loop.

do {
    process()
} while shouldContinue
```

`switch` requires every case of its enum value exactly once, or a final provisional `case _` for the remaining cases. There is no `default` branch or fallthrough:

```ashe
switch direction {
case .north {
    print("north")
}
case .south {
    print("south")
}
}
```

This subset is implemented and checked end to end. Declaration-order tags are an internal representation; stable ABI rules remain future work.

## Closures

Intended Swift-like surface:

```ashe
const doubled = numbers.map { number in
    number * 2
}

const compact = numbers.map { $0 * 2 }
```

Explicit parameter types should be possible:

```ashe
const operation = { (number: Int) -> Int in
    number * 2
}
```

Capture and ownership behavior must be safe and statically checked. The exact capture modifier syntax is not finalized.

## Extensions

`extension` is desired, inspired by Swift. Exact syntax, visibility rules, coherence/conflict behavior, and external-type extension rules remain open.

## Modules and imports

```ashe
import Networking.Client
import Foundation
import Rust.Tokio as Tokio
```

The language will have its own module system. Importing an umbrella module should make its public API available, while the compiler/linker should avoid retaining unused code where possible. Do not assume import means every dependency is free or skipped during analysis.

## Visibility

Default visibility is private. Intended levels:
- no modifier: private by default
- `private`
- `package`
- `public`

`package` exposes an item to modules within the same package but not external packages.

## Errors

The selected direction is typed errors with Swift/Mojo-inspired syntax:
- `throws` in function signatures.
- `throw` to raise an error.
- `do/catch` to handle errors.
- Static checking that callers handle or propagate errors.
- Efficient propagation without traditional stack unwinding.

Illustrative syntax:

```ashe
fn findUser(id: Int) throws User {
    if id < 0 {
        throw ValidationError()
    }
    return User()
}

do {
    const user = findUser(25)
} catch error {
    print(error)
}
```

The exact error type grammar and ABI are not finalized.

## Protocols and generics

Protocols are preferred to traits, inspired by Swift. Generic functions are intended to use protocol constraints and monomorphization. The first provisional compiler slice supports unconstrained function parameters inferred from call arguments:

```ashe
fn identity<T>(value: T) -> T {
    return value
}
```

Distinct concrete type arguments produce specialized native functions. Generic functions can call other generic functions, and instances are expanded transitively from concrete call sites. Same-type recursion reuses an instance, finite type changes that reach an existing instance are supported, and recursive structural growth is rejected to prevent unbounded specialization. Protocol constraints such as `T: Copyable`, explicit type arguments, and generic structs remain unimplemented. Protocol composition and dynamic dispatch rules need a more complete specification.
