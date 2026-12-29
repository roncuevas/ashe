# A3: comparative study of ownership, cleanup and lifetimes, and A3-PROTOTYPE-01

Status: **research and an isolated prototype for owner review.** No compiler code on `main`
changes. Nothing here selects the A3 representation, changes destruction order as language
semantics, or authorizes A3-PROTOTYPE-02/03, A4, A5, A8 or A13.

Baseline and measured compiler: `origin/main` at `aaaebccd` (A3-FIX-01 integrated). The variant
test suites ran on `b69abf55`, a later `main` with no change to `ashe-codegen-llvm`, `ashe-ir` or
`ashe-semantics`. Measured 2026-12-28.

State of the related units on `origin/main`: A2-REPRO (#138, #143), A3-OPTIONS (#145) and
A3-FIX-01 (#151, issue #147 closed) are integrated. A4, A5, A8 and A13 are not started.

## 1. Summary

- **Where the cost came from.** For sequential `await`s of `Int`, one frame slot and flag per
  awaited future, plus never retiring consumed owners, explain the quadratic IR and most of the
  Release build time. With one slot for awaited futures (variant D), `async_call_int` n=200
  builds in Release in 0.77 s instead of 25.19 s, and in Debug in 0.41 s and 96 MiB instead of
  3.18 s and 576 MiB.
- **Retiring owners alone (B) is not enough.** It makes `Int` IR linear, but the optimized
  resume function is the same size as on `main` and Release time barely moves.
- **What the prototype does not fix.** Live owned values stay quadratic (drop-site exponent
  1.95), as do synchronous `try` and early `return`. That needs sharing, which is
  A3-PROTOTYPE-02. C1–C5 are therefore not all met.
- **Variant C is rejected**: it grows coroutine frames and fails one test.
- **Two defects found, not fixed** (F2, F3): each leaks one allocation on a narrow path through
  `unsafe` expression blocks. F2 also affects owners added by A3-FIX-01.
- **Recommendation:** fix F2 and F3, then productionize D, then prototype a shared drop graph
  with owners expressed in the typed IR.

## 2. Ten reference languages

Sources were read at the commits below. "Implemented" means found in the source or in the
project's own current documentation; nothing was built or benchmarked, so no performance claim
of any of these projects is taken as evidence here.

| Language | Commit | What it does about cleanup and lifetimes | Where |
|---|---|---|---|
| Rust | [`543beefe`](https://github.com/rust-lang/rust/tree/543beefebe9b92570125380e9bdbdd8b0cf55ad1) | MIR `DropTree` hash-conses drop nodes by `(next, local)`, so exits that share a suffix share blocks; unwind and coroutine-drop paths are separate trees. Drop elaboration classifies each drop as `Dead`, `Static`, `Conditional` or `Open` from maybe-initialized dataflow over move paths, and creates flags only where needed. Coroutine layout saves only locals that require storage across a suspension and overlaps those whose storage does not conflict. | `compiler/rustc_mir_build/src/builder/scope.rs`, `rustc_mir_transform/src/{elaborate_drops.rs,elaborate_drop.rs}`, `coroutine/{layout.rs,drop.rs}` |
| Swift | [`6228f666`](https://github.com/swiftlang/swift/tree/6228f6664b2322eb531f7f50b416650618600585) | Ownership SSA: each owned value has exactly one lifetime-ending use on every path, checked by the verifier. Three lifetime classes: strict (`~Copyable`, `deinit` at consume or scope end, reverse declaration order), lexical (bounded by *deinit barriers*) and optimized (eager-move types may end at last use). | `docs/SIL/Ownership.md`, `lib/SIL/Verifier/LinearLifetimeChecker.cpp`, `lib/SILOptimizer/Mandatory/MoveOnly*` |
| Goose | [`55c1b442`](https://github.com/aardappel/goose/tree/55c1b442f617f9d57e5a05b0d0d897b94e636b23) | No heap, no reference counting and no destructors: dynamic values live on compiler-assigned data stacks freed at scope exit, and lifetime rules reject references that outlive their owner. Non-nested lifetimes move to pools. | `README.md`, `docs/goose_spec.md` |
| Mojo | [`30aec897`](https://github.com/modular/modular/tree/30aec897270c00b3b7bc170343e2c6c69153fc2e) | Destruction as soon as possible after last use, including intermediates inside one expression; the last use is found at compile time and references extend lifetimes. `explicit_destroy` types opt out of implicit destruction. | `Mojo/docs/site/manual/lifecycle/death.mdx`, `mojo/proposals/{value-ownership,lifetimes-and-provenance}.md` |
| Nim | [`ec37ba09`](https://github.com/nim-lang/Nim/tree/ec37ba09b7a9c2c22e4972b04245a9b79d1ed8ce) | ARC/ORC with `=destroy`, `=copy`, `=sink`, `=wasMoved`. `injectdestructors` rewrites the AST before any backend; an optimizer removes `wasMoved(x); destroy(x)` pairs; cursor inference elides copies; `--expandArc` prints the result. ORC adds a cycle collector. | `doc/destructors.md`, `compiler/{injectdestructors,optimizer}.nim`, `doc/mm.md` |
| Zig | [`f914f9f6`](https://codeberg.org/ziglang/zig/src/commit/f914f9f602d802e16356f9d32b76406a7ac0b3f2) | `defer`/`errdefer` run in reverse order; allocators are explicit. `AstGen` emits a `defer` instruction at each exit that points to one shared ZIR body, and `Sema` analyzes that body again at every exit, so the sharing does not survive into the typed IR. | `lib/std/zig/AstGen.zig` (`genDefers`), `src/Sema.zig` (`.defer`) |
| C / Clang | [`d7cb7b5d`](https://github.com/llvm/llvm-project/tree/d7cb7b5d731d6cf70fac864dba6cd7efc8f1d7f1) | ISO C has no destructors; `__attribute__((cleanup))` is a GNU/Clang extension; RAII is C++. Clang keeps an `EHScopeStack` and threads every exit through one cleanup block per scope, then dispatches with a `cleanup.dest` selector `switch` that collapses to a branch when it has one destination. | `clang/lib/CodeGen/{CGCleanup.cpp,EHScopeStack.h,CGCoroutine.cpp}` |
| Blood | [`3af1cf1f`](https://github.com/anomalyco/blood/tree/3af1cf1f1947cb27f66840dacbc04be06633fe11) | Documented: borrow checking without lifetime syntax, no hidden reference counting, `linear` types released exactly once, `defer`/`errdefer`, arenas. Tasks are scoped and cancellable on a pool of OS threads or deterministic VM fibers; the documentation lists waits that cancellation does not wake. No stackless coroutine or drop-on-cancel IR contract was identified in what was read. | `docs/guide/{ownership,concurrency}.md`, `compiler/codegen/ownership.blood` |
| Rattle | [`3237c149`](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) | Research preview, unmaintained. Formal semantics on MIR; contracts become proof obligations; the borrow checker and proof generator are untrusted because the kernel checks their output; the source-to-MIR front end stays trusted. | `README.md`, `rattle/docs/THREAT_MODEL.md` |
| Ruby | [`db23b39a`](https://github.com/ruby/ruby/tree/db23b39add2c929c009a977b059156cbbe76e278) | Garbage collected. External resources are released by `ensure`, usually hidden behind block APIs (`rb_ensure(rb_yield, port, pipe_close, port)`). | `doc/language/exceptions.md`, `io.c` |

Issues consulted for the cost of coroutine frames: rust-lang/rust
[#62958](https://github.com/rust-lang/rust/issues/62958) (open, "Async fn doubles argument
size"), [#69826](https://github.com/rust-lang/rust/issues/69826) (open, tracking coroutine
memory use), [#52924](https://github.com/rust-lang/rust/issues/52924) (closed, "Generators are
too big"). Their titles and state were checked; they show that precise storage liveness in
coroutines is still being worked on even where the design exists.

### Design proposals versus implemented mechanisms

- Mojo's two documents under `proposals/` describe the design; the manual page describes the
  current behavior. Only the latter is cited as implemented.
- Blood's guide describes the language as shipped; only its ownership lowering file was
  sampled, so deeper claims about its backend are **not verified**.
- Swift's `OwnershipManifesto.md` is a proposal and is not used as evidence here.

## 3. Audit of Ashe

Paths are under `crates/`. "Confirmed" means executed or read in the code path named;
"hypothesis" and "potential" were not measured.

| # | Kind | Finding and root cause | Minimal example and impact | Reference | Candidate, risk, unit |
|---|---|---|---|---|---|
| F1 | Confirmed (A2, this study) | A consumed `await` future and released suspension owners stay in `owned_binding_order`; each registration clears `await_cleanup`, so each cancellation tail repeats every earlier one (`ashe-codegen-llvm/src/function_async.rs` `emit_await`, `function_core.rs` `register_owned_binding`) | n sequential `await`s: n(n+1)/2 drop sites, even for `Int` | Rust `DropStyle::Dead`; Nim `wasMoved`/`destroy` elision | Retire consumed owners and reuse the future slot (section 5). Risk: losing an obligation of the destroy path. A3-PROTOTYPE-01 |
| F2 | **Confirmed defect** | `unsafe_block` restores `owned_flags` and `owned_binding_order` on exit (`function_expressions.rs:393`), so the destroy path, emitted once at the end, omits every owner registered inside the block, including suspension owners added by #151 | `return one([1], unsafe { await zero() })`, frame destroyed while suspended: one live allocation. Cancellation is correct | Swift verifier (every path) | Keep an append-only list for the destroy path. Reachability: a started frame is normally completed before destruction, but the cancel helper can leave its loop when there is nothing to wait for (`module_emitter.rs`, `ensure_cancel_future_helper`). New correctness unit |
| F3 | **Confirmed defect** | `Statement::Return` drops bindings but not pending temporaries (`function_statements.rs:137`) | `one([1], unsafe { if true { return 5 }\n 2 })`, synchronous: one live allocation | Rust drop scopes for temporaries | Include pending temporaries in early exits as error routing already does. New correctness unit |
| F4 | Confirmed (A2) | One error tail per distinct live set (`function_errors.rs` `route_error`, `ErrorCleanupKey`); early `return`, `break` and `continue` emit their drops inline | n `try` with n owned locals: n(n-1)/2 sites | Rust `DropTree`; Clang shared cleanup with selector | Persistent cleanup graph. A3-PROTOTYPE-02 (not authorized) |
| F5 | Confirmed (code) | Ownership obligations are split: scope drops, `Move` and `Retain` come from `ashe-ir/src/ownership.rs`, but temporaries (`function_temporaries.rs`), drop-flag selection (`function_move_tracking.rs`), await ownership, `for-in` snapshots and taskgroup teardown are decided during emission | A4 cannot verify what the IR does not say: F2 and F3 are both invisible to the IR | Swift OSSA; Rust MIR; Rattle | Express owners, consumption points and suspension live sets in the typed IR. Large change; A3 then A4 |
| F6 | Potential (code) | An awaited, non-moved owned result is retained and then the future is destroyed, releasing the promise's copy (`function_async.rs:315-323`), also when the future is a temporary that nothing else can read | `const a = await g()` with `Array<Int>`: one retain/release pair per `await` | Nim `=sink`; Swift `move_value` | Transfer out of a consumed temporary future. Risk: repeated awaits must still copy. Measure first. A3 follow-up |
| F7 | Hypothesis | Drop flags for synchronous code are chosen by **name**, function-wide (`function_move_tracking.rs` `move_sources`) | A shadowed name moved once may give unrelated bindings a flag | Rust move paths | Key by binding. Not measured |
| F8 | Potential (code) | In `async` functions every owned binding gets a flag, even when its state is static (`register_owned_binding`) | Flags and checks that the optimizer may or may not remove | Rust `Static`/`Dead` | Needs a dataflow over the IR; prefer F5 first |
| F9 | Open (A2) | LLVM backend time is superlinear on the coroutine resume function even with linear IR | `async_call_int` Release n=100 to n=200 | — | A13, not started |

Three things that must not be confused, and where Ashe stands:

| Notion | Question | Today |
|---|---|---|
| Ownership | Who must release? | IR for bindings; backend for temporaries, futures, snapshots |
| Initialization | Is there a value? | Runtime flag |
| Semantic liveness | Can it still be used? | Semantics (moves, borrows) |
| Storage liveness | Is the slot needed? | Left to LLVM; every async owner keeps a slot |
| Pending destruction | What must still run on this edge? | Recomputed per edge from emission order |

## 4. Techniques

| Technique | Source | Class | Why it fits or not |
|---|---|---|---|
| Retire consumed owners from the live set | Rust, Nim | **ADOPT NOW** (as its own production unit) | Removes work nobody can observe; no new representation; section 6 |
| Append-only destroy-path obligations; drop pending temporaries on early exit (F2, F3) | correctness | **ADOPT NOW** | Defects against "exactly once" |
| Owners and suspension live sets in the typed IR | Swift OSSA, Rust MIR | **PROTOTYPE** (A3-PROTOTYPE-02 input) | Gives one semantic authority independent of LLVM and something A4 can check |
| Hash-consed drop graph shared by exits | Rust `DropTree` | **PROTOTYPE** (A3-PROTOTYPE-02) | Targets F4; keeps order, since a node is `(local, next)` |
| Selector-based shared continuations | Clang | **INVESTIGATE** | Shares more than a tree but adds a dispatch and flag pressure in coroutine frames |
| Outlining drop sequences | Clang, A2 | **INVESTIGATE** | Cuts IR size; does not by itself cut work after inlining |
| `Dead`/`Static`/`Conditional` drop classification | Rust | **INVESTIGATE** | Removes flags; needs the IR dataflow of F5 first |
| Verifier for ownership paths | Swift, Rattle | **INVESTIGATE** (A4 design) | Progressive checks fit; full proofs do not |
| Move out of consumed temporaries (F6) | Nim, Swift | **INVESTIGATE** | Saves reference operations without moving any observable destruction |
| One frame slot for awaited futures | Rust coroutine layout | **ADOPT NOW** (with the row above) | The smallest instance of storage overlap, with a structural proof; largest measured gain |
| General storage overlap for values that never coexist | Rust coroutine layout | **INVESTIGATE** | Needs storage liveness over the IR |
| Escape analysis, stack or region allocation, grouped release | Goose | **DEFER** | Could be an optimization for non-escaping, trivially destructible data; needs representative workloads and A8 |
| Destruction as soon as possible | Mojo | **DEFER** | Changes observable destruction order; would need a language decision |
| `defer`-like user construct, `ensure` blocks | Zig, Ruby | **DEFER** | Ashe releases resources deterministically already; a user construct is a language decision (A8) |
| No heap / no destructors | Goose | **DISCARD** | Limits flexibility and contradicts resources with observable destruction |
| Mandatory GC or cycle collector | Ruby, Nim ORC | **DISCARD** | Excluded by Ashe's direction |
| Re-expanding cleanup at each exit | Zig Sema | **DISCARD** | It is what Ashe's error tails already do |
| Full proof system | Rattle | **DISCARD** for now | Out of proportion; its trusted-front-end boundary is the useful lesson |

## 5. A3-PROTOTYPE-01

Experimental patches in [`experiments/a3_prototype_01/`](experiments/a3_prototype_01/). They are
applied to a copy of the tree; the compiler on `main` is unchanged.

The list of registered owners has two consumers: the cancellation tails, emitted once per
suspension, and the destroy path, emitted once per function.

| Variant | Change |
|---|---|
| A | `main` |
| B | A consumed awaited future, a released suspension owner and a finished `for-in` snapshot leave the set used by **later cancellation tails**. The destroy path still walks the full list, so storage and earlier obligations are kept |
| C | B, and the consumed future is released without testing its flag (statically true there). The flag store stays, for the destroy path |
| D | B, and one slot and flag for all awaited futures of a function. Two are never live together: an owner is registered after its operand is evaluated and consumed before anything else is registered. A live one is always the newest, so both paths release it first |

Why retiring is safe: an owner is live only from its registration to its consumption, and the
code emitted in that interval (the poll loop and its cancellation tail) is emitted before the
retirement. Code emitted afterwards is reached only after consumption or without ever
registering the owner, so its flag is false there. A retired owner removes a check that could
never fire.

### Correctness (C7)

Full workspace suite per variant on macOS ARM64, Debug and Release (`main`: 1088 passed, 5
ignored; each variant tree adds the 5 cases of `extra_cases.rs` and 5 tests that `main` gained
since the baseline):

| Variant | Debug | Release |
|---|---|---|
| B | 1098 passed, 0 failed, 5 ignored | 1098 passed, 0 failed, 5 ignored |
| C | 1097 passed, **1 failed**, 5 ignored | 1097 passed, **1 failed**, 5 ignored |
| D | 1098 passed, 0 failed, 5 ignored | 1098 passed, 0 failed, 5 ignored |

The C failure is `float32_live_across_a_suspension_is_stored_in_the_async_frame`: the coroutine
frame of `hold` grows from 104 to 112 bytes because an extra pointer is spilled. Ownership is not
affected, but the frame is a measured property, so **C is rejected as written**. The likely cause
(without the flag test, LLVM forwards the stored future pointer and keeps it live across the
suspension) is a hypothesis; only the frame types were compared.

The 26 cleanup tests (21 from A3-FIX-01 and 5 new) also pass for B, C and D
under ASan and UBSan on macOS, with live-allocation checks. They cover normal completion, error
propagation, early return, caught errors, loops, branches, nested and bound futures, destruction
of suspended frames and cancellation tails. A mutant of B that also skips retired owners on the
destroy path fails at least 12 of them, so the suite discriminates the safety property.

Destruction order: B and C keep the relative order of the drops that remain. D moves the single
future slot, but releases a live awaited future first in both paths, which is where the newest
owner was before.

Limits: cancellation and destruction are driven through the IR harness; no external I/O
provider exercises them in a real run. The destroy-path gap F2 exists identically in all
variants.

## 6. Measurements

Fedora 44 aarch64 container on an Apple M1 Pro host (cgroup 6 GiB, no swap; each process limited
to 5 GiB of address space and 600 s), Clang 22.1.8, one `ashe --release` compiler per variant,
paired and shuffled rounds (7, 3 or 2 by build duration). 143 diagnoses succeeded, 934 samples,
one censored case. Full table: [`results/summary.md`](experiments/a3_prototype_01/results/summary.md);
raw data: [`results/results.jsonl`](experiments/a3_prototype_01/results/results.jsonl). Times are
medians. The VM was idle when the campaign started; the host was running other work.

| Fixture, n | Measure | A | B | C | D |
|---|---|---|---|---|---|
| `async_call_int` 200 | drop sites | 20503 | 603 | 603 | 404 |
| | LLVM IR KiB | 5823 | 593 | 578 | 534 |
| | Release build s / MiB | 25.19 / 302 | 21.72 / 291 | 21.55 / 291 | **0.77 / 99** |
| | Debug build s / MiB | 3.18 / 576 | 0.47 / 97 | 0.40 / 98 | 0.41 / 96 |
| `async_call_int` 100, Release | frame bytes / resume instructions | 1680 / 10218 | 1680 / 10218 | 1680 / 14961 | **888 / 4970** |
| `async_try_int` 200 | Release build s | 31.12 | 27.24 | 28.06 | **0.94** |
| `async_call_owned` 200 | drop sites | 40804 | 20904 | 20904 | 20705 |
| | Release build s / MiB | 65.84 / 551 | 67.81 / 543 | 83.04 / 545 | **31.46 / 347** |
| | Debug build s / MiB | 9.58 / 1862 | 3.38 / 594 | 3.34 / 585 | 3.31 / 585 |
| `async_try_owned` 200, Debug | build s / MiB | 17.30 / 3921 | 10.25 / 1889 | 11.78 / 1872 | 8.00 / 1867 |
| `async_call_owned` 100, Release | frame bytes | 4848 | 4848 | 4848 | 4064 |
| `async_call_int` 400, Debug | build | censored | 0.65 s | 0.62 s | 0.57 s |

- **Owners.** Drop flags initialized in `async_call_int` 200: 20710 (A), 810 (B, C), 412 (D).
  Largest cancellation tail: 200, 1, 1, 1. These are static counts in the IR; owners live at run
  time were not instrumented. The typed IR is identical in all variants: no variant touches
  `ashe-ir`, so its size was not a variable.
- **Debug frames.** `async_call_int` 100: 5744 (A, B), 6544 (C), 4856 (D). Frames were read only
  for n ≤ 100 and the runtime fixtures.
- **Executables** shrink or stay equal in B and D; the largest reduction is in Debug
  (`async_try_owned` 200: 6944 KiB to 5600 KiB with D).
- **Controls.** `sync_try_owned`, `early_returns` and the three taskgroup fixtures produce
  byte-identical LLVM IR in all four variants.
- **Uncertainty.** `results/summary.md` also gives same-round ratios to A with a 95 % bootstrap
  interval. A comparison passes the 10 % gate only if the whole interval is at or below 1.10, and
  fails only if it is entirely above; fewer than 3 pairs is inconclusive. Under this rule **no
  comparison fails and many are inconclusive**: build time 13 of 35 (B), 14 (C), 10 (D).
- **Runtime.** Three workloads of 2,000,000 iterations (success, error and early-exit paths), in
  Debug and Release. Run time within the gate: 3 of 6 (B), 3 of 6 (C), 5 of 6 (D); the rest are
  inconclusive (for example `runtime_success` Release C: 1.084, interval 0.984–1.165). Run RSS is
  within the gate everywhere, at 1.75 MiB. Cancellation is not exercised at run time.
- **The censored case.** `async_call_int` 400 Debug on A: Clang died on a signal at 4.98 GiB
  peak RSS. The driver labels it `censored_process_memory_inferred`. Whether the 5 GiB process
  limit or the 6 GiB cgroup limit fired was not determined (cgroup counters are cumulative).

## 7. Criteria C1–C8

| Criterion | B | C | D |
|---|---|---|---|
| C1 async drop exponent ≤ 1.1 | `Int` 0.99 yes; owned 1.94 **no** | same | `Int` 0.98–0.99 yes; owned 1.95 **no** |
| C2 `sync_try_owned`, `early_returns` | **no** (IR unchanged) | **no** | **no** |
| C3 IR-byte exponent ≤ 1.2 | `Int` 0.96 yes; owned 1.85 **no** | same | `Int` 0.96 yes; owned 1.87 **no** |
| C4 grid independent of n | **no** (52 sites per live value at n=50) | **no** | **no** |
| C5 Debug RSS | `async_try_owned` 200: 1.84 GiB **no** | 1.83 GiB **no** | 1.82 GiB **no** |
| | `async_call_int` 400 builds (127 MiB); `async_try_int` 400 not measured | same | same |
| C6 build p50 not > 10 % worse | **not established**: 13 of 35 inconclusive, none demonstrably worse | **not established**: 14 inconclusive; `async_call_owned` 200 Release ratio 1.26 on only 2 pairs | **not established**: 10 inconclusive, none demonstrably worse |
| C7 semantics | suite passes; cancellation driven by the IR harness, not by a real provider | **fails** a frame test | as B |
| C8 runtime and RSS | RSS within; run time **not established** (3 of 6 inconclusive); cancellation not measured | same, 3 of 6 inconclusive | RSS within; run time **not established** (1 of 6 inconclusive); cancellation not measured |

The A2 criteria judge a full A3. This prototype addresses one of its two causes and does not
claim C1–C5 beyond the `Int` fixtures. Closing C6 and C8 needs more rounds on a dedicated host;
the large `Int` speedups of D are far outside the noise and do not depend on that.

## 8. Relation to A13

The A2 baseline attributed Release time to the LLVM coroutine backend. D shows that part of
that input was Ashe's own:

| `-O3`, seconds | A | B | C | D |
|---|---|---|---|---|
| `async_call_int` 200, MachineScheduler | 9.70 | 9.76 | 9.77 | below the reported passes |
| `async_call_int` 200, CoroSplit | 0.79 | 0.76 | 0.79 | 0.03 |
| `async_call_int` 200, optimizer only | 5.41 | 3.34 | 3.47 | 0.24 |
| `async_call_owned` 200, Machine code sinking | 26.22 | 19.93 | 21.34 | 6.26 |
| `async_call_owned` 200, MachineScheduler | 17.49 | 19.29 | 20.25 | 5.99 |
| `async_call_owned` 200, CoroSplit | 5.97 | 3.93 | 5.55 | 1.53 |

`async_call_int` under D goes from 0.55 s (n=100) to 0.77 s (n=200). `async_call_owned` under D
still goes from 4.28 s to 31.46 s, a superlinear growth that this study does not attribute:
those programs keep n values live across n suspensions, so both Ashe's per-edge drops and the
backend's cost on large frames are present. A13 should measure after the awaited-future slot is
in production, or it will optimize for an input that is about to change. No LLVM pass was
disabled and A13 was not started.

## 9. Risks and limitations

- D relies on "at most one awaited future is live". It holds for the current lowering and is
  exercised by nested, bound, looped and branching cases, but it is not asserted by the
  compiler. A production version needs that assertion and a test that fails if it breaks.
- D changes which slot holds a future; anything that reads frame layout (the frame tests,
  debug info) must be rechecked.
- One host, one toolchain, one architecture. No native Linux and no x86_64 measurement.
- Fixtures are synthetic factorials with up to 400 sequential `await`s; typical programs are
  far smaller, where differences are small (see the n=10 rows).
- Short builds are noisy; several p95 values are far above their medians. Some large cases have
  only 2 or 3 samples.
- F2 and F3 exist in every variant. Destruction order is an implementation characteristic that
  no fixture characterizes for all exits (A5).
- Swift, Blood and Rattle were sampled, not audited; no reference compiler was built.

## 10. Discarded alternatives

- **Removing retired owners from the whole list.** Loses the destroy-path obligation; the
  regression suite fails on this mutant.
- **Reusing flags or slots across bindings in general.** Needs storage liveness that the
  backend does not compute; only the awaited future has a structural proof.
- **Clearing `await_cleanup` on retirement.** Not needed for correctness (a cached tail only
  checks flags that are false) and would emit more tails.
- Representation-level alternatives are in section 4 and in
  [`A3_CLEANUP_OPTIONS.md`](A3_CLEANUP_OPTIONS.md).

## 11. Recommendation

1. **A3-FIX-02**: correct F2 and F3. They are ownership defects and any A3 design must keep
   the obligations they show are missing.
2. **A3-IMPL-01**: productionize variant D (retire consumed owners and reuse one slot for
   awaited futures). It is small, needs no new representation, keeps destruction order and
   removes the largest measured cost for scalar `await` chains. Do not include C.
3. **A3-PROTOTYPE-02**: owners and suspension live sets in the typed IR, with drops shared as
   a hash-consed graph of `(owner, next)`. This is the only measured route left for C1–C5 on
   owned values and synchronous exits, and it gives A4 something to verify.

This does not select the A3 representation. It fits Ashe's direction: no collector, no new
syntax, the semantic authority moving into Ashe's IR instead of depending on LLVM to remove
work.

## 12. Proposed independent units

| Unit | Scope | Depends on | Acceptance |
|---|---|---|---|
| A3-FIX-02 (P0) | F2 and F3: destroy path keeps every owner; early exits drop pending temporaries | — | Probes of section 3 fail before and pass after; C7 |
| A3-IMPL-01 (P1) | Production version of variant D, asserting its one-live-future invariant | A3-FIX-02 | C6–C8; drop-site exponent ≤ 1.1 for `async_*_int`; no frame growth |
| A3-PROTOTYPE-02 (P0) | Owners and live sets in the typed IR with a shared drop graph | A3-FIX-02 | C1–C8 |
| A4-CONTRACT (P1) | Verifier contract including suspension live sets and destroy paths | — | Would reject F2 and F3 |
| A5 | Real-runtime cancellation; destruction-order characterization on every exit | — | Trace fixtures |
| A13 | Unchanged | — | — |

## 13. Portfolio and roadmap

Add A3-FIX-02, A3-IMPL-01 and A3-PROTOTYPE-02 as proposed units and mark A3-PROTOTYPE-01
complete after review. `ROADMAP.md` is not edited by this study.

## Reproduction

See [`experiments/a3_prototype_01/README.md`](experiments/a3_prototype_01/README.md).
