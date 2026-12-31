# A3-FIX-08: ownership of an `unsafe` block's value (#191)

## The defect

```ashe
const f = ready()
const g = unsafe { f }
return await g
```

Semantics accepted this, left `f` usable, and code generation stopped with
`OwnershipInvariant("a Future handle has one owner and cannot be retained")`.
The same happened with arrays and tuples holding futures, nested blocks, a value
the block itself declared, and the block used as an `own` argument, an `append`
argument, an assigned value or a `return` value. Reproduced on `main` at
`d00080e`.

## Root cause

The move analysis walked the block's statements and then treated its final value
as one more expression statement: a read. Whatever used the block was never seen
to move the binding behind it, so lowering produced a block that owns its result
around a borrowed value, and asked for a retain.

| Stage | Affected |
| --- | --- |
| Move analysis | **Yes, the defect.** No transfer through the block's value. |
| Copyability of types | No. Values holding a future were already marked. |
| IR lowering | No. It turns a transfer it is told about into `Move`. |
| Temporaries and drops | No. They follow the `Move` and its drop flag. |
| Errors and suspension | No separate defect; covered by tests. |

## Did the backend guard contain it?

Yes. Every retain that code generation emits goes through
`retain_owned_value_at`, which refuses any type holding a future: `Future`, and
optionals, arrays and tuples of them. A block can only make a second owner
through that retain. All probed forms were refused, so no second owner reached a
binary. The defect rejected valid programs; it did not corrupt memory. The guard
is unchanged.

## Rule applied

An `unsafe` block owns nothing past its end, and `unsafe` does not make an
exclusive value copyable (`MEMORY_MODEL.md`: moving does not copy, and the
previous owner may not use a moved value). So, for a value holding a future:

- a use that takes ownership takes it through the block: initialization,
  assignment, `own` argument, `append`, array or tuple element, `return`, and an
  `await` that consumes;
- a value declared inside the block leaves it by moving, whatever uses it;
- a child's handle does not leave through a block value. The join reaches a
  child only through a binding of the group block (A3-FIX-05), so this is
  rejected with `cannot move it out of its block`. Without that rule the join
  of #203 would treat the child as consumed and not wait for it.

Every program affected was rejected before, by one stage or the other.

## Uses that only read: decided, not implemented

`await unsafe { f }` where `f` is a repeatable future, and reading an array of
futures through a block (`unsafe { a }.count`), are left as they were: the
backend refuses them. The owner has since decided that a block is a value
(Rust, below): one that produces a value that is not `Copyable` transfers it, so
`await unsafe { f }` moves `f` while `await (f)` does not. The decision is
recorded in #207 and is not part of this change.
`a_reading_use_of_a_block_is_still_refused` pins the current behaviour.

## Interaction with shadowing scopes (#208)

A block analyzes its statements on a copy of the state and copies availability
back by name. That is only right if, when the block ends, each name means the
surrounding binding again. A scope that binds the name again restores it through
`with_binding`, both in the current state and in the states recorded for
`break`, `continue` and errors. Without that, a shadow after
`unsafe { f }`, inside another block, gave the moved `f` back.

A move by a block inside a shadowing scope still reaches the surrounding binding
on every way out, and moving a shadow leaves that binding alone.

## Other limits

- Only values holding a future move. A `Copyable` value still comes out of a
  block as a copy, so `take(unsafe { a })` leaves `a` usable while `take(a)`
  moves it. That is accepted behaviour today and is unchanged.
- A generic `T` that is not `Copyable` is not covered either; a binding does not
  move `T` with or without `unsafe` (see #190).
- #189 and #190 are unchanged.

## Proof

`crates/ashe-cli/tests/unsafe_block_ownership.rs`, under ASan and UBSan in Debug
and Release, with no live allocations at exit: the moving forms above, use after
the move, a move in a branch and in a loop, child handles, `Copyable` values,
errors and returns, cancellation and destruction, and synchronous functions.
Three of the 16 tests combine a block's move with a shadowing scope; one of them
fails without the #208 fix and the other two are guards. With the move analysis
of `main` at `825fe62`, 12 of the 16 fail; the rest are guards.

## How others treat a block's value

The wider comparison of the ten languages is in the A3-FIX-05 report.

| Source | Evidence | Behaviour |
| --- | --- | --- |
| Rust 1.99.1 | Executed | `let g = unsafe { f };` moves `f`. `unsafe { f }.len()` also moves it, while `(f).len()` does not. |
| Swift 6.4.4 | Executed (`-emit-sil`) | A noncopyable binding yielded by an `if` expression is consumed; a later use is an error. Swift has no `unsafe` block. |
| Nim `ec37ba09` | Source, `doc/destructors.md` | `=sink` moves the resources out of the source. Block results were not tested. |
| Mojo `30aec897` | Source | Transfer is written `^`. It has no block expressions to compare. |
| Zig | Language design, not executed | Values are copied; there is no ownership of a block result to track. |

Goose, Blood, Rattle and Ruby were not re-read for this defect.

**For A3 and A4:** an expression that yields another's value (blocks today,
conditional expressions later) must say whether it passes a place or produces a
value. Ownership analysis that only looks for identifiers misses it.
