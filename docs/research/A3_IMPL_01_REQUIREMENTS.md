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

## Destroying the future held by the shared slot

Read in the code of `f02fa0d2`. Nothing below is implemented.

| Aspect | Current representation |
| --- | --- |
| Type | `Type::Future(output, failure)`; only calls create it (`ashe-semantics/src/analyzer/calls.rs`) |
| Storage | One `ptr` to the coroutine frame, 8 bytes, for every output and failure type |
| Promise, inside the frame | `%ashe.promise.<T>`: complete, failed, consumed, result `T`, error, cancel, one more flag |
| Initialization state | An `i1` owner flag per owner, set at registration |
| Destroy | One drop glue function per future type, all with the same body: load the frame, call `@ashe_runtime_future_destroy` |
| Result and error | Released by the destroyed coroutine's own promise cleanup (`emit_async_promise_cleanup`), which knows `T` |
| Transfer | `await` of a moved future stores `consumed = true`; otherwise it retains the result |

So the owner does not need the concrete type to destroy a future: `llvm.coro.destroy` runs the
destroy function stored in the frame, and that function releases the typed result and error.
This holds only for **destroying**. Cancelling a child needs the type: the cancel helper
addresses the promise's cancel field, whose offset depends on `T`. The await temporaries are
never `async const` children.

### Alternatives

| Alternative | What it adds | Assessment |
| --- | --- | --- |
| A. One destroy obligation for the shared slot | Nothing at run time | Candidate. The frame already dispatches by type |
| B. Obligation plus a discriminant of the active future | A frame byte and a switch | Every arm would call the same function; it adds state that can go stale |
| C. Destroy descriptor stored with the value | A pointer per slot | Duplicates the destroy function that the coroutine frame already holds |
| D. Separate slots | Keeps today's growth | Required wherever equivalence is not proven: children, held temporaries, any future kind with owner-side teardown |

A is not selected yet. It needs every proof below; if one fails, use D for that case.

| Reuse must not | Required proof |
| --- | --- |
| Run the wrong destructor | A test that fails if drop glue bodies differ between future types; a mixed `Int`, `String` and `Array` sequence in one slot |
| Free a future twice | The owner flag is cleared at consumption and checked by every release; ASan |
| Omit the live future | Suspend and destroy at each `await` of a sequence; leak registry; the obligation-dropping mutant |
| Use stale type information | The slot's recorded type must not drive anything but destruction: result loads and retains use the `await` expression's type |
| Change the destruction order | The obligation is recorded once, so its position no longer says it is newest: release it first explicitly, and compare traces |
| Lose obligations of paths already emitted | Tails emitted earlier and `frame_obligations` entries are not edited when an owner is retired |
| Hold a child | Registering an `async const` child in the slot is an ownership invariant error |

### Rust, for comparison

At `rust-lang/rust` 543beefe, the coroutine transform keeps each saved local typed. It overlaps
storage only for locals that are never live together (`compute_storage_conflicts`,
`compiler/rustc_mir_transform/src/coroutine/layout.rs`), and builds drop paths from MIR `Drop`
terminators per suspension state (`coroutine/drop.rs`, `elaborate_drop.rs`), so the state acts
as the discriminant of alternative B. Ashe differs in one respect: the value in the slot is a
handle whose destructor travels with it, closer to dropping a `Box<dyn Future>` through its
vtable.

## Related defects

#166, #167 and #174 are fixed. #174 does not change variant D's argument: bound futures and
children keep their own slots. It adds two requirements:

- A child is identified by its place in the group, not by the name that declared it. The
  "never hold a child" check must use the current owner.
- A moved source has a cleared flag and must never be registered in the shared slot.

See [`A3_FIX_05_FUTURE_OWNERSHIP.md`](A3_FIX_05_FUTURE_OWNERSHIP.md). Variant D remains blocked
until the owner authorizes it.
