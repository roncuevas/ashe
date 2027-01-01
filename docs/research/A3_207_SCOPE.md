# #207: scope and validation requirements

The semantics are approved in #207. The owner approved the whole scope
below, **steps 1 and 2**. They are delivered separately: step 2 starts only after step 1
is merged and verified.

**Step 1 is integrated** (#239), with the block rule of "Semantic change" below. One existing
test pinned the earlier refusal of `await unsafe { f }` as undecided; it now pins the move.
An element used as a discarded statement (`(ready(), 1).0` alone) is still refused, by
decision. **Step 2 is implemented**: the backend takes the element out of the temporary at
the two places that used to retain it, and a module that takes an array element gets one
extra helper, `ashe_array_take`. The owner limited this unit to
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

The owner also accepted including index access on temporary arrays and member access on
temporary tuples that hold a future. That part does not depend on `unsafe`.

## Temporaries and persistent aggregates

A **temporary** aggregate is owned by the expression that produced it (a literal, a call
result, or a block value that moved out). A **persistent** aggregate is named by a
binding or parameter that outlives the access.

| Case | Selected element | Other elements | Aggregate |
| --- | --- | --- | --- |
| Use in place on a temporary (`await t.0`, borrowed argument) | borrowed by the use | destroyed with the aggregate, after the use | destroyed once |
| Transfer out of a temporary (`const g = t.0`, return, `own` argument, block value) | moves to the receiver, which destroys it | destroyed at the transfer | released once, without destroying the selected element |
| Use in place on a persistent aggregate (`await a[0]`, `peek(a[0])`) | borrowed | untouched | stays valid, unchanged from today |
| Move out of a persistent aggregate (`const g = a[0]`, `unsafe { a[0] }`) | refused: partial move | untouched | stays valid |

No general partial move is enabled: only a temporary, which nothing can observe after the
access, may give up an element.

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

Index evaluation, probed on the runtime branch (same compiler sources):

| Form | Today |
| --- | --- |
| Named array: `await a[try await bad()]`, `await a[await ready() - 7]` | runs |
| Literal whose later element fails: bound then indexed, or `.count` | runs |
| Temporary: `await [ready()][try await bad()]`, `await [ready()][await one()]`, `await [ready(), fut(try await bad())][0]`, `await [ready()][3]` | backend refusal |
| Block value taken from a temporary: `await unsafe { [ready()][0] }`, `const g = unsafe { [ready()][0] }` | backend refusal |

"Runs" means the output was right; destruction was not measured. The last row is a
transfer out of a temporary, so under the approved rule it needs step 2.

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

**Step 1, use in place.** Only when the element holds a future **and** the projection is
the operand of `await` or a borrowed argument: the consumer opens the temporary cleanup
scope, keeps the aggregate as a pending temporary, reads the element without retaining
it, and drops the aggregate after the use. Pending temporaries already become frame
owners across a suspension (`hold_temporaries_across_suspension`). No new IR node,
runtime function or ABI is expected; if one proves necessary, stop and report.

**Await on a temporary element.** `await` is repeatable when the future's result is
`Copyable`: step 1 reads the handle in place. When the result is not `Copyable`, `await`
consumes the handle, so it is a transfer out of the temporary and belongs to step 2. Step 1
must not implement it with a copied or artificially borrowed handle.

**Step 2, transfer out of a temporary.** Approved. It covers binding (`const`, `var`),
`return`, `own` arguments, block-expression results and an `await` that consumes the
handle, over temporary tuples, temporary arrays and the nested aggregates supported today.
For a tuple, take the selected member and drop
the others, which are known statically. For an array, drop every element except the
selected one and release the buffer; the skipped index is a runtime value, so this needs
new drop code in the backend. An array holding futures cannot be retained, so its buffer
has one owner and may be dismantled. The remaining elements are destroyed exactly once,
in the destruction order in force today; no new ordering rule is introduced. The localized
array drop code this needs is accepted. It adds no retain of non-`Copyable` values and no
reference counting.

### Invariants

1. No `Retain` and no second handle: a borrowed projection does not outlive its aggregate; a transferred element has exactly one new owner.
2. The aggregate is destroyed exactly once on every exit: normal, `try` failure, `return`/`break`/`continue` of the enclosing construct, cancellation of the suspended frame, taskgroup failure.
3. The aggregate outlives the suspension on its element; destroying it also destroys the other elements.
4. No partial move from a persistent aggregate: its element or member cannot be bound, returned, stored or passed as `own`.
5. The aggregate and the index are each evaluated once, in the order in force today:
   aggregate, index, bounds check, use. Nothing is extracted before the bounds check.
6. **Failed index evaluation.** If evaluating the index fails with `try`, or returns out of the enclosing construct, the already evaluated aggregate is destroyed exactly once and nothing is transferred. An out-of-range index traps as today; a trap ends the process and runs no cleanup.
7. **Cancellation during evaluation.** While suspended evaluating an element of a literal, the elements already built are destroyed; while suspended evaluating the index, the whole aggregate is. Nothing is transferred before the bounds check passes.
8. Non-future projections generate the same IR as today.

### Not probed, to settle during implementation

- A result that itself holds a future, reachable only through a generic `async` function instantiated with a future, awaited from a temporary element.
- Cancellation while suspended in an index or element expression: to be built into the validation matrix.

### Out of scope

Iterating an array of futures; struct members (a `Future` type cannot be written in a
field, and generic structs are analyzed but not lowered); generic `T`.

## Validation requirements

1. Matrix: {array, tuple} × {literal, call result, declared in block, moved from a binding} × {`await`, borrowed argument, `.count` or scalar member; step 2 adds bind, return, `own` argument, block result and consuming `await`} × {normal, `try` failure in the aggregate or the index, cancellation while suspended in either, taskgroup failure}, with exact output.
2. Use after the move, including a second loop iteration: source diagnostic.
3. Controls from "runs today" above, unchanged, plus nested `unsafe` blocks and `parameter`/`borrow` bindings.
4. Balance of allocations and coroutine frames, not only output; each destroy exactly once.
5. Shadowed names and renaming invariance (#213).
6. Debug and Release, ASan/UBSan, TSan for the cancellation rows; the IR comparison of [`experiments/a3_ir_audit/`](experiments/a3_ir_audit/README.md) with a control that differs and no difference elsewhere.
7. Document the rule and its limit in `docs/INTEROPERABILITY.md` and `docs/CONCURRENCY.md`.
