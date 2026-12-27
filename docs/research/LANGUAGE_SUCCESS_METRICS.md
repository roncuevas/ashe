# Language success metrics

**Status:** proposed measurement framework, not targets or release gates. Numerical thresholds remain to be owner-approved after baselines and representative workloads are agreed.
**Purpose:** test whether Ashe is becoming easier to use, safer, fast enough and maintainable, without claiming that survey popularity or one microbenchmark proves success.

## Principles

1. Measure user tasks and invariants, not feature counts.
2. Keep a declared workload set, exact outputs, version/toolchain and raw samples.
3. Separate compiler latency, run time, memory, binary size and edit-to-feedback.
4. Pair quantitative measures with user task observations and failure analysis.
5. Treat security and ownership correctness as gates, not tradeable score categories.
6. Publish distributions and misses; do not select only favorable workloads.
7. A survey item is evidence of reported preference, not a universal requirement.

## Metric families

| Goal | Measure | Method | Guardrail / interpretation |
|---|---|---|---|
| Ergonomic source | Time and edits to complete representative tasks; compile attempts; diagnostic recovery time | Blind task sessions with Rust/Swift/Ruby/Go/Zig-experienced participants; record task, version and familiarity | Do not infer “Ruby easy” from syntax resemblance; report sample and task limits |
| Readability | Correct comprehension of ownership, error and async behavior; review time and missed defects | Ask participants to predict behavior on unfamiliar code, then explain | Pair with code length; shorter code is not automatically clearer |
| Static safety | Seeded invalid programs rejected; accepted programs’ ownership outcomes; unsoundness bugs | Positive/negative conformance matrix, property generation, sanitizers, minimized reports | No aggregate line coverage substitutes for invariant coverage |
| Diagnostics | Correct source location; time-to-fix; related-location usefulness; nondeterminism | Golden structured diagnostics plus task study; perturb whitespace/multiple files | Separate semantic message correctness from JSON schema compatibility |
| Compile feedback | `check`, first executable, incremental edit-to-diagnostic and edit-to-run latency | Representative small/medium/large programs, clean and edit traces; separate phases | Current Clang dominance means compiler-only metrics cannot stand in for full build time |
| Compile resource use | Peak RSS, IR bytes/instructions, object/link time, cache footprint | Capture stage-local RSS and artifact hashes | Keep load, OS, architecture and toolchain matched |
| Runtime performance | p50/p95 execution, throughput and latency on representative programs | Exact-output benchmark harness, matched algorithms and optimization flags | Report variance, memory and binary size alongside time |
| Runtime memory | Peak RSS, allocations, retained bytes, leaks, drop count | Platform tools plus test instrumentation; ownership resource probes | Distinguish process/runtime overhead from data payload |
| Binary/distribution | executable/library size, startup, package size, clean consumer build | Release/debug artifacts and real consumer programs on supported targets | ABI stability is a separate explicit policy decision |
| Concurrency | Cancellation acknowledgement latency, resource retirement, task completion, race reports | Deterministic fake executor/provider and controlled barriers, not arbitrary sleeps | TSan only where host/runtime semantics and instrumentation support it |
| Portability/interoperability | Supported-target pass rate and real consumer integration | Native macOS ARM64 and specified Linux containers/hosts; C/Rust/Swift/Kotlin consumer fixtures as supported | CI Linux is not evidence of native macOS behavior |
| Agent productivity | Tokens and tool calls to verified task completion; repair rate; semantic equivalence | Fixed tasks, prompt/model/tool identity, success checks, repeated runs | Token count alone is not productivity; compare same task/output constraints |
| Maintainability | Change surface, review defects, build/test time, stale docs/contracts | PR-level review taxonomy; ownership of modules/contracts | A small abstraction count does not directly indicate simplicity |
| Ecosystem sustainability | dependency health, license fit, contributor retention, release freshness | Quarterly source-backed inventory and maintainers’ public indicators | Popularity metrics are noisy and should not dictate semantics |

## Minimum workload suite

- **Language basics:** scalar arithmetic, collections, error propagation, string construction, modules and realistic multi-file code.
- **Ownership:** move/copy/borrow cases, nested values, cleanup exits, resource wrappers and negative alias cases.
- **Compiler:** growing declarations, types, nested expressions, generic specialization, IR cleanup stress, cold build and repeated edit traces.
- **Runtime:** numeric loops, arrays/structs, strings, enum-heavy messages, realistic IO and async cancellation when implemented.
- **Interoperability:** C/Rust and supported Swift/Kotlin consumer fixtures, memory handoff and error conversion.
- **AI-facing:** semantic navigation, diagnostics repair, structured edits and tests selected for a change; compare human and agent output equivalence where both forms exist.

Every fixture must have expected output/error behavior, source hash, workload description, and toolchain instructions. Avoid synthetic-only scoring.

## Proposed decision gates

- **A feature is safe to ship** only when its specific positive/negative behavior, ownership/resource lifecycle, failure paths and supported platforms pass the relevant invariant suite.
- **A performance claim is publishable** only when correctness output is identical, compiler/runtime phases are separated, samples are repeated, host and toolchain are identified, memory/artifact costs are reported, and limitations are explicit.
- **A new compiler layer is justified** only if a representative workload has a measured problem and the layer improves the relevant metric without failing semantic equivalence or making maintenance costs disproportionate.
- **A new public contract is ready** only after semantics, ownership, error behavior, compatibility and FFI boundaries have explicit decisions and conformance tests.
- **A roadmap priority changes** only when user need/evidence, dependency impact, reversibility and cost are recorded together.

## Baseline work still needed

Before proposing numerical targets, establish (1) a maintained workload corpus representative of intended Ashe users, (2) clean/edit/build phase medians and RSS on macOS ARM64 and Linux, (3) current resource/ownership invariant coverage, (4) structured diagnostic quality measures, and (5) repeatable human/agent task protocols. Existing data is valuable but narrowly scoped. In particular, the cleanup prototype’s `16.8 s → 0.46 s` result is an experimental candidate result, not current Ashe performance.

## Review cadence

At each roadmap-stage review, report the metrics touched by that stage only. Reassess the whole portfolio on a slower cadence (for example, before release planning), including adverse results and changed usage patterns. Do not turn every metric in this document into a mandatory per-PR test.
