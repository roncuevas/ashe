# Expressions, closures, line breaks, diagnostics and `Future` ownership

Status: **product decisions D1–D7 and P1–P7 approved by the owner on 2027-01-01; nothing here
is implemented.** Only the two defect cards (EXPR-01a, FUT-FIX-01) are authorized, after this
document merges; every other card needs its own authorization (#241). The technical points are
marked **[P*n*]**, and what is still open is listed in [§10](#10-technical-decisions-p1p7).

- Implementation plan, cards, compatibility, tests and risks:
  [`CORE_EXPRESSIONS_PLAN.md`](CORE_EXPRESSIONS_PLAN.md).
- Evidence (executed behaviour, comparison, measurements):
  [`research/CORE_EXPRESSIONS_EVIDENCE.md`](research/CORE_EXPRESSIONS_EVIDENCE.md).

Principles: expressive, predictable syntax; safe by default; one ownership model; inference
only where the information exists; Rust-quality diagnostics; reuse compiler machinery; no new
runtime cost; AI-Native compatibility.

## 1. Approved decisions

| | Decision |
| --- | --- |
| D1 | Closures (`{ $0 * 2 }`, `{ a, b in a + b }`, `fn(x: Int) -> Int { ... }`, typed by context), trailing closures, and immediately executed `{ ... }` blocks, as values and as statements. Replaces the "no `$0`" part of CORE-0 decision 8 |
| D2 | An expression continued by an operator stays on its line unless parenthesized. Leading-dot method chains are the only line-start continuation. Horizontal space is not significant |
| D3 | `switch` is an expression whose branches take several statements without braces. Amends CORE-0 decision 10 |
| D4 | Implicit return of the final expression in every function body, not only one-liners |
| D5 | Warnings, notes, help, secondary locations and safe fixes are part of the compiler |
| D6 | `--deny-warnings` on `check` and `build`, after D5 |
| D7 | Keep today's `Future` model; warn on a provable replay; a consuming `await` is not a goal |

Approved with them: stored `var`/`const` fields, runtime `var` and compile-time `const`
computed properties ([§5.5](#55-stored-and-computed-properties-p4)), dependency warnings hidden
by default ([§7.5](#75-warnings-of-dependencies-p7)) and async/throwing closures postponed, not
discarded ([§4.7](#47-later-async-and-throwing-closures-p6)).

## 2. Public semantics and internal detail

Sections 3–8 are public language behaviour. How the compiler does it (node names, IR shape,
desugaring) is internal, lives in the plan, and may change without a new decision.

## 3. Line breaks (D2)

### 3.1 Rule

The innermost open delimiter decides what a line break means.

| Innermost delimiter | A line break |
| --- | --- |
| none, or `{` | ends the statement when the expression so far is complete |
| `(` (grouping, call, tuple, parameter list) **[P5]** | is ordinary space for operators; a following `(` or `[` is still not a call or subscript |
| `[` (literal, subscript) or `<` (generic list) | is allowed after the opener, after `,` and before the closer only |

A `{` inside `(` or `[` (a closure or block argument) restores statement mode inside it.

`<` opens a delimiter only where the parser is already reading a generic list (a declaration
or a type). In an expression it is the comparison operator, so `a <` at the end of a line is
rejected like any other operator. The parser's choice between the two must not depend on line
breaks.

Two rules hold **everywhere**, parentheses included:

- A line starting with `(` or `[` never calls or indexes what is on the previous line **[P2]**.
  Inside `(` or `[` this makes two expressions without a comma, which is a syntax error with
  help to move the delimiter up.
- A call's `(`, a subscript's `[` and a trailing closure's `{` are on the same line as what
  they apply to.

At statement level, and inside `[` for an element, also:

1. A line may not **end** with a binary, assignment or range operator (`+ - * / % == != < <=
   > >= && || and or ?? otherwise ..< ... = += ...`).
2. A line may not **start** with a binary operator, `-` included, when the previous line ends a
   complete expression. A negative value on its own line is written `(-x)`. No rule depends
   on the spaces around the operator.
3. A line starting with `.name` **continues** the previous expression (method or member
   chain). No other token does.
4. `return`, `break` and `continue` end at their line break. `else` and `catch` may start a
   line. `->`, `throws` and the `{` of a header stay with the header or on the next line:
   they cannot be mistaken for a statement there.

Several statements on one line stay legal, as today. Because no separator token exists, a
program rewritten onto one line can merge two statements: any tool that rewrites source must
keep the line breaks that matter (plan §1).

### 3.2 Examples

```ashe
const a = x + y
const b = (
    x +
    y
)
const c = total(
    price,
    tax
)
const d = [
    first,
    second,
]
const e = numbers
    .filter { $0 > 10 }
    .map { $0 * 2 }
    .sorted()
```

Rejected:

```ashe
const a = x +          // operator at end of line
    y
const b = x
    + y                // operator at start of line
const c = x
    -y                 // same rule; write `x - y`, or `(-y)` for a negative value
```

Changed meaning (no program in the repository does this, see the plan §3):

```ashe
const c = rows
[0]                    // today `rows[0]`; with D2 a second expression, reported as unused
```

Method chains name methods that do not exist yet (`filter`, `map`, `sorted`): the grammar is
defined here, the methods belong to CORE-4 and CORE-11.

### 3.3 Accidental separation

A `(` or `[` on a new line is legal, so the compiler reports the likely mistakes with
`semantic.detached_line` (warning). Only when a statement starts with `(` or `[` and the line
above ends with a name, `)` or `]`, and either:

- its value is unused; or
- it is the body's final value and the expression above has a function type (for `(`) or can
  be indexed (for `[`).

```ashe
const total = price
(tax)                   // warning: unused; not a call of the line above

fn pick() -> Array<Int> {
    const first = rows
    [0]                 // warning: returns `[0]`; write `rows[0]`, or `return [0]`
}
```

The help offers the joined form (`suggestion`, never applied automatically). `return (a, b)`
states that the new value is intended. A tuple returned as the final value after a line that
is not callable or indexable stays silent. Line-start operators are already errors, and a
leading-dot chain is a continuation, so neither needs this.

## 4. Braces: closures and blocks (D1)

### 4.1 Grammar (proposed)

```ebnf
block          = "{" statement* "}" ;                      (* value: final expression *)
closure        = "{" [ closureHeader "in" ] statement* "}"
               | "fn" "(" [ parameters ] ")" [ "->" type ] block ;
closureHeader  = closureName { "," closureName }
               | "(" [ parameters ] ")" [ "->" type ] ;
closureName    = identifier | "_" ;
anonymousArg   = "$" digits ;
trailingCall   = postfixExpression closure ;               (* `{` on the same line *)
primary        = ... | block | closure | anonymousArg | ifExpression | switchExpression ;
```

### 4.2 Which one a `{` is

Decided from syntax and the expected type only, **before** the body is checked. The first
rule that applies wins.

1. The brace belongs to a keyword (`fn`, `if`, `else`, `for`, `while`, `switch`, `do`,
   `catch`, `unsafe`, `taskgroup`, `concurrent`, `task`, a declaration or a computed
   property): it is that construct's body.
2. It is a trailing brace after a callee or a call (§4.5): closure.
3. It starts a statement and is not the value of its body: block.
4. It has a `... in` header, or names `$n`: closure.
5. The expected type is a function type: closure.
6. Otherwise: immediately executed block.

An **expression brace** is one decided by rules 2 and 4–6. A `$n` belongs to the nearest
enclosing expression brace; statement blocks and keyword bodies do not capture it.

Consequences, all deliberate:

- A statement `{ ... }` is a block that delimits a scope. An `in` header there is a syntax
  error; `$n` there refers to an enclosing closure and is an error when there is none.
- With an expected function type an expression brace is always a closure. A block that
  computes a function is written by binding the closure inside a block that has no expected
  type.
- An expression brace inside a closure cannot read the outer closure's `$n`: naming `$n`
  there makes it a closure of its own. Name the outer parameter. Statement blocks and control
  bodies (`if`, `for`) do see it.
- The bounded lookahead for a header is: identifiers and commas up to `in`, or a balanced
  `( ... )` followed by `->` or `in`. `in` is a keyword, so no statement contains that shape.

### 4.3 Parameters and inference

| Form | Parameters | Types |
| --- | --- | --- |
| `fn(x: Int) -> Int { x * 2 }`, `fn(a: Int, b: Int) { a + b }` | explicit | explicit; without `->` the return type is inferred (below) |
| `{ (x: Int) -> Int in x * 2 }` | explicit | explicit |
| `{ a, b in a + b }` | named | from the expected type, else from the evidence below |
| `{ $0 * 2 }` | `$0..$n`, arity is the highest index plus one | from the expected type, else from the evidence below |
| `{ 42 }` with expected `() -> Int` | none | from the expected type |

- **Without a context**, only this evidence gives a parameter a type:
  1. it is an argument of a non-generic function, constructor or operator whose parameter
     type is declared;
  2. it is an operand of an operator whose other operand has a known declared type;
  3. failing those, it is an operand next to a literal: the literal's default type.

  Declared types (1, 2) are collected over the whole body before any literal default (3);
  disagreement is an error. Member access, two unknown parameters together (`a + b`), generic
  calls and later uses of the binding are **not** evidence. So `{ $0 * 2 }` and `{ $0 > 10 }`
  take `Int`, as `const x = 2` does, while `{ a, b in a + b }` and `{ $0.count }` are errors
  that ask for a context or annotations **[P1]**.
- **Return type** of any closure form without `->`: the expected type if there is one,
  otherwise the one type of its final value and every `return`, literal defaults applied.
  Disagreement, or only `nil`, is an error. This is local to the literal; nothing is generic.
  A **named** `fn` without `->` is still `Unit` (§5.2): a declaration's signature does not
  depend on its body.
- All forms are the same closure: they share capture, ownership, borrowing and implicit
  return (§4.4, §5.1). They differ only in how the signature is written.
- With an expected type the arity must match; `$n` may skip indices the body does not use.
  Without one, an unused index has no type and is an error.
- `$n` cannot appear in a closure that declares its parameters.
- **Zero parameters** are written `fn() { ... }`, `fn() -> T { ... }` or
  `{ () -> T in ... }`; or `{ ... }` where a `() -> T` is expected. A bare `{ 42 }` with no
  context is a block.
- **Overloads** (not implemented yet): candidates select by the other arguments and labels.
  If they still disagree on whether a brace is a function, the call is ambiguous and needs an
  annotation. Closure bodies are never type-checked speculatively.
- A generic parameter `T` is not a function type: `id({ 1 })` passes `1`.

### 4.4 Control flow, capture and ownership

| | Immediate block | Closure |
| --- | --- | --- |
| Runs | once, in place | when called |
| `return` | leaves the enclosing **function** | leaves the **closure** |
| `break`, `continue` | target the enclosing loop | cannot cross the closure; error |
| `throw`, `try` | the enclosing `catch` or function | the closure's own effects **[P6]** |
| `await` | allowed where allowed around it | not in the first stages **[P6]** |
| Outer names | ordinary scope rules | captures |
| Allocation | none | none for non-capturing or non-escaping closures |

Closures keep CORE-0's staging: stage 1 captures nothing (a captured name is a diagnostic);
stage 2 captures by borrow only and cannot escape (decision 9). Moving a capture out of a
closure needs its own decision.

A block's value follows the existing ownership rules, for every type:

| Final expression | Effect |
| --- | --- |
| A value declared inside | moves out |
| A non-`Copyable` place declared outside | moved; later use is a diagnostic |
| A `Copyable` place declared outside | copied |
| A partial place of a persistent non-`Copyable` aggregate | rejected |
| A borrowed non-`Copyable` value | rejected |
| A child task handle | rejected: it cannot leave its block |

The value is evaluated first, then the other locals are destroyed in reverse order, on every
exit. Binding a `Unit` value is a diagnostic. A block that never completes contributes no
type; with no type from context it is a diagnostic.

**Divergent expressions (accepted direction, not implemented).** Divergence is a property of
any expression, not a special case of `unsafe`: an expression that always leaves (`return`,
`throw`, `break`, `continue`) is never `Unit`, fits any expected type, initializes nothing, and
counts for definite return. So this will be valid:

```ashe
fn example() -> Int {
    const r: Int = unsafe {
        return 7
    }
    r
}
```

Until then it is rejected. EXPR-01a only keeps the report clean: one primary diagnostic
(`expected type Int, found Unit`, or `semantic.cannot_infer_block_type` without an
annotation), without a derived `semantic.missing_return`. A diverging block that is a whole
statement, such as `unsafe { return 7 }` as the last line of a function returning `Int`, still
reports `semantic.missing_return`. Accepting these forms is one change to typing and definite
return, and belongs with value blocks (proposed card: BLOCK-02).

### 4.5 Trailing closures

- `f(a) { ... }`, or `f { ... }` when the closure is the only argument. One trailing closure;
  it binds the last parameter and omits its label.
- The `{` is on the callee's line (§3.1), so a brace on its own line is a block.
- In the header of `if`, `while`, `for` and `switch`, a `{` after an expression opens the
  body. A trailing closure there must be inside parentheses.

### 4.6 Examples

```ashe
const double = { $0 * 2 }                       // (Int) -> Int

// Four ways to write one function of type (Int, Int) -> Int:
const sum1 = { (a: Int, b: Int) in a + b }
const sum2: (Int, Int) -> Int = { $0 + $1 }
const sum3 = fn(a: Int, b: Int) {
    a + b
}
const sum4: (Int, Int) -> Int = { a, b in a + b }

const twice = fn(x: Int) -> Int { x * 2 }
const answer = fn() -> Int { 42 }

const result = {
    const x = 10
    x * 2
}                                               // Int

print({
    const x = 20
    x * 2
})                                              // block: `print` expects a value

{
    const scratch = build()                     // statement block: scope only
}
```

Rejected:

```ashe
const sum = { a, b in a + b }                   // no context: types unknown
const a = { const x = 1 }                       // binds Unit
const f = { $0 }                                // no context: `$0` has no type
const g = { x in $0 }                           // `$0` with declared parameters
items.each { break }                            // `break` cannot leave a closure
```

Function types (`(Int) -> Int`) and closures are new: CORE-9 owns them.

### 4.7 Later: async and throwing closures (P6)

**Postponed, not discarded; no syntax or implementation is authorized.** Intended later:
`async` closures, typed error propagation, async trailing closures, captures compatible with
structured concurrency and concurrent functional APIs (`concurrentMap`, `concurrentForEach`).

So that they extend the first closure design instead of replacing it:

- A function type carries its effects (`async`, `throws E`) from CLOSURE-01, even while the
  only accepted set is empty.
- The capture mode is part of a closure's representation. Borrow captures (stage 2) cannot
  cross a suspension or escape, so a closure run by a child task needs `copy` or `own`
  captures, under the existing rule that rejects shared mutable captures.
- How a header-less `{ await ... }` states or infers its effects is decided with that stage.

## 5. Value-producing constructs and implicit return (D3, D4)

### 5.1 One rule

The **value of a body** is its final statement when that statement is an expression, else
`Unit`. It applies to function bodies, closures, blocks, `unsafe` blocks, computed property
bodies, `if` branches and `switch` branches. `for`, `while`, `do`/`catch` and task groups are
not values.

- `return value` keeps working everywhere and means what it means today.
- `return`, `throw`, `break`, `continue` and other non-completing paths contribute no type.
- An expected type is pushed into every value position, using only the existing contextual
  rules (`nil`, literals, lifting to `T?`). No new conversions.

### 5.2 Functions

- `-> T`: every path that completes must produce a `T`, as a final expression or `return`.
- No `->` (or `-> Unit`): the function is `Unit`; a final non-`Unit` value is discarded, as
  today, and may be reported as unused. The return type is **never** inferred from a block
  body. `fn f() -> Int = expr` is unchanged.
- An unreachable final expression is not type-checked against `T`; it is reported as
  unreachable.
- Errors propagate as today: a final `try f()` propagates; `throw` completes no path.
- A mismatch reports the expected and found types at the exact location, says that the final
  expression is returned implicitly, and offers a fix only when it is correct and safe.

```ashe
fn calculate(x: Int) -> Int {
    if x < 0 {
        return 0
    }
    x * 2
}
```

Rejected:

```ashe
fn label(x: Int) -> String {
    x * 2                       // type mismatch: String expected, Int found
}

fn maybe(x: Int) -> Int {
    if x > 0 { x }              // `if` without `else` has no value: missing return
}
```

### 5.3 `if`

A value where one is required (including a final statement of a body with a non-`Unit` type);
then `else` is mandatory. In statement position nothing changes.

```ashe
const total = if premium {
    const discount = price / 10
    price - discount
} else {
    price
}
```

### 5.4 `switch`

```ashe
const result = switch response {
case .ok(value):
    value
case .err(error):
    log(error)
    0
}
```

- A branch is every statement up to the next `case`, `default` or `}`, as in today's `switch`
  statement. Each branch has its own scope, including its pattern bindings.
- Exhaustiveness, the position of `default:` and the absence of fallthrough do not change.
- Move state after the `switch` is the join of the branches that complete.
- `break`/`continue` target the enclosing loop.
- Literal patterns (`case 200:`) do not exist, in statements either. The example
  `case 200: "OK"` needs CORE-8.

Rejected:

```ashe
const s = switch r {
case .ok(v):
    v                           // Int
case .err(e):
    print(e)                    // Unit: branch types differ
}
```

### 5.5 Stored and computed properties (P4)

Syntax and product direction **approved**; technical design pending, not implemented.

```ashe
struct Rectangle {
    var width: Float64                  // stored, mutable
    var height: Float64
    const id: Int                       // stored, fixed after initialization

    var area: Float64 {                 // computed at run time, read-only
        width * height
    }

    var perimeter: Float64 {
        2.0 * (width + height)          // `Int` and `Float64` do not mix
    }
}
```

**Stored.**

- `var` is a mutable field, and the owner's mutability still applies: nothing changes through a
  `const` binding or an immutable parameter.
- `const` is fixed once initialized and cannot be reassigned, through any owner. For value
  types this should also cover its parts (`r.fixed.x = 1` is rejected), as in Swift; assigning
  the whole owner (`r = Rectangle(...)`) stays legal. *Both consequences are proposed.*
- Both are stored fields, so they are initialized by the memberwise initializer and take part
  in equality and formatting, as fields do today. *Proposed.*

**Computed `var`.** Approved: computed at run time, read-only without a setter, with ownership,
borrowing, mutability and implicit return rules respected. The details that follow are
*proposed* for the technical design. No storage, even though it is spelled `var`; without a setter it cannot be
assigned. Not in the memberwise initializer, equality or formatting. Evaluated on each access;
no cache or observers. The body is a value body (§5.1). The receiver is CORE-4's implicit,
immutably borrowed receiver; the result is owned, and returning a non-`Copyable` stored value
out of the receiver is rejected. No `await` or `throws` in the first slice.

**Computed `const`.** Allowed only when the whole value is known at compile time; no getter
runs. A `const` stored field is still a run-time value:

```ashe
struct Rectangle {
    var width: Float64
    var height: Float64

    const area: Float64 {               // error: depends on run-time values; use `var`
        width * height
    }
}
```

**Immutable is not compile-time.** `const image = await downloadImage(url)` and
`const result = calculate(input)` stay valid: those bindings are only immutable. The
compile-time requirement applies to computed properties declared `const`.

Which operations and functions a constant expression may use is a later design. No
compile-time interpreter is introduced here. References for that design are in the
[evidence](research/CORE_EXPRESSIONS_EVIDENCE.md#5-properties-and-constant-evaluation-p4).

**Open (need the owner):**

- **Bare `name: Type`.** Every existing struct uses it. Proposed: keep its current meaning,
  which is that of `var`. Deprecating or removing it is not decided.
- **A `const` computed property outside a type** (`const secondsPerDay: Int { ... }` at file
  level). Ashe has no file-level constants or properties today, so this is a new declaration
  kind with its own visibility, import and naming rules. Proposed: design it with constant
  evaluation, after member properties.
- Whether a `const` member is read through an instance only (proposed) or also through the
  type; static members do not exist.

Later, each separately: setters, `extension`, protocol `{ get }` satisfied by a computed
property, async or fallible properties.

## 6. `unsafe`

`unsafe { ... }` is a block (§5.1) that additionally authorizes operations whose
preconditions the compiler cannot check. Today the only one is **calling a foreign
function**. It disables no other check. Safe operations never require it.

A block has a *direct* operation if one is lexically inside it and inside no other `unsafe`
block within it. A block is necessary when it has a direct operation and no enclosing
`unsafe` block is necessary; every other `unsafe` block warns (as `rustc` does).

| Code | Warns |
| --- | --- |
| `unsafe { 10 + 20 }` | the block |
| `unsafe { unsafe { f() } }` | the outer one |
| `unsafe { f() unsafe { f() } }` | the inner one |
| `unsafe { f() }` | nothing |

`task` bodies and interpolations are lexically inside. A generic body is checked once. With
bare blocks available as statements, arguments and values (§4), a redundant `unsafe` is
removed by deleting the keyword. Where the expected type is a function type the brace would
then be a closure, so no `safe` fix is offered there.

## 7. Diagnostics (D5, D6)

### 7.1 Model

A diagnostic has: severity (`error`, `warning`; `note` and `help` are attached to one of
those), a stable code, a message, one primary location, labelled secondary locations, notes,
help, and fixes. A fix is a list of edits with an applicability: `safe` (preserves meaning,
may be applied automatically) or `suggestion` (never applied automatically). Warnings are a
compile-time result only; no runtime check exists to produce one.

Order is deterministic (file, offset, code). A generic body reports once.

### 7.2 JSON: schema version 2

Version 1 promises that a successful command writes no envelope
([`DIAGNOSTICS.md`](DIAGNOSTICS.md)), and in-repository consumers rely on it. A compatible
in-place change cannot be demonstrated for external consumers, so:

- `--diagnostics json` stays version 1, byte for byte: errors only, nothing on success.
- `--diagnostics json-v2` is new: it may write an envelope on success, with warnings.

```json
{"schemaVersion":2,"command":"check","success":true,"diagnostics":[
  {"severity":"warning","code":"semantic.unnecessary_unsafe",
   "message":"unnecessary `unsafe` block","file":"main.ashe",
   "range":{"start":20,"end":26},"location":{"line":2,"column":15},
   "related":[],"notes":["this block contains no unsafe operations"],"help":[],
   "fixes":[{"applicability":"safe","edits":[{"file":"main.ashe",
     "range":{"start":20,"end":27},"text":""}]}]}]}
```

For `check` and `build`, `success` agrees with the exit status. For `run` it reports the
compilation, since the envelope is written before the program starts; the exit status is then
the program's.

| Command | `json` (v1) | `json-v2` | `--deny-warnings` |
| --- | --- | --- | --- |
| `check`, `build` | as today | envelope on stderr when there is any diagnostic | yes |
| `run` | as today | same, written before the program starts; program output untouched | no |
| `symbols`, `context`, `references`, `types`, `test`, `fmt` | unchanged | not added | no |

Without a JSON flag, warnings of `check`, `build` and `run` go to stderr as text. In every form, only the warnings
that are reported count: those of dependencies are hidden (§7.5).

### 7.3 Strict mode (D6)

`ashe check --deny-warnings` and `ashe build --deny-warnings`: if any warning exists, exit
status is failure and `build` writes no artifact. The three outputs agree:

| `check`/`build` result | Exit | Text on stderr | `json` (v1) | `json-v2` |
| --- | --- | --- | --- | --- |
| Clean | 0 | nothing | nothing | nothing |
| Warnings | 0 | `warning[code]` | nothing | `success: true`, severity `warning` |
| Warnings, `--deny-warnings` | failure | `warning[code]`, then `error: warnings denied` | denied warnings as `error` with their codes | `success: false`, severity `warning`, top-level `"deniedWarnings": n` |
| Errors (with or without warnings) | failure | both | errors, plus denied warnings | `success: false`, both |

The v1 shape never changes; it lists denied warnings only under the new flag, so a v1
consumer never sees a failure without a diagnostic. `deniedWarnings` is absent when zero.

**Extensibility.** Every code has a default level in one registry, and one function maps code
and configuration to the effective level; `--deny-warnings` is the only configuration now.
Per-code `--allow`/`--deny` or source annotations can be added there later **[P3]**. Neither
is part of this design.

### 7.4 Catalogue

The direction of these codes is approved, `semantic.detached_line` included: descriptive,
stable once shipped and usable by tools. Exact spellings are fixed by the card that adds each
one. Existing codes keep their meaning and are not renamed.

| Code | Severity | Phase |
| --- | --- | --- |
| `parser.operator_line_break` | error | line breaks |
| `parser.anonymous_argument_outside_closure` | error | closures |
| `semantic.cannot_infer_closure_parameter` | error | closures |
| `semantic.closure_capture_unsupported` | error | closures stage 1 |
| `semantic.unit_value_binding` | error | EXPR-01a |
| `semantic.unit_value_use` | error | EXPR-01a (argument, array element, interpolation) |
| `semantic.cannot_infer_block_type` | error | EXPR-01a |
| `semantic.type_mismatch` (existing) + note "this final expression is the return value" | error | implicit return |
| `semantic.missing_return` (existing) | error | implicit return |
| `semantic.const_property_not_constant` | error | computed `const` |
| `semantic.detached_line` | warning | line breaks |
| `semantic.unnecessary_unsafe` | warning | first warnings |
| `semantic.future_replay` | warning | first warnings |
| `semantic.unused_future` | warning | first warnings |
| `semantic.unreachable_code`, `semantic.unused_variable`, `semantic.unused_import`, `semantic.unnecessary_mut`, `semantic.unused_result` | warning | later, one at a time |

Calling a foreign function outside `unsafe`, ownership and borrowing errors and type errors
exist today and gain secondary locations and help as the model lands.

Example (human form):

```text
error[semantic.type_mismatch]: expected type String, found Int
  --> main.ashe:2:5
   |
 1 | fn label(x: Int) -> String {
   |                     ------ expected because of this return type
 2 |     x * 2
   |     ^^^^^ this final expression is returned implicitly
```

A conversion is suggested only when one exists and is correct.

### 7.5 Warnings of dependencies (P7)

- Warnings of the package being checked or built are reported.
- Warnings of its dependencies are hidden by default, and `--deny-warnings` does not fail on
  a hidden one. Errors in dependencies are always reported.
- An option to audit dependency warnings is left for later; no flag is defined.
- A warning belongs to the package that holds its source location, so one found in a
  dependency's generic body is that dependency's.

v0.5 supports only local path dependencies ([packages](PACKAGES_AND_MODULES.md)), so in a
multi-package project the libraries next to the application count as dependencies and their
warnings appear when each is checked itself. *This reading is proposed; confirm it.*

## 8. `Future` (D7)

The model does not change. A `Future` is an owned value that moves by the ordinary rules and
is never an implicit shared reference. `await` is repeatable when the output and the failure
type are `Copyable`; the replay reads the stored completion and never runs the body again.
Otherwise it consumes.

| Situation | Result |
| --- | --- |
| First `await` | nothing |
| `await` on a binding already awaited on **every** path, replay allowed | warning `semantic.future_replay`, pointing at the first `await` |
| `await` on a consumed future or result | error (existing code), note: consumed by this `await` |
| Use after moving the future to another binding | error (existing ownership code) |
| Never awaited lazy `async` call | warning `semantic.unused_future` |
| Static analysis cannot prove it | nothing; no runtime check |

```ashe
const f = calculate()
const a = await f
const b = await f        // warning: replays the result of the first `await`; use `a`

for i in 0..<2 {
    print(await g)       // no warning: the first iteration is a first `await`
}
```

**A site warns only if every execution of that `await` is a replay**: the fact must hold on
all paths reaching it, loop entry included.

```ashe
const x = await h
for i in 0..<2 {
    print(await h)       // warning: every execution replays
}

for i in 0..<2 {
    print(await k)       // no warning: the site also runs as the first `await`,
}                        // although its second execution replays
```

In a generic body a replay is reported only if the constraints guarantee it is allowed for
every instantiation, and once.

Under `--deny-warnings` a replay fails the build like any warning; an intentional one binds
the result instead **[P3]**.

The fact "already awaited" belongs to the value: it moves with it (`const h = f`), and
reassigning the binding clears it. Fields and array elements are not tracked, so they never
warn. `await` inside one branch only gives no warning afterwards. `async const` children start
at declaration and are not "unused".

The consuming-`await` experiment and its costs stay recorded in the evidence (§3). It may be
re-evaluated as an optimization question after A3, with no commitment to change semantics.

## 9. Structured concurrency

Unchanged: one owner per future; each frame destroyed once; a moved child stays in its group;
pending children handled on every exit; an observed error is not raised again at the join; no
`Retain` of anything holding a future; LLVM emission reconstructs no ownership. No borrow
crosses a suspension.

## 10. Technical decisions P1–P7

| | Question | Decision or proposal | Status |
| --- | --- | --- | --- |
| P1 | Closure types without context | Infer only from the evidence of §4.3; otherwise an error. `{ a, b in a + b }` needs a context or annotations; `{ $0 * 2 }` is `Int` by the literal default | **Approved** |
| P2 | Line starting with `(` or `[` | Never a continuation; `semantic.detached_line` for likely accidents (§3.3) | **Approved** |
| P3 | Replay under `--deny-warnings` | It fails the build; no per-code suppression now, configuration stays possible | **Approved** |
| P4 | Stored and computed properties | `var`/`const` stored; `var` computed at run time; `const` computed only at compile time (§5.5) | **Approved**; technical design pending |
| P5 | Is a call's `(` "parentheses" for D2? | Yes, operators may break inside | **Approved** |
| P6 | `throws` and `async` closures | Postponed, not discarded (§4.7). A `{ await ... }` trailing closure waits for them | **Approved** |
| P7 | Warnings from dependencies | Hidden by default; errors always shown (§7.5) | **Approved** |

All approvals are the owner's, of 2027-01-01, which also settles: JSON v1 stays and the new
contract is `--diagnostics json-v2`; an `fn` literal without `->` infers its return type while a
named `fn` without it stays `Unit` (§4.3, §5.2); the direction of the codes (§7.4).

Open, to be confirmed with the card that needs each one: the `detached_line` conditions (§3.3);
the three property questions and the two `const` field consequences (§5.5); what counts as a
dependency (§7.5).
