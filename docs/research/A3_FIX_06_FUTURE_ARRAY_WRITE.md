# A3-FIX-06: writing to an array of futures (#179)

## Defect

On `b3ca727a` the compiler panicked (`retain glue requested for a type without owned storage`)
for `a[i] = x` **and** `a.append(x)` on any array whose elements hold a future, including
tuples, nested arrays and code under `if` or `for`.

A second defect sat behind it: `a.append(f)` did not move `f`. `await f` after it type-checked,
and `a.append(c)` let a child's handle escape its group. Without the panic, both would have
left one frame with two owners.

## Root cause

Both writes can copy the buffer, and the copy asked for a retain per element. A `Future` owns
storage, so it needs drop glue, but it has one owner and has no retain. Move analysis treated
the argument of `append` as a read.

## Semantics

Already approved, so nothing new was decided ([`MEMORY_MODEL.md`](../MEMORY_MODEL.md)):

- "Array replacement uses `values[index] = replacement` on a mutable `var` root and preserves
  length. [...] `values.append(value)` is also available on a mutable local root. Storage keeps
  hidden capacity, grows geometrically, and detaches shared buffers while retaining nested
  values."
- "Before a subscript write, check uniqueness. [...] then release the replaced element and
  transfer the new value into the slot."

A future has one owner and a child's handle only moves to a new binding in its block
([A3-FIX-05](A3_FIX_05_FUTURE_OWNERSHIP.md)). "Retaining nested values" therefore cannot apply
to a future: its array is never shared.

## Fix and ownership transfers

- `ModuleEmitter::copied_element_retain`: no retain for an element that holds a future, in the
  two loops that copy a buffer. Other element types emit what they did before.
- Move analysis: a future-holding argument of `append` moves; a child's handle is rejected
  (`semantic.task_handle_escape`).

| Operation | Owner afterwards |
| --- | --- |
| `a.append(f)`, `a[i] = f` | the array; `f` cannot be used |
| `a.append(make())`, `a[i] = make()` | the array |
| `a[i] = x`, previous element | destroyed once, at the write |
| dropping the array, also by cancellation | each element destroyed once |

The write destroys the old element after the index and the new value are evaluated and the
bounds are checked. A throw before that leaves the array as it was.

## Awaiting a temporary (#188)

The review of the no-sharing precondition found one counterexample, older than this change.
`await` retained the result unless the future was a `Move`, so `var x = await wrap(a)` left an
array of futures with two owners until the temporary frame was dropped, with no user code in
between, and `await wrap(one())` panicked in the compiler (also on `main` `87e100e`).

A temporary is awaited once. If its result holds a future, the result is now transferred: the
frame is marked consumed, so destroying it leaves the result alone, and nothing is retained.
A `Copyable` result is retained as before. `future_temporaries.rs` covers direct and aggregate
results, unused results, throwing paths and the `Copyable` case; `future_ownership.rs` cancels a
temporary before it moves its result.

## Reallocation

`append` without spare capacity copies the element handles into the new buffer and frees the old
one with a null element dropper: no frame is retained, resumed or destroyed. Every route that
could give a buffer a second owner is closed:

| Route | Outcome |
| --- | --- |
| binding, assignment, `own` argument, `return` of an owned value, `task` capture | moves |
| borrow and mutable borrow | no new owner; storing or returning the borrow needs a retain |
| `for`, element or field extraction, `copy` parameter | rejected by semantics |
| any remaining `Retain` (generics, `unsafe`, `checkedAt`) | refused by the backend |
| `await` | a result that holds a future is transferred, once |

The only other retain is glue for a type that contains the array, requested by `Retain` or by
`await`, both covered above. No runtime check is needed.

## IR and runtime

The IR of the 76 repository fixtures that emit is byte-identical to `main`. No allocation,
reference count or runtime function was added; arrays of futures emit the existing copy loop
without the retain call.

## Proof

`crates/ashe-cli/tests/future_arrays.rs` (14 tests; ASan, UBSan, allocation registry):
replacement and repeated writes, moving a handle in, growth, completed and failed elements, a
new value or index that throws, tuple and nested elements, an out-of-range write, generic code,
`Array<Array<Int>>` controls, and the rejections. `future_ownership.rs` cancels a frame that
owns a suspended element.

With the compiler sources of `main`, 11 of the 14 tests fail, and 5 in `future_ownership.rs`,
whose shared program now writes to an array of futures.

## Other languages

Only element replacement, `append` and growth were studied. Run here: Rust 1.99.1 (`Vec`
replace and push), C++ with clang 22.1.8 (`vector<unique_ptr>` replace and growth), Swift 6.4.4
(`InlineArray` of a `~Copyable` type, replacement only: it cannot grow) and Ruby 2.6.10. The
rest is from source or documentation.

| Language | Source | Elements in and out | Growth | Fit |
| --- | --- | --- | --- | --- |
| Rust `543beefe` | run; `build_drop_and_replace` | replace drops, then moves in; `push` moves | relocates, no drop | adopted |
| Swift `6228f666` | run | replace destroys the old element, under exclusive access | fixed size | adopted |
| C++ (libc++ `d7cb7b5d`) | run | `unique_ptr` move assignment; source left empty | moves the elements | using the source is rejected, which is stricter |
| Nim `ec37ba09` | `doc/destructors.md`, `lib/system.nim` | `=sink` destroys the destination, then takes the source; `add(y: sink T)` | not checked | same order |
| Mojo `30aec897` | `list.mojo` | `append(var value)`; writes through a `ref` | `unsafe_init_move_from`, no copy | same ownership; refs need borrows |
| Zig `f914f9f6` | `array_list.zig` | elements destroyed by hand | `remap` or `@memcpy` | relocation yes, manual destruction no |
| Goose `55c1b442` | `docs/reference.md` | `push` moves in, `pop` out; `copy` and reassignment rejected | not checked | stricter |
| Blood `3af1cf1f` | `docs/guide/ownership.md` | `push_linear`, `Vec.replace`, `drain_with`; no silent discard | not checked | explicit APIs; future work |
| Rattle `3237c149` | searched | no rule for elements of aggregates found | none found | none |
| Ruby `db23b39a` | run | `a << x` twice stores one shared object | collector | shared identity, not ownership |

## Limits

- `a.checkedAt(i)` on futures (#189), a generic function that stores its `T` into an array
  (#190) and `const g = unsafe { f }` (#191) stop with the backend's `OwnershipInvariant` instead of a source
  diagnostic. `print` and interpolation of futures report `UnsupportedType`. None panics.
- A future cannot be named as a type: no empty array, struct field or parameter can hold one.
- `a[0].append(f)` is not an assignment target; replace the whole element.
- #181 is unchanged.
- No partial move, borrowing iteration or element extraction was added.
- Run locally on macOS ARM64 only; Linux comes from CI.

## For A3 and A4

- A3: a cleanup plan can treat a future array as one owner with one element dropper; growth
  and replacement need no new obligation.
- A4: take `Copyable`, move-only, needs-drop and retainable from one source, so that semantics
  can reject every operation the backend now refuses, including values that reach a generic
  body or an `unsafe` block.
- A4, before generic structs compile: both `holds_future` functions stop at structs and enums.
  A `Box<Future<Int>>` would be copied and retained as ordinary storage. Today it cannot be
  built (`generic struct ... is not supported yet`, checked with #177 merged).
- A4: derive these for `Optional`, `Array`, tuples, structs, enums and monomorphized generics,
  transitively: copyable, move-only, retainable, needs drop, holds an exclusive resource, and
  may share storage. `Box<Future<Int>>` must be answered by them before generic structs compile.
- A3: an `await` transfers or copies its result according to the result's type, not to how the
  future expression was written.
