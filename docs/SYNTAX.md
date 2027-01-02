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

Enum cases may have positional associated values. Construct them with the enum name and case, and bind every value with names in `switch`. Switches must cover every case or end with one catch-all, preferably `default:` (equivalent to `case _:`); there is no fallthrough.

```ashe
enum Outcome {
    case accepted(String, Int)
    case rejected(Int)
    case empty
}

const outcome = Outcome.accepted("saved", 201)
switch outcome {
case .accepted(message, status):
    print(message)
    print(status)
case .rejected(code):
    print(code)
default:
    print("empty")
}
```

Each branch may contain zero or more statements; an empty branch is valid and has no effect. The final `default:` or `case _:` handles every enum case not listed above it, cannot bind payloads, and must be last. A named case may discard individual associated values with `_`, as in `case .accepted(_, status):`, or recursively destructure a tuple payload such as `case .record((name, (count, _))):`. Tuple patterns must match the payload shape and arity exactly. Nested enum-case, literal, and range patterns remain future work.

Payload types are explicit and ordered; bindings are immutable and visible only in their branch. Inline recursive value layouts are rejected. Arrays break inline layout cycles, but an enum carrying arrays can be returned because their storage is heap allocated. Enum equality is provisionally available when every payload field across all cases is comparable; it compares only the active case. Printing or interpolating a payload-free case displays its name; a case with associated values displays its name and recursively formatted payloads, for example `success(values([1, 2], (true, ready)), ok)`. Use a switch to bind payloads. The backend currently reserves a payload slot for each case, which may use more space than a compact union. This aggregate layout is internal and not a stable ABI. General pattern matching remains future work.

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

Boolean logic uses `!`, `&&`, and `||`; reserved word `or` is an alias for `||`. Every operand must be `Bool`; `&&` and both spellings of OR short-circuit, `&&` binds more tightly than OR, and both bind more tightly than nil coalescing.

Bitwise operators `&`, `|`, `^`, and prefix `~` apply to integers of one kind, for every width; they cannot overflow and never trap. Shifts `<<` and `>>` take an `Int` count, and the result has the left operand's kind. `<<` discards bits shifted out of the top. `>>` is arithmetic for signed values and logical for unsigned values. A count that is negative or not less than the operand's bit width traps in Debug and Release; there is no implicit masking. Constant evaluation does not fold these operators, so their results come from the runtime check, in both profiles.

Binary operators, loosest to tightest: `??`/`otherwise`; `||`/`or`; `&&`; `==`, `!=`; `<`, `<=`, `>`, `>=`; `|`; `^`; `&`; `<<`, `>>`; `+`, `-`; `*`, `/`, `%`. Prefix `-`, `+`, and `~` bind tighter than every binary operator, so `-a * b` is `(-a) * b`, `a / -b * c` is `(a / (-b)) * c`, and `~a * b` is `(~a) * b`. Prefix `!` binds its operand at multiplicative level, so `!a * b` is `!(a * b)`. Calls, subscripts, and member access bind tighter than any prefix, so `-a.m()` is `-(a.m())`. An integer literal directly under unary `-` is one signed value, so `-128` is a valid `Int8`; parentheses are transparent (`-(128)`), other unary operators are not (`-+128` is rejected). Every binary level is left-associative except `??`, which associates right to left. For example, `a & b == 0` is `(a & b) == 0`, and `a << 1 + 2` is `a << (1 + 2)`.

Integer `+`, `-`, `*`, unary `-`, `/`, and `%` trap on overflow in Debug and Release; division or remainder by zero and `Int.min / -1` or `Int.min % -1` also trap. No `try` or `throws` is required. Statically invalid constant expressions are diagnosed at compile time. Integer `/` truncates toward zero, and `%` takes the sign of the dividend (`-7 % 2` is `-1`, `7 % -2` is `1`). Integer `%` is defined for every integer type and is not defined for `Float64`. `Float64` `/` follows IEEE 754. `Float32` is the IEEE 754 binary32 type with LLVM `float` representation and 4-byte size and alignment; it has the same arithmetic, comparison and printing rules as `Float64`. Unsuffixed float literals are `Float64` unless their context is `Float32`; a `Float32` literal is rounded once, directly to binary32, and is an error if it rounds to infinity. Floating-point values of different widths never convert implicitly. `Float64(x)` widens a `Float32` exactly and `Float32(n)` rounds an `Int` to nearest, ties to even. `Float32(x)` narrows a `Float64` value by round to nearest, ties to even; overflow yields infinity with the sign of the value, and subnormal and signed-zero results follow IEEE 754. The conversion does not return `Result`, does not trap, and is never implicit. `Float32` is not part of the FFI, C-module, or Rust boundaries. Checked operations return `Result<T, E>` with `success` and `failure`: `checkedAdd`, `checkedSubtract`, `checkedMultiply`, `checkedDivide`, and `checkedRemainder`. Checked division and remainder distinguish zero from overflow. Explicit `wrappingAdd`/`Subtract`/`Multiply` and `saturatingAdd`/`Subtract`/`Multiply` are available by design. LLVM may remove checks only when it proves safety.

Ordinary array reads and writes trap on negative or out-of-range indices in Debug and Release. `checkedAt(index)` returns `Result<Element, BoundsError>` for recoverable reads. Checked mutation is deferred until it can be expressed safely with borrowing.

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

Parameters without an explicit external label remain unlabeled to preserve existing call syntax. Add an external label before the internal name when the call should name an argument; use `_` to state that it is omitted. Labels can be mixed and are checked in declaration order:

```ashe
fn move(from source: Int, to destination: Int) { }
fn log(_ message: String, at level: Int) { }

move(from: 1, to: 3)
log("ready", at: 2)
```

Labels compose with generic type inference and protocol constraints. Parameter ownership forms (`borrow`, `borrow mutable`, `own`, `copy`) are implemented; labels remain independent of ownership. The parser and type checker validate labels in declaration order, and lowering erases them before code generation, so they add no runtime cost. See [`ARGUMENT_LABELS.md`](ARGUMENT_LABELS.md) for overload identity and Swift/Kotlin binding rules. Repeated function names remain unsupported until overload resolution is implemented.

Recursive functions may call themselves. Ordinary arithmetic needs no error annotations or per-operation markers:

### Recursive functions

```ashe
fn fibonacci(value: Int) -> Int {
    if value < 2 { return value }
    const previous = fibonacci(value - 1)
    const earlier = fibonacci(value - 2)
    return previous + earlier
}

fn main() { print(fibonacci(10)) }
```

This program prints `55`. If arithmetic exceeds the representable range, it traps consistently in Debug and Release. Prefer a checked operation returning `Result` when the program needs to recover; wrapping and saturating behavior must be requested explicitly. `try` cannot turn ordinary arithmetic into a recoverable error.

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
const sameName = maybeName otherwise "Anonymous"

if const name = maybeName {
    print(name)
} else {
    print("Anonymous")
}
```

`??` and the reserved word operator `otherwise` are synonymous nil-coalescing spellings. They have the same precedence, associate right to left, and evaluate the fallback only when the optional is `nil`. Nil coalescing binds less tightly than logical OR (`||` or `or`). The `otherwise` spelling is distinct from `else`, which introduces a control-flow branch. Optional chaining is deferred beyond v0.1.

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

Approved direction, not implemented: the syntax below is not accepted by the current compiler. Grammar and inference rules are in [`CORE_EXPRESSIONS_DESIGN.md`](CORE_EXPRESSIONS_DESIGN.md#4-braces-closures-and-blocks-d1); the stage plan is in [`CORE_LANGUAGE_II.md`](CORE_LANGUAGE_II.md).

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

Constant arithmetic overflow and constant integer division by zero are diagnosed during compilation. Ordinary runtime integer overflow, division or remainder by zero, and `Int.min / -1` or `Int.min % -1` trap in both Debug and Release. Checked `Int` methods return `Result`; checked division distinguishes division by zero from quotient overflow. Explicit wrapping and saturating methods are available for addition, subtraction, and multiplication.

## Async functions and structured tasks (v0.4 approved design; runtime partially implemented)

`async` precedes `fn`; `await` is a prefix on an async call or an `async const` child binding. An async call does not create a child task: it suspends the current task only when awaited. `taskgroup` opens a lexical task scope, and `concurrent` is an exact semantic alias. `task` and `async const` start their child when declared. `taskgroup` initially returns `Void`. A Future handle is non-`Copyable`; repeated awaits copy a completed `Copyable` result, while a non-`Copyable` result transfers once.

```ashe
async fn readConfig(path: String) throws ReadError -> String {
    // ...
}

async fn loadPair() throws ReadError {
    taskgroup {
        async const first = readConfig("first.json")
        async const second = readConfig("second.json")

        do {
            const firstValue = try await first
            print(firstValue)
        } catch error {
            print(error)
        }

        const secondValue = try await second
        print(secondValue)
    }
}
```

Normal group exit joins children without cancelling them. Exiting the group early, external cancellation, or an unhandled child error requests cooperative cancellation and joins the remaining children. A `try await` error is handled only when a `do/catch` inside the group catches it; otherwise it propagates. Non-`Copyable` child results transfer once. Unsafe borrows and shared mutable captures are rejected across tasks. When multiple unhandled errors have completed before cancellation is requested, the earliest-created child supplies the propagated error; cancellation outcomes and cleanup errors do not replace it. The existing synchronous `main` remains the entry point, and a task group may run from it. The current native subset executes direct `async const` children and task blocks with copied or flow-proven moved captures in linear groups, joining them on normal exit. Mutable captures remain rejected; later reads of moved sources use the existing move diagnostics. Async errors, early exits, external cancellation, and children declared in branches or loops are not yet executable. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md).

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

## Approved, not implemented

Decided on 2027-01-01 (#241); the current compiler does not follow these yet. Details in
[`CORE_EXPRESSIONS_DESIGN.md`](CORE_EXPRESSIONS_DESIGN.md).

- An operator does not continue an expression across lines outside parentheses; leading-dot
  chains do.
- `{ ... }` is a block value or statement; closures as above, `fn(x: Int) -> Int { ... }` and
  trailing closures.
- `if` and `switch` produce values; `switch` branches take several statements.
- A function body returns its final expression.
- Struct fields are declared `var name: T` (mutable) or `const name: T` (fixed after
  initialization).
- `var name: T { ... }` declares a read-only property computed at run time;
  `const name: T { ... }` one whose value is known at compile time.
