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

Already approved, so nothing new was decided: `values[index] = replacement` releases the old
element and transfers the new one, and `append` adds one value
([`MEMORY_MODEL.md`](../MEMORY_MODEL.md)); a future has one owner and a child's handle only moves
to a new binding in its block ([A3-FIX-05](A3_FIX_05_FUTURE_OWNERSHIP.md)).

## Fix

- `ModuleEmitter::copied_element_retain`: no retain for an element that holds a future. Such an
  array is never shared, so copying it on growth only relocates the elements. Used by the two
  copy loops; other element types emit what they did before.
- Move analysis: a future-holding argument of `append` moves; a child's handle is rejected
  (`semantic.task_handle_escape`).

The write path destroys the old element after the index and the new value are evaluated and the
bounds are checked. A throw before that leaves the array as it was.

## Proof

`crates/ashe-cli/tests/future_arrays.rs` (ASan, UBSan, allocation registry): replacement,
moving a handle in, completed and failed elements, a new value or index that throws, growth,
tuple and nested elements, copied `Array<Array<Int>>` controls, and the two diagnostics.
`future_ownership.rs` cancels a frame that owns a suspended element. An out-of-range write traps.

## Other languages

Only element replacement was studied. Run here: Rust 1.99.1 (`Vec`), Swift 6.4.4 (`InlineArray`
of a `~Copyable` type) and C++ with clang 22.1.8 (`vector<unique_ptr>`): each destroys the old
element at the write and leaves the source moved from. The rest is from source or documentation.

| Language | Source | Replacement of an owned element | Fit |
| --- | --- | --- | --- |
| Rust `543beefe` | run; `build_drop_and_replace` in `rustc_mir_build` | drop, then move in | adopted |
| Swift `6228f666` | run | the same | adopted |
| C++ (libc++ `d7cb7b5d`) | run; `unique_ptr::operator=` resets from `release()` | the same; the empty source stays usable | move-then-reject is stricter |
| Nim `ec37ba09` | `doc/destructors.md`, `=sink` | `=destroy` the destination, then take the source | same order |
| Mojo `30aec897` | `list.mojo`, `__getitem__` returns `ref` | writes go through a mutable reference | needs borrows; future work |
| Zig `f914f9f6` | `array_list.zig`, `deinit` frees only the buffer | elements are destroyed by hand | rejected: no implicit leak |
| Goose `55c1b442` | `docs/stdlib.md`, linear elements | operations that would discard a linear value are compile errors | stricter; Ashe destroys instead |
| Blood `3af1cf1f` | `docs/style.md` | never silently discard linear elements | the same |
| Rattle `3237c149` | searched | no element-replacement rule found | none |
| Ruby `db23b39a` | `array.c`, `rb_ary_store` | stores a reference; the collector reclaims | shared identity, not ownership |

## Limits

- `a.checkedAt(i)` on futures, and a generic function that stores its `T` into an array, stop
  with the backend's `OwnershipInvariant` instead of a source diagnostic. Neither panics. A4
  owns the shared ownership properties that would let semantics report them.
- A future cannot be named as a type, so a struct field or parameter cannot hold one.
- #181 is unchanged.
- No partial move, borrowing iteration or element extraction was added.
- macOS ARM64 locally.
