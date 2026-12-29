# A3 exit-path audit (A3-FIX-03)

What each way of leaving code releases, as of the A3-FIX-03 change. "Temporaries" are owned
values of expressions in progress; "bindings" are named owners. Releases are newest first
within each group. The audit is finite: it covers these paths, not every composition of them.

| Path | Target; scopes left | Temporaries released | Bindings and transfers | Order |
| --- | --- | --- | --- | --- |
| Normal completion | End of the scope | None pending; the expression consumed them | Scope bindings dropped; a moved value is not | Reverse declaration |
| `return` | Caller; all | All pending | All in scope; the result is transferred | Taskgroup children, temporaries, bindings |
| `break` | After the loop; the loop body | Those created since the body started | Bindings of the body; the `for`-`in` snapshot after the loop | Bindings, taskgroup children, temporaries |
| `continue` | Next iteration; the loop body | Same as `break` | Same, snapshot kept | Same as `break` |
| `throw` | Nearest `catch` or caller | All pending, **even those the target does not leave** (#166) | Bindings down to the target | Temporaries, bindings |
| `try` propagation | Same as `throw` | Same, with the same defect | Same | Taskgroup children, temporaries, bindings |
| Caught error | `catch` body, then after `do` | Same, with the same defect | Error binding dropped at the end of `catch` | As above |
| Cancellation at `await` | Coroutine cleanup; all | Held across the suspension | Owners in scope; the awaited future first | Awaited future, then newest first |
| Cancellation at join | Coroutine cleanup; all | Held across the suspension | Children are cancelled, then dropped | Group children, then other owners |
| Destroy of a suspended frame | Frame freed | Through `frame_obligations` | Every registered owner whose flag is set; promise result and error | Newest registration first |
| Leaving `unsafe` | Depends on the exit used | As for that exit | Block bindings dropped; the value is transferred | As for that exit |
| Leaving a `taskgroup` | End of group, or the exit's target | As for that exit | Completion joins; `return` and errors cancel children | See the exit; `break`/`continue` are defective (#167) |
| Leaving a `for`-`in` | Loop end or an outer target | As for that exit | The snapshot is a binding, released once | As for that exit |

## Coverage

| Path | Tests | Not verified |
| --- | --- | --- |
| Normal completion, `return`, `unsafe` | `async_temporary_cleanup.rs` | Generic functions |
| `break`, `continue`, `for`-`in` | `loop_exit_cleanup.rs` | Loop exits inside `switch` cases; `for`-`in` over a `String` |
| `throw`, `try`, caught errors | Both files, caught outside the expression | Catch inside an expression (#166); errors out of nested taskgroups |
| Cancellation at `await` and join | `async_temporary_cleanup.rs`, injected and one real-runtime case | Loop exit while a sibling is failing |
| Destroy of a suspended frame | Both files, by rewriting the emitted IR | A public trigger |
| Taskgroups | `loop_exit_cleanup.rs` for groups without pending children | Children with an exit out of the group (#167) |

## Why the order of `break` and `continue` differs

The IR pass places the binding drops as statements before `break` and `continue`
(`ashe-ir/src/ownership.rs`), so they run before anything the emitter adds. `return` and errors
release temporaries first. Ashe has no user destructors, so a program cannot observe the
difference; unifying it belongs with the fix for #167, which moves the same drops.
