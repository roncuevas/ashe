# A3-PROTOTYPE-01: retiring consumed temporaries

Experimental. These patches are **not** part of the compiler and must not be applied to
`main`. Context and results: [`../../A3_OWNERSHIP_CLEANUP_STUDY.md`](../../A3_OWNERSHIP_CLEANUP_STUDY.md).

| File | Content |
|---|---|
| `b.patch` | Variant B: consumed owners leave the cancellation tails |
| `c.patch` | Variant C: B plus the unconditional drop of a consumed future |
| `d.patch` | Variant D: B plus one slot for awaited futures |
| `extra_cases.rs` | Regressions appended to `crates/ashe-cli/tests/async_temporary_cleanup.rs` |
| `measure.py` | Interleaved comparison on the A2 fixtures and new runtime workloads (Linux) |
| `results/` | Raw JSON Lines and the generated table |

Each patch is relative to `aaaebccd` and independent of the others.

Correctness, on a disposable worktree:

```sh
git apply docs/research/experiments/a3_prototype_01/b.patch
cat docs/research/experiments/a3_prototype_01/extra_cases.rs >> crates/ashe-cli/tests/async_temporary_cleanup.rs
cargo test --locked --workspace
cargo test --locked --workspace --release
```

Measurements, inside a memory-limited Linux container, after building one `ashe --release`
binary per variant:

```sh
python3 docs/research/experiments/a3_prototype_01/measure.py \
  --variant A=/path/ashe-A --variant B=/path/ashe-b --variant C=/path/ashe-c --variant D=/path/ashe-d \
  --source-commit <sha> --host-label "<hardware, VM, image, limits>" --output results.jsonl
python3 docs/research/experiments/a3_prototype_01/measure.py --summarize results.jsonl
```

`--summarize` was extended with the paired intervals after the campaign, so `script_sha256` in
`results/results.jsonl` identifies the measuring version of `measure.py` (commit `6f0115c`); the
measurement code is unchanged.
