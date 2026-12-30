# A3-FIX-05: ownership of futures and task handles

Fixes #174. Base: `29c5d760`. Host for everything executed: macOS ARM64.

## 1. Approved semantics

The owner approved this on 2026-12-29:

- A `Future` is not `Copyable`. Initializing a new `const` or `var` from one moves it: the new
  name owns it and the old name is invalid. No frame is copied, retained or allocated.
- The handle of an `async const` child may move only to a new `const` or `var` in the same
  block of the same `taskgroup`. The task stays in the group: moving the handle neither
  creates, cancels nor detaches it.

Rejected for a child's handle:

| Restriction | Why | Kind |
| --- | --- | --- |
| Return it, or assign it to a binding outside the group | No task outlives its group | Follows from structured concurrency |
| Move it into a nested block (including `unsafe`) or a `task` block, or pass it to an `own` parameter | The new owner releases the frame when its own scope ends, before the join | Temporary |
| Assign or overwrite it, put it in a tuple or array, destructure or discard it | The group tracks one owning binding | Temporary |

Rejected for any future: `a[i]` bound to a name and `for x in a`. One owner rules out copying
an element out. Collections of futures, partial moves, borrowing or consuming iteration, safe
element extraction and transfers to compatible scopes are not ruled out; they are future work.
Ordinary futures have none of the child limits.

## 2. Root cause

The defect did not depend on `taskgroup`: `const f = zero(); const h = f` was enough.

1. Move analysis treated every initializer as a read.
2. IR lowering therefore saw a borrowed value with owned storage and wrapped it in `Retain`.
3. A coroutine frame has no reference count, so the retain emitted nothing.
4. Both bindings destroyed the same frame.

A second problem appears only once the handle moves in a group: the group found each child by
the name that declared it, so the new owner was an ordinary binding, released before the join.

## 3. The fix, by layer

| Layer | Change |
| --- | --- |
| Semantics | Records which expressions hold a `Future`. Move analysis moves them at bindings, assignments and tuple or array elements, and keeps a child's handle in its block |
| IR | Unchanged: a moved value is already lowered as `Move`, and gets no `Retain` |
| Backend | A moved child handle takes over its task's place in the group. `Retain` of anything holding a `Future` is an error |
| Runtime | Unchanged |

The task's identity is its position in the group (its queue slot). The binding that owns it can
change; the slot cannot.

The backend check matters beyond this fix: generic bodies are analyzed without knowing `T`, so
`const y = x` with `T` instantiated to a future is only visible after monomorphization. It used
to be a use-after-free and is now a compile error.

## 4. The 22 variants

"Before" is `29c5d760` under ASan. UAF is `heap-use-after-free`.

| Variant | Before | After |
| --- | --- | --- |
| `const d = c` | UAF | runs |
| `var d = c` | UAF | runs |
| two moves in a row | UAF | runs |
| use of `c` after the move | accepted, UAF | `use_after_move`, naming the line of the move |
| two awaits, no move | runs | runs |
| two awaits after a move | UAF | runs |
| move, owned result | UAF | runs, result freed once |
| await, then move | UAF | runs |
| move, never awaited | UAF | runs |
| child into a tuple | UAF | `task_handle_escape` |
| child into an array | UAF | `task_handle_escape` |
| child into a nested tuple | UAF | `task_handle_escape` |
| child to a generic `own` parameter | ran | `task_handle_escape` |
| child through a generic identity | codegen error | `task_handle_escape` |
| child assigned to an untyped `nil` variable | `cannot_infer_nil` | same, plus `task_handle_escape` |
| child captured by `task` | ran | `task_handle_escape` |
| move at the end of the group | UAF | runs |
| child assigned to an outer variable | UAF | `task_handle_escape` |
| child assigned to another binding | UAF | `task_handle_escape` |
| ordinary future moved, no group | UAF | runs |
| ordinary future moved in a group | UAF | runs |
| ordinary future never awaited | runs | runs |

Two programs that compiled before are now rejected: a child's handle passed to a generic `own`
parameter, and one captured by a `task` block. They ran when the child had already completed.
**Demonstrated** on `29c5d76` with a suspended child, the real runtime and ASan: both crash at
the join with a `SEGV` reading address 0 (four of five variants; the fifth, capture followed by
`return`, did not crash). The move clears the child's slot and the join reads it. This is not a
use-after-free, and no use-after-free was reproduced for these two programs.

### Found in review

- A child's handle could move inside `unsafe { ... }`, which was not counted as a block. The
  child was cancelled when the block ended, or the backend stopped with an internal error. Fixed
  here.
- Shadowing is rejected (`DuplicateName`), so a name cannot stand for two handles in one group.
- Moving a child changes the owner only for code emitted afterwards: a frame stopped before the
  move releases through `c`, after it through `d`
  (`a_move_between_two_suspensions_keeps_both_stops`).
- #181: awaiting a child whose result is not `Copyable` clears its slot, and the join then reads
  it. Present before, not fixed here.

## 5. State model and invariants

Three independent states per child, extending the
[A3-FIX-04 model](A3_FIX_04_CLEANUP_DESTINATIONS.md):

- Binding: `Owned` to `Moved` at a move; only `Owned` bindings release (the owner flag).
- Task: `Suspended`, `Completed` or `Cancelled`; a move does not change it.
- Group membership: `(slot, owner)`; a move changes `owner` only.

| Invariant | Evidence |
| --- | --- |
| One owner per future | `the_previous_owner_cannot_be_used`, `the_backend_refuses_to_retain_a_future` |
| A move frees nothing | `moving_a_child_handle`, `moving_a_future_that_owns_a_value` |
| The group keeps a moved child | `the_join_polls_a_moved_child_after_an_external_wake` |
| Exits release it once | `leaving_a_group_with_a_moved_child`, `returning_from_the_group_cancels_a_suspended_moved_child`, `a_failing_sibling_cancels_a_suspended_moved_child` |
| Frame cancellation and destruction release it once | `stopping_a_frame_releases_a_moved_child_once` (IR rewritten) |
| A child's own error reaches the parent once | `a_moved_child_reports_its_own_error_once` |
| A double release is visible | `a_second_destruction_of_a_moved_frame_is_detected` |

All are in `crates/ashe-cli/tests/future_ownership.rs`. Cancellation uses the real runtime
(failing sibling, `return`). Destroying a suspended frame from its owner has no public trigger,
so `stops` rewrites the emitted IR.

## 6. Ten languages: moving a handle

**E** executed here, **S** source read, **D** project documentation, **H** inference.

| Language | What moving or copying a handle does | Old name | Obligation over the task | Evidence |
| --- | --- | --- | --- | --- |
| Rust, Tokio | `let d = c` moves a future or a `JoinHandle` (`raw` task pointer, no `Clone`); the task does not move | Compile error `E0382` | None on the handle: dropping it detaches. `JoinSet` aborts on drop; `futures` `RemoteHandle` cancels on drop | E (rustc 1.99.1, futures), S (tokio `a5ea1932`, futures-rs `831a78e1`) |
| Swift | `let d = c` copies a `Task` handle. An `async let` cannot be copied without `await` or captured by a closure | Stays valid | `async let` belongs to its scope; `Task` is unstructured | E (Swift 6.4.4) |
| C++ | A move constructor with `std::exchange` empties the source; copying the handle frees the frame twice | Valid object holding nothing | Only what the destructor does; `coroutine_handle` owns nothing | E (clang 22.1.8) |
| Goose | `let b: linear T& = a` moves; `let b = a` is rejected as ambiguous | Holds nothing | Linear values must be consumed on every path | D (`55c1b442`, experimental) |
| Blood | `fork` returns a linear `Task<T,E>`; `join(move t)` | Not usable after `move` (H) | `scope` joins on exit | D (`3af1cf1f`) |
| Rattle | Types are linear unless they have `Drop` | Using it up is checked | Proof obligations on the program | D (`3237c149`, research preview) |
| Ruby | `d = c` aliases one `Thread` object | Stays valid | None; the object is collected | E (Ruby 2.6.10) |
| Nim | `=sink` plus `=wasMoved` on the source; `=copy` can be an error | Reset to "nothing to destroy" | Destructor of whoever holds it | D, S (`ec37ba09`) |
| Mojo | `d = c^` transfers; a `Pinned` value cannot be moved at all | Uninitialized | Destructor, run after last use | D (`30aec897`) |
| Zig | Copying a struct copies the handle; `join` consumes by convention | Still usable; further use is undefined or a no-op (`Io.Future` is idempotent, not thread safe) | Manual, with `defer` | D, S (`f914f9f6`) |

Not executed: Goose, Blood, Rattle, Nim, Mojo and Zig are not installed. Tokio was read, not
run.

What Ashe takes: Rust's move with a compile error for the old name, and Swift's rule that the
structured child belongs to its scope. Ashe differs from Swift in allowing the child's handle
to change name inside the scope, and from Tokio in never detaching.

| Technique | Verdict |
| --- | --- |
| Move as the only way to rename a future | Adopt now (done) |
| Task identity separate from the owning binding | Adopt now (done, inside the group) |
| Defensive rejection of a second owner after monomorphization | Adopt now (done) |
| An explicit `Move`/`Copy` distinction that an IR verifier checks (Nim, Swift OSSA) | Prototype in A4 |
| Linear obligations for tasks (Goose, Blood) | Investigate |
| Moving child handles across blocks, aggregates or `own` parameters | Defer |
| Reference-counted or shared handles (Ruby, Swift `Task`), detach on drop (Tokio) | Discard |

## 7. Cost

A move adds no allocation, reference count, retain or frame copy. It adds an owner flag and the
drop sites guarded by it. Measured per program, macOS ARM64, clang 22.1.8, `ashe build`:

| Program | IR bytes | Drop sites | Owner flag stores | Frame `-O0` / `-O2` | `malloc` calls at run time |
| --- | --- | --- | --- | --- | --- |
| ordinary future, 0 / 1 / 2 moves | 33193 / 33987 / 34781 | 14 / 17 / 20 | 10 / 15 / 20 | 168, 176, 184 / 112 | 35 |
| child, 0 / 1 / 2 moves | 36350 / 38587 / 39896 | 18 / 25 / 29 | 14 / 23 / 29 | 216, 224, 232 / 120 | 35 |

`ashe check` on the largest fixture that checks: p50 51.3 ms before, 50.5 ms after (30
interleaved samples). `ashe build`: median paired delta -0.5 ms, 95 % interval -13.7 to 5.0.
The 76 repository fixtures that emit IR emit the same bytes as before; they move no future.

## 8. For A3 and A4

- The IR already says `Move`; what was missing is a rule that it must. An A4 verifier would
  reject `Retain` on a type holding a `Future`, and two live owners of one value.
- Represent group membership as (slot, owner) explicitly, not as a set of binding names.
- `Copy`, `Move`, `Borrow`, `Consume` and `Drop` should be distinct in the IR; today `Borrowed`
  plus a later `Retain` pass stands for copy, and any missing analysis turns into a copy.

- Both `ashe-semantics` and `ashe-codegen-llvm` have their own `holds_future`. A4 should take
  ownership properties from one source: copyable, move-only, needs drop, retainable, transfer
  restrictions, and how each propagates through aggregates.
- The backend check is a safety net for monomorphized generics, not a substitute for a semantic
  diagnostic.

## 9. Future work

- Move a child handle into nested blocks, tuples, arrays, `own` parameters and `task` blocks,
  which needs the group to own the frame or to delay its release until after the join.
- Semantic rejection, instead of a backend error, for generic bodies that duplicate a future.
- Let generic code move values of an unconstrained `T`.
- #179: the element write and `append` panic, fixed by [A3-FIX-06](A3_FIX_06_FUTURE_ARRAY_WRITE.md).
- Not verified: Linux locally (CI covers it), nested taskgroups and `async const` inside
  loops or conditionals in a group (the backend rejects both).
