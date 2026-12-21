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
