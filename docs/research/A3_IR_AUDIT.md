# Audit of the A3 IR comparisons

Audited against `main` `1bb1b02`. Scripts and rerun results:
[`experiments/a3_ir_audit/`](experiments/a3_ir_audit/README.md).

## The defect

A comparison built baseline and candidate from two worktrees into **one** target
directory, so Cargo could reuse one side's artifacts and compare a compiler with itself.

## Which comparisons were affected

| Comparison | Method, from the commands run | Standing |
| --- | --- | --- |
| #151, #168, #175, #180, #185 (early runs) | one worktree; changed files reverted (`apply -R`, `checkout`, `stash`), covering every changed compiler crate | not affected |
| #164 | a saved baseline binary against the new one | not affected |
| #185 final, #203, #205, #213 | separate target directories | not affected |
| A3 study (#158) | one binary per variant, four distinct hashes recorded | not affected |
| #223 at `cecbe56f` and `c71c20c4` | shared target | **invalid** |
| #223 at `0c98d57` | compared 0 files | **invalid** |
| #223 at `d828b13` and `91c76b5` | separate targets and a differing control | valid; these are the measurements to cite |

At `c71c20c4` the Debug suite also tested `main`'s compiler, not the branch's; that
run is invalid too. The corrected validation of #223 is the one on `d828b13` and `91c76b5`.

The older comparisons recorded no compiler identity, control or hashes, so "not
affected" rests on the commands that were run, not on those records.

## Rerun of #203, #205 and #213

One input tree for both compilers, one target directory per side, a control program
that must differ, and failure on missing or empty outputs.

| PR | Baseline | Candidate | 76 modules | 27 refused | Control |
| --- | --- | --- | --- | --- | --- |
| #203 | `6acadc2` | `779140d` | identical | same stage | IR differs |
| #205 | `6e545d7` | `988a106` | identical | same stage | refused by codegen, then IR |
| #213 | `3cbe7f9` | `d96f5a5` | identical | same stage | IR, then refused |

rustc 1.99.1, test profile, `CARGO_INCREMENTAL=0`, no debug symbols, macOS ARM64.
The candidate compiler of #213 and the baseline compiler of #205 have equal hashes:
those commits differ only in `ashe-query`, which the harness does not link.

Two first runs used controls that did not exercise the change and were refused by the
script. They are kept with the local evidence and are not counted.
