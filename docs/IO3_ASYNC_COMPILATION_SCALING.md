# IO3 async compilation scaling investigation

**Status:** investigation complete; no production codegen optimization was implemented. The functional compiler baseline is merge commit `d7ea34a34592263418c4680192ad491df49e25c8`. The private HTTP/1 GET provider keeps its existing limited GO. This report does not grant a broader IO3 or v0.9 GO.

## 1. Executive finding and root cause

The expansion begins in Ashe's LLVM text emitter, before Clang's optimization and coroutine passes. The `await` emitter creates a cancellation block at every static await. Each block emits the complete active taskgroup exit cleanup and the complete async owned-binding cleanup. When a taskgroup has `N` children and its parent contains `N` awaits, each await copies `O(N)` cleanup IR, yielding `O(N²)` generated IR. The repeated cleanup is guarded by ownership flags at runtime; these measurements show duplicated generated paths, not duplicate drops on one execution.

This is demonstrated without timers, a provider, or networking. A generated source with `N` child tasks, each calling an async function that itself awaits once, followed by `N` parent awaits produces 35,125 bytes and 180 blocks at `N=1`, and 16,354,496 bytes and 81,135 blocks at `N=64`. The source is 209 and 3,965 bytes respectively. Function count stays at 20. Over `N=16..64`, LLVM bytes rise 14.5x and blocks 14.0x for a 4x increase in `N`; LLVM emission p50 rises 13.5x. The measured ratios approach the 16x increase expected from a quadratic term as fixed small-program costs recede.

The original HTTP workload has the same signature: 3,372 to 17,806 source bytes, 44,659 to 16,394,333 LLVM bytes, 193 to 81,148 blocks, and 23 functions at both endpoints. The input source grows 5.3x while the generated module grows 366.9x. A provider-free taskgroup workload reproduces essentially the same 16.35 MB / 81.1k-block module, so Reqwest is not the cause.

Clang then spends substantial time optimizing this already-large CFG. Two Clang 22.1.8 per-pass reports on the same hashed 64-operation LLVM input attribute most pass wall time to `JumpThreadingPass` and `LoopRotatePass`. The two observed total wall times were 178.0 s and 119.7 s; both emitted byte-identical optimized LLVM. This variation is too large to present one pass-profile wall time as a stable benchmark. `CoroSplitPass` accounted for 2.10 s and 1.81 s in those runs, so coroutine splitting is not the main cost.

## 2. Reproduction and measurement boundary

The benchmark harness is [`benchmarks/profile_async_codegen.py`](../benchmarks/profile_async_codegen.py), with fixture-shape checks in [`benchmarks/test_profile_async_codegen.py`](../benchmarks/test_profile_async_codegen.py). It uses the internal `emit_llvm_fixture` example to inspect the unoptimized textual LLVM module and the existing compiler's `ASHE_PROFILE_TIMINGS` output for separate lexer, parser, semantic, lowering and LLVM-emission stages. Lowering includes specialization. The CLI stage samples run through `ashe check`; the original harness only executed size 1 per shape. The corrected harness executes every selected source before timing it. The await-loop shape is checked at all sizes 1 through 64, while its source and LLVM shape stay constant.

The [independent revalidation](../benchmarks/results/io3-async-revalidation.json.gz) ran all 81 combinations with the default Debug run profile, timing diagnostics off, exit zero, byte-exact stdout and empty stderr. Use the matrix command below with five repeats. All 81 tuples of workload, size, source hash and raw LLVM hash matched the original matrix plus focal records. Compiler source hashes match, CLI and emitter binary hashes differ. This establishes fresh functional evidence for those sources, without retroactively validating the original binaries or the separate Clang O2 output. The optional Clang diagnostic now consumes only an already selected and checked input. The harness hash in the rerun was read at completion after editing the optional Clang path during the campaign. That path was disabled for the rerun. The subsequent tool selection fix pins the CLI name clang to the selected executable in a temporary directory. For the archived run, Homebrew clang and clang-22 were verified to refer to the same file. A follow-up with explicit clang-22 ran sizes 2 and 4 and profiled size 2.

The original full matrix records sizes 1, 2, 4, 8, 16, 24, 32, 48 and 64 with three stage-profile samples per workload and size. The critical taskgroup/await shape has a separate five-sample run. Workload order is reversed on alternating rounds. Each source and LLVM module has a SHA-256; stage samples retain wall time and process peak RSS. Counts are textual module counts: function definitions, labels, and instruction lines in the emitter's two-space format. These instruction counts are exact for this emitter output; they are not dynamic instruction counts.

Host: macOS 27.3.1 ARM64; Rust/Cargo `1.99.1`; Python `3.14.7`; Homebrew Clang/LLVM `22.1.8`. Compiler code is the `d7ea34a` baseline; the diagnostic example and harness were local changes, recorded by a compiler-source SHA-256 in the result. The tree was dirty only for this research instrumentation and harness. No main checkout or `target/` was used. This is macOS ARM64 evidence, not Fedora evidence.

Reproduce the matrix with a compatible LLVM 22 installation:

```sh
CARGO_TARGET_DIR=/tmp/ashe-async-scale-target \
  cargo build -p ashe-cli --locked --bin ashe --example emit_llvm_fixture

PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
python3 benchmarks/profile_async_codegen.py \
  --binary /tmp/ashe-async-scale-target/debug/ashe \
  --emitter /tmp/ashe-async-scale-target/debug/examples/emit_llvm_fixture \
  --sizes 1,2,4,8,16,24,32,48,64 --repeats 3 \
  --output /tmp/ashe-async-scale-matrix.json
```

Reproduce the Clang diagnostic separately. It deliberately performs one expensive `-O2` pass profile for the 64-operation shape and writes a temporary optimized LLVM module whose digest and counts enter the JSON:

```sh
PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
python3 benchmarks/profile_async_codegen.py \
  --binary /tmp/ashe-async-scale-target/debug/ashe \
  --emitter /tmp/ashe-async-scale-target/debug/examples/emit_llvm_fixture \
  --sizes 1,2,4,8,16,24,32,48,64 \
  --workloads taskgroup_async_child_await_all --repeats 5 \
  --clang-profile-size 64 \
  --output /tmp/ashe-async-scale-clang.json
```

`opt`, `llvm-as`, `llvm-dis`, `llvm-size` and Clang 22.1.8 were present. `opt --print-passes` listed `coro-early`, `coro-split`, `coro-elide` and `coro-cleanup`; Clang accepted the emitted textual IR and `-ftime-report=per-pass`. The diagnostic used Clang's own driver pipeline, not an invented pass sequence. Pass timing reports and result hashes are preserved in [`benchmarks/results/macos-arm64-io3-async-compilation-scale-2026-12-25.json.gz`](../benchmarks/results/macos-arm64-io3-async-compilation-scale-2026-12-25.json.gz), with the two raw reports preserved losslessly as separate gzip files beside it. The uncompressed result SHA-256 is `3a424047bd5088e1e61c76566341dfbb825c3b1222feb496e4eeecd1755b9bf2`; the compressed artifact SHA-256 is `1f54489fe69b59633ba48f0ec32d8f480eca80f40ffd8c0d6a0facfbff72e586`.

## 3. Stage profile and growth curves

The table below is the five-sample provider-free `taskgroup_async_child_await_all` shape. Stage values are medians in milliseconds; RSS is the process peak during `ashe check`, not compiler-owned memory alone.

| Operations | Source bytes | LLVM bytes | Blocks | Functions | Instructions | Lexer | Parser | Semantics | IR lowering | LLVM emission | Peak RSS |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 209 | 35,125 | 180 | 20 | 622 | 0.024 | 0.031 | 0.188 | 0.067 | 0.463 | 5.42 MiB |
| 8 | 608 | 334,241 | 1,727 | 20 | 5,697 | 0.050 | 0.052 | 0.275 | 0.110 | 2.614 | 6.38 MiB |
| 16 | 1,085 | 1,129,005 | 5,775 | 20 | 18,937 | 0.079 | 0.068 | 0.368 | 0.138 | 8.196 | 9.11 MiB |
| 32 | 2,045 | 4,221,776 | 21,167 | 20 | 69,225 | 0.142 | 0.095 | 0.537 | 0.205 | 28.963 | 16.09 MiB |
| 64 | 3,965 | 16,354,496 | 81,135 | 20 | 265,033 | 0.260 | 0.157 | 0.926 | 0.355 | 110.608 | 39.92 MiB |

The other isolated shapes show where this behavior does and does not apply:

| Shape, size 1 → 64 | LLVM bytes | Blocks | Interpretation |
| --- | ---: | ---: | --- |
| Synchronous unrolled statements | 8,842 → 13,237 | 45 → 45 | Source work grows, CFG block count stays fixed. |
| Async child tasks without child suspension | 23,560 → 452,208 | 117 → 2,259 | Near-linear code growth in this shape. |
| One await in a loop, runtime bound 1 → 64 | 25,795 → 25,796 | 132 → 132 | One static await site; dynamic repetition does not expand the CFG. |
| Sequential static awaits | 24,668 → 662,296 | 125 → 5,417 | Superlinear cleanup growth without a taskgroup fanout. |
| Taskgroup fanout and parent awaits | 29,899 → 16,349,207 | 150 → 81,105 | Near-quadratic CFG growth. |
| Nested one-child taskgroups | 45,500 → 1,040,002 | 235 → 5,590 | Depth grows approximately linearly here; nesting alone is not the culprit. |
| Owned child results | 30,864 → 16,382,938 | 155 → 81,110 | Same repeated cleanup shape with owned values. |
| Fallible children and `try await` | 38,326 → 32,639,998 | 196 → 159,460 | Larger error/cancellation paths; also contains a separate quadratic compile-time lookup. |

The loop fixture keeps one static await and nearly constant source and IR as its loop bound changes. This separates static source/CFG size from dynamic sequential operation count. The HTTP report additionally compiled one 64-task binary and varied runtime request load through the provider; that is runtime concurrency evidence, not a family of separately compiled source programs. Its 64-request run admitted 32 and rejected 32 under the provider's 32-request HTTP sublimit.

The HTTP report's original three-sample compiler profile records 1 → 64 source bytes `3,372 → 17,806`, LLVM bytes `44,659 → 16,394,333`, blocks `193 → 81,148`, and functions `23 → 23`. Parse (which included its internal lexer in that harness) changes from about 0.6 ms to 2.4 ms; semantics from 1.3 ms to 4.6 ms; IR lowering including specialization from 0.5 ms to 2.0 ms; LLVM emission from 1.395 ms to 155.078 ms. Its Clang optimize/coroutine-lowering phase changes from 86.2 ms to 128.108 s, while C compilation stays near 0.29 s and link near 0.18–0.26 s. These exact HTTP figures are historical IO3-B1 evidence, not a new HTTP campaign. The original artifact records a dirty worktree and per-source/per-IR hashes; its base commit is `88f30f3`.

### Clang pass attribution

The exact synthetic input used for the replay is source SHA-256 `ecc8b2b621ac6bade013792226846856832b1b922bfd6ec9552b6c442e0249f7`, LLVM SHA-256 `998b86f2ac98f3600e415b7c41c48d6c03fc263f1626bb4f69a394695c557a7f`. The current emitter reproduced that LLVM file byte-for-byte. Both Clang profiles produced optimized IR SHA-256 `7ac417bbe2f433e428edd921dc91ab7444c351e5564e1e249113e7c36533e67f`.

| Pass | Earlier wall | Replay wall |
| --- | ---: | ---: |
| `JumpThreadingPass` | 114.39 s | 77.28 s |
| `LoopRotatePass` | 37.64 s | 25.30 s |
| `SimplifyCFGPass` | 4.94 s | 3.25 s |
| `CoroSplitPass` | 2.10 s | 1.81 s |
| Full pass pipeline wall | 178.01 s | 119.73 s |

`JumpThreadingPass` plus `LoopRotatePass` account for about 86% of the pass wall time in both runs. The source module already contains 81,135 blocks before these passes. After `-O2`, the module is 25,662,267 bytes with 43,867 blocks, 313,177 instruction lines and 10 functions: LLVM changes the CFG and increases textual byte/instruction size, but its coroutine split is a small share of the measured time. This distinguishes an expanded Ashe input from costly downstream optimization of that input.

## 4. Exact code paths

- [`function_async.rs`](../crates/ashe-codegen-llvm/src/function_async.rs#L130) implements `FunctionEmitter::emit_await`. Its cancellation block calls `emit_cancel_future_frame`, then `emit_taskgroup_exit_cleanup(0)` and `emit_async_owned_cleanup` before final suspension.
- [`function_async.rs`](../crates/ashe-codegen-llvm/src/function_async.rs#L86) implements taskgroup cleanup by iterating active groups and then every child in each group, emitting queue entry, future cancellation and drop IR.
- [`function_async.rs`](../crates/ashe-codegen-llvm/src/function_async.rs#L551) walks the function's recorded owned-binding order and emits drop code for each binding. `emit_drop_binding` consults ownership flags, preserving runtime exactly-once behavior, but every await still receives another emitted copy of those checks and branches.
- [`function_async_taskgroup.rs`](../crates/ashe-codegen-llvm/src/function_async_taskgroup.rs#L225) contains the fallible join. Its cancellation arm loops through children and calls `children.iter().position(...)` to recover the same index; the compiler-side comparison count is `1 + 2 + ... + N` for `N` children. This is a separate, direct `O(N²)` compile-time traversal. It increases lowering work but does not explain the dominant repeated await-cleanup CFG.

The expansion therefore has two proven sources: repeated emitted cleanup per static await, which creates quadratic IR for the tested fanout shape; and a nested compile-time lookup in the fallible join, which is quadratic work in that code path but emits a linear number of child cases in that one loop. The measurements do not establish that all async programs or all codegen paths are quadratic.

## 5. Workload coverage

| Requested class | Evidence in this investigation | Limit |
| --- | --- | --- |
| Sync repeated code | `sync_unrolled`, 1–64 | All selected sizes revalidated; no sync runtime comparison campaign. |
| Async without effective child suspension | `async_no_await` | All selected sizes revalidated. |
| Sequential await | `await_sequential` | Static await count grows with size; all selected sizes revalidated. |
| Repeated awaits with fixed source | `await_loop` | Bounds 1–64; `ashe check` at all sizes and exact-output runs at all selected bounds (`2080` at 64). |
| Independent tasks / taskgroups | `taskgroup_await_all`, provider-free child-await shape | Provider-free synthetic futures; not Tokio timers. |
| Nested taskgroups | `taskgroup_nested`, depth 1–64 | Tests nested code shape, not deeply nested dynamic runtime pressure. |
| Tokio timers | Existing IO2.5 timer evidence | Reused; no new timer campaign in this study. |
| Provider simulated, no networking | `ready`/`fetch` taskgroup shape | A compiler fixture, not a separately linked provider. |
| HTTP Reqwest | Existing IO3-B1 report and archive | Reused historical end-to-end run; no public HTTP API. |
| Owned cleanup | `owned_cleanup` | All selected sizes revalidated. |
| Throws/error propagation | `throws_cleanup` | All selected sizes revalidated. Fallible join code inspected. |
| Source unrolled versus equivalent loop | `await_sequential` and `await_loop` | The loop is sequential; no grammar-supported dynamic fanout API exists in this slice. |
| Runtime operation count with one binary | IO3-B1 64-task HTTP binary | Runtime-side harness varies provider requests; compiler work is fixed for that executable. |

## 6. Compiler references

These are architecture references, not matched performance results. No cross-language timing claim is made because comparable safety, runtime and source workloads were not measured.

| Project and primary source | Relevant mechanism | Relevance to Ashe |
| --- | --- | --- |
| [Rust 1.84.0 `rustc_mir_transform/src/coroutine.rs`](https://github.com/rust-lang/rust/blob/9fc6b43126469e3858e2fe86cafb4f0fd5068869/compiler/rustc_mir_transform/src/coroutine.rs) and [coroutine state-machine documentation](https://doc.rust-lang.org/1.84.0/unstable-book/language-features/coroutines.html) | MIR coroutine transform computes locals crossing suspension, creates state dispatch and a state-aware drop shim; drop elaboration precedes coroutine conversion. | Put liveness and drop-state decisions in Ashe's compiler IR/lowering before emitting LLVM. Do not port MIR ABI or assume every source local belongs in every frame state. |
| [Swift 6.2 SILGen concurrency](https://github.com/swiftlang/swift/blob/1ff1cc1170617ab23ab74aa8b741c8daca1903f6/lib/SILGen/SILGenConcurrency.cpp), [SIL async continuation types](https://github.com/swiftlang/swift/blob/1ff1cc1170617ab23ab74aa8b741c8daca1903f6/docs/SIL/Types.md), and [SIL instructions](https://github.com/swiftlang/swift/blob/1ff1cc1170617ab23ab74aa8b741c8daca1903f6/docs/SIL/Instructions.md) | SIL models explicit async continuation and resume/error successors; compiler lowering and async demotion operate on SIL. | A useful model for explicit suspension and cleanup states before LLVM. Swift's runtime, ABI and ownership rules are not interchangeable with Ashe's. |
| [Clang C++ coroutine lowering at LLVM 22.1.8](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.8/clang/lib/CodeGen/CGCoroutine.cpp), [LLVM coroutine pass source](https://github.com/llvm/llvm-project/tree/llvmorg-22.1.8/llvm/lib/Transforms/Coroutines), [LLVM coroutine pass documentation](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.8/llvm/docs/Coroutines.rst) | Frontend emits coroutine protocol and intrinsics; CoroSplit constructs frame/resume/destroy functions and lowers suspension; later generic passes optimize the resulting CFG. | The profiling confirms LLVM receives Ashe's large input. LLVM coroutine passes cannot undo duplicated cleanup text before parsing, and CoroSplit is not the dominant timed pass here. |
| [Go 1.25.5 runtime scheduler](https://github.com/golang/go/blob/fefb02adf45c4bcc879bd406a8d61f2a292c26a9/src/runtime/proc.go) | Go schedules stackful goroutines through runtime `g`, `m`, and `p` machinery rather than lowering every `await` into an LLVM stackless state machine. | Useful contrast for scheduler identity and stack model only; it does not solve Ashe's generated CFG or provide a drop-in lowering. |
| [Zig 0.15.2 language reference](https://github.com/ziglang/zig/blob/3eac10ac2933d96a71a90a1424659238169d5f28/doc/langref.html.in#L4259) and [stackless coroutine proposal #23446](https://github.com/ziglang/zig/issues/23446) | The pinned reference says async functions regressed with 0.11 and links a proposal for stackless coroutine primitives. | No stable implementation to reuse for this investigation; treat the proposal as design discussion, not implementation evidence. |

## 7. Alternatives and recommendation

| Alternative | Expected effect | Safety/runtime/debug impact | Assessment |
| --- | --- | --- | --- |
| Keep current expanded cleanup and rely on LLVM | No emitter changes; large input remains. | Existing behavior retained, but current compile-time and memory growth remains. | Not acceptable as the long-term fix for the measured large shape. |
| Replace `position` with indexed enumeration in the fallible join | Removes the nested compile-time search, preserving constants and child order. | No ownership or runtime semantic change; should be a low-risk isolated edit. | First small implementation prototype; it will not fix the main IR expansion. |
| Cache/deduplicate identical cleanup emission by lexical cleanup plan | Can share code when awaits have the same group and owner state. | Requires proving that group and drop state are identical; plans that grow per await may still duplicate. | Worth a focused prototype, not sufficient alone. |
| Shared cancellation cleanup with explicit active/drop flags | Emits a common cleanup body and lets each await edge enter it; addresses growing owned sets and repeated taskgroup cleanup. | Must preserve child cancellation, group lifetime, drop flags, error ordering and shutdown semantics. Debug locations need mapping to the originating await. | Preferred direction if backed by a small codegen prototype and tests. |
| Liveness/drop-state plan before LLVM | Avoids retaining or cleaning values outside each suspension's live set and provides the data needed for shared cleanup. | Changes an internal lowering contract; must preserve state-specific exactly-once drops and taskgroup child ownership. | Strong reusable mechanism, but the current implementation does not provide the needed async liveness plan. |
| General IR optimizer or global LLVM flag changes | Could remove some redundant CFG after emission. | Adds a new optimizer surface or shifts cost; cannot recover the time/memory already spent building a huge textual IR. | Do not pursue as the root fix. |

**Recommendation: GO for a separate, narrowly scoped implementation prototype; NO-GO for merging an optimization now.** Start with indexed enumeration in the fallible join, then prototype function-level shared cancellation cleanup backed by existing `owned_flags` and explicit active taskgroup state. Do not build a generic optimizer. Before adoption, demonstrate the 64-operation generated IR is no longer quadratic in cleanup work, run the full ownership/cancellation/taskgroup regression set, compare small and large builds, and measure runtime resume/cancel/shutdown to rule out a code-size win that regresses execution. If active-group state cannot be represented safely with the current IR, bring that internal design back for review before changing the emitter.

## 8. Regression strategy and acceptance evidence for a future fix

Keep this generated workload and its exact expected output. Add a focused generator/emitter regression that records cleanup-emission visits or emitted cleanup-body counts for sizes 8, 16, 32 and 64; assert the common cleanup body is emitted once per equivalent state rather than once per await. A timing threshold alone is too noisy. Retain source bytes, IR SHA-256, functions/blocks/instruction lines, stage samples, Clang pass report, peak RSS, and exact output for the fixed workload.

For the functional candidate, rerun owned temporaries, taskgroups, nested groups, error propagation, cancellation during await, completion/cancellation races, and shutdown cleanup. Run generated LLVM through the existing Clang pipeline and relevant sanitizers. Compare the same host/toolchain and source shape against this baseline; report paired runtime wake/resume, cancellation and shutdown results as well as compile time and executable size. No runtime profile comparison was performed here because there is no functional candidate.

## 9. Limitations and decision

- This confirms a quadratic cleanup-emission path in the tested taskgroup/await workload and a separate quadratic fallible-child index scan. It does not prove that every async source has quadratic behavior.
- The main isolated matrix is on macOS ARM64 with Rust 1.99.1 and Clang 22.1.8. Fedora 44/45 and other architectures were not run for this investigation. The IO3-B1 measurements are reused historical macOS evidence.
- Three samples cover the full shape matrix; the principal fanout shape has five stage samples. Clang's expensive 64-operation pass profile has two diagnostic observations, which differ by about 49 seconds. Do not use them as a stable p95 or service-level budget.
- RSS is process peak RSS from `getrusage`; it is not a phase-local compiler heap measurement. Coroutine frame byte size and post-native-codegen machine-code size were not measured in the isolated synthetic profile.
- No production optimization prototype, sanitizer campaign, Fedora run, or cross-language benchmark was completed. There is no candidate-vs-baseline runtime result.
- Workspace tests, frontend fuzzing and main CI for PR #65 are separate evidence. This research change changes only benchmark instrumentation/example/docs and does not change compiler runtime semantics.

The next implementation gate is a local, isolated codegen prototype and regression proof for shared cleanup; this report is not authorization to merge a functional optimization. IO3 remains limited to its existing private HTTP/1 GET provider. No POST, JSON, Axum, grammar, executor, or global v0.9 decision is part of this study.
