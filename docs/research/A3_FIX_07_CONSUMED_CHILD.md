# A3-FIX-07: the join after a consuming `await` (#181)

## The defect

```ashe
taskgroup {
    async const c = wrap(zero())   // Future<Future<Int>>
    const inner = await c          // consumes `c`
    async const s = fail()
}
```

A null read in `ashe_work.resume`, in a program that compiles. Reproduced on
`main` at `6acadc2`.

## Root cause

A taskgroup keeps a static list of its child bindings, and the join reads each
binding's handle slot.

`await` of a child whose result is not `Copyable` is a move out of the binding:
semantics marks it, lowering emits `Await(Move(c))`, and the backend zeroes the
slot and clears the binding's ownership flag. The `await` then owns the frame as
a temporary and destroys it once it has moved the result out.

Every other exit from the group drops its children through that ownership flag.
The join did not consult it, and read the emptied slot in three places:

| Site | When it runs | Read of an empty slot |
| --- | --- | --- |
| Error poll | A child can fail | `coro.done(null)` |
| Dispatch | The wake queue names the child | `resume(null)` (not reachable, see below) |
| Cancel remaining | A sibling failed | cancel of a null frame |

So the crash needs a consumed child and either a fallible consumed child or a
failing sibling. `break`, `continue`, `return`, `throw` and a `try` leaving the
group were already correct.

## What the empty slot means

It is not a task in an unknown state. For each way of being empty:

| Candidate | Reachable at the join |
| --- | --- |
| Never initialized | No. `async const` children are top-level statements of the group, and control reaches the join only after all of them. |
| Moved to another binding | No. The move replaces the binding in the group's list (A3-FIX-05). |
| Consumed by `await` | **Yes, the only case.** |

Obligations of a consumed child at the join:

- **Completion:** met. `await` yields only once the coroutine is done.
- **Queue entry:** met. Finishing the frame marks the queue slot complete, and a
  complete slot is not queued again.
- **Failure:** observed by the `await`. It either left the group, which skips the
  join, or was caught inside it.
- **Result and frame:** the result moved to the awaiting expression, and the
  temporary destroyed the frame.

Nothing is owed. No new semantics is needed: the group still joins every child
that has not already finished.

## Fix

The join asks the same question as a drop: does this binding still own its task?
It branches on the ownership flag at the three sites. The answer is per path, so
a child awaited under a condition, or in one loop iteration, is still joined
otherwise.

A null test on the handle would also stop the crash, but would treat any empty
slot as finished, including one left by a future defect. The flag is the record
of the transfer itself.

The check is emitted only for bindings the body actually moves out of
(`moved_out_bindings`, filled where the flag is cleared). Other groups emit the
same IR as before.

## State of a group child

| State | Slot | Flag | Queue slot | Join | Other exits |
| --- | --- | --- | --- | --- | --- |
| Not yet bound | unset | false | not started | unreachable | not dropped |
| Owned, running or suspended | handle | true | running or waiting | polls | cancels and destroys |
| Owned, completed or failed | handle | true | complete | reads its failure | destroys |
| Moved to `d` | empty | false | (now `d`'s) | handled as `d` | handled as `d` |
| Consumed by `await` | empty | false | complete | skips | not dropped |

Cancel, finish and destroy stay separate steps. A consumed child reaches finish
inside the `await`, and destroy when the temporary is dropped.

## Proof

Regressions are in `crates/ashe-cli/tests/future_ownership.rs`, under ASan and
UBSan in Debug and Release, with releases traced and allocations checked:

- join without failures, with a failing sibling before or after the `await`, and
  through a moved handle;
- a consumed child that can fail: success, a caught sibling error, and a sibling
  failing at the join;
- a consumed child that fails, caught inside the group or propagating out;
- consumption on one path and in one loop iteration only;
- `break`, `continue`, `return`, `throw` and `try` after consuming, with a child
  declared after the failing `try`;
- cancellation and destruction of a suspended parent after consuming;
- real external wakes: consume a suspended child, with a second suspended
  child, with a failing sibling, and cancel while the `await` is suspended.

With `main`'s backend and these tests, five of the seven new tests fail. The other
two (early exits, and stopping the frame) already passed and guard them.

## How others treat a finished child

Read for this defect only, at these revisions; none of it was executed here.
The wider comparison is in the A3-FIX-05 report.

| Source | Behaviour |
| --- | --- |
| Rust, `rustc_mir_transform/src/elaborate_drops.rs` (`543beefe`) | Drops follow maybe-initialized dataflow and drop flags: a moved place is not dropped on the paths that moved it. This fix applies the same record to the join. |
| Tokio, `tokio/src/task/join_set.rs` (`a5ea1932`) | `join_next` removes the entry of a task whose result it returned, so the set no longer waits on it. |
| Zig, `lib/std/Io.zig` (`f914f9f6`) | `Future.await` and `cancel` clear `any_future`; a second call returns the stored result without touching the task. |

Swift's `async let`, Nim's `=wasMoved` and Mojo's ownership add nothing to the
A3-FIX-05 notes for this case. Goose, Blood, Rattle and Ruby were not re-read.

## Limits and follow-up

- A generic struct result would also be consumed by `await`, but generic structs
  are not supported yet, so no program reaches it.
- #189, #190 and #191 are unchanged.
- **For A3 and A4:** a group's list of children is static, while ownership of a
  child is per path. A cleanup graph should make the join an obligation of the
  child's owner, discharged by a consuming `await`, instead of a second list
  that each exit has to reconcile.
