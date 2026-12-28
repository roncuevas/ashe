<!-- extend.jsonl -->
## Extended sizes

| workload | n | profile | status | build s | RSS MiB | drop sites |
|---|---|---|---|---|---|---|
| async_call_int | 250 | debug | ok | 4.1 | 1223 | 31878 |
| async_call_int | 300 | debug | ok | 7.1 | 2353 | 45753 |
| async_call_int | 400 | debug | censored_process_memory | 16.1 | 4980 | 81003 |
| async_call_int | 250 | release | ok | 33.3 | 430 | 31878 |
| async_call_int | 300 | release | ok | 49.7 | 580 | 45753 |
| async_call_int | 400 | release | ok | 92.0 | 983 | 81003 |
| async_try_int | 250 | debug | ok | 4.1 | 1234 | 32131 |
| async_try_int | 300 | debug | ok | 7.2 | 2383 | 46056 |
| async_try_int | 400 | debug | censored_process_memory | 15.8 | 4980 | 81406 |
| async_try_int | 250 | release | ok | 42.2 | 527 | 32131 |
| async_try_int | 300 | release | ok | 61.4 | 799 | 46056 |
| async_try_int | 400 | release | ok | 127.8 | 1362 | 81406 |
| async_try_owned | 250 | debug | censored_process_memory | 17.1 | 4978 | 94882 |
| async_try_owned | 250 | release | ok | 373.8 | 1147 | 94882 |
| async_try_owned | 300 | release | censored_time | 600.0 | 88 | 136357 |

<!-- intervene.jsonl -->
## IR interventions

| workload | n | level | variant | runs | build p50 s | RSS p50 MiB | drop sites | IR KiB |
|---|---|---|---|---|---|---|---|---|
| async_call_int | 100 | -O0 | no_debug_info | 3 | 0.47 | 141 | 5253 | 1287 |
| async_call_int | 100 | -O0 | original | 3 | 0.56 | 148 | 5253 | 1576 |
| async_call_int | 100 | -O0 | shared_cancel_tail | 3 | 0.12 | 84 | 303 | 303 |
| async_call_int | 100 | -O2 | no_debug_info | 3 | 2.39 | 143 | 5253 | 1287 |
| async_call_int | 100 | -O2 | original | 3 | 2.48 | 142 | 5253 | 1576 |
| async_call_int | 100 | -O2 | shared_cancel_tail | 3 | 2.99 | 157 | 303 | 303 |
| async_call_int | 200 | -O0 | no_debug_info | 3 | 2.19 | 570 | 20503 | 4757 |
| async_call_int | 200 | -O0 | original | 3 | 2.53 | 577 | 20503 | 5823 |
| async_call_int | 200 | -O0 | shared_cancel_tail | 3 | 0.19 | 98 | 603 | 595 |
| async_call_int | 200 | -O2 | no_debug_info | 3 | 18.25 | 300 | 20503 | 4757 |
| async_call_int | 200 | -O2 | original | 3 | 19.43 | 302 | 20503 | 5823 |
| async_call_int | 200 | -O2 | shared_cancel_tail | 3 | 23.95 | 371 | 603 | 595 |
| async_try_int | 200 | -O0 | no_debug_info | 3 | 2.04 | 579 | 20706 | 4837 |
| async_try_int | 200 | -O0 | original | 3 | 2.38 | 586 | 20706 | 5921 |
| async_try_int | 200 | -O0 | shared_cancel_tail | 3 | 0.19 | 103 | 806 | 691 |
| async_try_int | 200 | -O2 | no_debug_info | 3 | 23.68 | 392 | 20706 | 4837 |
| async_try_int | 200 | -O2 | original | 3 | 24.21 | 402 | 20706 | 5921 |
| async_try_int | 200 | -O2 | shared_cancel_tail | 3 | 28.39 | 434 | 806 | 691 |
| async_try_owned | 100 | -O0 | no_debug_info | 3 | 1.38 | 353 | 15457 | 3572 |
| async_try_owned | 100 | -O0 | original | 3 | 1.77 | 355 | 15457 | 4380 |
| async_try_owned | 100 | -O0 | shared_cancel_tail | 3 | 0.57 | 157 | 5656 | 1817 |
| async_try_owned | 100 | -O2 | no_debug_info | 3 | 12.63 | 255 | 15457 | 3572 |
| async_try_owned | 100 | -O2 | original | 3 | 12.88 | 259 | 15457 | 4380 |
| async_try_owned | 100 | -O2 | shared_cancel_tail | 3 | 11.17 | 270 | 5656 | 1817 |
| async_try_owned | 200 | -O0 | no_debug_info | 2 | 21.03 | 3913 | 60907 | 13765 |
| async_try_owned | 200 | -O0 | original | 2 | 16.29 | 3920 | 60907 | 16843 |
| async_try_owned | 200 | -O0 | shared_cancel_tail | 2 | 2.68 | 607 | 21306 | 6320 |
| async_try_owned | 200 | -O2 | no_debug_info | 2 | 170.23 | 752 | 60907 | 13765 |
| async_try_owned | 200 | -O2 | original | 2 | 208.54 | 759 | 60907 | 16843 |
| async_try_owned | 200 | -O2 | shared_cancel_tail | 2 | 112.82 | 808 | 21306 | 6320 |

<!-- passes.jsonl -->
## LLVM passes at -O2 (one sample each)

| workload | n | variant | scheduler | exit | build s | longest passes s |
|---|---|---|---|---|---|---|
| async_call_int | 50 | original | default | 0 | 0.45 | Machine Instruction Scheduler 0.14; CoroSplitPass 0.03; AArch64 Instruction Selection 0.03 |
| async_call_int | 50 | original | no_misched | 0 | 0.29 | CoroSplitPass 0.03; AArch64 Instruction Selection 0.03; SimplifyCFGPass 0.02 |
| async_call_int | 50 | shared_cancel_tail | default | 0 | 0.55 | Machine Instruction Scheduler 0.22; CoroSplitPass 0.03; Greedy Register Allocator 0.03 |
| async_call_int | 50 | shared_cancel_tail | no_misched | 0 | 0.32 | CoroSplitPass 0.03; Greedy Register Allocator 0.03; AArch64 Instruction Selection 0.03 |
| async_call_int | 100 | original | default | 0 | 2.35 | Machine Instruction Scheduler 1.13; CoroSplitPass 0.12; SimplifyCFGPass 0.11 |
| async_call_int | 100 | original | no_misched | 0 | 1.14 | CoroSplitPass 0.12; SimplifyCFGPass 0.11; SROAPass 0.09 |
| async_call_int | 100 | shared_cancel_tail | default | 0 | 2.94 | Machine Instruction Scheduler 1.67; CoroSplitPass 0.14; SimplifyCFGPass 0.13 |
| async_call_int | 100 | shared_cancel_tail | no_misched | 0 | 1.27 | CoroSplitPass 0.16; SimplifyCFGPass 0.13; Greedy Register Allocator 0.12 |
| async_call_int | 200 | original | default | 0 | 18.37 | Machine Instruction Scheduler 9.56; SROAPass 1.19; Control Flow Optimizer 0.95 |
| async_call_int | 200 | original | no_misched | 0 | 8.07 | SROAPass 1.18; Control Flow Optimizer 1.13; SimplifyCFGPass 0.87 |
| async_call_int | 200 | shared_cancel_tail | default | 0 | 23.16 | Machine Instruction Scheduler 14.86; Control Flow Optimizer 1.07; SimplifyCFGPass 0.98 |
| async_call_int | 200 | shared_cancel_tail | no_misched | 0 | 7.72 | Control Flow Optimizer 1.46; SimplifyCFGPass 0.98; CoroSplitPass 0.85 |
| async_try_owned | 50 | original | default | 0 | 1.72 | Machine Instruction Scheduler 0.60; Machine code sinking 0.10; CoroSplitPass 0.10 |
| async_try_owned | 50 | original | no_misched | 0 | 1.13 | Machine code sinking 0.10; CoroSplitPass 0.09; AArch64 Instruction Selection 0.08 |
| async_try_owned | 50 | shared_cancel_tail | default | 0 | 1.75 | Machine Instruction Scheduler 0.65; Greedy Register Allocator 0.11; CoroSplitPass 0.10 |
| async_try_owned | 50 | shared_cancel_tail | no_misched | 0 | 1.09 | Greedy Register Allocator 0.11; CoroSplitPass 0.10; AArch64 Instruction Selection 0.10 |
| async_try_owned | 100 | original | default | 0 | 11.94 | Machine Instruction Scheduler 4.26; Machine code sinking 1.65; SROAPass 0.84 |
| async_try_owned | 100 | original | no_misched | 0 | 7.51 | Machine code sinking 1.72; SROAPass 0.83; CoroSplitPass 0.56 |
| async_try_owned | 100 | shared_cancel_tail | default | 0 | 10.52 | Machine Instruction Scheduler 4.55; Register Coalescer 0.84; CoroSplitPass 0.59 |
| async_try_owned | 100 | shared_cancel_tail | no_misched | 0 | 6.02 | Register Coalescer 0.80; Greedy Register Allocator 0.61; CoroSplitPass 0.61 |
| async_try_owned | 200 | original | default | 0 | 150.18 | Machine code sinking 79.77; Machine Instruction Scheduler 24.77; SROAPass 9.37 |
| async_try_owned | 200 | original | no_misched | 0 | 128.04 | Machine code sinking 77.19; SROAPass 9.98; Greedy Register Allocator 9.49 |
| async_try_owned | 200 | shared_cancel_tail | default | 0 | 136.84 | Machine code sinking 55.15; Machine Instruction Scheduler 25.13; CoroSplitPass 13.35 |
| async_try_owned | 200 | shared_cancel_tail | no_misched | 0 | 79.58 | Machine code sinking 36.33; Greedy Register Allocator 7.24; CoroSplitPass 6.04 |

<!-- control.jsonl -->
## Timing control between two compilers

| workload | n | profile | compiler | runs | build p50 s | semantic p50 ms |
|---|---|---|---|---|---|---|
| async_call_int | 100 | debug | base | 7 | 0.659 | 0.201 |
| async_call_int | 100 | debug | other | 7 | 0.654 | 0.269 |
| async_call_int | 100 | release | base | 7 | 2.742 | 0.201 |
| async_call_int | 100 | release | other | 7 | 2.841 | 0.233 |
| async_try_owned | 100 | debug | base | 7 | 1.862 | 0.280 |
| async_try_owned | 100 | debug | other | 7 | 1.827 | 0.289 |
| sync_try_owned | 200 | release | base | 7 | 1.503 | 0.373 |
| sync_try_owned | 200 | release | other | 7 | 1.512 | 0.397 |

<!-- compare.jsonl -->
## IR comparison

| other source | cases | byte-identical |
|---|---|---|
| 16e9f7131b1964c7c1dd167021e6a4064d224421 | 172 | 172 |

<!-- compare-5b50a58.jsonl -->
## IR comparison

| other source | cases | byte-identical |
|---|---|---|
| 5b50a5831a687c74eddd41900e20ec7fbc143e8e | 172 | 172 |

<!-- compare-6f880d1.jsonl -->
## IR comparison

| other source | cases | byte-identical |
|---|---|---|
| 6f880d12c6cd752cfd3879ca75d3e72a1f552046 | 172 | 172 |

<!-- compare-cd89fe1.jsonl -->
## IR comparison

| other source | cases | byte-identical |
|---|---|---|
| cd89fe1192b6a384cd4e9aec41563fdeb0b593af | 172 | 172 |
