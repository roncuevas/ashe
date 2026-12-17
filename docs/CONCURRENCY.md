# Concurrency and parallelism

## Approved syntax and status

The first async/task slice has approved surface forms and semantics. The compiler now type-checks async signatures, non-copyable Future handles, and result transfer rules; it preserves `await` in typed IR, but native code generation still rejects async programs. Suspension, resumption, task execution, and runtime cleanup are not implemented. Actors, parallel execution, timeouts, and channels are approved future spellings whose semantics and release placement remain open. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md) for exact rules and finite stages.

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

Executables retain the existing synchronous `main`; `async main()` is not part of the design. A synchronous `main` may enter a `taskgroup`; its block provides an async execution context, so the parent may `await` there. The analyzer accepts this and type-checks the awaited output, but IR lowering still rejects task groups until runtime support is implemented. A `task { ... }` child has no result binding; use `async const` when the parent needs the operation's result. Group normal exit joins children without cancellation. Early exits, external cancellation, and unhandled errors cancel cooperatively and join; the full error timing rule is in the v0.4 design.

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

The approved async/task semantics and staged implementation gates are tracked in [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md). The compiler and runtime do not yet implement concurrency. Resolve the remaining public semantics for actors, parallel work, timeouts, and channels before implementing those later slices.
