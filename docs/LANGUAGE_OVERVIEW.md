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

The exact validation rules for entry points remain to be specified.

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

fn square(number: Int) -> Int = number * number
```

Ordinary function parameters use immutable borrowing by default. Explicit ownership modes are described in `MEMORY_MODEL.md`.

## Numeric types

Intended types:
- `Int`, `UInt`
- `Int8`, `Int16`, `Int32`, `Int64`
- `UInt8`, `UInt16`, `UInt32`, `UInt64`
- `Float32`, `Float64`
- `Float` as an intended alias for `Float64`

The exact width of platform-sized `Int` and `UInt`, overflow behavior, literal typing, and numeric conversion rules remain to be specified.

## Other primitive types

```ashe
const enabled: Bool = true
const initial: Char = "A"
const title: String = "Ashe"
```

`Bool` has `true` and `false`. `Char` is intended to represent a Unicode character. `String` is Unicode text. The exact Unicode representation and indexing model remain open.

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

## Optionals

```ashe
const name: String? = "Aaron"
const surname: String? = nil
```

Planned operations include safe optional binding, optional chaining, and nil coalescing (`??`). Example syntax:

```ashe
if let name = user.name {
    print(name)
}

const displayName = user.nickname ?? "Unknown"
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

do {
    process()
} while shouldContinue
```

`switch` is intended to support exhaustive pattern matching:

```ashe
switch result {
case .success(let value):
    print(value)
case .failure(let error):
    print(error)
}
```

Exact pattern grammar and enum syntax remain to be designed.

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

Protocols are preferred to traits, inspired by Swift. Generic functions use protocol constraints and are intended to be monomorphized:

```ashe
fn process<T: Copyable>(value: T) {
    // ...
}
```

Protocol composition and dynamic dispatch rules need a more complete specification.
