# Concurrency and parallelism

## Selected direction: hybrid model

Ashe is intended to support multiple levels of concurrency:

| Abstraction | Intended purpose |
|---|---|
| `async/await` | Asynchronous operations |
| `Task` | Units of concurrent work |
| `Actor` | Isolated mutable state |
| `parallel` | CPU/GPU parallel work |
| `Thread` | Direct OS-thread control |
| `Mutex` | Exclusive low-level synchronization |
| `RWLock` | Multiple readers or exclusive writer |
| `Atomic` | Atomic low-level operations |

Illustrative examples (syntax not finalized):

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
parallel for index in 0..<items.count {
    process(items[index])
}
```

```ashe
const worker = Thread.spawn {
    performHeavyWork()
}
worker.join()
```

## Runtime direction
- Use a scheduler and thread pool for Tasks and Actors.
- Do not allocate one OS thread per Task or Actor.
- Actors are the preferred abstraction for shared mutable state.
- Low-level synchronization remains available for systems work and carefully controlled libraries.

## Safety direction
- Borrowed references should not outlive their owners.
- Borrowed references should not escape actor isolation or cross actor boundaries unsafely.
- Concepts such as `Sendable`, `Shareable`, and `Syncable` were proposed, but their precise contracts are open.

## Deferred work
Concurrency is not part of the first compiler vertical slice. Do not create runtime abstractions before the basic compiler pipeline is operational.

The v0.4 proposal is tracked in [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md). Its async/await, task, cancellation, actor reentrancy, and cross-thread ownership examples remain proposals until approved and implemented.
