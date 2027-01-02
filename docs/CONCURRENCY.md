# Concurrency and parallelism

## Approved syntax and status

The first async/task slice has approved surface forms and semantics. The compiler type-checks async signatures, non-copyable Future handles, and result transfer rules, then lowers `await` to LLVM coroutines. Direct `async const` children and `task` blocks execute in linear `taskgroup`/`concurrent` blocks and are joined on normal exit. A Future can be awaited repeatedly only when both its output and declared failure type (if any) are `Copyable`; otherwise its result or failure transfers once and the handle is consumed. Repeated await reads the stored completion and does not rerun the async body. A task block infers one escaping error type into its Future; local catches consume their error effect, and one task cannot escape with multiple distinct error types. The group applies the same exact `throws E` or catch rule to both child forms. Immutable `Copyable` captures are copied into generated async-function parameters using existing retain/drop handling; non-`Copyable` captures move only when the existing flow analysis finds the source available, and later uses are rejected. Mutable captures are rejected. A `return`, `throw`, `break`, or `continue` leaving a group cancels pending child frames and runs their owned-value cleanup at suspension boundaries; explicit throws can reach an enclosing catch or a throwing async function. A loop-control statement targeting a loop inside the group remains inside it and does not cancel children. Handled `try await` failures are not reported again by implicit join. External cancellation and branch/loop child declarations remain unsupported. This bounded subset has no external wakeup source. Actors, parallel execution, timeouts, and channels are later slices. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md) for exact rules and finite stages.

| Abstraction | Intended purpose |
|---|---|
| `async fn`, `await` | Suspending async calls; calls do not create tasks |
| `taskgroup` / `task`, `concurrent`, `async const` | Structured child tasks; `concurrent` aliases `taskgroup` |
| `actor` with `fn` methods | Isolated mutable state |
| `await actor.method()` | Calls across actor isolation |
| `parallel for`, `parallel {}`, `parallelMap`, `parallel(workers: N)` | CPU parallel work |
| `await operation() within duration` | Bounded asynchronous operation |
| `Channel<T>(capacity: N)`, `send()`, `receive()` | Bounded message passing |
| `own` parameters | Ownership transfer inferred from function signatures |

The approved async/task forms are:

```ashe
async fn downloadData() -> Data {
    // ...
}

async fn loadPair() {
    taskgroup {
        async const left = downloadData()
        async const right = downloadData()

        const leftValue = await left
        const rightValue = await right
        print(leftValue)
        print(rightValue)
    }
}
```

Executables retain the existing synchronous `main`; `async main()` is not part of the design. A synchronous `main` may enter a `taskgroup`; its block provides an async execution context, so the parent may `await` there. The current backend executes direct `async const` children and `task { ... }` blocks with copied or flow-proven moved captures, joining them at normal exit. Task blocks return no result binding; use `async const` when the parent needs an operation's result. `return`, `throw`, `break`, and `continue` that leave a group cancel and clean up pending children; loop-control targeting a loop within the group preserves normal joining. A throwing async call can be propagated through `try await` and handled with a local `do/catch` without cancelling sibling tasks. An explicit throw may leave a linear taskgroup when caught by the enclosing `do/catch` or propagated by a throwing async function. Unawaited fallible direct children are checked at join: an escaping failure must match the enclosing `throws E`, while incompatible effects must be handled locally. External cancellation remains unsupported. See the staged v0.4 gates.

A `Future` has one owner. `const d = c` (or `var`) moves it: `d` owns the future and `c` can no longer be used. The handle of an `async const` child can move only to a new `const` or `var` in the same block of its `taskgroup`, and the task stays in the group. Assigning a child's handle, storing it in a tuple or array, capturing it, returning it or passing it to an `own` parameter is rejected for now. See [`research/A3_FIX_05_FUTURE_OWNERSHIP.md`](research/A3_FIX_05_FUTURE_OWNERSHIP.md).

An `unsafe` block changes no ownership rule. Its value goes to whatever uses the block, so a value that holds a future (`Future`, or an `Optional`, `Array` or tuple containing one) moves out of it: after `await unsafe { f }`, `f` can no longer be used. An element or member of a binding cannot leave a block that way; that would be a partial move.

A use that takes no ownership may read an element of a temporary array or tuple in place: `await [ready()][0]`, `await (first(), second()).1`, a borrowed argument, `.count` or a further member. The aggregate keeps the handle and is destroyed after the use. `await` does this only when the result holds no future, so that it stays repeatable; otherwise it consumes the handle. Every other use takes the element out of the temporary: binding it with `const` or `var`, returning it, passing it as `own`, producing it from a block, or a consuming `await`. The element gets a new owner, the other elements are destroyed at that point, level by level for nested aggregates, and the array's storage is released without it. The index is checked before anything is taken. An element of a binding still cannot be moved out, and discarding an element of a temporary as a statement (`(ready(), 1).0` alone, or `const _`) is not supported. Unconstrained generic `T` is unchanged. This limit to values that hold a future is incremental, not the final transfer rule; see [`research/A3_207_SCOPE.md`](research/A3_207_SCOPE.md).

For memory safety, the current semantic implementation rejects `borrow` and `borrow mutable` parameters on async functions until lifetimes can be proven across suspension. Use `own` to transfer a value into a future, or `copy` for a `Copyable` value. This is an implementation restriction pending async lifetime analysis.

`concurrent { ... }` has exactly the same semantics as `taskgroup { ... }`:

```ashe
concurrent {
    task { await sendNotification() }
}
```

```ashe
actor Counter {
    var value: Int = 0

    fn increment() {
        value += 1
    }

    fn getValue() -> Int {
        return value
    }
}
```

```ashe
parallel for item in items {
    process(item)
}
```

```ashe
async const left = fetchLeft()
async const right = fetchRight()
```

```ashe
await operation() within 5.seconds
```

```ashe
const channel = Channel<Message>(capacity: 32)
channel.send(message)
channel.receive()
```

Illustrative future systems facilities such as direct `Thread` control, `Mutex`, `RWLock`, atomics, and GPU scheduling are not part of the approved syntax list or automatic v0.4 requirements.

```ashe
// Thread/Mutex API is a future design question, not approved syntax.
const worker = Thread.spawn {
    performHeavyWork()
}
worker.join()
```

Decided on 2027-01-01 (#241): this `Future` model stays, and a consuming `await` is not a goal.
Warnings for a provable replay and for a never-awaited future are approved and not implemented
([`CORE_EXPRESSIONS_DESIGN.md` §8](CORE_EXPRESSIONS_DESIGN.md#8-future-d7)).

## Runtime direction
- Use a scheduler and thread pool for Tasks and Actors.
- Do not allocate one OS thread per Task or Actor.
- Actors are the preferred abstraction for shared mutable state.
- Direct threads and low-level synchronization remain future design questions; their availability is not approved by the current syntax list.

## Safety direction
- Borrowed references should not outlive their owners.
- Borrowed references should not escape actor isolation or cross actor boundaries unsafely.
- Concepts such as `Sendable`, `Shareable`, and `Syncable` were proposed, but their precise contracts are open.

## Deferred work
Concurrency is not part of the first compiler vertical slice. Do not create runtime abstractions before the basic compiler pipeline is operational.

The approved async/task semantics and staged implementation gates are tracked in [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md). Beyond the bounded CPU-only taskgroup slice, general async scheduling and concurrent execution are not complete. Actor, parallel, timeout, and channel semantics must be resolved before those later slices.
