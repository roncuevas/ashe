# A3 exit-path audit

What each way of leaving code releases, as of the A3-FIX-04 change. "Temporaries" are owned
values of expressions in progress; "bindings" are named owners. Releases are newest first
within each group. The audit is finite: it covers these paths, not every composition of them.

| Path | Target; scopes left | Temporaries released | Bindings and transfers | Order |
| --- | --- | --- | --- | --- |
| Normal completion | End of the scope | None pending; the expression consumed them | Scope bindings dropped; a moved value is not | Reverse declaration |
| `return` | Caller; all | All pending | All in scope; the result is transferred | Taskgroup children, temporaries, bindings |
| `break` | After the loop; the loop body | Those created since the body started | Bindings of the body; the `for`-`in` snapshot after the loop | Taskgroup children, temporaries, bindings |
| `continue` | Next iteration; the loop body | Same as `break` | Same, snapshot kept | Same as `break` |
| `throw` | Nearest `catch` or caller | Those created since the `do` block started; all when leaving the function | Bindings down to the target | Temporaries, bindings |
| `try` propagation | Same as `throw` | Same | Same | Taskgroup children, temporaries, bindings |
| Caught error | `catch` body, then after `do` | Same; those of enclosing expressions stay | Error binding dropped at the end of `catch` | As above |
| Cancellation at `await` | Coroutine cleanup; all | Held across the suspension | Owners in scope; the awaited future first | Awaited future, then newest first |
| Cancellation at join | Coroutine cleanup; all | Held across the suspension | Children are cancelled, then dropped | Group children, then other owners |
| Destroy of a suspended frame | Frame freed | Through `frame_obligations` | Every registered owner whose flag is set; promise result and error | Newest registration first |
| Leaving `unsafe` | Depends on the exit used | As for that exit | Block bindings dropped; the value is transferred | As for that exit |
| Leaving a `taskgroup` | End of group, or the exit's target | As for that exit | Completion joins; every early exit cancels and finishes the children it leaves | Children before anything else the exit releases |
| Leaving a `for`-`in` | Loop end or an outer target | As for that exit | The snapshot is a binding, released once | As for that exit |

## Coverage

| Path | Tests | Not verified |
| --- | --- | --- |
| Normal completion, `return`, `unsafe` | `async_temporary_cleanup.rs` | Generic functions |
| `break`, `continue`, `for`-`in` | `loop_exit_cleanup.rs`, `taskgroup_exit_cleanup.rs` | Loop exits inside `switch` cases with owned temporaries |
| `throw`, `try`, caught errors | `catch_destination_cleanup.rs` and both cleanup files | Errors out of nested taskgroups, which the backend rejects |
| Cancellation at `await` and join | `async_temporary_cleanup.rs`, injected and real-runtime cases | Loop exit while a sibling fails inside the same group |
| Destroy of a suspended frame | Both files, by rewriting the emitted IR | A public trigger |
| Taskgroups | `taskgroup_exit_cleanup.rs`, `future_ownership.rs` for moved children | Nested groups (rejected by the backend) |

## Order of loop exits

`break` and `continue` carry the bindings they release, as `return` does, so all three exits
tear down taskgroups, then release pending temporaries, then bindings.

## Moved child handles

#174 is fixed. A child moved to another binding is released once on normal exit, `break`,
`continue`, `return`, a thrown error, a failing sibling, and cancellation or destruction of the
suspended frame (`future_ownership.rs`; the last two rewrite the emitted IR).

Open: #181, a child whose single-use result was awaited is read from its cleared slot at the join.
