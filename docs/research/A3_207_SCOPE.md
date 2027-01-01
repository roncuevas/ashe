# #207: scope and validation requirements

Not implemented. The semantics are approved in #207. The owner limited this unit to
values that hold a future in the concrete types supported today: `Future`, and
`Optional`, `Array` or tuple containing one.

**This limit is incremental, not the definitive semantics of the language.** The
direction remains to decide transfers from general ownership properties of a type;
that generalization is recorded for A4. Unconstrained generic `T` keeps its current
behaviour.

## Approved rule

A block expression that produces a non-`Copyable` value by ownership transfers it, and
the surrounding context operates on the result. `unsafe` changes no ownership rule.
`await f` stays repeatable, `f` and `(f)` are equivalent, `await unsafe { f }` moves
`f`, `unsafe { a }.count` moves `a`, `peek(unsafe { f })` moves `f` and lends the
temporary. `taskgroup` child handles keep their restrictions.

## Behaviour on `main` (`2ca2783`, macOS ARM64)

Runs today and must keep running:

- `await (f)` twice; `await a[0]` twice; `await t.0` twice; `peek(a[0])`; `try await a[0]`.
- `[ready()].count`; `(ready(), 1).1`.
- A value declared inside the block: `await unsafe { const g = ready()\n g }`, and its `.count` and borrowed-argument forms.

Refused by the backend today (`a Future handle has one owner and cannot be retained`):

| Group | Forms probed |
| --- | --- |
| Reading an outer binding through `unsafe` | `await unsafe { f }`, `await unsafe { (f) }`, `unsafe { a }.count`, `unsafe { a }[0]`, `unsafe { t }.0`, `unsafe { t }.1`, interpolation of `unsafe { a }.count` |
| Element or member of an outer binding inside the block | `await unsafe { a[0] }`, `await unsafe { t.0 }` |
| Index or member of a temporary, **without** `unsafe` | `await [ready()][0]`, `await (ready(), 1).0`, `peek([ready()][0])`, `peek((ready(), 1).0)`, `const g = [ready()][0]`, `const g = (ready(), 1).0` |
| A declared value indexed outside its block | `await unsafe { const a = [ready()]\n a }[0]` |

No probed form that compiles today would stop compiling. Refused at the source today and
unchanged: `const g = a[0]`, `for f in a`.

## Semantic change

`ashe-semantics/src/move_analysis/unsafe_block.rs`: the block's value moves out when
the use takes ownership, the block declares it, **or it holds a future**. Consequences:

| Block value | Result |
| --- | --- |
| A name (`f`, `(f)`, `a`, `t`) | moved; a later use is a source diagnostic |
| An element or member (`a[0]`, `t.0`) | partial move, refused at the source (today: backend) |
| A child handle | refused as an escaping handle, as today |

No change for generics, for values without a future, or for direct uses without a block.

## Backend changes

`.count`, `await` and borrowed arguments of a moved temporary already work, as the
declared-value forms show. Two emission sites need a change, both in
`ashe-codegen-llvm`:

1. `subscript()` (`function_array_access.rs`): for a temporary array it retains the element and drops the array inside the expression.
2. Tuple member access (`function_expressions.rs`): same pattern.

Proposed change, only when the element holds a future **and** the projection is the
operand of `await` or a borrowed argument: the consumer opens the temporary cleanup
scope, keeps the aggregate as a pending temporary, reads the element without retaining
it, and drops the aggregate after the use. Pending temporaries already become frame
owners across a suspension (`hold_temporaries_across_suspension`). No new IR node,
runtime function or ABI is expected; if one proves necessary, stop and report.

### Invariants

1. No `Retain` and no second handle: the projection is borrowed and does not outlive its aggregate.
2. The aggregate is destroyed exactly once on every exit: normal, `try` failure, `return`/`break`/`continue` of the enclosing construct, cancellation of the suspended frame, taskgroup failure.
3. The aggregate outlives the suspension on its element; destroying it also destroys the other elements.
4. No partial move: the element or member cannot be bound, returned, stored or passed as `own`. Those forms stay refused.
5. Evaluation order is unchanged: aggregate, index, bounds check, use.
6. An out-of-range index traps as today.
7. Non-future projections generate the same IR as today.

### Not probed, to settle during implementation

- A result that itself holds a future, reachable only through a generic `async` function instantiated with a future, awaited from a temporary element.
- Whether the refused partial moves from a temporary (`const g = [ready()][0]`) should get the existing source diagnostic for partial moves. Proposed: yes, if it needs no new diagnostic kind.

### Out of scope

Iterating an array of futures; struct members (a `Future` type cannot be written in a
field, and generic structs are analyzed but not lowered); generic `T`.

## Validation requirements

1. Matrix: {array, tuple} × {literal, declared in block, moved from a binding} × {`await`, borrowed argument, `.count` or scalar member} × {normal, `try` failure, cancellation while suspended, taskgroup failure}, with exact output.
2. Use after the move, including a second loop iteration: source diagnostic.
3. Controls from "runs today" above, unchanged, plus nested `unsafe` blocks and `parameter`/`borrow` bindings.
4. Balance of allocations and coroutine frames, not only output; each destroy exactly once.
5. Shadowed names and renaming invariance (#213).
6. Debug and Release, ASan/UBSan, TSan for the cancellation rows; the IR comparison of [`experiments/a3_ir_audit/`](experiments/a3_ir_audit/README.md) with a control that differs and no difference elsewhere.
7. Document the rule and its limit in `docs/INTEROPERABILITY.md` and `docs/CONCURRENCY.md`.
