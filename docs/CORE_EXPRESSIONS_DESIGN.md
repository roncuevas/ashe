# Expressions, `unsafe`, computed properties and `Future` ownership

Status: **proposal**, issue #241. Nothing here is implemented or approved, and it does not
change the roadmap. Evidence (current behaviour, ten-language comparison, measurements) is in
[`research/CORE_EXPRESSIONS_EVIDENCE.md`](research/CORE_EXPRESSIONS_EVIDENCE.md).

## 1. Summary

| Unit | Recommendation | Priority | Depends on |
| --- | --- | --- | --- |
| CORE-EXPR-01 | `{ ... }` is a value in four positions; `unsafe` becomes the same node plus an authorization flag | P1 | none |
| CORE-UNSAFE-01 | Warn on an `unsafe` block that authorizes nothing | P1 | CORE-EXPR-01 |
| CORE-EXPR-02 | `if` and `switch` produce values (`switch` is the existing CORE-7) | P2 | CORE-EXPR-01; CORE-8 for literal `case` |
| CORE-PROPERTY-01 | `var name: T { ... }`, lowered to a borrowed-receiver function | P2 | CORE-4 receiver model |
| CORE-FUTURE-01 | Consuming `await` is the right target, **not yet** | P0 research (done) | none |
| CORE-FUTURE-02 | Do not start until the gates of §6.4 are met | pending | A3, owner approval |

Two findings change the order suggested in the request:

1. **CORE-EXPR-01 must precede CORE-UNSAFE-01.** `unsafe { ... }` is today the only block
   expression, and programs and tests use it as one. A warning without a replacement would
   flag correct code with no fix available.
2. **A consuming `await` does not simplify A3 today.** On the current backend it doubles
   owner-flag checks and IR size (§6.3). It needs A3 first, not the other way round.

## 2. CORE-EXPR-01: block expressions

### 2.1 Syntax and positions

`{ statements... tail? }` is an expression in these positions only:

- the initializer of `const` or `var`;
- the right side of an assignment;
- the operand of `return`;
- the tail of another value block or value branch.

Not as an argument, operand, condition, `for` collection or `switch` subject. This keeps `{`
unambiguous in every header (`if c {`, `switch v {`, `for x in xs {`), leaves no statement or
argument temporaries pending around a block that exits early, and can be widened later without
breaking programs. A bare block in statement position stays a syntax error, so a future
trailing closure after `f(x)` on the previous line stays free. `unsafe { ... }` keeps being
allowed wherever it is today.

**Closures.** The closure syntax (decision 8, proposal only) is
`{ (value: Int) -> Int in ... }`. The rule that separates the two: **a closure literal always
has an `in` header; a brace without one is a block.** No block statement can start with
`name in` or `(...) in`, so bounded lookahead decides. Consequence: a zero-parameter closure
cannot be written `{ 42 }`, and the `{ $0 * 3 }` example in `SYNTAX.md` conflicts with this
rule and with decision 8 (no `$0`).

### 2.2 Semantics

- Own lexical scope; statements run in order, once; no closure, frame or heap allocation.
- The value is the tail: the last statement when it is an expression. Otherwise the type is
  `Unit`.
- Locals that do not leave are destroyed once, in reverse order, after the tail is evaluated.
- Ownership of the tail, for every type (not a `Future` exception):

| Tail | Effect |
| --- | --- |
| A value declared inside the block | moves out |
| A non-`Copyable` place declared outside | moved; a later use is a diagnostic (#207, in `main` for values holding a future) |
| A `Copyable` place declared outside | copied, as today |
| A partial place of a persistent aggregate, non-`Copyable` | rejected (no partial moves) |
| A child task handle | rejected: it cannot leave its block (A3-FIX-05) |

- `return`, `break`, `continue`, `throw` and a failing `try` act on the **enclosing function,
  loop or `catch`**, never on the block. This differs from Swift closures and must be
  documented. A block that cannot fall through contributes no type; the checker needs an
  internal "does not continue" result (no surface `Never` type). A block that never falls
  through, with no type from context, is a diagnostic.
- `await` is allowed exactly where it is allowed around the block. The block creates no async
  context. `async const` directly inside a value block stays rejected.
- `try` stays on each throwing call; the block introduces no error scope.
- Binding a `Unit` value is a diagnostic. `Unit` is still the block's type, but a `Unit`
  binding is not lowerable today.

### 2.3 Newlines

The grammar has no newline sensitivity, so these merge:

```ashe
const x = {
    const c = a
    -b          // parsed as `const c = a - b`; the block has no tail
}
```

The same happens with a line starting with `(` or `[`. In a value block the usual outcome is a
type error (`Unit` where a value is required), not a silent change. Recommendation: keep the
grammar and add a note to that diagnostic when the last statement spans such a line break.
Making newlines significant is a public grammar change and is listed as decision D2.

### 2.4 Implementation

One node instead of two: `ExpressionKind::Block { body, authorizes_unsafe }` in the AST
replaces `UnsafeBlock`. The IR node loses the word `Unsafe`, which the backend does not need.
Analyzer, move analysis, lowering and emission reuse the existing `unsafe` paths, so ownership
and cleanup rules cannot diverge. Also touched: `ashe-fmt`, the AST visitor, query traversal,
parser fuzzing.

Fix in the same unit, because every value block shares them (reproduced, see evidence §1):

- a block that always exits (`const r = unsafe { return 7 }`) emits invalid LLVM IR;
- binding a block without a tail does the same, or reports a backend `UnsupportedType(Unit)`
  when the binding is used.

### 2.5 Examples

Valid:

```ashe
const total = {
    const a = 10
    const b = 20
    a + b
}

const resource = {
    const value = createResource()
    value                       // moves out
}

fn pick(flag: Bool) -> Int {
    const r: Int = {
        if flag { return 1 }    // returns from `pick`
        2
    }
    return r
}
```

Rejected:

```ashe
const a = { const x = 1 }          // binds Unit
const b = { return 1 }             // never produces a value, no type from context
const f = calculate()
const g = { f }
print(await f)                     // `f` was moved into the block
print({ 1 })                       // not one of the four positions
```

## 3. CORE-UNSAFE-01: contract and diagnostics

### 3.1 Contract

`unsafe` authorizes operations whose preconditions the compiler cannot check. Today the only
such operation is **calling a foreign function**. Pointers, uninitialized memory and other
low-level operations are not approved by this document.

It disables nothing: types, ownership, borrowing, use-after-move, initialization,
destruction, cleanup, overflow traps and concurrency rules are the same inside and outside.
With the shared node of §2.4 this holds by construction: the flag is read in one place, the
foreign-call check.

### 3.2 Which block warns

A block has a *direct* operation if an unsafe operation is lexically inside it and inside no
other `unsafe` block within it. A block is necessary when it has a direct operation and no
enclosing `unsafe` block is necessary. Every other block warns. This is what `rustc` does:

| Code | Warns |
| --- | --- |
| `unsafe { 10 + 20 }` | the block |
| `unsafe { unsafe { f() } }` | the outer one (no direct operation) |
| `unsafe { f() unsafe { f() } }` | the inner one (nested in a necessary block) |
| `unsafe { f() }` | nothing |

`task` bodies and interpolations inside the block count: authorization is lexical. A generic
body is checked once, on the template, so monomorphization does not repeat the warning.

| Situation | Result |
| --- | --- |
| Unsafe operation outside `unsafe` | error (exists today) |
| Block with no unsafe operation | warning `semantic.unnecessary_unsafe` |
| Redundant nested block | warning, with a note pointing at the enclosing one |
| Ownership violation inside `unsafe` | error (exists today) |
| Delimited foreign call | allowed |

```text
warning: unnecessary unsafe block
note: this block contains no unsafe operations
```

### 3.3 Warnings do not exist yet

The compiler has no warning channel: analysis returns success or errors, and the JSON envelope
writes `"severity":"error"` and derives `success` from an empty list. The unit must:

- carry warnings on the successful analysis result;
- print them to stderr with exit status 0;
- emit `"severity":"warning"` in JSON, with `success` true when only warnings exist (D5:
  whether this keeps `schemaVersion` 1);
- keep benchmark fixtures free of them, because the harness requires empty stderr.

There is no strict mode to hook into. `--deny-warnings` is a separate decision (D6).

Tests: each row above; one warning per generic template; warning plus a type error in the same
file; `package` builds report the warning with the right file; LSP/MCP consumers of the JSON
envelope treat a warnings-only result as success.

## 4. CORE-EXPR-02: `if` and `switch` expressions

Allowed in the four positions of §2.1. `if` and `switch` in statement position do not change,
and neither do existing programs: they are expressions only where a value is required.

- `if` needs `else` (`else if` and `if const` included).
- `switch` must be exhaustive, as today; there is no fallthrough.
- Each branch is a value block of §2.2: statements, then a tail. This **changes decision 10**
  ("one expression per branch"), and needs approval (D3). The alternative is to keep it for
  `switch` and allow statements only in `if`, which leaves two rules for one concept.
- With an expected type (annotation, assignment target, return type) every branch is checked
  against it, using the contextual typing that exists (`nil`, literals, lifting to `T?`).
  Without one, all branches that continue must have the same type. No new implicit
  conversions.
- Branches that `return`, `throw`, `break` or `continue` contribute no type.
- Only the selected branch runs. Move state after the expression is the join of the branches
  that continue, as for statements today.
- `break` and `continue` inside a `switch` branch target the enclosing loop.

Literal patterns (`case 200:`) **do not exist**, in statements either: `switch` works on enums
only. The integer example of the request needs CORE-8. CORE-EXPR-02 covers `switch` over
enums.

The IR needs value-producing `If` and `Switch` nodes carrying each branch's value and cleanup,
as the block node does. Desugaring to an uninitialized binding is rejected: the IR has no
uninitialized state, and adding one is A3/A4 work.

```ashe
const message = if age >= 18 { "Adult" } else { "Minor" }

const total = if premium {
    const discount = price / 10
    price - discount
} else {
    price
}

const text = switch outcome {
case .accepted(name):
    name
case .rejected(code):
    return code
}
```

Rejected: `if c { 1 }` (no `else`), branches of type `Int` and `String`, a non-exhaustive
`switch`, a use after one branch moved the value, `print(if c { 1 } else { 2 })`.

## 5. CORE-PROPERTY-01: computed properties

```ashe
struct Rectangle {
    width: Float64
    height: Float64

    var area: Float64 { width * height }
}

print(rectangle.area)
```

Stored fields keep `name: Type`. Computed properties use `var`, which is a syntax error in a
struct body today, so nothing existing changes, and it matches the protocol requirement
spelling `var name: T { get }`.

Contract of the first slice (read-only):

- No storage: not part of the memberwise initializer, equality or formatting.
- Evaluated on every access; no cache, no observers.
- Lowered to an ordinary function `Rectangle.area` with an immutably borrowed receiver,
  called statically and monomorphized. No new IR node and no dynamic dispatch; inlining is
  left to LLVM.
- The receiver is CORE-4's implicit receiver. The property must not introduce a second one,
  so it lands after it, or delivers that part of it.
- The body is a value block (§2.2). Ordinary functions with a declared return type require
  `return` today; this does not change them (D4).
- The result is owned. A `Copyable` field is copied; returning a non-`Copyable` stored value
  out of the borrowed receiver is rejected.
- No `await`, no `throws`; a body may catch its own errors.
- Member visibility follows the rule in force; no new modifier.
- A name shared with a field, method or other property is a diagnostic.

Rejected: `rectangle.area = 1` (no setter), `var x: Int { try fail() }`, a getter that moves a
field out of the receiver.

Later, each its own decision: setters (`mutating`, needs a `var` root; `+=` is get, modify,
set); `extension` (CORE-0 "later"); protocol `{ get }` requirements satisfied by a computed
property (semantics exists, lowering must call instead of reading a field); async or fallible
properties. Properties on generic instances wait for CORE-3c lowering.

## 6. CORE-FUTURE-01: the `await` contract

### 6.1 Today

One owner. `await` is repeatable when the output and the failure type are `Copyable`;
otherwise it consumes. The decision is one predicate, `is_repeatable_future_type`.

### 6.2 Alternatives

| | A: keep | B: `await` always consumes | C: explicit consuming spelling |
| --- | --- | --- | --- |
| One rule for every `T` | no | yes | no |
| Generic `Future<T>` independent of constraints | no | yes | no |
| `unsafe { f }` / `f` asymmetry of #207 under `await` | stays | gone | stays |
| Frame released at `await` | only when non-`Copyable` | always | on request |
| `await a[0]`, `await t.0` on a binding | runs | **rejected** (partial move) | runs |
| New syntax | none | none | yes |
| Breaks programs | no | yes | no |

C is discarded: it adds syntax to keep two behaviours. B is what Rust and Blood do; A is
close to Swift `async let` and Zig, which let one owner observe the result again.

### 6.3 Cost of B, measured

The predicate was patched to consume always, and nothing else changed (evidence §3):

| n sequential `await`, `Int` | 1 | 10 | 50 | 200 |
| --- | --- | --- | --- | --- |
| IR bytes, A → B | +4 % | +34 % | +77 % | +94 % |
| Owner-flag loads | 10 → 13 | 100 → 175 | 1480 → 2855 | 20905 → 41405 |
| Frame bytes, `-O0` | 104 → 112 | 616 → 704 | 2896 → 3344 | 11448 → 13248 |
| Build p50 at n=200 | | | | 2.5× to 3.6× (two runs) |

The move makes each binding's ownership dynamic, and every later exit checks it again. A
compiler that knew the binding is moved on all paths would need no check and no drop, which
should make B cheaper than A. **That is an inference**: it needs the state tracking of the A3
cleanup graph and was not measured.

The workspace suite under the same patch has 39 failures out of 1540 run: 21 from `await` on an
array or tuple element, 12 from a use after the move, 4 from IR-shape or allocation assertions
and 2 from unit tests that pin the current rule.

Removing the repeatable path deletes one predicate and one side table in semantics. The join's
ownership check (A3-FIX-07) stays, because consumption is still per path.

### 6.4 Recommendation and gates

Adopt B as the target contract. Keep A until all of these hold:

1. With B, IR bytes, frame size and build p50 are no worse than with A on the chains of §6.3.
2. Aggregates holding futures remain usable. Step 1 of #207 (in `main`) reads an element of a
   temporary in place, which B would refuse until step 2 (in progress) extracts it. Step 2
   covers temporaries only; a named
   array needs a consuming operation (`removeLast`, consuming `for`, or similar). Without one,
   `Array<Future<T>>` can be built but never drained.
3. The owner approves the breaking change, with a diagnostic that names the first `await`
   and suggests binding the result.

Under B:

```ashe
const f = calculate()
const result = await f
print(result)
print(result)            // the result follows its ordinary ownership rules

const again = await f    // error: `f` was consumed by `await`
```

```ashe
const f = calculate()
for i in 0..<2 {
    print(await f)       // error on the second iteration
}
```

Borrowing does not change: observing a value borrows it, `await` transfers, and no borrow
crosses a suspension. Polling mutates the frame through the owner and is not a source-level
borrow. `SharedFuture` (name, API, layout, synchronization) stays unapproved and undesigned.

### 6.5 Structured concurrency invariants

Unchanged by either alternative, and to be asserted by the A4 verifier: one owner per future;
each frame destroyed exactly once; a moved child stays in its group; a consuming `await` moves
the drop obligation to the awaiting context while the join obligation is discharged; pending
children are handled on every exit; an observed error is not raised again at the join; no
`Retain` of anything holding a future; LLVM emission reconstructs no ownership.

## 7. Relation to other work

| Work | Interaction |
| --- | --- |
| #207 | Step 1 (#239) is in `main` and fits A. Under B its in-place `await` of an element goes; borrowed argument and `.count` stay. Step 2 is in progress and is needed by either alternative. |
| #238 (CORE-3c-3.3) | Independent; properties on generic instances wait for CORE-3c. |
| A3 | Gate 1 of §6.4. Value blocks and branches add exit paths to its matrix. |
| A4 | Verifier rules: §6.5; one value-producing node family. |
| A5 | Owns the conformance matrix of §8. |
| A7 | Value branches add no error typing rule; `throw` diverges. |
| A8 | The tail-ownership table of §2.2 is stated for non-`Copyable` types, not futures. |
| A11 | IO resources returned from blocks follow the same table. |
| A13 | Every unit must report IR size and build time on growing fixtures. |

## 8. Test matrix

Forms: {block, `unsafe` block, `if`, `switch`} × positions {initializer, assignment,
`return`, nested tail}.

| Axis | Cases |
| --- | --- |
| Value | `Int`, `String`, `Array<String>`, struct, enum with owned payload, `Future`, `Unit` (rejected) |
| Ownership | declared inside, moved from outside, copied, partial place (rejected), child handle (rejected), use after move, move in one branch only, second loop iteration |
| Exit | fall through, `return`, `break`, `continue`, `throw`, failing `try`, trap |
| Async | `await` before and inside the tail, cancellation while suspended, failing sibling, `taskgroup` inside the block |
| Generics | tail of type `T`, `T: Copyable`, instantiation with a future |
| Cleanup | release trace: each value destroyed once, reverse order, no live allocation at exit |

Proof per unit: parser and semantics tests with source locations; run tests in Debug and
Release; ASan/UBSan, TSan for cancellation rows; unchanged IR for programs that do not use the
new forms (`research/experiments/a3_ir_audit`); IR bytes, frame size and build p50 on fixtures
with 1, 10, 50 and 200 blocks or branches; macOS ARM64 and Linux CI.

## 9. Implementation cards

| Card | Work | Done when |
| --- | --- | --- |
| EXPR-01a | Fix the two backend failures of §2.4 for `unsafe` blocks | diagnostics at source, or correct programs; no invalid IR |
| EXPR-01b | Behaviour-preserving rename to one block node | IR identical for the corpus |
| EXPR-01c | Parse and check bare blocks in the four positions | §2.5 passes; §8 block rows |
| UNSAFE-01a | Warning channel in analysis, CLI text and JSON | existing diagnostics unchanged |
| UNSAFE-01b | `semantic.unnecessary_unsafe`; rewrite the tests that use `unsafe` as a block | §3.2 table; suite has no warnings |
| EXPR-02a | `if` expression | §4, §8 `if` rows |
| EXPR-02b | `switch` expression over enums (CORE-7) | §4, §8 `switch` rows |
| PROPERTY-01a | Read-only properties, after CORE-4's receiver | §5 |
| FUTURE-02 | Not a card yet | gates of §6.4 |

Each card is one PR. EXPR-01a is a defect fix and can start without approving anything else.

## 10. Decisions for the owner

| | Decision | Recommendation |
| --- | --- | --- |
| D1 | Bare block syntax and the `in` rule for closures | approve |
| D2 | Newline significance | keep the grammar, add the note |
| D3 | Statements in `switch` expression branches (changes decision 10) | allow |
| D4 | Tail value in ordinary functions with a declared return type | not now |
| D5 | `"severity":"warning"` within `schemaVersion` 1 | yes, additive |
| D6 | `--deny-warnings` | later, separately |
| D7 | Consuming `await` | target, behind the gates of §6.4 |
