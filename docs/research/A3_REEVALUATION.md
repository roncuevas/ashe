# A3 status and reevaluation after the corrective phase

Compiler and runtime sources are those of `main` `1bb1b02` (`769e262` adds only
documentation and tests). Measurements are on macOS ARM64 unless marked.

## Corrective phase

A3-FIX-01 to A3-FIX-10 are closed and integrated:

| Fix | PR | Fix | PR |
| --- | --- | --- | --- |
| A3-FIX-01 | #151 | A3-FIX-06 | #185 |
| A3-FIX-02 | #164 | A3-FIX-07 | #203 |
| A3-FIX-03 | #168 | A3-FIX-08 | #205 |
| A3-FIX-04 | #175 | A3-FIX-09 | #213 |
| A3-FIX-05 | #180 | A3-FIX-10 | #223 |

Closing these units does **not** show that Ashe has no memory defects. Each fixed a
reproduced defect and was checked on a finite set of cases. Sanitizer campaigns are
evidence for the routes they ran; some covered Debug only.

## Open items and what they block

| Issue | Class | Behaviour | Required before consolidating A3-IMPL-01 |
| --- | --- | --- | --- |
| #214, #129 | **memory safety (P0)**: runtime use-after-free | intermittent abort, hang or TSan report; [investigation](A3_RUNTIME_RACE.md) | **yes** |
| #207 reading use of `unsafe` moves | approved, not implemented | refused by the backend; [scope](A3_207_SCOPE.md) | **yes** (owner decision) |
| #189 `checkedAt` on futures | diagnostics | invalid program, refused with a backend `OwnershipInvariant` | no |
| #190 generic store of a future | pending functionality | valid, refused by the backend | no |
| #226 `break`/`continue` out of a group | incorrect rejection | valid, refused | no |
| #228 edge at `task` creation | architecture; incorrect rejection | valid, refused | no; belongs to A4 |
| unreachable `catch` moving a future (noted in #228, no issue of its own) | incorrect rejection | refused by the backend | no |

Variant D may be prototyped before these two are fixed; it must not be consolidated
before them. The compiler items fail closed. No open memory-safety defect is known in
the compiler's ownership lowering; that is not proof there is none.

Not rechecked here: the architectural limits F5 (ownership split between IR and
backend) and F7 (synchronous drop flags chosen by name), the wrong results in #111
and #218, #128, #141, and the stack overflows #139, #152 and #183.

## The cost variant D targets is still present

Owner flag checks (`load i1, ptr`) with n sequential awaits on the current compiler:

| n | 10 | 50 | 100 | 200 |
| --- | --- | --- | --- | --- |
| `Int` | 104 | 1484 | 5459 | 20909 |
| `Array<Int>` | 172 | 2812 | 10612 | 41212 |

The study counted 20503 drop sites at n=200: a different metric with the same growth.
Variant D has not been rebuilt or remeasured on the current compiler.

## C1-C8

The thresholds are those of [`A3_CLEANUP_OPTIONS.md`](A3_CLEANUP_OPTIONS.md) §8.1 and
are unchanged.

**Current compiler:** no candidate has been measured against any criterion. C1-C8
are all open.

**Variant D, historical** (baseline `aaaebccd`, Fedora 44 aarch64, from
[the study](A3_OWNERSHIP_CLEANUP_STUDY.md) §7). These are not results for the
current compiler.

| Criterion | Standing for D | Note |
| --- | --- | --- |
| C1 async drop exponent ≤ 1.1 | partial: satisfied for `Int`, not satisfied for owned values | |
| C2 sync error/return exponent ≤ 1.1 | not satisfied; out of D's scope | D does not change synchronous IR |
| C3 IR-byte exponent ≤ 1.2 | partial: satisfied for `Int`, not satisfied for owned values | |
| C4 per-value cost independent of n | not satisfied | |
| C5 Debug RSS limits | not satisfied | `async_try_owned` 200: 1.82 GiB |
| C6 build p50 not more than 10 % worse | inconclusive | 10 of 35 comparisons inconclusive |
| C7 exact destruction semantics | inconclusive | suite of that time passed; cancellation was driven by an IR harness, not by a provider |
| C8 runtime and RSS within 10 % | inconclusive | RSS within; run time and cancellation not established |

## Limits of the earlier evidence for D

- Patches `b`, `c` and `d` do not apply: A3-FIX-02 rewrote the destroy path. D has to be ported.
- Its build times and frame sizes are indicative only.
- Its suite result (1098 tests) is stale: the suite at `91c76b5` has 1470 and covers new future-move and join paths.
- Its invariant, one pending awaited future per frame, was argued on `f02fa0d`. Moves changed in #185, #203, #205, #213 and #223, and #207 will change them again. It must be re-proved and asserted by the compiler.
- It addresses scalar `await` chains only. Owned values and synchronous exits stay quadratic; that remains A3-PROTOTYPE-02.
- [`A3_IMPL_01_REQUIREMENTS.md`](A3_IMPL_01_REQUIREMENTS.md) still applies; the shared slot's destroy obligation is unproven.

## Evidence

Committed: the IR audit scripts, controls and hashes, and the runtime reproduction
scripts. Kept outside the repository in the owner's local evidence store:
`a3-study-evidence/a3-ir-audit/` (full audit, including refused runs) and
`a3-study-evidence/a3-fix-10/` (the validations of #223, with the invalidated ones
marked). Local evidence cannot be reviewed from this repository.
