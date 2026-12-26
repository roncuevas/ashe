# Async error cleanup sharing experiment

This local prototype tests whether equivalent fallible async exits can share their cleanup tail after the `await_cleanup` work in #71. It changes only LLVM emission. It does not change error selection, taskgroup semantics, runtime behavior, public ABI, or syntax.

## Cause and prototype

`route_error` in `crates/ashe-codegen-llvm/src/function_errors.rs` emitted taskgroup cancellation, pending temporary drops, owned-binding drops, and the error destination inline for every propagated error. In the 64-child fallible fixture, repeated routes expanded the same cleanup structure.

The prototype caches the most recent cleanup tail for a function. It reuses a tail only when its typed key matches the taskgroup depth and ordered child/queue shape, catch target, pending temporary identities and types, and error-drop bindings. For each binding, the key also includes the resolved local storage operand and type, ownership flag, and async-child status because different switch cases can reuse the same source name and switch span while resolving to distinct stack slots. The key uses Rust `Eq` over typed fields; it does not use `Debug` output or a textual serialization as semantic identity. Each incoming path stores its own error pointer in a stack slot before branching to the shared block. Different cleanup shapes retain separate blocks. Debug-info emission keeps the existing per-site cleanup to preserve source locations.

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

An earlier full-workspace attempt on this candidate passed the 1,000-timer cancellation stress test, then 12 `io3_http` tests failed to link sanitizer executables because the filesystem returned `No space left on device`; existing targets were preserved. The repeat on the current typed-key HEAD completed with 709 tests passed and 5 ignored across 56 suites, including HTTP. `cargo clippy --workspace --all-targets --locked -- -D warnings`, formatting, and `git diff --check` passed on this HEAD. The focused `async_frame_liveness` suite passed 12/12 with Homebrew LLVM/Clang 22.1.8. The initial focused run using Apple Clang 21 failed at LLVM parsing (`llvm.coro.end` return type); rerunning with the repository's LLVM 22 toolchain passed. This is a toolchain mismatch, not evidence of a candidate regression.

Codex found a concrete key collision: same-named managed switch payloads in different cases can have equal `DropBinding` values but different resolved storage. The regression `fallible_switch_bindings_with_same_name_keep_distinct_cleanup_storage` reproduced an AddressSanitizer bus error in `ashe_string_release` before the fix. The key now includes resolved binding state for error drops and taskgroup children. The regression passes with ASan after the fix. Re-emitting the 64-child fixture after the key change produced the same LLVM hash and structural counts recorded above; the five timing samples predate this key hardening and were not repeated.

The current regression coverage preserves selected error payloads, distinct switch storage, nested catch targets, and errors before and after await, and checks the 64-child fallible output. The error-cleanup cache key was then converted from formatted text to typed `Eq` fields. The key follow-up artifact [`async-throws-cleanup-typed-key-64-20261226.json`](../benchmarks/results/async-throws-cleanup-typed-key-64-20261226.json) records five validated compiler-stage samples: LLVM emission p50 31.03 ms (range 30.99–31.70 ms), with the same 1,264,720-byte module SHA-256 and the same 6,248 blocks / 21,348 instructions. The old and typed-key samples are not an interleaved A/B measurement, so this does not establish that typed equality is faster than formatted-string equality. It does show that the key representation change preserved this fixture's emitted IR. Key construction still walks the active cleanup state and clones identity fields; broader scale and compile-time cost remain to be measured.

## Revalidation against main at `ae5625f`

The paired artifact [`async-throws-paired-runtime-clang-ae5625f-a1d2edc-2026-12-26.json`](../benchmarks/results/async-throws-paired-runtime-clang-ae5625f-a1d2edc-2026-12-26.json) compares B at main `ae5625f` with C at candidate `a1d2edc`. Both variants were checked with exact stdout `0\n`, empty stderr, successful exit, identical source hash, and `opt -passes=verify` under Homebrew LLVM/Clang 22.1.8. Each variant has a recorded LLVM hash. The three interleaved Clang `-O2 -ftime-report=per-pass` pairs and compressed pass reports are linked from the JSON. Main later advanced to `56b62c0` with CORE changes; those original benchmark samples remain tied to their recorded commits and are not presented as measurements from `56b62c0`.

| Metric | B: current main | C: #74 candidate | Change C vs B |
|---|---:|---:|---:|
| Unoptimized LLVM bytes | 16,753,373 | 1,264,720 | −92.45% |
| Basic blocks | 82,853 | 6,248 | −92.46% |
| Instructions | 271,446 | 21,348 | −92.14% |
| Clang `-O2` time, median of 3 pairs | 54.81 s | 1.61 s | −97.1% |
| Clang peak RSS, median of 3 pairs | 1,400.8 MB | 159.4 MB | −88.6% |

The full `ashe build` measurements retain DWARF, so the shared error tail remains disabled in both variants. This is reflected by their effectively unchanged artifacts: Debug binaries are both 10,400,016 B and Release binaries are both 5,889,600 B. One paired build per profile took 34.035 / 33.608 s in Debug and 253.487 / 264.681 s in Release (B / C); these single build samples do not establish a compile-time change. With 30 alternating execution pairs per profile, Debug p50/p95 was 4.144 / 4.712 ms for B and 4.079 / 4.805 ms for C. Release p50/p95 was 4.082 / 4.511 ms for B and 4.128 / 5.927 ms for C. The paired median C−B runtime delta was −0.053 ms in Debug (95% bootstrap interval −0.165 to +0.062 ms) and +0.036 ms in Release (−0.123 to +0.184 ms). Both intervals include zero. This workload shows no resolved execution regression or improvement and does not demonstrate a benefit in the normal CLI build while DWARF is retained.

The focused `async_frame_liveness` suite passed 14/14 after rebuilding only the stale `ashe-codegen-llvm` Cargo artifact and putting LLVM 22 before Apple Clang on `PATH`. Its exercised cleanup programs were compiled and run with ASan and UBSan in Debug and Release. A first run against a stale crate artifact had false structural failures; the clean package rebuild resolved those failures. The suite also initially picked Apple Clang 21, which rejected the LLVM coroutine intrinsic signature; using the repository's LLVM 22 toolchain resolved that toolchain mismatch. No TSan run was needed for this codegen-only change because it adds no concurrent runtime code. After merging latest main `56b62c0`, the full workspace passed 823 tests with 5 ignored across 62 suites; Clippy with warnings denied, formatting, and `git diff --check` passed on that updated HEAD. Existing cancellation, shutdown, and HTTP tests are included in the workspace run; they do not provide exhaustive interleaving proof for every cleanup key.

The switch-storage regression and the fixture `.stdout` sidecar are present on the current HEAD, and the corresponding review threads are resolved. Results from the earlier baseline remain preserved in their original artifacts; this section is the current-main comparison. The optimization remains an experimental codegen improvement for no-DWARF emission. It is not a general user-visible `ashe build` speedup, and should not be adopted into normal Debug/Release builds until the separate DWARF prototype demonstrates correct debug behavior and reproducible benefit.
