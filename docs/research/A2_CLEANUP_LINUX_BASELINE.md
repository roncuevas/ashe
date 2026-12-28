# A2: cleanup scaling on Linux

Status: **A2-REPRO completed as an experimental characterization on Fedora 44 aarch64 in a
container** (accepted by the maintainer and merged in
[#138](https://github.com/roncuevas/ashe/pull/138), `c086a57`). **Native Fedora x86_64
reproduction is pending** as an independent cross-platform validation, required before the
performance conclusions are treated as general. Measured 2026-12-28. No compiler code changed. Nothing here selects a
cleanup representation (A3).

## Summary

- On Linux, cleanup code grows **quadratically** in three places: each synchronous error or
  early exit with live owned values, each `await` cancellation edge (even when every value is
  `Int`), and, in async functions with owned values, both at once.
- The previous hypothesis (duplicated `await.cleanup` tails) is **confirmed for IR size,
  Debug time and Debug memory**, and **refuted as the sole cause of Release time**.
- A second, independent cost exists: LLVM backend passes are superlinear on the coroutine
  resume function even after the IR is made linear.
- With 200 `try await` calls returning `Array<Int>`, one Release build takes 170 s (p50 of 3)
  and one Debug build peaks at 3.9 GiB.

## Method

| Item | Value |
|---|---|
| Measured source | `729bb8f78edd15ba679c5dec6fd91ea039585457` |
| Compared source | `16e9f7131b1964c7c1dd167021e6a4064d224421`; IR also against `5b50a5831a687c74eddd41900e20ec7fbc143e8e` and `6f880d12c6cd752cfd3879ca75d3e72a1f552046` (all `origin/main` on 2026-12-28) |
| Host | Apple M1 Pro, 16 GiB, macOS 27.3.1 |
| Virtualization | Docker Desktop linuxkit VM, kernel 7.0.14, aarch64, 8 CPUs, 7.7 GiB |
| Container | Fedora 44, `fedora@sha256:15da97ed9aa94dd3d92c3925eb89520f6c80e07ea7ee24cba848d1f8b6912b3e`, cgroup 6 GiB, no swap |
| Toolchain | Clang 22.1.8, GNU ld 2.46.1, rustc/cargo 1.100.1, Python 3.14.11 |
| Profiles | Debug `-O0 -g`; Release (`--release`) `-O2 -g` |
| Per-build limits | 5 GiB address space per process; 300 s (baseline), 600 s (follow-ups) |

`benchmarks/measure_cleanup_scaling.py` builds every case once with `clang` and `ld` wrappers
(IR shape, pass report, linker time), then times them in shuffled rounds (seed 2): 15 rounds
when a build takes under 10 s, 5 under 60 s, else 3. p50 is the median; p95 is the nearest
rank, which is the maximum when n is 3 or 5. Every executable had to exit 0 with the exact
expected stdout and empty stderr. Every Ashe build is a clean build; the CLI has no
incremental mode.

Result: **172 cases, 2468 timed samples, all successful**; no censored case in the baseline.
No sample was discarded.

### Workloads

| Name | Shape (n calls or children) |
|---|---|
| `{sync,async}_{call,try}_{int,owned}` | n sequential calls in one function: plain or `try`, sync or `await`, returning `Int` or `Array<Int>` |
| grid | `async_call_int`, `async_try_int` with 25/50/100 extra live `Array<Int>` values |
| `early_returns` | historical fixture: n bindings, each followed by an early `return` |
| `taskgroup_await_all`, `owned_cleanup`, `throws_cleanup` | existing `profile_async_codegen.py` fixtures, n children |

`sync_try_*` is byte-identical to the historical `docs/research/experiments/cleanup_scaling.py`.
The other factorial shapes are new in A2.

### Conditions and noise

- The host was shared with unrelated sessions: host 1-minute load during the baseline was
  2.6–86.7 (median 15.9); load inside the VM was 0.9–9.3. **Absolute times are noisy**
  (p95/p50 up to 3.0 among builds over 1 s). IR metrics are not affected.
- The host load sampler of the first session stopped at 07:35:25Z while the measurement went
  on; a second sampler started at 07:36:04Z. The 39 s between them are not reconstructed.
- `memory.events` showed `oom_kill 1` throughout: it predates the baseline (an unlimited
  preliminary build) and did not increase.
- RSS of a build is the largest process of the tree, not the sum.

## Growth

Build time p50 in seconds / peak RSS in MiB:

| workload | profile | n=10 | 25 | 50 | 100 | 150 | 200 |
|---|---|---:|---:|---:|---:|---:|---:|
| sync_try_owned | debug | 0.04/70 | 0.04/71 | 0.05/73 | 0.08/79 | 0.15/90 | 0.26/104 |
| sync_try_owned | release | 0.05/77 | 0.05/78 | 0.08/81 | 0.31/88 | 1.08/104 | 1.63/128 |
| early_returns | release | 0.04/76 | 0.05/77 | 0.08/80 | 0.31/89 | 1.07/104 | 2.53/129 |
| async_call_int | debug | 0.15/91 | 0.18/91 | 0.25/92 | 0.61/147 | 1.39/250 | 2.56/577 |
| async_call_int | release | 0.28/99 | 0.31/99 | 0.67/99 | 2.73/142 | 9.42/232 | 21.46/301 |
| async_try_int | release | 0.30/99 | 0.34/99 | 0.75/100 | 3.24/163 | 11.89/262 | 28.35/400 |
| async_call_owned | debug | 0.16/91 | 0.20/91 | 0.35/106 | 1.20/226 | 2.90/681 | 6.51/1862 |
| async_call_owned | release | 0.33/99 | 0.51/99 | 1.49/117 | 7.88/211 | 29.95/358 | 71.76/551 |
| async_try_owned | debug | 0.18/91 | 0.23/91 | 0.45/125 | 1.79/354 | 4.97/1352 | 15.64/3921 |
| async_try_owned | release | 0.34/99 | 0.62/99 | 2.09/127 | 13.83/258 | 55.48/464 | 169.69/763 |
| throws_cleanup | release | 0.33/99 | 0.46/99 | 0.74/100 | 1.29/124 | 2.08/151 | 3.21/174 |

`ashe_drop_*` call sites in the emitted IR:

| workload | n=10 | 25 | 50 | 100 | 150 | 200 | exponent 100→200 |
|---|---:|---:|---:|---:|---:|---:|---:|
| sync_try_owned | 56 | 326 | 1276 | 5051 | 11326 | 20101 | 1.99 |
| early_returns | 65 | 350 | 1325 | 5150 | 11475 | 20300 | 1.98 |
| async_call_int | 78 | 378 | 1378 | 5253 | 11628 | 20503 | 1.96 |
| async_try_int | 91 | 406 | 1431 | 5356 | 11781 | 20706 | 1.95 |
| async_call_owned | 144 | 729 | 2704 | 10404 | 23104 | 40804 | 1.97 |
| async_try_owned | 202 | 1057 | 3982 | 15457 | 34432 | 60907 | 1.98 |
| throws_cleanup | 82 | 202 | 402 | 802 | 1202 | 1602 | 1.00 |

IR bytes follow the same shape (exponents 1.73–1.94 for the rows above except the taskgroup
fixtures at 0.98–0.99). At n=200, `async_try_owned` emits 16.8 MiB of IR, 124 141 blocks,
315 813 instructions and 207 suspend points; the optimizer returns 44.8 MiB of IR.

Controls: `sync_call_int`, `sync_try_int` and `sync_call_owned` do not grow quadratically and
build in under 0.6 s at n=200. The three taskgroup fixtures are linear in the number of
children.

Awaits × live values (`async_call_int`, Release): drop sites grow linearly in the live count L
with slope n+2, so the cost is the **product** of awaits and live values.

| n | L=0 | 25 | 50 | 100 |
|---:|---|---|---|---|
| 10 | 0.28 s, 78 | 0.38 s, 378 | 0.48 s, 678 | 0.87 s, 1278 |
| 50 | 0.67 s, 1378 | 0.95 s, 2678 | 1.27 s, 3978 | 2.09 s, 6578 |
| 100 | 2.73 s, 5253 | 3.37 s, 7803 | 4.20 s, 10353 | 6.04 s, 15453 |

### Stage attribution

Frontend stages and LLVM emission are not the cause: at `async_try_owned` n=200 Release,
semantic analysis 0.44 ms, ownership 0.04 ms, IR lowering 1.2 ms, emission 119 ms, Clang plus
link 169.5 s (linker alone 0.095 s). `early_returns` n=400 shows the largest frontend cost
seen (25 ms semantic, 17 ms ownership) against 16.9 s total.

### Limits reached

Extended series, 5 GiB per process, 600 s, one sample each (`extend.jsonl`):

| workload | Debug | Release |
|---|---|---|
| async_call_int | 300 ok (7.1 s, 2.3 GiB); **400 censored by memory** | 400 ok (92 s, 983 MiB) |
| async_try_int | 300 ok (7.2 s, 2.3 GiB); **400 censored by memory** | 400 ok (128 s, 1.3 GiB) |
| async_try_owned | **250 censored by memory** | 250 ok (374 s); **300 censored by time** |

No global OOM occurred.

## Causal analysis

### 1. One cancellation tail per await (async)

`register_owned_binding` clears the cached `await_cleanup` label
(`crates/ashe-codegen-llvm/src/function_core.rs`). `emit_await` registers each awaited future
as an owned temporary and keeps it registered after consumption, guarded by a `drop.live`
flag (`function_async.rs`). So every await invalidates the cache and emits a new tail that
drops every temporary registered so far: n awaits give n(n+1)/2 sites, even for `Int`.

At n=200, `async_call_int`: 20 101 of 20 503 sites are under `await.cleanup`.

### 2. One error tail per distinct live set (sync and async)

`route_error` (`function_errors.rs`) shares a tail only when the key (targets, groups, live
drops, pending temporaries) is equal. With owned locals every `try` has a different live set:
n(n-1)/2 sites (19 900 at n=200 in `sync_try_owned`). With `Int` the set is empty and the
code is linear. Early `return` behaves the same way. This is independent of async.

### 3. Counterfactual on the emitted IR

`probe_cleanup_cause.py intervene` edits the IR, never the compiler. `shared_cancel_tail`
redirects all cancellation edges to the function's last tail, which is valid for these
fixtures because live flags start false. Behaviour (stdout) was checked at n=25; **neither
the cancellation path nor pending temporaries were executed**. The intervention is therefore
**not a semantically validated implementation**: it is a diagnostic, not a design. A smaller
IR also does not by itself show a faster Release build.

Clang object compilation, p50 (`intervene.jsonl`, 3 rounds; 2 for owned n=200):

| case | drop sites | `-O0` s | `-O0` RSS MiB | `-O2` s |
|---|---|---|---|---|
| async_call_int 200 | 20503 → 603 | 2.53 → 0.19 | 577 → 98 | 19.4 → **24.0** |
| async_try_int 200 | 20706 → 806 | 2.38 → 0.19 | 586 → 103 | 24.2 → **28.4** |
| async_try_owned 100 | 15457 → 5656 | 1.77 → 0.57 | 355 → 157 | 12.9 → 11.2 |
| async_try_owned 200 | 60907 → 21306 | 16.3 → 2.68 | 3920 → 607 | 209 → 113 |

Removing all debug information cuts IR bytes by about 18 % and leaves Debug RSS unchanged:
`-g` is not the driver of the memory peak.

### 4. Release time: a second cause

`probe_cleanup_cause.py passes` (`passes.jsonl`, **one sample per cell**), `-O2` seconds:

| case | original | original, no MachineScheduler | shared tail | shared tail, no MachineScheduler |
|---|---:|---:|---:|---:|
| async_call_int 100 | 2.35 | 1.14 | 2.94 | 1.27 |
| async_call_int 200 | 18.4 | 8.07 | 23.2 | 7.72 |
| async_try_owned 100 | 11.9 | 7.51 | 10.5 | 6.02 |
| async_try_owned 200 | 150 | 128 | 137 | 79.6 |

The dominant pass depends on the case: Machine Instruction Scheduler for `Int` (15 of 23 s
with shared tails), Machine code sinking for owned values (55 s shared, 80 s original).
CoroSplit is not dominant in Release; it is the largest single pass in Debug at n=200.
Disabling the scheduler is only a diagnostic intervention, **not an approved solution**, and
it does not make growth linear.

## Independent finding: LLVM backend cost of the coroutine resume function

Even with linear IR, `async_call_int` Release goes from 2.9 s (n=100) to 23 s (n=200). The
synchronous control with the same number of calls builds in 0.04 s. A3 cannot be expected to
fix this by sharing cleanup.

Registered as candidate unit **A13** in [`ROADMAP.md`](../ROADMAP.md), **not started**. Its
later scope:

- a minimal reproduction outside Ashe;
- per-pass attribution with repeated samples;
- large functions against small ones;
- outlining drop glue;
- splitting the resume function;
- compatible LLVM versions compared;
- a possible upstream report with the minimal reproduction.

No backend change is part of A2.

## Comparison with earlier evidence

| Evidence | Then | Here | Reading |
|---|---|---|---|
| macOS ARM64 research: 400 sync `try`, Release | 16.8 s (prototype 0.46 s) | `sync_try_owned` 400: 11.7 s | Different OS and toolchain, not comparable. The quadratic shape reproduces; the 0.46 s prototype was **not** reproduced and is not an implemented improvement. |
| Preliminary (single samples, no limits) 200 `try await` owned, Release | 158.9 s | p50 170 s, max 248 s | Consistent in magnitude. |
| Preliminary 200, Debug | 16.6 s, 3.8 GiB | 15.6 s, 3.9 GiB | Consistent. |
| Preliminary 400, Debug | VM OOM kill | censored at 250 (owned) and 400 (`Int`) by the 5 GiB limit | Same limit, now contained. |

The preliminary file stays marked inconclusive and is not mixed with this baseline.

## Validity on current main

For all **172 cases**, the compilers built from `729bb8f` and `16e9f71` emit **byte-identical
IR** (`compare.jsonl`). The same holds for the later `5b50a58`
(`compare-5b50a58.jsonl`) and for `6f880d1` (`compare-6f880d1.jsonl`).
At merge time it was also identical for `cd89fe1` (`compare-cd89fe1.jsonl`), which adds
`Float32` support in codegen and linking that these fixtures do not reach. The IR, pass and size
results therefore hold on all three.

Frontend code did change (parser, semantics, query). The interleaved timing control
(`control.jsonl`, `729bb8f` against `16e9f71`, 7 rounds, 4 cases) shows build p50 within 4 % between both compilers.
Semantic-stage p50 moved between +3 % and +34 % (0.20 → 0.27 ms in the largest relative case),
negligible against totals but not representative of the newer analyzer if quoted alone. The
two populations are not mixed.

## Criteria for evaluating A3

C1–C8 are **approved** by the maintainer (2026-12-28) for evaluating A3, with the
qualifications below. C7 has no regression tolerance. None of them selects a representation. Compare paired and interleaved on one host and toolchain with these fixtures.

| # | Kind | Criterion | Today |
|---|---|---|---|
| C1 | Fundamental structural goal | Drop-site exponent 100→200 ≤ 1.1 for async cancel and destroy paths, `Int` and owned | 1.95–1.98 |
| C2 | Fundamental structural goal | Drop-site exponent ≤ 1.1 for `sync_try_owned` and `early_returns` | 1.98–1.99 |
| C3 | Quantitative, to verify experimentally | IR-byte exponent ≤ 1.2 for every fixture | up to 1.94 |
| C4 | Fundamental structural goal | Grid: added drop sites per extra live value independent of n | n+2 |
| C5 | Quantitative, to verify experimentally | Debug peak RSS ≤ 1 GiB for `async_try_owned` n=200; `async_*_int` n=400 builds within 5 GiB | 3.9 GiB; censored |
| C6 | Build performance | No case slower than baseline p50 by more than 10 % beyond noise, Debug or Release; controls and taskgroup fixtures with no IR growth | — |
| C7 | **Mandatory semantic correctness** | Same stdout, same number and order of destructions, including **executed** cancellation and pending temporaries (A5) | not covered here |
| C8 | Runtime performance and memory | Generated programs no worse than baseline by more than 10 % beyond noise in run time and peak RSS, so compile cost is not moved to run time | not covered here |

- **C6** needs interleaved, repeated measurements under comparable conditions. When noise makes
  the evidence inconclusive, do not attribute a regression to the design.
- **C8** needs new runtime workloads. These fixtures run for milliseconds and execute each
  path once: their run time and RSS are recorded, but cannot detect a runtime regression.
  The workloads must exercise the success, error, early-exit and cancellation paths
  repeatedly, with live owned values.
  Measurements must be long enough, repeated and interleaved under equivalent conditions, with
  compile time kept separate from run time. When noise prevents a conclusion, claim neither a
  regression nor an improvement. The 10 % is an upper limit, not a performance target.
- A smaller IR is not evidence of a faster Release build. The counterfactual made Release
  `Int` builds about 20 % slower with far less IR, so A3 should not be judged on an absolute
  Release time for async code while the second cause is open.

## Pending evidence, limitations

- **Native Fedora x86_64 reproduction is pending**; no such host was available. It should cover
  a bounded matrix (for example the factorial and `early_returns` fixtures at n=50, 100 and
  200, under the same limits), not the whole campaign. Fedora CI runs are not a benchmark
  reproduction, and the two environments must not be treated as equivalent.
- Only Fedora 44 aarch64 in a container on a VM.
- Shared, loaded host; times are noisy. No CPU pinning.
- Executed cancellation and pending temporaries are not exercised.
- No runtime performance workload (C8).
- Phase-one IR, pass and linker figures are one instrumented build per case.
- Pass attribution uses one sample per cell.
- Optimized IR reports no `ashe_drop_*` calls because they are inlined or removed; optimized
  drop counts are not comparable with emitted ones.

## Data and reproduction

Raw data, host load logs, full per-case tables (`tables.md`: all stages, run time, run RSS,
linker, passes, optimized IR, censored cases) and follow-up tables (`follow-up-tables.md`:
extended sizes and limits, interventions, passes, timing control, IR comparisons) are in
[`benchmarks/results/a2-cleanup-linux-aarch64-729bb8f-2026-12-28/`](../../benchmarks/results/a2-cleanup-linux-aarch64-729bb8f-2026-12-28/).
`probe_sha256` in the follow-up files records the probe script of each run; the script gained
the `control` and `passes` subcommands between runs.

Inside a memory-limited Linux container with the toolchain above, plus GNU `time` and
`binutils`:

```sh
cargo build --release --locked -p ashe-cli
python3 benchmarks/measure_cleanup_scaling.py \
  --source-commit "$(git rev-parse HEAD)" --host-label "<hardware, VM, image, limits>" \
  --output results.jsonl
python3 benchmarks/measure_cleanup_scaling.py --summarize results.jsonl
python3 benchmarks/tabulate_cleanup.py results.jsonl        # or any follow-up .jsonl
python3 benchmarks/probe_cleanup_cause.py <verify|compare|control|intervene|passes|extend> \
  --source-commit <sha> --host-label "<label>" --output <new>.jsonl
# compare and control also need: --other <second ashe binary> --other-commit <sha>
```
