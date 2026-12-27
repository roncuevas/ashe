# Executor, scheduler, and memory: documentary audit and initial P4 proposal

**Status:** audit and proposal, 2026-12-27. No code changed, no ABI stabilized, no implementation or allocator replaced. This extends `SUBSTITUTABLE_COMPONENTS.md` (proposals P4) and is subject to CORE review for semantic guarantees and IO review for the executor boundary.

## 1. What an alternative executor or allocator must not change

Syntax, the type system, and the language guarantees are fixed by semantics, not by the executor or the allocator. The observable behavior that any replacement must reproduce is:

- the round-robin order of a taskgroup, the earliest-created failure as the primary error, and cooperative cancellation with join (`docs/CONCURRENCY.md`, `docs/V0.4_RUNTIME_DESIGN.md`);
- non-atomic reference counting, owned by one thread: frames and non-atomic managed values never move to another thread (`docs/V0.9_IO0_PROVIDER_CONTRACT.md`);
- ownership transfer, `Copyable` checks, and cleanup of temporaries, which are semantic and checked before any backend runs.

A conforming replacement is one that reproduces these observable results, and passes the existing tests that check them.

## 2. Responsibility split

| Responsibility | Owner | Where it is today |
|---|---|---|
| `async`/`await`/`Future` meaning, taskgroup structure, error and cancellation rules | Ashe semantics (CORE) | `ashe-semantics`, `ashe-ir` (`Await`, `TaskGroup`) |
| Coroutine frame layout and suspension points | LLVM backend | `ashe-codegen-llvm/src/function_async.rs`, `llvm.coro.*` |
| Taskgroup emission: join, observation of errors, cleanup flags | LLVM backend | `ashe-codegen-llvm/src/function_async_taskgroup.rs` |
| Frame operations used by generated code | C runtime | `ashe-codegen-llvm/src/async_runtime.rs` (`ashe_runtime_future_*`, statically linked) |
| I/O queue for a taskgroup (ready queue, slots, indexes) | C runtime | `ashe-cli/src/commands/io_runtime.c` (`ashe_io_queue_*`), linked into the program |
| Wake sink: pending events, operation registry, cancel, close, interrupt | Rust bridge, C ABI | `ashe-cli/src/io_bridge.rs` (`ashe_io_sink_*`, a `Mutex` and `Condvar` per sink, one global registry) |
| Provider: timers, HTTP, a dedicated current-thread runtime | External provider (Tokio) | `ashe-cli/src/tokio_provider.rs`, thread `ashe-tokio-current-thread` |
| Allocation | libc | `malloc`/`free` in generated IR (`runtime.rs`, 17 lines mention them) and in `io_runtime.c` |

Three observations from this table:

1. The boundary between the C queue and the Rust sink is already a C ABI with opaque `u64` handles. Generated code and the C queue never see Tokio types.
2. The ready queue and the frame index are in C, not in LLVM text. A replacement of the queue is a replacement of a C file linked into the program.
3. The global `REGISTRY` in `io_bridge.rs` is process-wide mutable state. It is runtime state, not compiler state, so `AGENTS.md`'s rule against global mutable compiler state does not apply, but any second provider would have to coexist with it.

## 3. Proposed executor boundary (P4-E)

Goal: allow an alternative executor or scheduler to be selected without changing syntax, types, or guarantees, and without dynamic dispatch in the hot path.

**Candidate boundary: the existing sink ABI plus the queue ABI.** The operations generated code needs from a scheduler are already named:

- queue: `ashe_io_queue_create`, `ashe_io_queue_start`, `ashe_io_queue_finish`, `ashe_io_queue_destroy`;
- sink: create, group create and destroy, operation register, handle, cancel, poll or register, rearm after pending, complete, retire, `next_event`, `try_next_event`, interrupt, close.

**Conformance contract for an executor implementation (section 3 of `SUBSTITUTABLE_COMPONENTS.md`):**

1. Inputs and outputs: the operations above, with the same signatures and return codes.
2. Invariants: a frame is resumed only by its owner thread; an operation completes at most once; a cancelled operation never resumes its frame after cancellation is observed.
3. Ordering: the same round-robin and earliest-created-failure rules. These are semantic and must be reproduced exactly.
4. Ownership: the executor owns frames and queue storage; the provider owns no Ashe value.
5. Error model: failure of the sink is reported as `EVENT_FAILED`; no panic crosses the C boundary.
6. Concurrency: notifications may come from any thread; `next_event` and resumption are owner-thread only.
7. Safety: no `unsafe` obligation may be pushed onto generated code.
8. Tests: the existing async suites (`async_child_errors.rs`, `async_external_wakeup.rs`, `async_frame_liveness.rs`, `async_capture_ownership.rs`, `tokio_cancellation_scale.rs`) run against each executor. No new test is needed to define the contract; a replacement must pass them unchanged.
9. Benchmarks: `async_io1_benchmark.rs` and the scale study measure wakeup and idle behavior with the interleaved method of `docs/performance.md`.
10. Dependencies: none added by this proposal.

**Selection mechanism.** The queue is C source compiled and linked into programs that use async (`native.rs` includes `io_runtime.c` as a string). An alternative executor would be an alternative C file with the same symbols, selected at build time. That is static selection, consistent with the principle that modularity must not add dynamic dispatch. No runtime switch is proposed.

**What is not proposed:** splitting the current executor now, rewriting it, or changing `ashe_io_sink_*` signatures. The ABI is private: `docs/C_RUNTIME_BOUNDARY.md` says it is not an exported Ashe ABI, and this proposal does not stabilize it.

## 4. Responsibilities that stay in Ashe or LLVM

- **Stay in semantics (CORE):** the meaning of cancellation, the order of join and error observation, the rule that a non-`Copyable` Future transfers once, and the rule that a `Copyable` result may be awaited repeatedly. An executor that changed these would be a language change.
- **Stay in LLVM:** coroutine frames and suspension points. Replacing `llvm.coro` would change frame layout, which is not a substitutable component today.
- **Candidates for substitution:** the ready queue policy within the rules above, the wake source (provider), the dedicated driver thread, and the timers.

## 5. Memory contract (P4-M)

Concepts that must stay distinct, because the current code mixes some of them:

| Concept | What it is | Where it lives | Can an allocator change it? |
|---|---|---|---|
| Allocator | Source of raw bytes | libc `malloc`/`free` | Yes, by definition |
| Ownership | Who must release a value | Semantics and drop glue in IR/LLVM | No |
| Borrowing | Temporary access without ownership | Semantics | No |
| Reference counting | Retain and release of `String`, `Array`, `Future` storage | Generated code, non-atomic | No (count semantics are fixed) |
| Copy-on-write | Array values share storage until mutated | Runtime and generated code | No |
| Destruction | Drop glue and frame destruction | LLVM and `ashe_runtime_future_destroy` | No |
| Layout | Element and struct sizes | LLVM types; 64-bit checks in `C_RUNTIME_BOUNDARY.md` | No |
| Alignment | Pointer alignment for stored values | Not documented in the C boundary (see finding M1) | Yes, if documented |
| Buffer transfer | Move of owned storage between values | Semantics (`own`) and IR | No |
| Copy operations | `memcpy`, `memcmp` over explicit lengths | Generated code and runtime | No |

**Finding M1.** `C_RUNTIME_BOUNDARY.md` states the allocation failure behavior and the 64-bit element-size limit, but not the alignment guarantee. Generated code relies on `malloc` alignment, which the C standard specifies as suitable for any fundamental type. An allocator contract must state the alignment it guarantees, and this document proposes that the current value (the `malloc` guarantee on the supported 64-bit hosts) be written down before any change.

**Proposed allocator contract (not implemented):**

1. Operations: allocate `size` bytes with alignment at least `A`, free a pointer returned by the contract, and report failure. Reallocation is not part of the contract until a caller needs it; the current code does not use `realloc`.
2. Failure: allocation failure aborts, as it does today. A replacement must not return null to generated code.
3. Size checks stay in generated code and the runtime, before the call (the existing overflow rejection). The allocator is not trusted to check overflow.
4. Symbols: generated IR and `io_runtime.c` call a fixed set of names (for example `ashe_alloc` and `ashe_free`) whose default implementation is `malloc`/`free`. Selection is by linking an alternative implementation of those names. This adds no indirection in generated code beyond the call that already exists, and no dynamic dispatch.
5. Ownership: the allocator does not know Ashe types. Layout, element size, and drop glue stay in the compiler.
6. Alignment: the contract states the alignment guarantee; the default meets it.

**Not proposed:** replacing the `malloc`/`free` uses now, adding a per-call indirection, or changing any ownership or reference-count rule. Replacing the calls without a measured reason would add risk without evidence (`AGENTS.md`: no replacement without evidence).

## 6. Decisions and owners

- **CORE:** confirm that the observable ordering and cancellation rules in section 1 are the semantic guarantees, and confirm that no executor change alters them.
- **IO:** own the executor boundary in section 3. Decide whether the sink ABI is the boundary, and whether the global `REGISTRY` must be scoped per program before a second provider exists.
- **AI-Native:** no change. Syntax is outside this proposal.
- **CI/CD:** run the listed async suites on any executor candidate, and verify that the alternative link is selected as intended.

## 7. Next steps (each a separate change, none authorized here)

1. Document the alignment guarantee of the C boundary (M1), a documentation-only change.
2. IO and CORE review of section 3's boundary and section 4's responsibility split.
3. Only after review: a measured experiment with a second executor or allocator behind the same symbols, reported with interleaved A/B results. Neither is implemented here.
