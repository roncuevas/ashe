# #207: scope and validation requirements

Not implemented. This prepares the unit; the semantics are already approved in #207.

## Approved rule

A block expression that produces a non-`Copyable` value by ownership transfers it.
The surrounding context operates on the result. `unsafe` changes no ownership rule.

| Form | Approved meaning |
| --- | --- |
| `await f` | unchanged; repeatable when the result is `Copyable` |
| `await (f)` | same as `await f` |
| `await unsafe { f }` | moves `f` |
| `unsafe { a }.count` | moves `a` if it is not `Copyable` |
| `peek(unsafe { f })` | moves `f`, lends the temporary |
| `taskgroup` child handles | restrictions unchanged |

## Behaviour on `main` (`1bb1b02` sources, macOS ARM64)

| Program | Today |
| --- | --- |
| `await (f)` twice | runs |
| `await unsafe { f }`, then or without `await f` | semantics accepts; backend refuses (`a Future handle has one owner and cannot be retained`) |
| `unsafe { a }.count`, `a = [ready()]` | same refusal |
| `await unsafe { a }[0]` | same refusal |
| `peek(unsafe { f })` with a `borrow` parameter | same refusal |
| `await unsafe { const g = ready()\n g }` | runs |
| `unsafe { const a = [ready()]\n a }.count` | runs |
| `peek(unsafe { const g = ready()\n g })` | runs |
| `await unsafe { const a = [ready()]\n a }[0]` | **refused by the backend**, same message |

A `Future` type cannot be written in a struct field, and generic structs are not
supported, so member access to a stored future has no program to test beyond
`.count`.

## Change surface

- `ashe-semantics/src/move_analysis/unsafe_block.rs`: a value moves out only when the
  use takes ownership or the block declares it. Under the rule, a value holding a
  future moves out in every use, including reads.
- The rows that declare the value inside the block show that the temporary's path
  exists for `await`, `.count` and a borrowed argument. It does **not** exist for
  indexing a temporary array, so the unit is not semantics-only. Whether the fix is
  in IR lowering or LLVM emission has not been investigated.

## Open question for the owner

"Non-`Copyable`" in the move analysis means today "holds a future". An unconstrained
generic `T` is not treated as move-only: `const y = v` followed by `const z = v`
compiles, and so does `peek(unsafe { v })` followed by `peek(v)`.

Recommendation: implement the rule with the existing predicate, and leave generic `T`
as it is. Applying it to unconstrained `T` would reject programs that compile today
and would not be a rule about `unsafe`. The analysis in #207 said no compiling
program would change; that holds only with this reading. A generic instantiated
with a future has not been probed.

## Validation requirements

1. Each form of the table: accepted, runs, exact output.
2. Use of the binding after the move, including the second iteration of a loop: source diagnostic (`use after move`), not a backend error.
3. Controls that stay as today: `await f` twice, `await (f)` twice, `Copyable` values read through a block, nested `unsafe` blocks, `parameter` and `borrow` bindings (a borrowed value cannot move out).
4. Child handles: `await unsafe { c }` stays rejected; `await c` stays repeatable.
5. The temporary is destroyed exactly once on the normal exit, on `try` failure, on `return`/`break`/`continue` from the enclosing construct, on cancellation of the suspended frame, and on taskgroup failure. Balance of allocations and frames checked, not only output.
6. Shadowed names and the renaming invariance of #213.
7. Debug and Release, ASan/UBSan, the IR comparison of [`experiments/a3_ir_audit/`](experiments/a3_ir_audit/README.md) with a control that differs.
8. Document the rule in `docs/INTEROPERABILITY.md` and `docs/CONCURRENCY.md`.
