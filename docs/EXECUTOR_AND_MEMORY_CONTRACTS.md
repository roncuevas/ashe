# Executor, scheduler, and memory: documentary audit (P4)

**Status:** documentary audit, 2026-12-27. No code changed. No ABI is stabilized, no executor is rewritten, no scheduler or allocator is introduced. This document separates what the current code does from what a contract would have to require. CORE owns the semantic guarantees in section 2, and IO owns the executor and provider boundaries in sections 3 to 5. Neither has reviewed this yet. This extends `SUBSTITUTABLE_COMPONENTS.md`.

Evidence is cited by file and function on `origin/main` at the time of writing. Where a claim was not verified in this pass, it says so.

## 1. Concepts that must stay separate

| Concept | Meaning here | Owner | Substitutable without a language change? |
|---|---|---|---|
| Concurrency semantics | `async`, `await`, `Future`, `taskgroup`, error observation, cooperative cancellation, join order | CORE (Ashe semantics) | No. Changing these is a language change. |
| Executor | Drives Ashe frames on the owner thread: resumes them, observes completions, runs cleanup | IO, with codegen | Only behind an equivalent contract (section 3). |
| Scheduler | The policy that chooses which ready frame to resume. The semantic rule is that the earliest-created failure among failures completed before a cancellation request is the one observed. Round-robin child order is an implementation strategy, not a language guarantee (`docs/V0.4_RUNTIME_DESIGN.md`). | IO, bound by CORE's rules for the failure rule only | Partially: any policy may replace round-robin if it keeps the earliest-created failure rule and the join semantics. |
| Thread manager | Creates and joins the threads that run the provider | IO | Candidate; not substitutable until a second implementation passes section 8. Today it is inside the provider (section 6). |
| Coroutine frames | LLVM stackless frames: layout, suspension points, destruction | LLVM backend | No. Frame layout is tied to `llvm.coro.*`. |
| IO bridge | The C ABI between generated code and the Rust sink: operations, events, cancellation state | IO | Its signatures are the candidate boundary (section 3), but it is not a contract yet. |
| External providers | Timers and HTTP (Tokio today) | IO | Candidate; not substitutable until a second implementation passes section 8. Only `tokio_provider.rs` depends on Tokio. |

## 2. Where each responsibility lives today

| Responsibility | Location | Substitution status |
|---|---|---|
| Semantic rules for taskgroup, errors, cancellation | `ashe-semantics`, `ashe-ir` (`Await`, `TaskGroup`), `docs/CONCURRENCY.md` | Semantic. Not a component. |
| Executor driver loop | Generated code calls `ashe_io_queue_*` (`function_async_taskgroup.rs`, `async_runtime.rs`); queue storage and owner-thread binding are in `io_runtime.c` | Codegen calls and the C queue | Only behind an equivalent contract (section 3). |
| Frame creation, suspension, destruction | `ashe-codegen-llvm/src/function_async.rs` (`llvm.coro.free` at line 483) and `async_runtime.rs` (`ashe_runtime_future_destroy`, and `llvm.coro.destroy` at lines 27–29) | Coupled to LLVM coroutines. |
| Taskgroup emission: join, error observation, cleanup flags | `function_async_taskgroup.rs` | Coupled to codegen. It emits the calls below. |
| Per-program ready queue, slots, frame and operation indexes | `ashe-cli/src/commands/io_runtime.c` (`ashe_io_queue_create/start/finish/destroy`) | C source, compiled into programs that use async. Candidate for substitution. |
| Sink: pending events, operation registry, states, cancel, retire, close | `ashe-cli/src/io_bridge.rs` (`ashe_io_sink_*`, `Mutex` and `Condvar` per sink, process-wide `REGISTRY`) | Rust with a C ABI. Candidate for substitution. |
| Provider driver thread and current-thread runtime | `ashe-cli/src/tokio_provider.rs` (thread `ashe-tokio-current-thread`) | Candidate for substitution. |

## 3. What `ashe_io_queue_*` and `ashe_io_sink_*` do not cover

These two ABIs are necessary for a replacement but do not form a complete executor contract. A replacement that implements only them would be wrong in these areas:

1. **Frame lifecycle.** Frame creation and destruction belong to LLVM coroutines and `ashe_runtime_future_destroy`, not to either ABI.
2. **Join and error observation.** The order in which a taskgroup observes children and chooses the primary error is emitted by `function_async_taskgroup.rs`. The sink reports events but does not decide this.
3. **Ready-queue policy.** `io_runtime.c` holds the queue. The rule that the earliest-created failure wins is semantic and is enforced by the code that calls the queue. The round-robin child order is only the current strategy; a replacement may choose another order that preserves that failure rule and the join semantics.
4. **Thread manager.** The driver thread is created and joined inside `tokio_provider.rs`, per sink incarnation. No ABI exposes thread creation.
5. **Shutdown orchestration.** `sink_close` refuses to close while operations remain (section 5). The order of retirement is decided by the caller, which is generated code.
6. **Provider-specific state.** Timer and HTTP state is held in the Tokio driver and in `http_results`, which the sink removes on retire.
7. **ABI version and owner thread.** `io_runtime.c` checks the ABI version and binds the queue to the thread that created it (`queue->owner`). A replacement must reproduce both.
8. **Process-wide registry.** `io_bridge.rs` keeps a process-wide `REGISTRY` of sinks. Whether it stays global is an open decision (section 9).
9. **Frame destruction hook.** `ashe_io_frame_destroying` (`async_runtime.rs`) runs before a frame is destroyed. It belongs to neither ABI.

A replacement must therefore supply the semantic rules as tests (section 8), not only the ABI.

## 4. Lifecycle audit

### 4.1 Task lifecycle

An operation is registered for a group (`operation_register`), receives an event (readiness, completion, or cancellation acknowledgement), has its terminal result taken, and is retired (`operation_retire`), which removes it from the registry. The group is destroyed only after its operations are retired.

### 4.2 Thread affinity and migration

- Frames and non-atomic managed values belong to the owner thread (`docs/V0.9_IO0_PROVIDER_CONTRACT.md`). The provider notifies the sink; it does not resume frames. In `tokio_provider.rs`, a grep for frame resumption (`resume`, `poll_once`, `ashe_runtime_future`, `coro`) found no match. The provider's calls into the sink include `notify` (lines 334, 555), `publish_http_result` (lines 359, 379), `fail_sink` (nine call sites), and direct state changes under `lock_sink` (six places). A replacement must reproduce all of these. This is a grep result, not a test.
- **Migration:** none. Frames do not move between threads, and no task is re-scheduled onto another thread. If a future scheduler wanted migration, it would need the non-atomic counts to become atomic or the frames to stay pinned; this is a semantic decision for CORE, not an executor detail.

### 4.3 Concurrent wakeups, duplicates, and stale notifications

`notify_inner` in `io_bridge.rs` is a state machine per operation with states `Pending`, `CancelRequested`, `Complete`, and `Cancelled` (the last two are terminal), and readiness as a flag:

- A readiness event for an operation already marked ready returns `STATUS_DUPLICATE`; for a terminal operation it returns `STATUS_STALE`.
- A completion for an operation with a pending cancellation returns `STATUS_CANCEL_WON`; a second completion returns `STATUS_DUPLICATE`.
- A notification for an unknown cookie returns `STATUS_STALE`. Registration takes a slot and a `generation` that must be non-zero (`operation_register`). How the cookie encodes the generation, and therefore whether a reused slot can receive an old event, was not traced in this pass.
- A readiness event queues a wakeup only when the operation is armed. Completion and cancel-acknowledgement events queue regardless of `armed` (`io_bridge.rs:442–446`).

These paths were read; the concurrency between `notify_inner` and `next_event` is protected by one `Mutex` per sink, so the state transitions are serialized. A stress test of duplicate and late events under load is not present in this audit (see section 8).

### 4.4 Cancellation

`operation_cancel` returns FAILED or CLOSED first, then applies this table (`io_bridge.rs:558–563`):

| Current terminal state | Result |
|---|---|
| `Pending` | moves to `CancelRequested`; returns `STATUS_CANCEL_WON` |
| `CancelRequested` | `STATUS_DUPLICATE` |
| `Complete` | `STATUS_COMPLETE_WON` (the completion stands) |
| `Cancelled` | `STATUS_ALREADY_CANCELLED` |
| unknown | `STATUS_STALE` |

The provider side is `tokio_provider.rs` (`process_cancel`, `cancel`). The test files `tokio_cancellation_scale.rs` and `async_child_errors.rs` exist and are listed in section 8; whether they cover each row above was not checked in this pass.

### 4.5 Frame destruction

Frames are destroyed by `ashe_runtime_future_destroy` and by `llvm.coro.destroy` on the cleanup path (`async_runtime.rs`, lines 27–29). Destruction of a frame that is still suspended is the cleanup path of cancellation. `async_frame_liveness.rs` exists; its coverage of this path was not read. The exact ordering between frame destruction and sink retirement was not traced in this pass.

### 4.6 Acknowledgement

`operation_retire` requires that the terminal result has been taken (`terminal_taken`) and that the operation is `Complete` or `Cancelled`. Otherwise it returns `STATUS_FAILED`. Retirement is therefore the acknowledgement that the result was consumed.

### 4.7 Resource release

`operation_retire` removes the operation, its id, its HTTP result (when the `http` feature is enabled), and decrements its group count. For operations that started a provider timer or HTTP request, it first calls `tokio_provider::retire`; if that fails, the sink is marked failed. This call is compiled only outside test builds (`cfg(not(test))`), so unit tests of the sink do not exercise it.

### 4.8 Ordered shutdown

- `sink_close` returns `STATUS_FAILED` if any group or operation remains. Close therefore never cancels pending work; the caller must retire everything first.
- Close sets `closed`, notifies waiters, then calls `tokio_provider::shutdown`, which sends a shutdown control, drops the work and control senders, and joins the driver thread. A failed join marks the sink failed.
- After close, notifications return `STATUS_CLOSED`. The registry entry is removed last.
- `tokio_provider::shutdown` returns `STATUS_OK` when no driver exists for the incarnation, so a second shutdown is harmless.

**Gap (finding S1).** Between `closed = true` and the registry removal, a concurrent caller sees `STATUS_CLOSED` rather than an absent handle. This is consistent, but it means the handle is valid for a short period after close. Whether any caller relies on that window was not audited.

**Gap (finding S2).** Operations pending at shutdown are not reported to the taskgroup by close; close fails. The taskgroup must therefore cancel and retire its children before closing. That ordering is emitted by codegen and not checked by the sink.

### 4.9 Pending operations during shutdown

With the current code, a pending operation at close is a refusal, not a cancellation. A program that closes early fails with `STATUS_FAILED` at the sink level. The semantic behavior of early exit (cooperative cancellation and join) is in `docs/CONCURRENCY.md`.

## 5. Memory contract

### 5.1 Concepts and their owners

| Concept | Current implementation | Owner | An allocator may change it? |
|---|---|---|---|
| Allocator | libc `malloc`/`free` in generated IR (`runtime.rs`, `function_array_access.rs`, `function_ffi.rs`, `ffi.rs`) and in `io_runtime.c` | runtime | Candidate; not substitutable until section 8 passes |
| Deallocator pairing | Every `free` must receive a pointer from `malloc` in the same runtime | runtime | Only as a matched pair |
| Ownership | Semantic rules plus drop glue emitted by LLVM | CORE | No |
| Borrowing | Semantic only | CORE | No |
| Reference counting | Arrays (`ashe_array_retain/release`) and strings (`ashe_string_retain/release`) use `add`/`sub` on an `i64` count, with no atomic instruction (checked: no `atomicrmw`/`cmpxchg` in `runtime.rs`); static string literals use count `-1` | CORE and runtime | No: count rules are semantic |
| Copy-on-write | The array write path allocates a new header (`function_array_access.rs`). The trigger condition was not audited in this pass. | CORE and codegen | No |
| Destruction | Drop glue, `ashe_array_release` with optional element dropper, frame destruction | LLVM and runtime | No |
| Layout | String descriptor `{ i64 byte_length, ptr data, i64 reference_count }`; element layout limited for 64-bit ABIs (`C_RUNTIME_BOUNDARY.md`) | LLVM and runtime | No |
| Buffer transfer | `own` moves at the semantic level; sink HTTP results hold provider data until retire | CORE and IO | Transfer rules no; provider buffer handling yes |
| Copy operations | `memcpy`, `memcmp` over explicit lengths (`ashe_wrap_c_string` copies `strlen + 1` bytes) | runtime | Candidate; not substitutable until section 8 passes |

### 5.2 Size, alignment, and the allocator/deallocator pair

- **Size.** Allocation sizes are computed before `malloc`. For arrays, `checked_allocation_size` rejects overflow; the element-size limit is `i64::MAX` on the supported 64-bit ABIs (`C_RUNTIME_BOUNDARY.md`).
- **Alignment (finding M1).** `C_RUNTIME_BOUNDARY.md` does not state an alignment guarantee. Generated code relies on the alignment that `malloc` provides on the supported hosts. This is undocumented, and any allocator change must first write it down.
- **Pairing.** Allocation tracking (`ALLOCATION_TRACKING_RUNTIME`, `emit_with_allocation_tracking`) is opt-in and used by tests; default output does not emit it. Every `free` in the runtime must match a `malloc` from the same contract. Mixing allocators is not permitted.

### 5.3 Zero-size allocations

Every `malloc` site checked requests at least one byte: the array write path allocates a header, `ashe_wrap_c_string` allocates `strlen + 1`, `ffi.rs:298` and `function_ffi.rs:379` use a size of at least 1, `ffi.rs:323` sits behind an empty check, and `io_runtime.c:630` rejects a zero count. The allocation sites at `function_async.rs:375`, `function_arrays.rs:55`, `function_array_append.rs:207`, and `runtime.rs:227/250/266` were not traced for zero size, so the claim that no site requests zero bytes is not established. A contract must require a non-zero size or define the behavior of zero explicitly.

### 5.4 Overflow

- Array size computation is checked before the call (`checked_allocation_size`).
- The reference count of an array or string aborts when it would reach `i64::MAX` (`ashe_array_retain`, lines 12–17 of `runtime.rs`); the same runtime function also aborts when the count is zero or negative.
- Overflow checks belong to generated code and the runtime, not to the allocator. An allocator must not be trusted to detect overflow.

### 5.5 Out of memory

- Failure is an abort: `ashe_wrap_c_string` and the array write path test for null and call `abort`. The contract keeps this behavior, and no replacement may return null to generated code.
- The allocation-tracking node allocation also aborts on null (`ALLOCATION_TRACKING_RUNTIME`).

### 5.6 Reference counting, copy-on-write, and destruction

Reference counts are non-atomic and are owned by one thread (section 4.2). This is a semantic rule, not an allocator property. An allocator change does not affect it, and an allocator that made frames migrate would violate it.

### 5.7 Transfers between components

The buffers that cross a component boundary are: the C queue's storage (owned by `io_runtime.c`), the sink's registry entries (owned by `io_bridge.rs`), and HTTP results stored in `http_results` until retire. Byte-level ownership of HTTP bodies was not audited in this pass. A contract must state, for each crossing buffer, who allocates it, who frees it, and when.

## 6. Separation of the semantic guarantees from the implementation

| Guarantee (semantic, must hold for any implementation) | Current implementation strategy |
|---|---|
| Earliest-created failure among failures completed before a cancellation request | Emitted taskgroup code and `io_runtime.c` queue |
| Join completes only after every child has finished or been cancelled | Emitted taskgroup code and provider/sink completion |
| Round-robin child-to-child order (strategy, not semantic) | Emitted taskgroup poll loop and `io_runtime.c` queue; `docs/V0.4_RUNTIME_DESIGN.md` states it is not a language-level ordering guarantee |
| Cancellation is cooperative; a cancelled child does not replace the primary error | Emitted code, provider `cancel`, sink state machine |
| Non-atomic counts, owner-thread frames | Runtime with plain `add`/`sub`, single-owner design |
| Shutdown joins before reporting success | `sink_close` refusal, then `tokio_provider::shutdown` join |
| No Ashe frame is resumed from a provider thread | Provider notifies the sink only |
| Allocation failure aborts | Null checks in runtime call sites |

The right-hand column is an implementation choice and may change if the left-hand guarantee and its tests still hold.

## 7. Which responsibilities a replacement could realistically take

- **Candidates for substitution, once a contract exists and a second implementation passes section 8:** the C ready queue (`io_runtime.c`), the sink state machine (`io_bridge.rs`), the provider driver thread and runtime (`tokio_provider.rs`), and the allocator behind a fixed set of symbols.
- **Coupled to LLVM and not replaceable without a backend change:** frame layout and suspension (`llvm.coro.*`), taskgroup emission, drop glue, and retain/release emission.
- **Semantic, not a component:** the ordering rules, the cancellation rules, the ownership rules, and the non-atomic count rule.

No responsibility is demonstrated to be substitutable. The candidates above become substitutable only after a second implementation passes the tests in section 8.

## 8. Conformance tests required before any substitution

Existing tests that a replacement must pass unchanged: `async_child_errors.rs`, `async_external_wakeup.rs`, `async_frame_liveness.rs`, `async_capture_ownership.rs`, `tokio_cancellation_scale.rs`, `async_io1_benchmark.rs` for wakeup and idle behavior, and `tokio_provider_tests.rs::owner_close_waits_for_cancel_ack_and_operation_retirement` for pending-timer shutdown ordering. That existing test verifies close refusal while the operation is pending, retention of the driver, cancellation acknowledgement and retirement before a successful close. Do not duplicate it.

Tests missing today, which a contract would require:

1. Duplicate and late notifications under concurrency (section 4.3), as a stress test against the sink.
2. Cancellation idempotence for each terminal state (section 4.4), as a direct test of `operation_cancel`.
3. Zero-size and overflow boundaries for every allocation site (section 5.3 and 5.4), not only the two sites audited here.
4. Alignment of allocated values (finding M1).
5. Out-of-memory abort behavior, tested with an injected allocator failure.

## 9. Decisions and owners

- **CORE:** confirm the semantic guarantees in section 6, and decide the migration question in section 4.2 before any scheduler change.
- **IO:** decide whether the sink ABI and the queue ABI are the boundary; decide whether the process-wide `REGISTRY` must be scoped before a second provider exists; review findings S1 and S2.
- **AI-Native:** no change. Syntax is outside this document.
- **CI/CD:** run the existing async suites and the missing tests of section 8 on any candidate, and verify which link is selected.

## 10. Next steps (each a separate change, none authorized here)

1. Document the alignment guarantee (M1), documentation only.
2. Write the missing tests in section 8 against the current implementation, to measure today's behavior before any change.
3. Review by CORE and IO of sections 4 and 6.
4. Only after review: a measured experiment with a second executor or allocator behind the same symbols.
