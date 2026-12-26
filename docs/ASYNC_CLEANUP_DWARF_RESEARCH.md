# Async cleanup sharing with DWARF: validation report

Status: independent compiler prototype; no production adoption or release decision.

## Question and approach

The cleanup sharing in #71 and the fallible cleanup cache in #74 were disabled when Ashe emitted debug locations. Each cleanup block inherited a different source `!dbg` location, so sharing would collapse distinct source locations onto one cleanup body. The prototype preserves each incoming await/error edge's source location and marks the common compiler-generated cleanup body with an implicit `DILocation(line: 0, column: 0, isImplicitCode: true)`. It adds no per-operation runtime flags or scheduler state. As in #74, a shared error tail carries its incoming error through a private pointer spill slot; that stack storage is part of the runtime cost. Error-tail equality still uses the typed key from #74.

This follows LLVM's source-level debug model: line tables identify user statements, implicit code may have no user line, and coroutine splitting creates distinct resume/destroy functions. References: [LLVM Source Level Debugging](https://llvm.org/docs/SourceLevelDebugging.html), [LLVM `DILocation` metadata](https://llvm.org/docs/LangRef.html#dilocation-metadata), [LLVM Coroutines](https://llvm.org/docs/Coroutines.html), and the LLVM implementation in [`DebugInfoMetadata.h`](https://github.com/llvm/llvm-project/blob/main/llvm/include/llvm/IR/DebugInfoMetadata.h). The relevant Rust reference is [`rustc_mir_transform::coroutine`](https://github.com/rust-lang/rust/blob/master/compiler/rustc_mir_transform/src/coroutine.rs), which makes resume/drop state explicit before LLVM lowering. Ashe keeps its current LLVM coroutine and executor design.

## Reproducible build measurements

The fixture family creates N independent async children, awaits each in a taskgroup, sums the results, and checks exact stdout. The sweep has three interleaved pairs per size in Debug and three additional interleaved pairs at size 64 in Release. Source hashes, CLI hashes, sample order, return status, stdout, RSS, executable hashes/sizes, and DWARF bundle sizes are in [`async-cleanup-dwarf-build-sweep-2026-12-26.json`](../benchmarks/results/async-cleanup-dwarf-build-sweep-2026-12-26.json). Host: macOS 27.3.1 ARM64; Rust 1.99.1; Homebrew Clang 22.1.8. The paired build results are `ashe build` outputs with debug information retained. The benchmark helper records elapsed wall time and `resource.getrusage(RUSAGE_CHILDREN).ru_maxrss` for each isolated command; RSS is the platform-reported maximum for the measured child, not a claimed sum of every descendant process.

| Operations | Debug baseline p50 | Debug shared p50 | Change | Baseline / shared peak RSS | Baseline / shared executable bytes |
|---:|---:|---:|---:|---:|---:|
| 1 | 0.806 s | 0.801 s | -0.6% | 83.5 / 82.9 MB | 2,667,304 / 2,667,304 |
| 8 | 1.121 s | 0.908 s | -19.0% | 80.7 / 81.0 MB | 2,700,360 / 2,683,832 |
| 16 | 2.355 s | 1.067 s | -54.7% | 138.2 / 84.4 MB | 2,749,904 / 2,683,848 |
| 32 | 12.232 s | 1.459 s | -88.1% | 415.4 / 94.3 MB | 2,981,072 / 2,716,872 |
| 64 | 175.882 s | 2.265 s | -98.7% | 1,326.3 / 139.1 MB | 3,889,952 / 2,749,896 |
| 64 Release | 156.716 s | 2.311 s | -98.5% | 1,311.9 / 140.4 MB | 3,889,952 / 2,749,896 |

Each cell is a median of three samples; no tail percentile is claimed from three samples. Each built executable ran successfully with its expected sum and empty stderr. At 64, the DWARF bundles were 6,611,514 B and 6,611,456 B, a 58-byte difference. This indicates the compile-time and executable-size reduction did not come from dropping debug sections. The one-operation control showed no meaningful difference. The workload is a repeated taskgroup-await shape; it does not establish a universal compiler speedup.

The fixture and per-pass reports for the separate no-DWARF throws comparison live in PR #74. On that fallible workload, #71 emitted 16,753,373 B / 82,853 blocks / 271,446 instructions; #74 emitted 1,264,720 B / 6,248 blocks / 21,348 instructions. Three interleaved Clang 22 `-O2` pairs took 65.733–67.020 s for #71 and 1.945–2.027 s for #74, with peak RSS 1.61–1.69 GB versus 153–160 MB. Those are no-DWARF emitter measurements. Normal CLI `ashe build` with DWARF did not benefit from #74 because its error-tail sharing remained disabled until this prototype.

## Debugger and sanitizer checks

A Debug consumer built from the prototype ran with output `1`, `2`, `owned resource`, `3`. The source and expected output are preserved as [`async-cleanup-dwarf-debug.ashe`](../benchmarks/fixtures/async-cleanup-dwarf-debug.ashe) and its `.stdout` sidecar; source SHA-256: `a085b26b2a2f155146869fa6a5b616c2cf207f3c8031aeb158da6c2272d9eaa3`. LLDB set source breakpoints before and after await (source lines 8 and 10); each mapped to both `ashe_work.resume` and `ashe_work.destroy`. `dwarfdump --verify` reported no errors, and the line table retained rows for both source lines. This confirms static source mapping and coroutine symbol association.

LLDB could not launch the generated executable: `run` returned `process exited with status -1 (no such process)`. The same failure occurred with `/bin/echo`, so it is an environment launch restriction, not evidence about Ashe's program. Dynamic stepping, runtime stack traces, and observing cancellation/destruction while stopped in the debugger remain unvalidated. The prototype's focused async-frame suite passed under Clang 22 ASan/UBSan, including cancellation with an owned string and array across a debug-info await. That Debug emitter does not include the test-only allocation registry, so the sanitizer proves no detected invalid access/double free for the exercised path, not a leak count.

### Debug-location follow-up

The first follow-up review found that the block-label scan used `split_inclusive('\n')` but checked the retained newline, so the implicit location node existed without being attached to instructions in shared cleanup blocks. The scan now strips the newline before recognizing cleanup labels. A regression resolves `main`'s own `DISubprogram`, finds its implicit `DILocation`, and asserts that instructions in `await.cleanup`/`error.cleanup` reference that exact node. The focused test passes with the repository's LLVM/Clang 22.1.8; Apple Clang 21 rejects the LLVM 22 coroutine intrinsic signature and is not used for these results.

After this correction, the canonical 64-child fallible fixture rebuilt in both Debug and Release, ran with exact stdout `0\n` and empty stderr, and passed `llvm-dwarfdump --verify` in both profiles. These are one post-fix sample per profile and verify the combined cleanup/throws path. The earlier three-pair Release sweep and multi-size sweep remain historical pre-fix performance measurements; they establish the structural/build-time effect of sharing but do not measure the corrected debug-location assignment. LLDB resolved breakpoints at the lines immediately before and after `await` to `ashe_work.resume` and `ashe_work.destroy` on the post-fix Debug executable. `run` again failed with `process exited with status -1 (no such process)`, so dynamic stepping, breakpoint hits, cancellation traces, and runtime stack traces remain unverified.

## Result and next gate

The build-time result is favorable across 8–64 operations and keeps the DWARF bundle size stable. The one-operation control is neutral. Structural and output evidence supports a draft review of the prototype; it does not establish a production GO. Keep the functional prototype stacked separately from #74 and keep all existing cleanup ownership, generation, and error-order invariants.

## Combined DWARF and fallible cleanup

The separate throws prototype from PR #74 was evaluated together with shared await cleanup and implicit DWARF cleanup locations. The common fixture and all samples are recorded in [`async-cleanup-dwarf-throws-build-2026-12-26.json`](../benchmarks/results/async-cleanup-dwarf-throws-build-2026-12-26.json). It uses the exact 64-child source and expected-output sidecar from #74 (source SHA-256 `2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`). The debug-info LLVM module is 1,467,998 B, SHA-256 `a37fee1b98c72ca1841c5cc288b4e7028870545b427096ed887ac45fe02458cf`, with 20 functions, 6,248 basic blocks, and 21,348 instructions. `ashe_main` has one shared `await.cleanup` and two `error.cleanup` blocks. `opt -passes=verify` passes. Those two error tails remain separate because their cleanup keys differ.

| Profile | Full `ashe build` | Peak RSS | Executable | Output / DWARF verification |
|---|---:|---:|---:|---|
| Debug | 1.262 s | 135.5 MB | 2,917,264 B | `0\n`, stderr empty, `llvm-dwarfdump --verify` passed |
| Release | 3.025 s | 219.9 MB | 2,832,080 B | `0\n`, stderr empty, `llvm-dwarfdump --verify` passed |

The initial combined prototype run used one build per profile and is not a confidence interval. On the same fallible source, #74 without DWARF cleanup sharing built in 34.035 s Debug and 253.487 s Release, with executables of 10,400,016 B and 5,889,600 B. That comparison is historical: the full-build measurements used #74 at `a1d2edc` and the initial combined prototype at `b690f03`, both before main advanced to `56b62c0`.

The stacked follow-up was then tested on the updated #74 branch. Its final candidate `e14d263` emits 1,468,259 B of DWARF LLVM for the canonical fixture (SHA-256 `54655993ccb5325637a1dc08fd739786ec38548766c802de5a64a1db8b5aea62`), with 20 functions, 6,248 blocks, and 21,348 instructions. The main function has one shared await cleanup and two distinct error cleanup tails. `opt -passes=verify` passes. The exact full CLI builds took 2.436 s Debug and 3.669 s Release in one run each; peak RSS was 138.9 MB and 208.1 MB, executables were 2,917,264 B and 2,832,080 B, and both ran with stdout `0\n`, empty stderr, and successful `llvm-dwarfdump --verify`. These remain single samples, but they confirm that the combined code path compiles and retains verified DWARF on the updated base. The no-DWARF #74 result, the non-fallible multi-size DWARF sweep, and these combined fallible measurements are separate evidence.

The LLDB attempt was repeated against the Debug executable. Source breakpoints at lines 8 and 10 each resolved to two locations: `ashe_work.resume` and `ashe_work.destroy`. `run` failed with `process exited with status -1 (no such process)`. LLDB produced the same error when asked to run `/bin/echo`, confirming the host launch limitation. Static breakpoint resolution and DWARF verification pass; dynamic stepping, observed stack traces, breakpoint hits during cancellation, and runtime destruction traces remain unverified. The stacked follow-up kept all #74 storage-collision and cleanup tests and added two DWARF-specific regressions. Its full workspace passed 825 tests with 5 ignored across 62 suites; Clippy with warnings denied, formatting, and diff-check passed. The focused async-frame suite passed 16 tests, including ASan/UBSan execution of cancellation and fallible cleanup. TSan was not run because these changes affect emitted control flow and debug metadata, not concurrent runtime code. A functional draft is suitable for review with these LLDB limitations called out; no production adoption is implied.
