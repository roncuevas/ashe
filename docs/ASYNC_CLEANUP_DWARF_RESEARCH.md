# Async cleanup sharing with DWARF: validation report

Status: PR #81 is integrated in `main` at merge commit `84c733e331b66294ac88057f0cb96cceffb1ab92` from reviewed head `42d11ee636cec274a8cb6cc2db17c9789f824fa4`, with limited technical GO for the currently covered cleanup paths. This report documents bounded evidence and does not grant global v0.9 GO or a release tag/publication. Fedora physical validation and dynamic stepping in Release remain open.

## Question and approach

The cleanup sharing in #71 and the fallible cleanup cache in #74 were disabled when Ashe emitted debug locations. Each cleanup block inherited a different source `!dbg` location, so sharing would collapse distinct source locations onto one cleanup body. The implementation integrated by #81 preserves each incoming await/error edge's source location and marks the common compiler-generated cleanup body with an implicit `DILocation(line: 0, column: 0, isImplicitCode: true)`. It adds no per-operation runtime flags or scheduler state. As in #74, a shared error tail carries its incoming error through a private pointer spill slot; that stack storage is part of the runtime cost. Error-tail equality still uses the typed key from #74.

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

Each cell is a median of three samples. P95 is nearest-rank, so with three observations it is the maximum and is not a stable tail estimate. Each built executable ran successfully with its expected sum and empty stderr. At 64, the DWARF bundles were 6,611,514 B and 6,611,456 B, a 58-byte difference. This indicates the compile-time and executable-size reduction did not come from dropping debug sections. The one-operation control showed no meaningful difference. The workload is a repeated taskgroup-await shape; it does not establish a universal compiler speedup.

The raw sweep artifact now includes p95 and round-paired bootstrap summaries for build time and direct-child RSS. With three pairs, nearest-rank p95 is the maximum. The intervals use 20,000 resamples of paired candidate-minus-baseline deltas; seeds are recorded per group in the JSON. Values below are p50 / p95, with the paired median delta and its 95% percentile interval:

| Profile / operations | Build baseline → shared (s) | Paired build Δ (95% CI, s) | RSS baseline → shared (decimal MB) | Paired RSS Δ (95% CI, MB) |
|---|---:|---:|---:|---:|
| Debug / 1 | 0.806 / 1.071 → 0.801 / 0.928 | -0.005 [-0.143, 0.011] | 83.509 / 86.442 → 82.919 / 83.788 | -0.672 [-3.523, 0.279] |
| Debug / 8 | 1.121 / 1.137 → 0.908 / 0.908 | -0.228 [-0.230, -0.213] | 80.708 / 82.117 → 80.970 / 81.199 | -0.033 [-1.147, 1.016] |
| Debug / 16 | 2.355 / 2.380 → 1.067 / 1.072 | -1.309 [-1.312, -1.284] | 138.248 / 140.837 → 84.443 / 86.376 | -54.460 [-57.147, -53.658] |
| Debug / 32 | 12.232 / 12.526 → 1.459 / 1.641 | -10.870 [-10.885, -10.282] | 415.433 / 423.494 → 94.274 / 96.027 | -321.782 [-329.220, -277.398] |
| Debug / 64 | 175.882 / 177.897 → 2.265 / 2.474 | -173.709 [-175.423, -159.931] | 1,326.285 / 1,374.716 → 139.051 / 139.231 | -1,188.151 [-1,235.665, -1,155.187] |
| Release / 64 | 156.716 / 185.636 → 2.311 / 2.353 | -154.406 [-183.284, -150.954] | 1,311.932 / 1,340.162 → 140.427 / 145.572 | -1,176.289 [-1,199.735, -1,088.504] |

These are only three paired observations per group. The size-1 build-time and RSS intervals include zero; the remaining intervals describe these measured workloads and are not general compiler budgets.

The fixture and per-pass reports for the separate no-DWARF throws comparison are historical evidence from PR #74. On that fallible workload, #71 emitted 16,753,373 B / 82,853 blocks / 271,446 instructions; #74 emitted 1,264,720 B / 6,248 blocks / 21,348 instructions. Three interleaved Clang 22 `-O2` pairs took 65.733–67.020 s for #71 and 1.945–2.027 s for #74, with peak RSS 1.61–1.69 GB versus 153–160 MB. Those are no-DWARF emitter measurements and are not current-main measurements. Normal CLI `ashe build` with DWARF did not benefit from #74 alone; #81 later enabled compatible error-tail sharing with DWARF.

## Debugger and sanitizer checks

A Debug consumer built from the prototype ran with output `1`, `2`, `owned resource`, `3`. The source and expected output are preserved as [`async-cleanup-dwarf-debug.ashe`](../benchmarks/fixtures/async-cleanup-dwarf-debug.ashe) and its `.stdout` sidecar; source SHA-256: `a085b26b2a2f155146869fa6a5b616c2cf207f3c8031aeb158da6c2272d9eaa3`. LLDB set source breakpoints before and after await (source lines 8 and 10); each mapped to both `ashe_work.resume` and `ashe_work.destroy`. `dwarfdump --verify` reported no errors, and the line table retained rows for both source lines. This confirms static source mapping and coroutine symbol association.

LLDB could not launch the generated executable: `run` returned `process exited with status -1 (no such process)`. The same failure occurred with `/bin/echo`, so it is an environment launch restriction, not evidence about Ashe's program. Dynamic stepping, runtime stack traces, and observing cancellation/destruction while stopped in the debugger remain unvalidated. The prototype's focused async-frame suite passed under Clang 22 ASan/UBSan, including cancellation with an owned string and array across a debug-info await. That Debug emitter does not include the test-only allocation registry, so the sanitizer proves no detected invalid access/double free for the exercised path, not a leak count.

### Debug-location follow-up

The first follow-up review found that the block-label scan used `split_inclusive('\n')` but checked the retained newline, so the implicit location node existed without being attached to instructions in shared cleanup blocks. The scan now strips the newline before recognizing cleanup labels. A second review found that helper blocks emitted inside cleanup (`drop.live`, `drop.end`, and `taskgroup.cancel`) also need the implicit location; the state now follows those generated successors and stops at the next non-cleanup block. The regression resolves `main`'s own `DISubprogram`, finds its implicit `DILocation`, keeps a managed string live across fallible awaits, requires a cleanup successor block, and rejects any successor instruction lacking that exact location. The focused test and the full workspace pass with the repository's LLVM/Clang 22.1.8; Apple Clang 21 rejects the LLVM 22 coroutine intrinsic signature and is not used for these results.

After these corrections, the canonical 64-child fallible fixture rebuilt in both Debug and Release, ran with exact stdout `0\n` and empty stderr, and passed `llvm-dwarfdump --verify` in both profiles. The final binaries were 2,917,232 B Debug and 2,832,064 B Release; their hashes and exact commands/outputs are recorded in the follow-up JSON entry. These are one post-fix verification sample per profile; timing and RSS were not measured in this run. The workspace passed 825 tests with 5 ignored across 62 suites in 560.54 s, and Clippy with warnings denied, formatting, and `git diff --check` passed on the same code. The earlier three-pair Release sweep and multi-size sweep remain historical performance measurements from before the debug-location fixes; they establish the structural/build-time effect of sharing but do not measure the corrected debug-location assignment. LLDB resolved breakpoints at the lines immediately before and after `await` to `ashe_work.resume` and `ashe_work.destroy` on the post-fix Debug executable. `run` again failed with `process exited with status -1 (no such process)` on macOS. Later dynamic checks succeeded in the Fedora 44 ARM64 Docker guest as recorded below; Release stepping and native Fedora behavior remain unverified.

## Result and next gate

The build-time result was favorable across 8–64 operations and kept the DWARF bundle size stable; the one-operation control was neutral. PR #81 integrated the compatible DWARF path at merge commit `84c733e331b66294ac88057f0cb96cceffb1ab92` after regression, ownership, LLVM-verifier, and debugger-metadata checks, with limited technical GO for the currently covered cleanup paths. The cited timings remain tied to their recorded candidate SHAs and do not claim a universal speedup. Cleanup ownership, generations, and error ordering remain required invariants. This report does not declare a release tag, publication, or global v0.9 GO.

## Combined DWARF and fallible cleanup

The separate throws prototype from PR #74 was evaluated together with shared await cleanup and implicit DWARF cleanup locations. The common fixture and all samples are recorded in [`async-cleanup-dwarf-throws-build-2026-12-26.json`](../benchmarks/results/async-cleanup-dwarf-throws-build-2026-12-26.json). It uses the exact 64-child source and expected-output sidecar from #74 (source SHA-256 `2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`). The debug-info LLVM module is 1,467,998 B, SHA-256 `a37fee1b98c72ca1841c5cc288b4e7028870545b427096ed887ac45fe02458cf`, with 20 functions, 6,248 basic blocks, and 21,348 instructions. `ashe_main` has one shared `await.cleanup` and two `error.cleanup` blocks. `opt -passes=verify` passes. Those two error tails remain separate because their cleanup keys differ.

| Profile | Full `ashe build` | Peak RSS | Executable | Output / DWARF verification |
|---|---:|---:|---:|---|
| Debug | 1.262 s | 135.5 MB | 2,917,264 B | `0\n`, stderr empty, `llvm-dwarfdump --verify` passed |
| Release | 3.025 s | 219.9 MB | 2,832,080 B | `0\n`, stderr empty, `llvm-dwarfdump --verify` passed |

The initial combined prototype run used one build per profile and is not a confidence interval. On the same fallible source, #74 without DWARF cleanup sharing built in 34.035 s Debug and 253.487 s Release, with executables of 10,400,016 B and 5,889,600 B. That comparison is historical: the full-build measurements used #74 at `a1d2edc` and the initial combined prototype at `b690f03`, both before main advanced to `56b62c0`.

The stacked follow-up was then tested on the updated #74 branch. Its final candidate `e14d263` emits 1,468,259 B of DWARF LLVM for the canonical fixture (SHA-256 `54655993ccb5325637a1dc08fd739786ec38548766c802de5a64a1db8b5aea62`), with 20 functions, 6,248 blocks, and 21,348 instructions. The main function has one shared await cleanup and two distinct error cleanup tails. `opt -passes=verify` passes. The exact full CLI builds took 2.436 s Debug and 3.669 s Release in one run each; peak RSS was 138.9 MB and 208.1 MB, executables were 2,917,264 B and 2,832,080 B, and both ran with stdout `0\n`, empty stderr, and successful `llvm-dwarfdump --verify`. These remain single samples, but they confirm that the combined code path compiles and retains verified DWARF on the updated base. The no-DWARF #74 result, the non-fallible multi-size DWARF sweep, and these combined fallible measurements are separate evidence.

### Post-fix paired full-build measurement

Three alternating pairs compared `main@c5e8c07` with the pre-integration stacked candidate `#81@77777d1` on the canonical 64-child fallible fixture. The candidate contains both #74's throws cleanup changes and #81's DWARF changes, so this comparison measures their combined effect; it does not isolate the incremental benefit of #81 or describe the final integrated HEAD. The raw samples and hashes are preserved in [`async-cleanup-dwarf-postfix-paired-2026-12-26.json`](../benchmarks/results/async-cleanup-dwarf-postfix-paired-2026-12-26.json).

| Ashe build mode | Baseline samples | Candidate samples | Baseline p50 | Candidate p50 | Peak RSS p50, baseline → candidate |
|---|---|---|---:|---:|---:|
| Debug (`-O0 -g`) | 41.638, 40.927, 44.567 s | 1.213, 1.169, 1.342 s | 41.638 s | 1.213 s | 2,711 → 135 MB |
| Release (`-O2 -g`) | 286.448, 251.462, 253.435 s | 3.087, 3.027, 3.086 s | 253.435 s | 3.086 s | 2,773 → 211 MB |

The artifact now records nearest-rank p95 (the maximum of three samples) and 20,000-resample paired bootstrap intervals for build-time and RSS deltas (seed 20261226 for Debug, 20261227 for Release):

| Profile / metric | Baseline p50 / p95 | Candidate p50 / p95 | Paired median delta (95% CI) |
|---|---:|---:|---:|
| Debug build (s) | 41.638 / 44.567 | 1.213 / 1.342 | -40.424 [-43.225, -39.759] s |
| Debug direct-child RSS (decimal MB) | 2,711.339 / 2,802.696 | 135.414 / 137.396 | -2,573.943 [-2,667.282, -2,334.294] MB |
| Release build (s) | 253.435 / 286.448 | 3.086 / 3.087 | -250.349 [-283.361, -248.435] s |
| Release direct-child RSS (decimal MB) | 2,772.976 / 2,858.861 | 210.633 / 211.173 | -2,562.343 [-2,647.687, -2,399.732] MB |

Every command exited successfully, produced exact stdout `0\n`, and had empty stderr. The CLI hashes differed between revisions; the fixture SHA-256 is `2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`. Timing is wall time for `ashe build`, including Clang compilation and linking; validation ran outside the timed interval. RSS is macOS `RUSAGE_CHILDREN.ru_maxrss` for the direct CLI child and does not sum descendant Clang RSS. The host was macOS 27.3.1 ARM64 with Rust 1.99.1 and Clang/LLVM 22.1.8. Three samples support medians and observed ranges, not tail percentiles or broad compiler claims. These results are for one unrolled 64-child fallible workload.

### Artifact and storage management proposal

- Keep build targets separate when source revisions, toolchains, target triples, profiles, or sanitizer flags differ. Reuse a target only for compatible, non-concurrent builds after checking source-path-sensitive test outputs; a prior cross-worktree run produced an identical CLI hash for distinct revisions.
- Keep ASan, TSan, UBSan, LSan, and ordinary build outputs in distinct target directories when their flags or runtimes differ.
- Evaluate lower Rust dependency debug information through per-command Cargo profile environment overrides for development-only builds. Retain project debug information for DWARF and debugger validation; do not change global Cargo configuration.
- Check free space and target sizes before large benchmarks, retain a stated safety margin, and clean only an identified, owned target with no active build. Prefer `cargo clean -p` or a specific target directory; do not use global Cargo or Docker cleanup.
- Pin and reuse one compatible Docker image digest and its layers. After tests, inspect the exact container, mounts, volumes, and evidence location before removing only that container. Never prune shared images, volumes, or build cache as part of this workflow.

This proposal is documentation only. No Cargo or Docker global settings changed.

The macOS LLDB attempts on the Debug executable and `/bin/echo` returned `process exited with status -1 (no such process)`, including with `target.disable-aslr=false`; no system-wide protection was changed. A prior Fedora 44 ARM64 container had LLDB 22.1.8 and ptrace capability, but its dynamic run did not complete after that specific temporary container exhausted the Docker Desktop storage path. The user authorized removal of that exact `ashe-pr-review` container after its identity and mounts were checked; it had read-only source bind mounts and no volumes, and was removed without pruning images or shared caches. Later storage checks showed 58 GiB free. The subsequent ephemeral-container LLDB validation is recorded below. No native Fedora debugger run is claimed. The #81 implementation kept the #74 storage-collision and cleanup tests and added DWARF-specific regressions. On the synchronized #81 checkout, the macOS workspace passed 841 tests with 5 ignored across 62 suites; Clippy with warnings denied, formatting and diff-check passed with Homebrew Clang/LLVM 22.1.8. The focused tests exercised ASan/UBSan; macOS does not support the requested LeakSanitizer mode, so leak detection remains enabled only on supported non-macOS targets. TSan was not rerun because these changes affect emitted control flow and debug metadata, not concurrent runtime code. Fedora 44 ARM64 container LLDB validation covered the documented Debug workloads; Fedora physical and dynamic Release stepping remain unverified. This report's remaining caveats do not negate the limited #81 integration GO.


## Cancellation helper comparison with PR #86 (2026-12-27)

PR #86 is integrated in `main` (merge `08ecb431e9eca5012f2a6dcd1ab52ddd1b17fef2`), and #81 was synchronized to the resulting main at `42d11ee636cec274a8cb6cc2db17c9789f824fa4` before integration. The comparison below was captured before that synchronization and is an isolated local experiment, not a measurement of the current #81 HEAD. It compares the #81-era candidate `cd7ae9b` against local integration `40fa7fe` that adds the #86 cancellation helper. Both use the same fallible, unrolled 64-child fixture (SHA-256 `2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`) and expected stdout hash recorded in the raw JSON artifact.

| Measurement | #81-era candidate | Local #81 + #86 | Change / paired uncertainty |
|---|---:|---:|---|
| LLVM bytes with DWARF | 1,468,252 | 513,308 | -65.0% |
| Basic blocks | 6,248 | 2,094 | -66.5% |
| Instructions | 21,348 | 8,885 | -58.4% |
| LLVM bytes without DWARF | 1,264,720 | 425,666 | -66.3% |
| Debug `ashe build` p50 / p95 (6 pairs) | 1.985 / 12.087 s | 1.024 / 7.016 s | p50 -48.4%; paired median Δ -0.712 s (95% bootstrap CI -3.752 to +1.763 s) |
| Debug direct CLI-child RSS p50 / p95 (6 pairs) | 138.1 / 140.0 MB | 84.6 / 88.4 MB | p50 -38.7%; paired median Δ -52.8 MB (CI -54.7 to -42.7 MB) |
| Debug executable median (range) | 2,917,272 B (2,917,264–2,917,280) | 2,785,176 B (2,785,168–2,785,184) | -132,096 B (-4.5%) in every pair |
| Release `ashe build` p50 / p95 (6 pairs) | 3.756 / 33.093 s | 1.793 / 8.833 s | p50 -52.3%; paired median Δ -1.962 s (CI -13.458 to -1.609 s) |
| Release direct CLI-child RSS p50 / p95 (6 pairs) | 215.7 / 223.0 MB | 122.7 / 125.6 MB | p50 -43.1%; paired median Δ -91.5 MB (CI -100.5 to -84.2 MB) |
| Release executable median (range) | 2,832,096 B | 2,716,512 B | -115,584 B (-4.1%) in every pair |

The six build pairs per profile were interleaved in alternating order; each build's program then ran outside the measured build interval and matched stdout `0\n`, exit status 0, and empty stderr. Raw samples, hashes, exact command metadata, and RSS scope are in [`async-cleanup-dwarf-cancel-helper-paired-2026-12-27.json`](../benchmarks/results/async-cleanup-dwarf-cancel-helper-paired-2026-12-27.json). The artifact's summary records all samples, nearest-rank p50/p95 (with six samples p95 equals the maximum), and 95% bootstrap intervals for the round-paired candidate-minus-baseline median difference (20,000 resamples, seed 20261218). The Debug build-time point estimates are favorable, but the paired interval includes zero because pair 4 reverses (3.114 s baseline versus 7.016 s candidate) and cold-build outliers are large; this six-pair comparison therefore does not establish a robust Debug build-time improvement. The Release build-time interval excludes zero (-13.458 to -1.609 s), although six samples and the observed outliers still limit generalization. RSS intervals and executable deltas are consistently negative across pairs. The RSS field measures the direct CLI child via `RUSAGE_CHILDREN`; it does not add Clang descendant RSS. These measurements describe this fixture and host only; they are not a measurement of the current #81 HEAD after its main synchronization and do not isolate a standalone production delta for #86.

Both DWARF modules passed `opt -passes=verify`; their objects passed `llvm-dwarfdump --verify`. A 100-operation cancellation test passed for 10%, 50%, and 100% cancellation on both the #81-era candidate and local combined candidate. Observed combined runtimes were 277.9, 270.5, and 274.3 ms; these are single test-run observations, not a paired runtime benchmark. The corresponding earlier #81 observations were 284.7, 280.5, and 291.4 ms. A previous 1,000-operation run did not finish within ten minutes and was interrupted; that is a runtime/resource limitation, not a functional failure finding. Focused codegen and async suites passed on the local combined candidate. Hosted checks on #81's synchronized `42d11ee` passed before merge (CI `52054096647`, fuzz `52054096624`), and post-merge CI `52059607522` and fuzz `52059607435` passed on `84c733e`.

The macOS LLDB launch remains blocked even for `/bin/echo`; a separate Fedora 44 ARM64 Docker run later validated dynamic stepping, source breakpoints, cancellation destruction, and fallible catch paths. The environment and exact coverage are recorded below. Static `llvm-dwarfdump` verification is not being used as a substitute for those runtime checks. The private experiment documents structural codegen reduction; #81 and #86 were integrated separately after their own checks and reviews. It does not establish universal compiler or runtime gains.


### Dynamic LLDB validation in Fedora 44 ARM64 Docker (2026-12-27)

A lightweight existing `fedora:44` ARM64 image (280 MB; image ID `sha256:15da97ed9aa94dd3d92c3925eb89520f6c80e07ea7ee24cba848d1f8b6912b3e`) was used in an ephemeral `--rm` container on macOS 27.3.1 ARM64. The container ran with `SYS_PTRACE` and unconfined seccomp only for this command. It is a Fedora 44 Docker guest, not physical Fedora. `rustc` was 1.99.1, Clang 22.1.8, and LLDB 22.1.8. The temporary focused harness was compiled from #81 HEAD `42d11ee`; it exercised the real Linux bridge archive built by Cargo and exact program outputs. The test and an accessor used only to copy each executable were restored and are not in the PR.

- Normal awaits: LLDB resolved the source breakpoint at line 8 before `await`, `thread step-over` stopped at line 9 after the await, and backtraces included `ashe_work.resume` and `ashe_main.resume` with Ashe source locations. The process exited 0 with exact fixture stdout and empty stderr.
- Cancellation: LLDB stopped in `ashe_work.destroy` during structured cancellation. The backtrace showed `ashe_work.destroy`, `ashe_drop_1`, and `ashe_main.resume`. The owned string/array fixture printed only `checkpoint\n`, exited 0, and wrote no stderr.
- Error propagation: LLDB stopped at the catch body on line 72 after the child failure propagated. The backtrace included `ashe_main.resume`; continuing printed exact `0\n`, exited 0, and wrote no stderr.

Command transcripts and stdout/stderr sidecars are in [`async-cleanup-dwarf-lldb-fedora44-2026-12-27`](../benchmarks/results/async-cleanup-dwarf-lldb-fedora44-2026-12-27/); metadata includes binary hashes and sizes. LLDB printed two shared-library section-address mismatch warnings for `libgcc_s` and `libm`; the three consumers still launched, stopped at the requested points, and exited normally. This closes the dynamic validation gap for these three Fedora ARM64 container workloads, including normal stepping, error catch, and coroutine destruction. It does not establish native Fedora behavior or validate all source constructs and optimized Release stepping.

## Incremental structural comparison for PR #81 (2026-12-27)

This deterministic comparison isolates #81 from the already-integrated #74, #86, and #83 changes. Baseline `main@bf8cbdf2dc51cac26582726575def6566e8d1ca3` already contains #74's fallible cleanup, #86's private cancellation helper, and #83's CI-only changes; candidate `42d11ee636cec274a8cb6cc2db17c9789f824fa4` is #81's reviewed head and has the same git tree as merge commit `84c733e331b66294ac88057f0cb96cceffb1ab92`. Both emit the canonical 64-child fallible fixture (`benchmarks/fixtures/async-throws-cleanup-64.ashe`, SHA-256 `2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`). Counts, hashes, CLI/emitter hashes, and `opt -passes=verify` results are recorded in [`async-cleanup-dwarf-incremental-structure-2026-12-27.json`](../benchmarks/results/async-cleanup-dwarf-incremental-structure-2026-12-27.json).

| Structural metric | Baseline (`main@bf8cbdf`) | Candidate (`#81@42d11ee`) | Change |
|---|---:|---:|---:|
| LLVM bytes with DWARF | 7,721,984 | 513,304 | -93.35% |
| Basic blocks with DWARF | 34,410 | 2,094 | -93.91% |
| Instructions with DWARF | 146,276 | 8,885 | -93.93% |
| Shared `await.cleanup` labels | 64 | 1 | -63 labels |
| Implicit cleanup `DILocation` nodes | 0 | 2 | +2 |
| LLVM bytes without DWARF | 425,666 | 425,666 | 0% |
| Basic blocks without DWARF | 2,094 | 2,094 | 0% |
| Instructions without DWARF | 8,885 | 8,885 | 0% |

All four LLVM modules passed `opt -passes=verify` with exit 0 and empty stderr. The nodebug modules are byte-identical (SHA-256 `6221481fb447a3759ed3261fe4f5967f213a6fce9ea5bdacc57bbbb57ad1e9e1`). The Debug candidate keeps one shared `await.cleanup`, retains the incoming source locations, and attaches implicit `DILocation(line: 0, column: 0, isImplicitCode: true)` nodes to shared cleanup blocks; the baseline disables sharing and emits 64 distinct cleanup blocks with 145,304 `!dbg` references versus 7,910 in the candidate. This is a structural module measurement, not a build-time or runtime benchmark. Timing samples collected during this run were not used because unrelated host load (load average roughly 130–150 with many external Clang processes) produced wide outliers, and the nodebug structure already matches previous historical comparisons.

## Integration and hosted CI record (2026-12-27)

The related PRs were integrated into `main` in this order; every hosted CI and fuzz run listed passed on the exact merge commit or reviewed PR head unless noted:

| PR | Merge commit / reviewed head | Evidence |
|---|---|---|
| #74 | merge `93da3a7bc61dbae47e13a647fdb7874756cc95a4` | Post-merge CI `52046525150` success (~17m56s) and fuzz `52046525093` success (~2m19s). |
| #86 | merge `08ecb431e9eca5012f2a6dcd1ab52ddd1b17fef2` | Post-merge CI `52050622609` success (~16m45s) and fuzz `52050622627` success (~2m39s). Extracts future-cancellation loop into private deduplicated LLVM helper; shared with #81's merged tree. |
| #83 | merge `bf8cbdf2dc51cac26582726575def6566e8d1ca3` | Post-merge CI `52054066812` success (~16m07s) and fuzz `52054066701` success (~2m35s). CI/fuzz workflow only. |
| #81 | reviewed head `42d11ee636cec274a8cb6cc2db17c9789f824fa4`; merge `84c733e331b66294ac88057f0cb96cceffb1ab92` | Pre-merge CI `52054096647` success (~16m51s), fuzz `52054096624` success (~2m34s), and fresh Codex review with no findings. Post-merge CI `52059607522` success (~14m24s) and fuzz `52059607435` success (~2m02s). Integrated with limited technical GO for the currently covered cleanup paths; Fedora physical validation and dynamic Release stepping remain open. |

PR #82 documents this experiment and debug validation; it changes documentation and benchmark artifacts only. No functional code is added by #82.

PR #83's workflow changes add PR-only `concurrency` cancellation and cache Cargo registry/index data plus the `cargo-fuzz` binary; they do not change compiler output or runtime behavior. Cached/restored Cargo archives observed in workflow logs were about 22.36 MB, and cached/restored fuzz Cargo archives were about 8.88 MB with `cargo-fuzz 0.13.2` about 0.92 MB. These are observed cache sizes and hits, not proof of a fixed runtime saving. PR-only cancellation was observed during validation: CI run `52060980956` (PR #82, head `28c3ff8`) was cancelled when a newer workflow run started; main-branch runs use a `github.run_id` concurrency group and are not cancelled by this policy. A snapshot of the most recent 100 CI and 100 fuzz runs at 2026-12-27T05:14Z (window from 2026-12-25T23:12:54Z) contained 84 PR runs each; CI showed 16 consecutive PR overlap events totaling 12,261 s (204.3 min) of potentially cancellable remaining runtime (~243.3 min per 100 PR runs), and fuzz showed 6 overlaps totaling 442 s (7.4 min, ~8.8 min per 100 PR runs). Those per-100 figures are history-based estimates, not measured savings; realized savings depend on cancellation timing and run overlap. No compile-time improvement is attributed to cache hits from the available samples.

## 1,000-operation cancellation timeout: causal closure (2026-12-27)

**Symptom.** A 1,000-operation cancellation workload did not finish within ten minutes before PR #86 was integrated. The interrupted run is recorded above as a runtime/resource limitation, not a functional failure.

**Cause (as closed by the PERF lead).** The cost was the expansion of the generated LLVM IR for repeated future-cancellation code, and the time Clang spent optimizing that expanded IR. PR #86 extracts the cancellation loop into one private, deduplicated LLVM helper, which removes that expansion. PR #81 then shares async cleanup under DWARF, further reducing the emitted DWARF LLVM. The stage-level IR evidence is in [`async-cleanup-dwarf-incremental-structure-2026-12-27.json`](../benchmarks/results/async-cleanup-dwarf-incremental-structure-2026-12-27.json): on the 64-child fallible fixture, DWARF LLVM falls from 7,721,984 B to 513,304 B (-93.35%) and basic blocks from 34,410 to 2,094 between `main@bf8cbdf` and `42d11ee`, with `opt -passes=verify` passing. The #81-era versus #81+#86 cancellation comparison is in the section above and in [`async-cleanup-dwarf-cancel-helper-paired-2026-12-27.json`](../benchmarks/results/async-cleanup-dwarf-cancel-helper-paired-2026-12-27.json).

**Evidence limits.**
- The 1,000-timer cancellation stress test passed on an earlier candidate (see [`ASYNC_THROWS_CLEANUP_EXPERIMENT.md`](ASYNC_THROWS_CLEANUP_EXPERIMENT.md)); that run was not repeated on the final integrated `main` for this record.
- No 1,000-operation runtime or build-time sample was collected after #86 in the session that wrote this section. Do not cite a post-#86 1,000-operation duration from this document.
- Measurements are for one fixture on one host (macOS ARM64, Apple Clang/Homebrew LLVM 22.1.8). They are not a general compiler speedup claim.

**IR reproduction and historical hash check.** `ashe build` does not preserve its intermediate `.ll`: `build_file_inner` writes it to a `TemporaryPath`, which removes it when the build returns. The structural artifacts were emitted by a temporary internal example, not by the public `ashe build` command. The recovered helper is now kept at [`crates/ashe-cli/examples/emit_llvm_dwarf_bench.rs`](../crates/ashe-cli/examples/emit_llvm_dwarf_bench.rs). It parses, analyzes, lowers, and calls `emit_with_debug_info(..., optimized: false)` for `debug`; `nodebug` calls `emit`. Build the helper in Cargo's default Debug profile and redirect its stdout:

```bash
cargo build --locked -p ashe-cli --example emit_llvm_dwarf_bench
target/debug/examples/emit_llvm_dwarf_bench benchmarks/fixtures/async-throws-cleanup-64.ashe debug > /tmp/async-throws-cleanup-64.debug.ll
target/debug/examples/emit_llvm_dwarf_bench benchmarks/fixtures/async-throws-cleanup-64.ashe nodebug > /tmp/async-throws-cleanup-64.nodebug.ll
opt -passes=verify -disable-output /tmp/async-throws-cleanup-64.debug.ll
opt -passes=verify -disable-output /tmp/async-throws-cleanup-64.nodebug.ll
shasum -a 256 /tmp/async-throws-cleanup-64.debug.ll /tmp/async-throws-cleanup-64.nodebug.ll
```

Do not set `ASHE_PROFILE_TIMINGS` for the hash reproduction; it writes stage timings to stderr but does not change LLVM output. Use the same source fixture (`2092768dac999df1f1f3ef2edb6769cccddf9d97fe54bd5b10a4647f32625862`) and the Debug emitter settings above. The historical JSON records these expected outputs and emitter-binary hashes:

| Variant | Emitter SHA-256 | Debug LLVM SHA-256 | Nodebug LLVM SHA-256 |
|---|---|---|---|
| `main@bf8cbdf` | `b8b2af77a041299e202b07d775553fb2e9de945eeff9dd3544e541a6d9c2f20a` | `17b5366c60938b345012b312c40cb2c52f9b59419a946fedbe4ccb54f923c021` | `6221481fb447a3759ed3261fe4f5967f213a6fce9ea5bdacc57bbbb57ad1e9e1` |
| `#81` reviewed HEAD `42d11ee` | `49a3e97de56c9cdaa9a80df598b609bed8e1e5cfae71bc4d4c54995dd93146be` | `40517738b33a532dffa0d1a2784f9ed4377713ebf29218346878c3637dc5300d` | `6221481fb447a3759ed3261fe4f5967f213a6fce9ea5bdacc57bbbb57ad1e9e1` |

The two recovered local emitter executables matched the recorded emitter hashes. Re-running them against the matching fixture trees reproduced all four module hashes; all four reconstructed `.ll` files passed LLVM 22.1.8 `opt -passes=verify` with empty stderr. The raw `.ll` files were not part of the historical Git artifacts; their reconstructed copies are retained outside the repository for this review. The versioned example makes future emission reproducible from a source checkout.

The helper was not tracked by either historical revision, so hash reproduction at those revisions requires copying the helper source into a temporary historical worktree before building. From the current repository root, use a fresh path for each revision:

```bash
REV=bf8cbdf2dc51cac26582726575def6566e8d1ca3
TREE=/tmp/ashe-$REV
git worktree add --detach "$TREE" "$REV"
mkdir -p "$TREE/crates/ashe-cli/examples"
cp crates/ashe-cli/examples/emit_llvm_dwarf_bench.rs "$TREE/crates/ashe-cli/examples/"
(cd "$TREE" && cargo build --locked -p ashe-cli --example emit_llvm_dwarf_bench)
"$TREE/target/debug/examples/emit_llvm_dwarf_bench" "$TREE/benchmarks/fixtures/async-throws-cleanup-64.ashe" debug > /tmp/async-throws-cleanup-64.debug.ll
"$TREE/target/debug/examples/emit_llvm_dwarf_bench" "$TREE/benchmarks/fixtures/async-throws-cleanup-64.ashe" nodebug > /tmp/async-throws-cleanup-64.nodebug.ll
opt -passes=verify -disable-output /tmp/async-throws-cleanup-64.debug.ll
opt -passes=verify -disable-output /tmp/async-throws-cleanup-64.nodebug.ll
shasum -a 256 /tmp/async-throws-cleanup-64.debug.ll /tmp/async-throws-cleanup-64.nodebug.ll
```

Repeat with `REV=42d11ee636cec274a8cb6cc2db17c9789f824fa4` and different output paths. The fixture path and expected hashes are the ones in the table above. This preserves the historical codegen and fixture while making the temporary helper available; it does not claim the helper was part of either historical commit. Remove only these worktrees after the checks if desired.

**1,000-operation follow-up.** The repository already has `mass_timer_cancellation_retires_all_handles_at_10_50_and_100_percent`, which generates and runs 1,000 real timer operations at three cancellation rates and checks handles, wakes, and output. It is a functional stress regression, not a timed reproduction of the prior ten-minute run. The historical 1,000-timer pass was on an earlier candidate; this document makes no new post-#86 duration or performance claim. The existing workspace test will run in the PR's hosted CI. A separate timed workload is only needed before making a current 1,000-operation performance claim, and should be coordinated with CI and measured on an idle host.

**Open items (not blocking CORE or AI).** Low-load definitive benchmark of `main`; isolated runtime performance; physical Fedora x86_64 validation; dynamic LLDB stepping in Release; focused TSan where applicable.
