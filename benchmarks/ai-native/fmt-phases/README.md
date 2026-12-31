# Per-phase diagnosis of `ashe-fmt`

`run.py` builds HEAD in a temporary worktree with `instrumentation.patch`
(phase marks in `ashe-fmt`) and `phases.rs` (counting allocator and macOS
process counters), runs the corpus of budgets P2-P4 and one more decade, and
writes every sample. The largest input needs about 2.5 GiB of memory.

    python3 benchmarks/ai-native/fmt-phases/run.py /tmp/phases.json

The patch applies to the formatter of AI-4B; if those files change, redo it.
Results and their limits are in
[`docs/AI_NATIVE_AI4_DESIGN.md`](../../../docs/AI_NATIVE_AI4_DESIGN.md).

The first session, `../results/ai4b-diag-phases-2026-12-30.json`, was taken
with the same patch and `phases.rs` at revision `d7fe4db` by a throwaway runner
without process RSS. Its keys `instr` and `peak` are `instructions` and
`peak_heap` in later sessions.
