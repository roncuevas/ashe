# A3-IMPL-01: requirements (not implemented, not authorized)

Production version of variant D from [`A3_OWNERSHIP_CLEANUP_STUDY.md`](A3_OWNERSHIP_CLEANUP_STUDY.md):
retire consumed owners from later cancellation tails and reuse one frame slot for awaited futures.
Variant D is the preferred candidate, not an approved design. Variant C is excluded.

## Invariant

At most one awaited future that needs the shared slot is pending per frame. An owner is
registered after its operand is evaluated and consumed before anything else is registered.

1. State that argument for every lowering that produces `await`, not only the sequential case.
2. Make the compiler check it: registering the slot while it is occupied must be reported as an
   ownership invariant error, with a unit test that reaches that error.
3. Never share storage between resources whose lifetimes can overlap. Bound futures,
   `async const` children and held temporaries keep their own slots.

## Obligations on the destroy path

The prototype patch predates A3-FIX-02 and must be rewritten, not applied.

- The destroy path walks `frame_obligations`, which records each owner's type, slot and flag at
  registration. A shared slot registered once per `await` would leave several obligations over
  one flag, each with a different future type; the newest one would release whatever is live.
  Record the slot's obligation once, or show that the release is identical for every future
  type that can occupy it.
- Release a live awaited future before every other owner on both paths, as today.
- Retiring an owner must not change tails already emitted, nor `frame_obligations`.

## Verification

- C7 with no tolerance: nested awaits, branches, loops, futures bound to names, errors caught
  and propagated, taskgroups, `unsafe` blocks, destruction of suspended frames and
  cancellation through the real runtime; same number and order of releases, ASan and UBSan.
- A negative control: a mutant that drops an obligation must fail the tests.
- No coroutine frame grows on the measured fixtures.
- Conclusive C6 and C8 on the relevant workloads: enough paired rounds on a quiet host for the
  95 % interval to be entirely on one side of 1.10.
- This unit is not required to satisfy C1–C5 on its own.

## Related open defect

`break` and `continue` inside an `unsafe` expression leak pending temporaries (#163). It is
independent of the shared slot, but C7 cannot be claimed for those paths while it is open.
