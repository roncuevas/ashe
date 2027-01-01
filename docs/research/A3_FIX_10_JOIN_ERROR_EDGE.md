# A3-FIX-10: the implicit join as an error edge (#212)

## The defect

```ashe
const s = "o\(1)"
do { taskgroup { async const c = failing() } } catch e { print(take(s)) }
```

The program is valid: `s` moves once. It was a use-after-free. With
`print(take(s))` before the group it is invalid, was accepted, and crashed.
Reproduced on `main` at `4ea114a`, in an `async fn` and in a synchronous
`main`, Debug and Release.

## Root cause

A `catch` was analyzed only if its `do` body recorded a state: at `throw`,
`try`, `await`, or a `task` that can fail. A group's join also delivers the
error of an `async const` child that no `await` observed, and recorded nothing.

The move analysis is also what tells lowering which values move. A `catch` it
never visited got copies where it needed moves, so correct programs were
miscompiled, not only undiagnosed.

## The rule

A child whose `Future` can fail owes one observation of that error.

| Event | Obligation |
| --- | --- |
| `async const` | created, if the `Future` can fail |
| `const` or `var d = c` | follows the handle |
| `await` of the handle, succeeding or failing | met |
| paths joining | kept if any path keeps it |
| `async const _` | cannot be met: there is no handle |

The group's join is a way into the enclosing `catch`, with the state the group
ends in, when the group reaches its end and a child still owes the observation
or a `task` can fail. A group left by `return`, `break`, `continue` or `throw`
cancels its children and drops their errors, so it has no such edge. That also
accepts a program #213 rejected: a move after creating a `task`, in a group left
by `return`.

`await` meets the obligation before its own error state is recorded, so a
`catch` inside the group sees the child as observed, and a sibling still owing
keeps the edge.

The type checker stays the only authority on what can fail: it passes the spans
of failing `task` blocks and of expressions of a fallible `Future` type. IR,
LLVM and runtime are unchanged. Only `const` and `var` can receive a child's
handle, so no other transfer has to carry the obligation.

## Relation to structured concurrency

The approved contract already says when a failure is seen: at an `await`, or as
the group joins, after which unfinished siblings are cancelled. Six things are
separate and must stay so:

| | Kept by | Ends when |
| --- | --- | --- |
| Handle ownership | move analysis | the handle moves or a consuming `await` takes it |
| Binding availability | move analysis | a move; a repeatable `await` does not move |
| Task execution | runtime | the task completes or is cancelled |
| Error observation | move analysis, this change | an `await`, or the join |
| Join | runtime | the group ends, by any way out |
| Destruction | lowering and backend | after the join or cancellation |

Observing an error destroys nothing and ends no join. Moving a handle observes
nothing.

## For A4 and A5, not implemented

- A control-flow representation needs the join's error edge as an edge, with its
  own cleanup, not a fact recomputed by each analysis.
- A group left early has no child-error edge.
- The observation obligation is path state: it merges with "any path".
- Error observation, join and destruction are three obligations.
- A5 must not treat "observed" as "finished": the child may still be joined.

The existing Rust and Swift comparisons (A3-FIX-05) cover who owns a handle, not
this edge. No new comparison was made.

## Proof

`crates/ashe-cli/tests/join_error_edge.rs`, 10 tests. Accepted programs run under
ASan and UBSan at `-O0` and `-O2` with no live allocation at exit, including a
temporary held across a failing join, cancellation and destruction. With the
semantics of `main`, 5 fail; the rest are guards.

## Found and not fixed

A `taskgroup` left by `break` or `continue` is analyzed as if execution went on
past it, so a move before the `break` looks repeated:

```ashe
while i < 1 { i = i + 1
 taskgroup { print(take(s))
 break } }  // rejected: `s` was moved
```

It rejects a valid program on `main` `4ea114a` and is not an error edge (#226).

## Inherited approximation: the edge at `task` creation (#228)

Creating a `task` that can fail, or whose body awaits, also reaches the
enclosing `catch` with the state at that point, apart from the join. This change
keeps it, provisionally.

- It is an inherited, conservative approximation.
- It does not necessarily stand for an error that can be observed.
- It can reject valid programs: in a group left early, a value moved before the
  `task` is still rejected in the `catch`, as on `main`.
- It is not Ashe's definitive semantics.

Removing it alone leaves such a `catch` unanalyzed, and an unanalyzed `catch`
that moves a future does not compile, so a program accepted today would stop
building. That already happens with `async const` on `main`.

**Requirement for A4:** tell apart reachability for semantic analysis, error
edges that can actually execute, the ownership state on each edge, and the
observation of errors at the join.
