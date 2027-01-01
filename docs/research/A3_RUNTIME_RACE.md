# Runtime use-after-free in external wake propagation (#214, #129)

Investigation and proposed fix. **The runtime is not changed.**
Runtime sources of `main` `1bb1b02`; macOS ARM64, clang 22.1.8.
Scripts: [`experiments/a3_runtime_race/`](experiments/a3_runtime_race/).

## Root cause

The two reports share one: **nothing keeps the waiter's group alive while an external
thread wakes it.**

1. The parent registers itself in the awaited slot (`entry->waiter = {group, slot}`, a raw pointer).
2. An external producer completes the operation. `propagate_task_progress` takes the
   waiter under the awaited group's mutex, **releases it**, and then calls
   `wake_task_waiter`, which reads `waiter.group->count` without a lock and locks
   `waiter.group->mutex`.
3. The parent does not need that wake. It polls again, finds the child `READY`, runs
   it, finishes, and calls `ashe_io_queue_destroy` on the waiter's group.
4. The producer then touches a destroyed, freed group.

`ashe_io_queue_destroy` waits until the *operations of the destroyed group* are
retired. It knows nothing about producers that hold it as a *waiter*.

| Report | Same defect seen as |
| --- | --- |
| #129 | `free` in `ashe_io_queue_destroy` against the read in `wake_task_waiter` |
| #214 | lock and read in `wake_task_waiter` on a group whose mutex was destroyed, so ThreadSanitizer no longer relates it to the owner's earlier critical section (inferred from the report naming the lock as the mutex's creation) |

The fixture follows the producer contract of the IO1 report (retire as the last access,
after every wake call has returned). The defect is in the runtime.

## Reproduction

Test program of `nested_group_await_completion_is_thread_sanitizer_clean`.

**Forced order** (producer pauses after taking the waiter): AddressSanitizer reports
`heap-use-after-free` in `wake_task_waiter`, memory freed by `ashe_io_queue_destroy`,
**20 of 20** runs. Without a sanitizer-visible pause the window is narrow.

**Unforced**, ThreadSanitizer, 8 parallel:

| Build | Runs | Abort | Hang until the 5 s alarm | TSan race |
| --- | --- | --- | --- | --- |
| current runtime | 4000 | 7 | 5 | 1 |
| current runtime, earlier batch | 2000 | 4 | 1 | 1 |
| lifetime lock (this proposal) | 4000 | 0 | 0 | 0 |
| lifetime lock plus waiter clearing | 2000 | 0 | 0 | 0 |

Batches ran one after another, not interleaved. The aborts are silent `fail()` calls;
an instrumented build (2000 runs: 2 aborts, 2 hangs, 1 race) placed its aborts at
`pthread_mutex_lock` in `wake_task_waiter` returning an error.

The TSan report of #214 could not be forced on demand. Its explanation rests on the
mechanism above; 2 occurrences in 6000 runs against 0 in 6000 is not by itself strong
evidence. The hang's cause was not isolated: it is only known to have disappeared.

**Linux:** #129 was observed on Ubuntu CI. It was **not reproduced or validated on
Linux** here: the local container store failed with a read-only file system.

## Which programs can reach it

It needs a thread other than the owner calling `ashe_io_wake_complete` or
`ashe_io_wake_cancelled`. The compiler never emits them; only test fixtures and a
benchmark call them. The Tokio provider notifies through the sink and completion runs
on the owner thread. That last point comes from reading `process_sink_event`; it was
not stress-tested here.

## Cancellation and destruction obligations affected

- **Abort or hang:** pending destructors, cancellation callbacks, operation retirement and group destruction never run.
- **Use-after-free:** if the memory was reused by a new group whose slot matches, the producer would write its wait state and enqueue it (`AsheIoTaskId` carries no generation). Inferred; not observed.
- **Registrations that outlive their group:** destroy never clears `waiter` fields in other groups that name it. None was found (0 in 200 runs and in the forced order). Open as an invariant, not as a reproduced defect.

## Effect on C7

A single-threaded campaign cannot reach this path, including the study's IR-harness
cancellation. Any C7 or C8 evidence with external raw producers is unreliable until
this is fixed: a failure would show as an abort or hang that cannot be attributed to
the variant under test. Those measurements must be run on the fixed runtime.

## Proposed fix

[`lifetime-lock.patch`](experiments/a3_runtime_race/lifetime-lock.patch): one mutex per
runtime root, held

- during the outermost `propagate_task_progress` (the recursion uses an unlocked body), and
- in `ashe_io_queue_destroy` while the group is unbound, unlinked and destroyed.

A producer that has taken a waiter therefore delays that group's destruction until it
has finished with it. Lock order is root lock, then group mutexes; no path was found
that takes the root lock while holding a group mutex, and the producer never waits for
the owner while holding it. It adds no reference count and changes no ABI. It is shared
per runtime, not process-wide. Its cost is not yet measured.

Checked on a copy: forced order clean under AddressSanitizer (20/20), with waiter
clearing also under ThreadSanitizer (20/20); the stress results above; and, with the
patch applied to a temporary checkout of `769e262`, `run.sh` (forced order 20/20 clean,
2000/2000 stress runs clean) and the `ashe-cli` tests in Debug (912 passed, 0 failed,
5 ignored). The other crates' tests and a Release run were not repeated with the patch.
Without the patch, `force_order.py` gives use-after-free in 20/20.

Not included: clearing stale registrations, for lack of a reproduction. A test-build
assertion in destroy would collect evidence first.

### Alternatives

| Alternative | Why not proposed |
| --- | --- |
| Only the owner thread propagates | removes cross-thread access altogether, but the owner sleeps on one group's condition variable, so it needs a new runtime-wide wake channel |
| Remove the raw wake API, keep only the sink path | smallest runtime, but changes the IO1 private contract, fixtures and benchmark; owner decision |
| Reference count per group | new lifetime scheme, and pinning needs nested group locks; `park_parent_group` already locks child then parent |
| Generation in `AsheIoTaskId` | cannot protect memory that has been freed |

## Requirements for the implementation unit

1. A deterministic regression test: a test-only hook between taking the waiter and waking it, with a timed pause. The hook must not wait for the destroy, which the fix blocks. It must fail without the fix.
2. ThreadSanitizer and AddressSanitizer clean on macOS and Linux with the same binary configuration.
3. A stated stress campaign on both platforms, before and after.
4. Cancellation with an external producer, and nested groups destroyed while a producer is inside propagation.
5. Cost of the lock on the async runtime benchmarks.
6. Decide about the assertion on registrations that outlive their group.
