# Concurrency and parallelism

## Approved syntax direction and status

The following surface forms have approved design direction; this does not mean they are implemented or all required in v0.4. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md) for unresolved semantics and release stages.

| Abstraction | Intended purpose |
|---|---|
| `taskgroup` / `task`, `concurrent`, `async const` | Structured concurrent tasks |
| `actor` with `fn` methods | Isolated mutable state |
| `await actor.method()` | Calls across actor isolation |
| `parallel for`, `parallel {}`, `parallelMap`, `parallel(workers: N)` | CPU parallel work |
| `await operation() within duration` | Bounded asynchronous operation |
| `Channel<T>(capacity: N)`, `send()`, `receive()` | Bounded message passing |
| `own` parameters | Ownership transfer inferred from function signatures |

Fragments below show the approved spellings only; they do not settle grammar, evaluation order, or scope semantics:

```ashe
async fn downloadData() -> Data {
    // ...
}

async fn main() {
    const data = await downloadData()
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

The v0.4 design is tracked in [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md). The syntax preferences are approved; the compiler and runtime do not yet implement concurrency. Define and approve the semantics required by each included slice before implementing it.
