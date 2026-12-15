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

## Type aliases

File-level `typealias` declarations give an existing type another name. They are transparent synonyms, not new nominal types, and may refer forward to another alias:

```ashe
typealias UserId = Identifier
typealias Identifier = Int
typealias UserIds = Array<UserId>
```

Aliases can name composed types such as arrays, optionals, and tuples. This initial slice has no generic alias parameters; use the original type name to construct nominal structs and enums.

## Structs

The provisional v0.2 struct slice uses nominal value types with explicitly typed stored fields, named initialization, and member access:

```ashe
struct Point: Equatable {
    x: Int,
    y: Int,
}

const point = Point(y: 2, x: 1)
print(point.x)

var mutablePoint = point
mutablePoint.x = 3
```

Every field must be initialized exactly once; named arguments may appear in any order and their expressions are evaluated in source order. A field can be assigned only when its root binding is `var`; `const` bindings and function parameters remain immutable. Nested struct fields follow the same rule. The built-in `Equatable` conformance can be declared after the type name when every field supports equality. Custom initializers, recursive inline layouts, and the general value-copy strategy are deferred. See [`OPEN_QUESTIONS.md`](OPEN_QUESTIONS.md) for the provisional scope.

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

Enum cases may have positional associated values. Construct them with the enum name and case, and bind every value with names in `switch`. Switches must cover every case or end with the provisional wildcard branch `case _`; there is no `default` or fallthrough.

```ashe
enum Outcome {
    case accepted(String, Int)
    case rejected(Int)
    case empty
}

const outcome = Outcome.accepted("saved", 201)
switch outcome {
case .accepted(message, status) {
    print(message)
    print(status)
}
case .rejected(code) {
    print(code)
}
case .empty {
    print("empty")
}
}
```

The provisional final branch `case _ { ... }` handles every enum case not listed above it. It cannot bind payloads and must be last. A named case may discard individual associated values with `_`, as in `case .accepted(_, status) { ... }`, or recursively destructure a tuple payload such as `case .record((name, (count, _)))`. Tuple patterns must match the payload shape and arity exactly. Nested enum-case, literal, and range patterns remain future work.

Payload types are explicit and ordered; bindings are immutable and visible only in their branch. Inline recursive value layouts are rejected. Arrays break inline layout cycles, but an enum carrying arrays can be returned because their storage is heap allocated. Enum equality is provisionally available when every payload field across all cases is comparable; it compares only the active case. Printing or interpolating an enum displays its case name; use a switch to inspect payloads. The backend currently reserves a payload slot for each case, which may use more space than a compact union. This aggregate layout is internal and not a stable ABI. General pattern matching remains future work.

## Comparisons

```ashe
if age >= 18 {
    print("Adult")
}

if name == "Ashe" {
    print("Hello")
}
```

The compiler implements `==`, `!=`, `<`, `<=`, `>`, and `>=`. Comparisons return `Bool`; arithmetic binds more tightly than comparisons. Generic equality requires `T: Equatable`; primitive values conform automatically, and structs/enums opt in with `: Equatable`. See `SEMANTICS.md` for supported operand types.

Boolean logic uses `!`, `&&`, and `||`. Every operand must be `Bool`; `&&` and `||` short-circuit, `&&` binds more tightly than `||`, and both bind more tightly than nil coalescing. The word `or` remains a nil-coalescing alias and does not mean logical OR.

Integer `/` truncates toward zero and requires `try` when its result is not known at compile time. A zero divisor or quotient overflow raises `DivisionError`; a constant zero divisor is diagnosed during compilation. `Float64` `/` follows IEEE 754 and does not throw.

## Protocol requirements

Protocols may be empty markers or declare get-only properties:

```ashe
protocol Identifiable { var id: Int { get } }
struct User: Identifiable { id: Int }

fn getID<T: Identifiable>(value: T) -> Int { return value.id }
```

A conforming struct must have a stored field with the same name and type. Enums may conform only to empty protocols. Property setters, computed properties, method requirements, protocol values, and dynamic dispatch are not implemented.

## Function declarations

```ashe
fn add(left: Int, right: Int) -> Int {
    return left + right
}

fn echo(value: String) = value

fn identity<T>(value: T) -> T {
    return value
}

fn same<T: Equatable>(left: T, right: T) -> Bool {
    return left == right
}
```

Use `= expression` for a single-expression body. Its result type is inferred, including when the body calls a later declaration or returns a generic parameter. A block body uses `{ ... }`; functions returning a value from a block declare `-> Type`. Function type parameters use angle brackets after the function name. Call arguments infer type parameters. Combine `Equatable` and user-declared protocol constraints with `&`, such as `T: Equatable & Identifiable`; every listed constraint must be satisfied. Explicit type arguments are not supported.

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

`??` and the word operator `or` are synonymous nil-coalescing spellings. They have the same precedence, associate right to left, and evaluate the fallback only when the optional is `nil`. Nil coalescing binds less tightly than logical `||`; the `or` spelling is reserved for nil coalescing and cannot be used as a logical operator. The `else` branch is optional, and the bound name is available only inside the true branch. Optional chaining is deferred beyond v0.1.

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

The v0.1 compiler provisionally supports integer ranges only in `for` loops. Endpoints are evaluated once, left to right, and must be `Int`. The loop variable is immutable and scoped to the body. Half-open ranges omit the upper bound; closed ranges include it. Standalone range values, collection iteration, and strided ranges remain deferred. A provisional v0.2 `do`-`while` loop executes the body before testing its `Bool` condition:

```ashe
var shouldContinue = true
do {
    process()
    shouldContinue = false
} while shouldContinue
```

The condition sees enclosing bindings, not names declared in the body. In the provisional loop-control slice, `break` exits and `continue` advances the innermost enclosing loop; both are errors outside loops, and loop labels are unsupported.

## Closures

```ashe
const values = [1, 2, 3]
const doubled = values.map { value in value * 2 }
const tripled = values.map { $0 * 3 }
```

## Error handling

```ashe
enum ReadError {
    case missing(String)
    case denied
}

fn readConfig(path: String) throws ReadError -> String {
    if path == "" { throw ReadError.missing(path) }
    if path == "private" { throw ReadError.denied }
    return path
}

do {
    const config = try readConfig("settings.json")
} catch error {
    print(error)
}
```

Each function declares one error type with `throws`; use an enum to group failure cases. `throw` raises a case of that declared enum. Use `try` to propagate an error or handle it with `do/catch`. The catch binding currently contains the rendered error message; typed catch patterns remain open.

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
