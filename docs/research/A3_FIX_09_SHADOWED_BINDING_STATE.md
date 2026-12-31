# A3-FIX-09: ownership state of shadowed bindings (#208)

## The defect

```ashe
const s = "o\(1)"
print(take(s))                             // moves s
if const s = pick(1) {} else { return 0 }  // another binding named s
return take(s)                             // accepted; the binary crashes
```

Reproduced on `main` at `d8343ba`. Present since whole-binding move analysis
(`1c30c80`).

## Root cause

The move analysis stores state by name. Inside a scope that binds a name again,
the entry under that name describes the inner binding, and that entry reached
the outer binding by two routes:

1. leaving the construct, since an entry was kept when its name existed before;
2. every state recorded from inside it: `break`, `continue`, `throw`, `try` and
   `await`. Restoring the entry at the end of the construct would not have
   covered these.

A `task` body is the same mistake in another shape: it is analyzed with its own
names, but its error states went into the surrounding `catch`.

| Direction | `main` |
| --- | --- |
| A moved outer binding becomes usable again | crash with `String`, `Future`; trap with `Array<String>` |
| Moving an inner binding spends the outer one | valid programs rejected |
| A future captured by a `task` is usable in a surrounding `catch` | crash |
| A `catch` around a failing `task` sees every outer binding as moved | valid programs rejected |

IR lowering and LLVM emission are not affected: they resolve the innermost
binding and restore their maps at scope exit. Fifteen programs with `return`,
`break`, `continue` and errors out of shadowing scopes released every value once
on `main`.

## Which constructs shadow

A binding, a tuple pattern, a parameter and a `switch` payload reject a name
already in scope. Four constructs do not: `if const`, `for` over a range, `for`
over a collection and `catch`. `task` bodies are separate frames. Ashe has no
closures.

## The fix, and why it is enough without binding identities

Nothing inside a shadowing scope can name the shadowed binding: there are no
closures, references or places that outlive a name lookup, and a `task` captures
the binding the name resolves to. So the shadowed binding's state on **every**
way out equals its state on entry. `with_binding` (`move_analysis/scopes.rs`)
saves that entry, analyzes the scope, and writes it back into the current state
and into each state the scope recorded. Nested scopes restore from the inside
out. All four constructs go through it; the two `for` forms now share one body.

A `task` body gets its own error and loop stacks. If an error can leave it, as
the type checker records in `task_error_types`, the surrounding `catch` receives
the outer state at the `task` and at the group's join, where the error arrives.
An `await` inside a `task` that cannot fail adds no edge at the join; treating
it as one rejected a valid program (found in review).

This argument stops holding if Ashe gains a way to reach a binding other than by
the name in scope, such as closures or stored borrows. State then has to be
keyed by identity.

## Every route out of a scope

Ownership state leaves a scope in exactly these ways. `return` discards it.

| Route | Where it is stored | Restored by |
| --- | --- | --- |
| Falling through | the current state | `with_binding` |
| `break` | the innermost loop's `breaks` | `with_binding` |
| `continue` | the innermost loop's `continues` | `with_binding` |
| `throw`, `try`, `await` | the innermost `do`'s error states | `with_binding` |
| A `task` that fails or awaits | the `do`'s error states | the outer state at the `task` |
| The join of a group with a failing `task` | the `do`'s error states | the group's state, itself restored |

Loop exit and header states are joins of the above. A join takes a binding's
attributes from the state before the construct and only availability from the
paths, and no route carries an inner name it did not restore.

The task capture map of the type checker is also keyed by name. It is filled at
each `task` from the bindings visible there, so a shadow replaces what it hides.

## Not fixed here: #212

A `catch` reached only by an unawaited `async const` child's error is not
analyzed at all. The binary crashes. It does not involve shadowing; it is a
missing error edge and has its own issue.

## Proof

`crates/ashe-cli/tests/shadowed_binding_ownership.rs`, 13 tests. Accepted
programs run under ASan and UBSan in Debug and Release with no live allocation
at exit, including a suspension inside a shadowing scope with cancellation and
destruction. With `main`'s move analysis 7 fail; the other 6 are controls.

**Identity.** Renaming a shadowing binding must change nothing. One test builds
1152 programs from the four constructs, twelve ways in and out of them, three
states of the outer binding and its later moves, over a `String` and a
`Future`, and requires the same errors on the same lines for both spellings
(1020 rejected, 132 accepted). It compares diagnostics only, so it guards
ownership decisions, availability and transfers, not what a binary does.

**Sanitizer campaign.** The 132 accepted pairs were also executed under ASan
and UBSan with the allocation registry, in Debug only: all clean, with identical
output and release order. The probe stops at the first profile, so it never ran
them in Release. It is not part of the suite.

It was run twice, and only the second run describes the final move analysis:
first with the move analysis of `979dca7`, then with that of `3bcad99`, after
the fix for tasks that cannot fail; each ran from the working tree shortly before
its changes were committed. Both runs predate the later merges of `main`; neither was repeated on a merged
head.

## Diagnostic limitation: "moved" and "may have been moved"

The existing join turns two "may have been moved" states into "moved", so the
wording of a rejection depends on how many joins a state passed through, and the
two spellings of a program can word the same rejection differently. Only the
message reads the difference: every ownership decision asks whether the binding
is available, and the join treats both states alike. So it cannot accept or
reject a program wrongly. It predates this change and is not corrected here.

## How others identify a binding

| Source | Evidence | Identity used by ownership checking |
| --- | --- | --- |
| Rust 1.99.1 | Executed | Moved outer stays moved across `if let Some(s)`; moving the inner `s` leaves the outer usable. |
| `rustc` `543beefe` | Source | Names resolve to `HirId` (owner and local index); MIR has `Local` indices, and `MovePathLookup` maps each `Local` to move paths. |
| Swift 6.4.4 | Executed (`-emit-sil`) | A consumed noncopyable outer stays consumed across a shadowing `if let`. |
| Swift `6228f666` | Source, documentation | Declarations are `ValueDecl`/`VarDecl` objects; SIL tracks ownership on SSA values (`docs/SIL/Ownership.md`). |
| Nim `ec37ba09` | Source | `TSym` carries `itemId`; `injectdestructors.nim` compares symbols, not spellings. |
| Zig `f914f9f6` | Source | `AstGen` rejects shadowing an outer local, so the question does not arise. |
| Rattle, Mojo | Not established | No passage read settles it. |

C, C++, Goose, Blood and Ruby were not re-read.

## Requirements for A4

- A textual name is not an identity.
- Ownership state belongs to a binding, not to a name.
- Scopes may contain distinct bindings with the same name.
- Flow joins must preserve identities.
- A destruction obligation belongs to a resource and the binding that holds it.
- **Renaming invariance.** Renaming a binding consistently, without changing how
  any name resolves, must preserve the availability of resources, ownership
  decisions, transfers, cleanup obligations, observable behaviour and
  destruction order. Today a permanent test checks the diagnostics, and a
  one-off campaign checked behaviour and order.

Conceptual separation, none of it implemented:

| Identity | Names | Needed to |
| --- | --- | --- |
| `BindingId` | one declaration | key availability; this defect would not be expressible |
| `StorageId` | one place that holds a value | tell reassignment from a new value, and name partial places |
| `ResourceId` | one owned allocation or handle | follow it through moves between bindings and into aggregates |
| `CleanupObligation` | the duty to destroy a resource | prove exactly one destruction on every exit and suspension |

`BindingId` comes first: the others are relations over it. Codegen already keys
drop flags by name and span, which is a partial `BindingId` in one stage only.
