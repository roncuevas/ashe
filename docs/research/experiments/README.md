# Experiments

Programs and scripts behind [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](../INDEPENDENT_ARCHITECTURE_REVIEW.md). They are research material, not project benchmarks or release evidence. Do not run them in GitHub Actions.

Host, tool versions, compiler commit, and every reported number are in [`results.json`](results.json). All runs were on one macOS arm64 machine.

| File | Question | Expected result |
|---|---|---|
| `cleanup_scaling.py ASHE [--int or --returns]` | How does cleanup code grow with live owned locals? | Each executable prints its fixed answer; `drop_calls` grows as n² today |
| `cleanup-chain-prototype.patch` | Does sharing cleanup suffixes fix it? | Throwaway. Not for merging. Covers synchronous error exits only |
| `cleanup_equivalence.py BASE CANDIDATE COUNT [DYLIB]` | Do two compilers clean up identically? | `identical COUNT, rejected 0` |
| `string_cost.c` | Which step makes string building slow? | Every variant prints `777 10888890` |
| `alloc_count.c` | How many allocations does a program make? | One line on standard error (macOS only) |
| `enum_scaling.py ASHE` | What do unused enum cases cost? | Exact fixture check; warm-up both; alternate paired variant order and retain samples/p50/p95 |
| `trap_report_shim.py` | What does a trap report cost? | Same output on success; a message on a trap |
| `unary_minus.py` | When does the proposed precedence change results? | No different values, only different traps |
| `compare.py ROUNDS "CMD" ...` | Interleaved timing | Fails if a command fails or its output changes |

**Correction (2026-12-27) for `unary_minus.py`.** Its result holds only for a leading sign, `-a op b`. The script does not test a sign after `*` or `/`, where values can change. See [`A1_UNARY_PRECEDENCE_SPEC.md`](../A1_UNARY_PRECEDENCE_SPEC.md#51-correction-to-earlier-research).

`programs/` holds the timed workloads. `for_in.ashe` uses `sum.rs` as its Rust counterpart, because the result is the same and only the loop form differs.

## Building

```sh
ashe build programs/fib.ashe -o fib.a --release          # the flag must follow the file
rustc -C opt-level=2 -C overflow-checks=on programs/fib.rs -o fib.r
swiftc -O programs/strings.swift -o strings.s
python3 compare.py 11 --expected-output programs/fib.expected ./fib.a ./fib.r
```

`programs/fib.expected` is the exact UTF-8 output (`267914296` followed by a newline). `compare.py` checks it byte-for-byte and rejects stderr or unsuccessful exits before accepting a sample. `cleanup_equivalence.py` rejects unexpected runtime stderr; when allocation instrumentation is requested it removes only one complete counter report and rejects any remaining diagnostics. `enum_scaling.py` checks each cold and timed run against the exact output fixture for that case count; it warms both programs, alternates which variant runs first per round, and emits paired samples, p50 and p95 as JSON. `/usr/bin/time -l -o time.txt` keeps resource measurements separate from program stderr. `ASHE_TIME` can substitute a timing wrapper for harness self-checks; measured research runs must use the system `/usr/bin/time`. `cleanup_scaling.py` builds its Rust version with `-O -Cpanic=abort`; each output row contains individual measurements in `samples_s` as well as medians. Save stdout as JSON Lines to a newly named artifact for future runs, for example `python3 cleanup_scaling.py /path/to/ashe --rounds 5 > cleanup-run-2026-12-27.jsonl`. The committed `results.json` predates per-round retention and contains aggregates only; individual historical samples cannot be recovered from it. Apply the prototype from the repository root of a throwaway copy with `patch -p0`, then delete that copy's `target` directory if it was copied too. Otherwise Cargo may reuse the old crate and the comparison measures nothing. This happened once here.

## Limits

- Programs are small and synthetic. They isolate a mechanism and do not rank languages.
- Rust and Swift use different string and array representations, so only the visible result is equivalent.
- `string_cost.c` models Ashe's generated code by hand. Its first variant takes about the same time as the real program, which supports the model but does not prove it.
- Runs marked with a higher load in `results.json` are less precise.
