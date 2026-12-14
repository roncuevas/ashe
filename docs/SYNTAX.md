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

## Tuples

Tuples group at least two ordered values, which may have different types. Parentheses around one expression only group it; a comma creates a tuple. A trailing comma is allowed after two or more elements.

```ashe
const response = (200, "OK")
print(response.0)
print(response.1)

fn swap(pair: (Int, String)) -> (String, Int) {
    return (pair.1, pair.0)
}
```

Tuple types are structural: `(Int, String)` describes the same type wherever that element sequence appears. Access uses a zero-based compile-time index. Elements are read-only in this initial slice; `var` can replace the whole tuple, while member mutation, labels, and destructuring remain deferred.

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
```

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

if let name = maybeName {
    print(name)
} else {
    print("Anonymous")
}
```

The `else` branch is optional. The bound name is available only inside the true branch. Optional chaining is deferred beyond v0.1.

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
