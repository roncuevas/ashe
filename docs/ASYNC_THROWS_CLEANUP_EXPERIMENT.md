# Async error cleanup sharing experiment

This local prototype tests whether equivalent fallible async exits can share their cleanup tail after the `await_cleanup` work in #71. It changes only LLVM emission. It does not change error selection, taskgroup semantics, runtime behavior, public ABI, or syntax.

## Cause and prototype

`route_error` in `crates/ashe-codegen-llvm/src/function_errors.rs` emitted taskgroup cancellation, pending temporary drops, owned-binding drops, and the error destination inline for every propagated error. In the 64-child fallible fixture, repeated routes expanded the same cleanup structure.

The prototype caches the most recent cleanup tail for a function. It reuses a tail only when its key matches the taskgroup depth and ordered child/queue shape, catch target, pending temporary identities and types, and error-drop bindings. For each binding, the key also includes the resolved local pointer and type, ownership flag, and async-child status because different switch cases can reuse the same source name and switch span while resolving to distinct stack slots. Each incoming path stores its own error pointer in a stack slot before branching to the shared block. Different cleanup shapes retain separate blocks. Debug-info emission keeps the existing per-site cleanup to preserve source locations.

This is a small memoization of emitted code, not a runtime cleanup table. It adds no runtime flag, pointer, scheduler, or allocation. The current string-form key is compiler-only; changing it to a typed key is not justified by this experiment. The implementation remains provisional until broader error and ownership cases pass.

## Reproduction and results

The fixture is [`async-throws-cleanup-64.ashe`](../benchmarks/fixtures/async-throws-cleanup-64.ashe), with the exact expected output in [`async-throws-cleanup-64.stdout`](../benchmarks/fixtures/async-throws-cleanup-64.stdout). Its SHA-256 is recorded with all samples and module hashes in [`async-throws-cleanup-64-20261226.json`](../benchmarks/results/async-throws-cleanup-64-20261226.json). A is main at `411995b`; B is cleanup sharing from #71 at `2efd2a3`; C is the throws prototype at `06086a5`. Each generated program exited successfully with stdout `0\n` and empty stderr. All three LLVM modules passed `opt -passes=verify` using LLVM 22.1.8.

| Metric | A: main | B: #71 cleanup | C: throws prototype | C vs B |
|---|---:|---:|---:|---:|
| LLVM bytes | 32,640,056 | 16,753,373 | 1,264,720 | −92.45% |
| Basic blocks | 159,460 | 82,853 | 6,248 | −92.46% |
| Instructions | 521,555 | 271,446 | 21,348 | −92.13% |
| `await.cleanup` blocks | 0 | 1 | 1 | — |
| `error.cleanup` blocks | 0 | 0 | 3 | — |
| LLVM emission p50, 5 alternating samples | 332.975 ms | 178.467 ms | 32.145 ms | −82.0% |

The remaining three error cleanup blocks represent distinct cleanup keys; they are not evidence of incomplete sharing for equivalent routes. The run measured emission time and unoptimized LLVM structure. It did not measure Clang optimization time, total compile time, RSS, executable size, or runtime performance for C. No general linear-growth claim follows from this single fixture.

To recheck the structure after checkout, run:

```sh
PATH="/opt/homebrew/opt/llvm@22/bin:$PATH" cargo test -p ashe-cli --locked --test async_frame_liveness
PATH="/opt/homebrew/opt/llvm@22/bin:$PATH" opt -passes=verify generated.ll -disable-output
```

The integration test generates and validates a 64-child fallible program, including exact output. The compact JSON retains the 15 measured emission samples and hashes for the measured modules. The generated 32 MB and 16 MB baseline modules are not stored in Git.

## Correctness evidence and limits

On the final local candidate, the focused `async_frame_liveness` integration suite passed 11 tests, including the new storage-collision regression; the `aggregate_cleanup` unit regression passed after being updated to follow the shared cleanup branch. Workspace Clippy with warnings denied, formatting, and `git diff --check` passed. The 64-await candidate had previously passed ASan and UBSan in Debug and Release. The new switch regression reproduced an ASan bus error before the fix and passed under the same sanitizer helper after it. TSan was not rerun because this change only affects compiler-emitted control flow and adds no concurrent runtime code.

The latest full-workspace run reached and passed the 1,000-timer cancellation stress test (374.25 seconds), then 12 `io3_http` tests failed to link sanitizer executables because the filesystem returned `No space left on device`. About 385 MB remained at the end. Those HTTP tests fail before their consumers run; existing targets were preserved. This leaves the workspace gate incomplete on this host. The complete workspace run on the synced #71 branch passed separately; that does not substitute for this candidate's missing full run.

Codex found a concrete key collision: same-named managed switch payloads in different cases can have equal `DropBinding` values but different resolved storage. The regression `fallible_switch_bindings_with_same_name_keep_distinct_cleanup_storage` reproduced an AddressSanitizer bus error in `ashe_string_release` before the fix. The key now includes resolved binding state for error drops and taskgroup children. The regression passes with ASan after the fix. Re-emitting the 64-child fixture after the key change produced the same LLVM hash and structural counts recorded above; the five timing samples predate this key hardening and were not repeated.

The current regression coverage preserves selected error payloads and checks the 64-child fallible output. It does not yet establish runtime-performance neutrality for throws, complete cancellation/error interleavings, or behavior for every heterogeneous cleanup key. Therefore C is a reviewable experiment, not an adopted compiler optimization. Keep it separate from #71 and do not merge it until the missing validation is addressed.
