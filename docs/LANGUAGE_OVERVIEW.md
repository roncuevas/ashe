# Language overview

This document describes the intended language surface. Some advanced features are future-facing; consult `STATUS.md` and `V0.1_SCOPE.md` for maturity.

Code blocks are syntax fragments unless identified as a complete program. Future-facing examples illustrate proposed syntax and are not necessarily accepted by the current compiler.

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

Function arguments may use external labels independent of local parameter names; the parser and type checker enforce the confirmed defaults and source-compatibility rule. Labels are erased during lowering. Function overloading remains unimplemented; its identity and future binding behavior are documented in [`ARGUMENT_LABELS.md`](ARGUMENT_LABELS.md).

## Numeric types

Intended types:
- `Int`, `UInt`
- `Int8`, `Int16`, `Int32`, `Int64`
- `UInt8`, `UInt16`, `UInt32`, `UInt64`
- `Float32`, `Float64`
- `Float` as an intended alias for `Float64`

The v0.1 compiler supports target-sized `Int` (currently represented as 64-bit on supported hosts) and `Float64`. Integer literals infer `Int`; fractional literals infer `Float64`; ordinary integer arithmetic traps on overflow in Debug and Release. Integer division truncates toward zero and traps for zero divisors or `Int.min / -1`. The confirmed checked APIs return `Result<T, E>` with `success` and `failure`: `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`; checked division distinguishes zero from quotient overflow. Explicit wrapping and saturating variants cover addition, subtraction, and multiplication. Ordinary array subscripts trap on invalid bounds; `checkedAt(index)` returns `Result<Element, BoundsError>`. These approved behaviors are still being implemented; see `STATUS.md`. Other fixed-width types remain planned and must follow equivalent integer rules when implemented. `Float64` division follows IEEE 754.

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

The language intends `Set<T>` and `Dictionary<K, V>` as value types, but these examples are design sketches: the current compiler supports only the documented `Array<T>` subset. Set and dictionary literals, mutation, and ownership behavior remain future work.

The current native compiler implements a provisional `Array<T>` subset: homogeneous literals, `.count`, integer indexing, replacement, and `values.append(value)` through a mutable local root. Ordinary reads and writes trap for invalid bounds. `checkedAt(index) -> Result<Element, BoundsError>` returns checked success/failure. `try` cannot make ordinary subscripting recoverable. Append grows hidden capacity geometrically and detaches shared storage, so copies keep independent values. Owned local arrays use explicit retain/drop paths for supported routes; the finite v0.1 matrix is in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md). Allocation tracking is test-only and does not clean up production executables. Iteration over non-array collections is deferred.

## Structs

The provisional first struct slice supports nominal structs with explicitly typed stored fields, complete named initialization, field access and mutation through a `var` binding, and function arguments and returns. For example, `Point(y: 2, x: 1)` initializes fields by name, while `point.x = 3` mutates a `var` value. Field assignment through `const` values or immutable parameters is rejected. `print(point)` and interpolation show structs as `Point(x: 1, y: 2)`, using declaration order and recursively formatted field values. Custom initializers, equality, and copy semantics for reference-backed fields remain deferred; see [`SEMANTICS.md`](SEMANTICS.md).

## Tuples

Tuples are ordered, heterogeneous value types with structural types. A tuple has at least two elements; parentheses without a comma group a single expression. Use zero-based member access such as `pair.0`. The initial native implementation supports tuple inference and annotations, function parameters and returns, optionals, array elements, formatted printing, nested tuple destructuring (including tuple payloads in enum switches), and provisional member mutation through `var` roots. `_` can discard a tuple element; array/struct patterns and labels are deferred.

## Enums

The initial implementation supports nominal enums with positional associated values:

```ashe
enum Outcome {
    case success(String)
    case failure(Int)
}

const result = Outcome.success("saved")
switch result {
case .success(message): print(message)
case .failure(code): print(code)
}
```

Printing a payload case shows its name and recursively formatted values, for example `success(saved)`; a case without payloads prints only its name. The same representation is used in string interpolation.

Cases may also omit payloads. Switches are exhaustive; a provisional final `case _` can cover remaining cases, while associated values bind to immutable names or use `_` to discard a payload. Tuple payloads support recursive tuple destructuring with exact shape and arity checks. Recursive inline value layouts are rejected; ownership rules and patterns beyond tuple destructuring remain open.

## Optionals

```ashe
const name: String? = "Aaron"
const surname: String? = nil
```

The implemented subset includes safe optional binding and nil coalescing (`??` or `otherwise`). These two spellings are equivalent; logical OR uses `||` or its word alias `or`. A value can be wrapped automatically when a binding, argument, return, or struct field expects its optional type. Optional chaining remains planned. Example syntax:

```ashe
if const name = user.name {
    print(name)
}

const displayName = user.nickname ?? "Unknown"
const sameDisplayName = user.nickname or "Unknown"
```

The parser accepts these forms; see [`SYNTAX.md`](SYNTAX.md) and [`SEMANTICS.md`](SEMANTICS.md) for their current rules.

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
```

The v0.1 slice supports `for` over `Int` ranges using `..<` or `...`; the iteration binding is immutable and local to the loop body. A provisional v0.2 slice also supports `for value in values` for arrays and strings. Array loops borrow immutable elements from a retained snapshot; string loops decode immutable Unicode scalar `Char` values from a retained snapshot. Changing or replacing the source binding in the body does not change which values the loop visits. Other collection types remain deferred. The v0.2 control-flow slice adds `do { ... } while condition`, which checks a `Bool` after the body runs once, plus unlabeled `break` and `continue` for the innermost loop. Example syntax:

```ashe
do {
    process()
} while shouldContinue
```

`switch` requires every case of its enum value exactly once, or one final catch-all (`default` or `case _`). Branch bodies are unbraced and end at the next branch or the switch's closing brace. There is no fallthrough:

```ashe
switch direction {
case .north:
    print("north")
case .south:
    print("south")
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
enum UserError { case invalidIdentifier }

fn findUser(id: Int) throws UserError -> Int {
    if id < 0 {
        throw UserError.invalidIdentifier
    }
    return id
}

do {
    const user = try findUser(25)
} catch error {
    print(error)
}
```

The compiler currently supports one user-defined enum error per function. `throw` values are checked against the declared type; the generic catch binding receives their rendered text. Typed catch patterns are still open.

The exact error type grammar and ABI are not finalized.

## Protocols and generics

Protocols are preferred to traits, inspired by Swift. Generic functions use protocol constraints and monomorphization. The provisional compiler supports function parameters inferred from call arguments, including the built-in `Equatable` constraint:

```ashe
fn identity<T>(value: T) -> T {
    return value
}
```

Distinct concrete type arguments produce specialized native functions. Generic functions can call other generic functions, and instances are expanded transitively from concrete call sites. Same-type recursion reuses an instance, finite type changes that reach an existing instance are supported, and recursive structural growth is rejected to prevent unbounded specialization. The compiler supports built-in `Equatable` and user-declared protocols with get-only property requirements. Empty protocols act as markers. Struct conformances must provide every required stored field with the exact declared type; enums may conform only to empty protocols. For example:

```ashe
protocol Identifiable { var id: Int { get } }
struct User: Identifiable { id: Int }
fn getID<T: Identifiable>(value: T) -> Int { return value.id }
```

Generic functions can read required properties from constrained parameters. Combine generic constraints with `&`, for example `T: Equatable & Identifiable`; a concrete type must conform to every listed protocol. `Equatable` remains special: primitive scalar and string types satisfy it automatically, while structs/enums must declare conformance and have comparable fields or payloads. The v0.3 `Copyable` constraint is structurally checked for current value types and supports explicit `copy` parameters; custom copy requirements and implementations are not available. Method requirements, setters, computed properties, protocol values, dynamic dispatch, protocol inheritance, associated types, and conformance coherence remain unimplemented.

**Provisional protocol direction:** declarations and conformances are explicit, and generic constraints use `T: ProtocolA & ProtocolB`. Constrained calls resolve at compile time and use monomorphization, avoiding runtime protocol objects. Property requirements are get-only and satisfied by exact matching struct fields. This direction is informed by Swift protocol requirements and composition, plus Rust trait bounds, but does not promise compatibility with either.
