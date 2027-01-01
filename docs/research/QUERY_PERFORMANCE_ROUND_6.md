# Query infrastructure performance: round 6

## Scope and baseline

This round starts from integrated main `a53208a05c42740e45613267263b5fb629f0ea4e`,
the merge of #231. Its post-merge CI (`53103213660`, Fedora 44 and Ubuntu
24.04) and four-target frontend fuzz run (`53103213633`) completed successfully.
The new experiment is a multi-file package with one unresolved function call
per source module. It isolates a workload that creates many semantic
diagnostics and exercises source-to-file mapping, line/column calculation and
JSON rendering.

The fixture contains 100, 250, 500, 1,000, 2,000 or 5,000 modules plus
`main.ashe`. Files are created before timing. Each binary gets two warmups and
15 paired measured runs per size; pair order is randomized with seed
`20270112`. Each child process is fresh, while the filesystem cache is warm.
The harness checks process status, empty stdout, diagnostic count, valid JSON
and byte-for-byte equality of baseline and candidate diagnostics on every
run. It records raw timing samples, fixture and response hashes, binary hashes,
paired differences and a seeded 10,000-resample bootstrap interval for the
median paired delta. p95 is descriptive for 15 observations.

Host and tools: macOS 27.3.1 ARM64, Python 3.14.7, Rust/Cargo 1.100.1,
Release. No Clang is needed for this `check` workload. The baseline binary is
SHA-256 `223348cdda3a9708ad0291101d9b5cc753358787c9b52a32eca444faed66d430`;
the final candidate binary is recorded in the raw result. The raw paired
report is [`round6-diagnostics-paired.json`](../../benchmarks/results/round6-diagnostics-paired.json),
SHA-256 `20e9f771318ec64269cec7414590ebec3205e7b4d1e95c83ef25b0d96f4491ad`.

| Source files | Errors | Baseline p50 | Candidate p50 | Paired median delta (95% bootstrap CI) | Baseline → candidate p95 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 101 | 100 | 7.77 ms | 7.50 ms | −0.10 ms (−0.57, +0.25) | 8.20 → 9.07 ms |
| 251 | 250 | 10.56 ms | 10.79 ms | +0.19 ms (+0.12, +0.28) | 11.93 → 14.48 ms |
| 501 | 500 | 17.18 ms | 17.16 ms | +0.08 ms (−0.38, +0.32) | 20.01 → 19.62 ms |
| 1,001 | 1,000 | 32.11 ms | 30.16 ms | −1.97 ms (−2.59, −0.84) | 33.77 → 32.74 ms |
| 2,001 | 2,000 | 65.95 ms | 56.04 ms | −9.92 ms (−10.44, −9.23) | 100.14 → 60.57 ms |
| 5,001 | 5,000 | 216.57 ms | 147.73 ms | −69.11 ms (−70.00, −67.94) | 224.31 → 200.09 ms |

At 1,001 files the end-to-end p50 is 6.1% lower; at 2,001 it is 15.0% lower;
at 5,001 it is 31.9% lower. There is no stable gain below 501 files, and the
250-error fixture has a small, repeatable 0.19 ms p50 regression on this host.
These results describe a deliberately diagnostic-heavy synthetic package;
they do not predict normal project latency. The p95 values are not service
budgets, and the 2,001-file baseline tail is particularly dispersed.

Separate instrumented samples from the existing `ASHE_PROFILE_TIMINGS` hook
attribute the larger cases to semantic error location calculation. At 1,001
files its semantic phase p50 changed from 3.36 to 1.49 ms; at 2,001 files,
12.69 to 2.36 ms; at 5,001 files, 74.90 to 5.51 ms. Other recorded phases and
the lexer/parser were effectively unchanged. These phase samples enable the
existing diagnostic timers only for those runs and include their instrumentation
overhead; the normal paired timings do not enable them.

## Implemented changes

Before this change, both semantic analysis paths calculated each error's line
by counting newlines from byte zero to the error, then counted characters from
the start of that line. The CLI repeated location work against each original
file. For many diagnostics late in a large combined source, repeated prefix
scans made location work grow with both diagnostic count and source length.

The semantic and ownership analyzers now build one immutable line-start table
after the internal 512-error threshold. Source positions use a binary search
over that table and count Unicode scalar values only from the current line
start to the span. The table is shared by internal analyzer clones with
`Arc<[usize]>`; it is request-local and drops with analysis. Below the
threshold the previous direct position calculation remains in use. No
cross-request state or authorization result is reused.

For multi-file semantic diagnostics, the CLI computes the first global line
for each source file once and derives the local line from the error's already
computed global line. It keeps the prior local position path below 512 errors.
The converter now calls one `semantic_diagnostic` helper directly instead of
building and popping a one-element `Vec<Diagnostic>` for every error. It still
allocates the final output vector and diagnostic contents as before.

The index adds temporary storage proportional to source lines when activated;
the CLI line-base vector adds one machine word per file for large diagnostic
batches. Neither survives the operation. Allocation counts and isolated RSS
were not measured in this round, so no peak-memory reduction is claimed. The
structural change removes one temporary one-element diagnostic vector per
error on the multi-file path.

Correctness coverage includes differential checks of indexed and prior
position calculations for ASCII, Unicode, blank lines, and EOF; file-boundary
and gap behavior; local coordinates for a second file in concatenated source;
and exact baseline/candidate diagnostic bytes at every benchmark size. Existing
semantic and CLI diagnostic tests remain in place.

## Experiments not adopted

Replacing the multi-file `SourceFile` lookup with `partition_point` was tested
as a separate candidate before the line-position work and after it. It did
not produce a consistent end-to-end benefit at 501–5,001 files, so the existing
linear lookup remains. A lower 8-error activation threshold and an eager
activation were also measured; neither removed small-workload overhead
reliably. The retained threshold is simple and prevents constructing the line
table for small error sets, but the 251-file result is a known small
workload regression to monitor.

No optimization was made to package graph traversal, project loading, query
indexes, snapshot ownership, or serialization beyond the per-error temporary
vector removal. `Resolver::visit` still uses a linear active-stack cycle check,
and semantic error de-duplication still scans prior errors. Both remain
candidate bottlenecks requiring isolated evidence before a change. A retained
`LoadedProject` clone in `Snapshot::analyze` also remains; changing its
ownership would affect resolver contracts and was not attempted.

## Relevant upstream techniques

The new comparison was limited to source-position lookup, since that was the
measured hot path:

- Rust `rustc_span` stores source line starts and uses `partition_point` in
  `SourceFile::lookup_line` (source at commit
  [`49b660916449cfa21af0847749010915ac38faaa`](https://github.com/rust-lang/rust/blob/49b660916449cfa21af0847749010915ac38faaa/compiler/rustc_span/src/lib.rs#L2448-L2449)).
  Ashe adopts the line table and lookup idea, not rustc's broader source-map
  or span architecture.
- Go's `go/token.File` stores line-start offsets, and `PositionFor` resolves
  positions through its file table (commit
  [`371ba8d4f3f1af045923d00f53984f48568b7818`](https://github.com/golang/go/blob/371ba8d4f3f1af045923d00f53984f48568b7818/src/go/token/position.go#L465-L468)).
  Its explicit `AddLine` and `SetLines` support is tied to Go tooling needs;
  Ashe only needs a request-local immutable table.
- Swift's `SourceManager` exposes line/column lookup through its source
  manager (commit
  [`6228f6664b2322eb531f7f50b416650618600585`](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/include/swift/Basic/SourceManager.h#L488-L507)),
  delegating the source-buffer details to LLVM's `SourceMgr`. That supports
  keeping coordinate lookup behind a source abstraction but does not justify
  changing Ashe's current representation.

Earlier request-scoped query, package, and authorization comparisons remain
documented in [round 5](QUERY_PERFORMANCE_ROUND_5.md). This round found no
evidence to change the existing `Facts`, AccessPolicy, snapshot, or query-index
contracts.

## Reproduction

Build the baseline from main at the report's source revision and the candidate
from the round 6 branch with Rust/Cargo 1.100.1, `--locked --release`. Then run
from the candidate checkout:

```sh
RUSTUP_TOOLCHAIN=1.100.1 python3 benchmarks/diagnostic-scaling/compare.py \
  --baseline /path/to/main/ashe \
  --candidate /path/to/round6/ashe \
  --sizes 100,250,500,1000,2000,5000 \
  --warmups 2 --pairs 15 --phase-repeats 5 --seed 20270112 \
  --toolchain 'Rust 1.100.1, Cargo 1.100.1, Release' \
  --output benchmarks/results/round6-diagnostics-paired.json
```

Fixture generation is outside timed runs. `ASHE_PROFILE_TIMINGS` is used only
for the separate phase samples. The harness records per-run times, diagnostic
hashes, fixture hashes, randomized execution order, toolchain/host metadata,
binary hashes, p50/p95, and bootstrap intervals. It marks RSS as unmeasured;
do not infer allocator counts or memory savings from these timings.
