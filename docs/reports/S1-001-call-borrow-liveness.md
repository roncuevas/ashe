# S1-001 — Call argument borrow liveness

## Cause

The ownership pass evaluated each call argument left to right but did not retain an earlier `borrow` or `borrow mutable` as active while checking later arguments. As a result, a later `own` argument could move the same managed value before the earlier borrowed parameter finished using it. The generated Release executable could then read released String storage.

## Correction

The ownership pass now records a call-scoped borrow after evaluating that argument and keeps it active while it analyzes later arguments, including nested calls. Existing root-place analysis for identifiers, member access, and subscripts is reused. A move or mutation of an overlapping root receives a source-located semantic error. The borrow ends when analysis of the call's arguments finishes, including throwing paths. No copy is inserted.

New diagnostics:

- `semantic.move_while_borrowed`: a later argument attempts to move a root borrowed by an earlier argument.
- `semantic.mutation_while_borrowed`: later argument evaluation attempts an incompatible mutation.

## Evidence

| Case | Authorized base `78f3987` | Corrected branch |
| --- | --- | --- |
| Direct `borrow` then `own` of the same String | `ashe check` accepted; Release executable exited 139 | `ashe check` and `ashe build` reject with `semantic.move_while_borrowed` |
| Earlier borrow, later nested `own` call on same String | Semantic analysis accepted the invalid alias | Rejected with the same diagnostic |
| `borrow mutable` and `own` same root | No active-borrow check in move analysis | Rejected |
| Borrowed member/subscript root followed by move or mutable reborrow of the aggregate | No cross-argument liveness check | Rejected using the existing root-place relation |
| Independent owner or fresh temporary moved later | Accepted | Accepted |
| `copy` of the borrowed source | Accepted | Accepted; sanitizer regression passes |
| Throwing later argument with independent owner | Accepted | Accepted |

The positive consumer test runs under Clang AddressSanitizer and UndefinedBehaviorSanitizer at `-O0` and `-O2` and verifies exact output plus the existing allocation probe. Sanitizers validate the corrected positive ownership paths; the baseline `SIGSEGV` was reproduced without sanitizer instrumentation, so this report does not claim an ASan diagnosis for the baseline crash.

## Limits

This change uses the existing conservative root-name model. It does not add field-sensitive disjointness, general lifetime inference, or a CFG borrow checker. The current analyzer treats projections of one local root as potentially aliasing. The change does not alter grammar, ABI, runtime, or async semantics.

Baseline reproduction on macOS ARM64 with the authorized source revision: `ashe check` exited 0 and the generated Release program exited 139. The corrected CLI integration test runs both `ashe check` and `ashe build` for both preserved invalid programs and requires rejection with a call-borrow diagnostic. A valid independent-owner/`copy` consumer passes the existing ASan/UBSan harness at Clang `-O0` and `-O2`.

Local validation: all 107 `ashe-semantics` tests passed; the focused CLI integration tests passed (2 tests); Clippy, formatting, and `git diff --check` passed. The full workspace suite has two unrelated macOS sanitizer/FFI failures: one invocation reports that LeakSanitizer `detect_leaks` is unsupported on this platform, and one FFI allocation-failure test cannot read its producer release log. `scripts/test-fedora.sh` cannot run on macOS and reports that it must run on Fedora. The existing lexer, parser, and package-manifest fuzz targets each completed the documented 30-second run without a finding; these frontend fuzzers do not exercise semantic ownership analysis.

Hosted PR validation on head `b9136bafe41e1088ed924fd7c7b92c9fcbb7685d` completed with all five required checks passing: Fedora 44 Linux checks, lexer fuzz, parser fuzz, package-manifest fuzz, and GitGuardian. These hosted results are separate from the local macOS workspace limitations above.

A separate baseline probe compiled the original source-generated LLVM IR with ASan/UBSan at `-O0` and `-O2`. Instrumentation changed the outcome: both processes exited 0, neither sanitizer emitted a diagnostic, and the `-O0` output was corrupted. Thus sanitizers did not identify the native cause of the unsanitized Release `SIGSEGV`; the confirmed cause is the semantically accepted overlapping borrow and move, while the precise backend/runtime failure mechanism remains unclassified.

## P2 — Task capture borrow-context isolation

The initial S1-001 fix correctly kept outer call borrows active while evaluating a later task argument and transferring captures, but also left those borrows installed while analyzing the isolated task body. A `Copyable` capture therefore looked like a move from the borrowed caller binding even though the task body operates on its own copied parameter. Before PR #38, the supplied `observe(value, unsafe { taskgroup { task { consume(value) } } 0 })` case passed `ashe check`; at the initial PR #38 head it failed with `semantic.move_while_borrowed`.

The move analyzer checks that Copyable capture sources remain live and checks/transfers non-Copyable captures in the enclosing context. It then temporarily removes the outer active-borrow set while analyzing the task body and restores it afterward. This leaves a non-Copyable/`own` capture rejected when it would move an outer borrowed value, while Copyable task-local parameters can be moved or passed to nested calls. Nested task bodies receive the same isolation boundary.

Regressions cover a Copyable capture, nested taskgroups/tasks, a nested owned call with a throwing later argument, restoration of the outer borrow for a later argument, a non-Copyable Future capture that must be rejected, and a Copyable capture from an already-moved source that must still be rejected. The CLI consumer test runs `ashe check` in this macOS environment; native build/execution and its ASan/UBSan pass are run where the supported Clang 22 toolchain is available. Apple Clang 21 here rejects the existing coroutine LLVM intrinsic before executing this fixture, so the test reports that platform limitation and skips native execution locally. The test runs the build, executable, and sanitizer paths on the Fedora 44 CI toolchain.

## P2 — Shadowed `if const` binding identity

Codex's follow-up review found that active call borrows are currently tracked by binding name. When a later argument introduces an `if const value = other` binding that shadows a previously borrowed outer `value`, consuming the independent optional payload was incorrectly treated as moving the borrowed outer String. The case was accepted on the pre-S1-001 base and rejected on PR #38 head `0d421df`.

The move analysis now masks only active borrows whose name is shadowed while it analyzes the `if const` branch, then restores the full outer borrow set before analyzing later expressions. Capture-transfer checks and the remainder of the call stay in the outer context. The positive semantic and CLI regressions verify that consuming the independent shadow is accepted and prints both values; a paired negative semantic case moves the outer value after the branch and still receives `MoveWhileBorrowed`. This is the smallest fix supported by the current name-based binding model; stable binding IDs remain future work if the language adds scopes that cannot be represented by this narrow masking rule.

Codex's review of `90ee1e2` found the same name-shadowing issue for `for` variables and `catch` bindings. The same scoped helper now masks only the binder's name while analyzing loop iterations and catch bodies, then restores the outer active borrows. Regressions cover valid `for Int` and caught-error bindings shadowing an outer borrowed String, plus attempts to move the outer String after either scope, which remain rejected. No binding IDs, CFG lifetime model, grammar, or runtime changes were added.

Latest local validation for this extension: `cargo test --workspace` passed 514 tests across 47 suites; the focused loop/catch regression passed; Clippy, formatting, and `git diff --check` passed. The earlier 90ee1e2 hosted run had all five required checks green; the new loop/catch changes require a fresh CI run and Codex review before S1-001 can be recommended for GO.

## Follow-up scope checks — collection loops and switch payloads

The follow-up `for value in [1, 2]` case reproduced `OverlappingMutableBorrow` on head `226467c`: unlike range loops, `ForInCollection` had not used the scoped helper. The collection-loop body now uses the same helper. Its positive test accepts an Int payload shadowing the borrowed String name, and its paired negative test confirms the outer borrow is restored and still blocks a later move. The focused two-part regression passes.

Switch payload bindings follow a different existing rule: semantic binding checks reject a payload name that duplicates any existing binding with `DuplicateName`. A distinct payload name works while the call borrow is active. Tests record both behaviors; the move analyzer does not mask a switch payload name because same-name shadowing is not currently a supported switch scope. No switch semantics were changed.

Latest local validation for these checks: `cargo test -p ashe-semantics` passed 112 tests; Clippy for the crate, formatting, and `git diff --check` passed. The collection-loop fix requires a fresh PR review and CI run.
