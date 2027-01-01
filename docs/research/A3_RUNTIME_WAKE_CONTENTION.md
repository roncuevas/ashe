# Performance debt: concurrent wake contention in the async runtime

A separate, unscheduled optimization unit. **Nothing here is implemented or chosen.**

## Status of the cost

The owner accepted, for #233 only: throughput −39%, −38% and −54% with two, four and
eight external producers on one runtime, and 15–16% longer mass cancellation. This does
not change Ashe's general performance criteria or the A3 thresholds C1–C8.

The cost still matters: Ashe must keep interoperating with external providers and
runtimes, even though the compiler emits no concurrent external producer today.

## Baseline and measurements

Runtime alone with a stub bridge, `-O2`, macOS ARM64, clang 22.1.8, 9 interleaved
rounds, ratios paired by round, host load average 40–80.
Harness: [`experiments/a3_runtime_race/perf/`](experiments/a3_runtime_race/perf/).

| Measure | `main` (median) | Lock, ratio | Read/write lock, ratio |
| --- | --- | --- | --- |
| 1 producer, wakes/s | 6.5 M | 0.94–0.98 | 0.88 |
| 2 producers | 3.9–4.5 M | 0.61–0.69 | 0.75 |
| 4 producers | 1.8–1.9 M | 0.59–0.62 | 0.70 |
| 8 producers | 1.3 M | 0.42–0.46 | 0.81 |
| Independent runtimes 1–8 | 2.4–5.7 M | 0.89–1.01 | 0.89–0.92 |
| Mass cancel 4000, cancel | 108–113 µs | 1.15–1.18 | 1.30–1.31 |
| Mass cancel 4000, destroy | 420–450 µs | 1.07–1.09 | 1.20–1.22 |
| Maximum RSS, 4000 groups | 5.5 MB | 1.06 | 1.15 |

**Observed contention.** On `main` producers of one runtime propagate in parallel under
separate group mutexes. The runtime lock serializes them, so throughput falls as
producers are added. This is explained from the code and the measurements; no lock
profiler was run.

## Safety invariants any replacement must keep

1. A producer never touches a group that is destroyed or being destroyed.
2. A registration and its use are one critical section with respect to destroy.
3. The synchronization object outlives every user.
4. `waiter` and `registered_on` change together; none survives its group.
5. No notification is lost between the readiness check and registration.
6. One lock order; no lock held across user code, bridge calls or blocking waits.
7. Nothing shared between independent runtimes.
8. The cancellation contract is unchanged; each resource is destroyed once.

## Read/write lock variant

Propagation takes the lock shared; registration and destroy take it exclusive. It passed
the lifetime scenarios under ASan/UBSan and TSan, 300 rounds. It is **not** accepted as
the future design: propagation also drops registrations while holding the lock shared, and
the argument that the awaited group's mutex serializes those writes has only test support.
Writer starvation was not examined. Cancel and single-producer costs are higher.

## Other directions, not measured

- Write registrations only under exclusive access, deferring their removal from propagation.
- Allocate the lock for roots only (memory, not contention).
- Generation-checked waiter handles or per-group pinning counts instead of one lock.
  These change the runtime's architecture and were outside the approved scope.
- Skipping the lock on the owner thread was measured and gave no gain.

## Limitations of the measurements

- macOS only; no Linux numbers.
- A synthetic harness: producers spin with `sched_yield` and complete prepared batches.
- The host was shared and loaded. A later repetition at load 27–51 was unusable for
  contention (the `main` single-producer figure fell to 1 M, ratios 0.16–8); its
  cancellation ratios agreed (1.16 and 1.31).
- The contention figures above predate per-sample output validation in the runner, which
  now rejects stderr, a wrong metric set or a wrong count of verified waiters. No quiet
  window was available to repeat them with it.

## Conditions for taking this up

A real workload with concurrent external producers on one runtime, or a C7 measurement
that shows the cost. Start by reproducing this baseline on an idle host.
