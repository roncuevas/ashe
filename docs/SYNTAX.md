# Syntax conventions and examples

This is an illustrative syntax reference. Grammar details should be finalized alongside the parser.

## Basic program

```ashe
fn main() {
    const message = "Hello, Ashe!"
    print(message)
}
```

## Bindings

```ashe
const answer: Int = 42
var attempts = 0
attempts = attempts + 1
```

## Structs

The provisional v0.2 struct slice uses nominal value types with explicitly typed stored fields, named initialization, and member access:

```ashe
struct Point {
    x: Int,
    y: Int,
}

const point = Point(y: 2, x: 1)
print(point.x)

var mutablePoint = point
mutablePoint.x = 3
```

Every field must be initialized exactly once; named arguments may appear in any order and their expressions are evaluated in source order. A field can be assigned only when its root binding is `var`; `const` bindings and function parameters remain immutable. Nested struct fields follow the same rule. Custom initializers, recursive inline layouts, and the general value-copy strategy are deferred. See [`OPEN_QUESTIONS.md`](OPEN_QUESTIONS.md) for the provisional scope.

## Tuples

Tuples group at least two ordered values, which may have different types. Parentheses around one expression only group it; a comma creates a tuple. A trailing comma is allowed after two or more elements.

```ashe
var response = (200, "OK")
response.0 = 201
response.1 = "Accepted"
print(response.0)
print(response.1)

fn swap(pair: (Int, String)) -> (String, Int) {
    return (pair.1, pair.0)
}
```

Tuple types are structural: `(Int, String)` describes the same type wherever that element sequence appears. Access uses a zero-based compile-time index. In the provisional tuple mutation slice, `var` bindings can update an element, including through nested tuple and struct members such as `values.0.1`; `const` bindings and parameters remain immutable. Each assignment is checked against the selected element's type. Tuple bindings may destructure nested tuples, with an optional annotation for the complete tuple type:

```ashe
const (status, (payload, code)): (Int, (String, Int)) = result
var (x, y) = (1, 2)
```

The pattern must match tuple shape and arity exactly. The initializer is evaluated once, and `const` or `var` applies to every bound name. Wildcards, array patterns, and struct patterns are not supported in this slice.

## Enums and exhaustive switching

The initial enum slice supports payload-free cases. Construct a case with its enum name, then match every case once with `switch`; there is no `default` or fallthrough.

```ashe
enum Direction {
    case north
    case south
}

const direction = Direction.north
switch direction {
case .north {
    print("north")
}
case .south {
    print("south")
}
}
```

Cases use declaration-order integer tags in the current backend, which is an implementation detail and does not define a stable ABI. Associated values, case bindings, and general pattern matching remain future work.

## Comparisons

```ashe
if age >= 18 {
    print("Adult")
}

if name == "Ashe" {
    print("Hello")
}
```

The compiler implements `==`, `!=`, `<`, `<=`, `>`, and `>=`. Comparisons return `Bool`; arithmetic binds more tightly than comparisons. See `SEMANTICS.md` for supported operand types.

Integer `/` truncates toward zero and requires `try` when its result is not known at compile time. A zero divisor or quotient overflow raises `DivisionError`; a constant zero divisor is diagnosed during compilation. `Float64` `/` follows IEEE 754 and does not throw.

## Function declarations

```ashe
fn add(left: Int, right: Int) -> Int {
    return left + right
}

fn triple(value: Int) -> Int = value * 3

fn identity<T>(value: T) -> T {
    return value
}
```

Function type parameters use angle brackets after the function name. In the initial generic slice, call arguments infer type parameters; explicit type arguments and protocol constraints are not supported.

## Strings

```ashe
const language = "Ashe"
print("Hello, \(language)!")

const message = """
Hello,
\(language)!
"""
```

Ordinary double-quoted strings are single-line. Triple-quoted strings may span lines and preserve all content between their delimiters, including indentation and boundary newlines. Interpolation accepts v0.1 expressions with `\(...)`; interpolated strings cannot be nested. Supported escapes are `\n`, `\r`, `\t`, `\\`, and `\"`; unknown escapes are errors.

`Char` contains one Unicode scalar and uses single-quoted literals. Supported escapes are `\n`, `\r`, `\t`, `\\`, and `\'`, for example `'A'` or `'\n'`. After escape processing, a `Char` literal must contain exactly one scalar.

Strings use UTF-8 storage. Integer subscripting is unavailable because a text position is not a constant-time byte offset; iteration visits Unicode scalar `Char` values. Equality compares the exact scalar sequence without automatic normalization.

## Optionals

```ashe
const maybeName: String? = nil
const shownName = maybeName ?? "Anonymous"
const sameName = maybeName or "Anonymous"

if let name = maybeName {
    print(name)
} else {
    print("Anonymous")
}
```

`??` and the word operator `or` are synonymous nil-coalescing spellings. They have the same precedence, associate right to left, and evaluate the fallback only when the optional is `nil`. The `or` spelling is reserved for this operator. The `else` branch is optional, and the bound name is available only inside the true branch. Optional chaining is deferred beyond v0.1.

## Ranges

Integer ranges use `..<` for a half-open range and `...` for an inclusive range:

```ashe
for index in 0..<10 {
    print(index)
}

for digit in 0...9 {
    print(digit)
}
```

The v0.1 compiler provisionally supports these forms only in `for` loops. Endpoints are evaluated once, left to right, and must be `Int`. The loop variable is immutable and scoped to the body. Half-open ranges omit the upper bound; closed ranges include it. Standalone range values, collection iteration, strided ranges, `break`, and `continue` remain deferred.

## Closures

```ashe
const values = [1, 2, 3]
const doubled = values.map { value in value * 2 }
const tripled = values.map { $0 * 3 }
```

## Error handling

```ashe
fn readConfig() throws Config {
    // ...
}

do {
    const config = try readConfig()
} catch error {
    print(error)
}
```

Each function declares one error type with `throws`; group multiple failure cases in an error enum. Use `try` to propagate an error or handle it with `do/catch`. Exact catch patterns and the position of `throws` in a function signature remain open.

Constant arithmetic overflow and constant integer division by zero are diagnosed during compilation. Runtime integer overflow raises `OverflowError`; integer division by zero or an unrepresentable quotient raises `DivisionError`. Both errors must be propagated or caught.

## Imports

```ashe
import Foundation
import Networking.Client
import Rust.Tokio as Tokio
```

## Manifest sketch

The package manifest is intended to be written in Ashe syntax:

```ashe
package MyProject {
    version "1.0.0"

    dependencies {
        package "tokio" from Rust version "1.0"
        package "Foundation" from Swift
        package "openssl" from C version "3.0"
        package "http" version "2.0"
    }
}
```

The manifest grammar and dependency source model remain to be implemented.
