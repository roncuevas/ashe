# Optimization round 10: eliminate temporary query data

## Scope and baseline

This round starts from the integrated #254 merge `37cbf3b8952baba1659b8002dce709e593d21dcf` (also `origin/main` when the worktree was created). It changes only query internals and the isolated benchmark harness. No public API, access policy, provenance field, snapshot lifetime, or cross-request state changes.

The review followed two concrete ownership/data-flow questions:

1. `package_declarations` sorts declaration records by package, textual module name, file, and byte offset. The previous comparator materialized `ModuleId::module_text()` strings during sort comparisons.
2. Reference indexes keep one lazy parsed-name cell per module. A module that already carries `ModuleSource.names` cannot use that cell, yet the old index still allocated and retained its map entry.

The comparator now streams UTF-8 bytes from module segments and inserts the same `.` separators that `join(".")` did. The reference index now creates map entries only for modules whose `names` field is absent. Both retain the existing behavior and data model.

## Complexity and expected resource effect

Let `R` be the number of declarations, `D` the byte length of a module's textual name, `M` the number of modules, and `U` the modules for which names must be parsed lazily.

| Path | Before | After | What changes |
| --- | --- | --- | --- |
| Declaration ordering | `O(R log R * D)` comparisons plus a temporary `String` per module-name comparison | `O(R log R * D)` comparisons with no comparison-time `String` | Same asymptotic time; removes transient strings and their allocator traffic. |
| Lazy name-cell table | `O(M)` entries and retained table capacity | `O(U)` entries and retained table capacity | Same lookup semantics; table shrinks when some modules already contain names. `U` can equal `M`, so no universal reduction is claimed. |

No scan, authorization check, sort key, or source parse was removed. The work does not alter TOCTOU behavior or reuse data across snapshots or authorities.

## Controlled A/B evidence

The baseline binary is built from `37cbf3b8952baba1659b8002dce709e593d21dcf`; the candidate is built from this report's final commit. The benchmark harness is copied to the baseline tree so both binaries use identical probe code. Both use Rust/Cargo 1.100.1, isolated release target directories, deterministic fixtures of 100, 1,000, and 10,000 files with four declarations each, two warmups, and seven randomized paired samples. Fixture generation is outside the measured interval. Each sample starts a fresh process, loads the project, and then turns on allocation counters only around one query. Output fingerprints must match across every sample.

The raw artifact is [`round10-query-allocations-rust11001.json`](../../benchmarks/results/round10-query-allocations-rust11001.json). It includes pair order, all samples, fixture/source/binary hashes, p50 and p95, paired deltas, bootstrap intervals, host and toolchain metadata.

| Workload | Query p50, baseline → candidate | Allocation calls, baseline → candidate | Requested bytes, baseline → candidate | Process RSS p50, baseline → candidate |
| --- | ---: | ---: | ---: | ---: |
| 100 files, symbols | 0.184 → 0.171 ms | 4,607 → 3,809 | 413,982 → 406,800 | 5.70 → 5.72 MiB |
| 1,000 files, symbols | 1.707 → 1.575 ms | 46,010 → 38,012 | 3,657,102 → 3,585,120 | 26.63 → 27.76 MiB |
| 10,000 files, symbols | 31.001 → 25.413 ms | 460,014 → 380,016 | 46,776,222 → 46,056,240 | 250.78 → 250.11 MiB |
| 100 files, references | 0.037 → 0.031 ms | 99 → 98 | 18,665 → 13,409 | 5.72 → 5.72 MiB |
| 1,000 files, references | 0.203 → 0.175 ms | 99 → 98 | 256,745 → 172,769 | 28.27 → 27.44 MiB |
| 10,000 files, references | 2.013 → 1.710 ms | 99 → 98 | 2,034,409 → 1,362,657 | 254.29 → 252.61 MiB |

At 10,000 files, symbol enumeration requests 79,998 fewer allocations and 719,982 fewer bytes. The allocation reduction is consistent at all three sizes. Its paired latency interval includes zero for this seven-pair run, so this is an allocation result, not a general latency claim. At 10,000 files, the one-reference query requests 671,752 fewer bytes and has a lower paired query-time median; its short-run latency interval does not establish a service guarantee. The exact paired intervals and p95 samples are in the raw file.

RSS varies with process and snapshot loading. It is not query-only RSS, retained snapshot memory, or allocator live bytes. The probe records requested bytes cumulatively, and times answer and snapshot destruction separately. It does not count frees or derive live bytes. Those limits are preserved in the raw report.

## Correctness and security evidence

- The comparator has exhaustive pairwise test cases over empty module paths, empty segments, Unicode, dotted segments, punctuation, and ASCII case. Each result is compared directly with the old `left.join(".").cmp(&right.join("."))` ordering.
- Existing query tests exercise record ordering and reference behavior. The allocation probe also checks a stable full-result fingerprint for every paired sample.
- The index test verifies that a module with recorded names has no `parsed_names` entry, while modules needing lazy parsing do have entries and are parsed only when queried.
- Permissive and restricted query behavior continues through the same snapshot and policy paths; no authorization logic changed.
- Harness tests validate expected item counts, stderr separation, probe metrics, and paired sampling.

## Other hypotheses and references

The comparator experiment confirmed a concrete Rust allocation hotspot; changing collection types or adding interning would add complexity without addressing the repeated temporary-string construction. The lazy table change follows the same reuse-first principle used by rust-analyzer-style query systems: hold only the per-request data a query can actually need, while keeping its ownership inside the snapshot/index. This round does not add an incremental query engine, cache, or new index. No external implementation was copied and no dependency was added.

The accumulated U4–U9 measurements remain workload-specific. This round does not combine percentages from different fixtures or attribute unrelated `main` changes to prior PRs. End-to-end CLI, loader, and compiler costs remain outside this query-only allocation experiment.

## Backlog

| Opportunity | Impact | Cost/risk | Dependency |
| --- | --- | --- | --- |
| Measure `LoadedProject` error-path clones without changing the public error contract | Potentially large temporary-memory reduction | High; resolver consumes modules and `LoadError` preserves sources | A separate ownership/error-contract proposal |
| Measure map capacity versus live entries in query indexes on real Ashe snapshots | Better retained-memory evidence | Low; benchmark-only instrumentation | Representative multi-package fixtures |
| Isolate `package_declarations` sort-only allocation/time | Directly attributes the streaming comparator result | Low; dedicated harness path | No production instrumentation |
| Retained snapshot bytes and per-phase live memory | Clarifies memory behavior beyond cumulative allocations/RSS | Medium; allocator/harness lifecycle accounting | Keep counters exclusive to benchmark binaries |

`#197` remains research; `#102` remains open; AI-8 stays blocked; untrusted-client exposure remains NO-GO. This work does not start #195, #196, #198, #199, or #200 and does not touch #237.
