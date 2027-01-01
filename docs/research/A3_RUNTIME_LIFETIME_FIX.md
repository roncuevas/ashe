# Runtime lifetime lock for external wake propagation (#214, #129)

Fix for the use-after-free described in [`A3_RUNTIME_RACE.md`](A3_RUNTIME_RACE.md).
Measured on `main` `8598edd` plus this change; macOS ARM64, clang 22.1.8.

## Design

Each runtime (its root queue) has one `wake_lock`. It guards every *registration*: the
pair `waiter` (on the awaited slot) and `registered_on` (on the waiting slot), which
name each other.

| Where | What it does under the lock |
| --- | --- |
| `propagate_task_progress` | the whole propagation, including every hop through raw group pointers |
| `ashe_io_prepare_park` | registers, dropping any previous registration of either side |
| `ashe_io_queue_destroy` | `withdraw_group`: drops every registration naming a slot of the group |

Without the lock the producer can be inside a group being destroyed. Without the
withdrawal a later wake can still reach a destroyed group. Both are needed: a test
fails if either is removed.

No reference counting, no generations, no ABI or compiler change, no lock shared
between runtimes. `wake_lock` is initialized only on roots.

### Lock order

`wake_lock`, then group mutexes; of two group mutexes, the child's before its parent's.
No path takes a `wake_lock` while holding a group mutex (`prepare_park` releases its
own group's mutex first).

### Invariants

| Invariant | Why it holds | Evidence |
| --- | --- | --- |
| A producer never touches a destroyed waiter | it reads the registration and uses it inside one critical section; destroy withdraws in the same lock before freeing anything | forced-order tests; inspection |
| A group is not destroyed while a protected access is in progress | `withdraw_group` blocks on the lock | `destroy_during_wake` |
| The lock outlives its users | it lives in the root; a producer has not retired its operation in the group it starts from, that group cannot finish destroy, and the root is destroyed after its children | inspection (producer contract of the IO1 report) |
| Registration is synchronized | written only under `wake_lock` | TSan; inspection (no whole-slot assignment exists) |
| No lost notification | the slot is marked ready under the group mutex before propagation; `prepare_park` reads the awaited state and registers inside `wake_lock`, so a propagation runs either before the read or after the registration | `stress`; inspection |
| No deadlock | one order; propagation takes only group mutexes, calls no user code and does not wait on conditions | scenarios run under `alarm(120)` |
| Each resource destroyed once | destroy paths are unchanged; the lock is destroyed once, with the root | ASan |
| Cancellation contract unchanged | cancel callbacks and bridge calls run outside `wake_lock` | `cancel_callback_joins_during_wake`; full suite |

Reentrancy: the lock is not recursive and propagation does not re-enter it (recursion
uses `propagate_locked`). The only test hook inside it is compiled with
`ASHE_IO_TESTING`.

Concurrent destruction: a group is destroyed by its owner thread only, and children
before parents; producers never destroy.

## Tests

`crates/ashe-cli/tests/async_runtime_lifetime.rs` builds the runtime with
`fixtures/runtime_lifetime.c` under ASan+UBSan and TSan at `-O0` and `-O2`.

| Scenario | Removing the withdrawal | Removing the lock | Runtime of `main` |
| --- | --- | --- | --- |
| `destroy_during_wake` | passes | fails | fails |
| `destroy_before_wake` | fails | passes | fails |
| `destroy_after_waiting_again` | fails | passes | fails |
| `cancel_waiter_during_wake` | passes | fails | fails |
| `cancel_callback_joins_during_wake` | passes | passes | passes (control against holding the lock across a callback) |
| `independent_runtimes` | passes | passes | passes (control against a global lock) |
| `stress`, `stress_runtimes` | fail | fail | fail |

The `main` column adds only the test hook; its failures are `heap-use-after-free` reports
from AddressSanitizer at `-O0`. A global-lock mutant fails `independent_runtimes`; holding the lock across
cancellation reaches the alarm.

`destroy_after_waiting_again` also fails when `register_waiter` does not drop the
previous registration.

The earlier unforced counts on the original program (7 aborts, 5 hangs and 1 TSan
report in 4000 runs) are 13 failures of different kinds, **not 13 races**.

Final check on the original program (`run.sh`, 8 parallel, host load above 70):

| Runtime | Forced order, ASan | Unforced runs, TSan | Abort | Hang | TSan race |
| --- | --- | --- | --- | --- | --- |
| `main` | use-after-free 20/20 | 4000 | 6 | 0 | 6 |
| this change | use-after-free 0/20, clean 20/20 | 4000 | 0 | 0 | 0 |

The two batches ran one after the other.

## What this closes

- **#129**: its report and acceptance (a forced-order test, TSan clean after the fix,
  Linux and macOS) are covered; see the Linux section.
- **#214**: the unforced control on `main` produced reports with the issue's signature:
  the 4-byte read at `wake_task_waiter` line 421 against the write at
  `ashe_io_queue_finish` line 1125, under the same mutex identity (3 saved reports). That
  is a later run with the same functions and lines, **not the original trace**. The forced
  order does not produce it (under TSan it aborts 20 of 20, locking a destroyed mutex),
  so the cause stays inferred: the address of a destroyed group is reused while the
  producer still holds it. With the fix, 0 reports in 4000 runs.

The evidence supports closing both after integration and verification on `main`, with
that caveat recorded on #214; no separate follow-up is needed unless the report returns.

Neither issue should be closed before the change is integrated and verified.

### Gates

Formatting, Clippy, workspace tests (1520 passed, 0 failed, 6 ignored, in Debug and in
Release), sanitizer lanes in both profiles, benchmark harness, architecture checks,
packaging and archive verification. Linux runs in CI only; local Docker is unusable.

## Performance

[`experiments/a3_runtime_race/perf/`](experiments/a3_runtime_race/perf/): the runtime
alone with a stub bridge, `-O2`, base and candidate interleaved over 9 rounds, ratios
paired by round. The host had a load average between 40 and 80, so tails are noisy.

| Measure (candidate / base) | Ratio, median | Note |
| --- | --- | --- |
| Completion on the owner thread, p95/p99 | 1.00 | 1 µs clock resolution |
| External producer to owner resumed, p50/p95/p99 | 1.00 / 1.08 / 1.00 | paired range 0.5–4.7; no finding either way |
| **Throughput, 2 / 4 / 8 producers on one runtime** | **0.61 / 0.62 / 0.46** | regression |
| Throughput, 1 producer | 0.98 | |
| Independent runtimes, 1 / 2 / 4 / 8 | 0.93 / 1.01 / 0.99 / 0.90 | wakes per second |
| Mass cancel, 1000 / 4000: cancel | **1.15 / 1.16** | 124 µs against 108 µs for 4000 |
| Mass cancel, 1000 / 4000: destroy | 1.09 / 1.09 | |
| Maximum RSS, 4000 groups | 1.06 | 16 bytes per slot, and an unused mutex in non-root queues |

The `mass_cancel` teardown that produced these rows completed operations after
destroying the waiters' groups, which on the runtime before the fix is the
use-after-free itself. It ran after both timed intervals. The teardown is removed and
a later `mass_cancel` run of both sides, clean under ASan and UBSan, gave the same
cancel ratios (1.15 / 1.16) and destroy ratios of 1.08 / 1.11, on a loaded machine
with wide per-round ranges.

At `-O0` (7 rounds) the direction is the same: 4 and 8 producers 0.60 and 0.42.

**Cause of the regression.** Producers that completed operations of one runtime used to
propagate in parallel, each under its own group mutexes. They now serialize.

**Reach.** The compiler emits no call to `ashe_io_wake_complete` or
`ashe_io_wake_cancelled`, and the Tokio provider completes on the owner thread
(established by reading the code, not by a stress run). Only C fixtures and the
benchmark reach concurrent producers. Owner-thread completion also takes the lock,
uncontended.

### Alternatives, measured on the same harness

| Variant | 8 producers | 1 producer | Mass cancel 4000 (cancel) | Assessment |
| --- | --- | --- | --- | --- |
| A. mutex (this change) | 0.42–0.46 | 0.94–0.98 | 1.16–1.18 | simplest argument |
| B. read/write lock, propagation shared | 0.81 | 0.88 | 1.30 | recovers most contention, costs cancel and single producer; concurrent updates of registrations need an argument beyond the tests that pass |
| C. owner thread skips the lock | 0.46 | 0.98 | 1.16 | no gain; rejected |

A smaller improvement, not measured: allocate the lock only for roots. Generations or
counted waiter handles were not explored; they exceed the approved scope.

### Tokio provider, end to end

`tokio_scale` (compiled Ashe programs, real bridge, `-O2`), timer delay 0, instrumentation
off, three interleaved runs of five samples per side, 1 to 10000 operations, concurrent
and sequential. Paired medians of candidate over base stay within 0.96–1.04 for owner
span, process CPU and peak RSS. Single-operation runs vary up to 1.3 between runs, on
both sides of 1. No regression found. This exercises owner-thread completion only.

## Accepted cost

The owner accepted the regressions above for this change only. It does not change Ashe's
performance criteria or the A3 thresholds. The follow-up is
[`A3_RUNTIME_WAKE_CONTENTION.md`](A3_RUNTIME_WAKE_CONTENTION.md) (#234).

## Linux

CI runs the scenarios on Ubuntu 24.04 and Fedora 44: ASan+UBSan and TSan, `-O0` and
`-O2`, 50 stress rounds. It also runs the Tokio provider tests.

**Deterministic reproduction on Linux.** A temporary branch ran the same scenarios
against `main`'s runtime plus the test hook (CI run 53104876729, not merged). On both
distributions, under ASan+UBSan at `-O0`, the six lifetime scenarios failed with
`heap-use-after-free` and the two controls passed. Under TSan at `-O0`,
`destroy_during_wake` and `cancel_waiter_during_wake` reported `heap-use-after-free`;
`destroy_before_wake` and `destroy_after_waiting_again` failed the fixture's check that no
wake reaches the destroyed waiter; `stress_runtimes` reported on both, `stress` on Fedora
only. `-O2` did not run in the control: the test stops after the first optimization level
with failures. With the fix, every scenario passes at both levels.

Not done on Linux: the 4000-run stress of the original program, and any performance
measurement.

## Limits

- The perf numbers are macOS only.
- The interleaving is forced for the reproduced paths, not exhaustively explored.
- Producer retirement ordering is a contract, not checked by the runtime.
