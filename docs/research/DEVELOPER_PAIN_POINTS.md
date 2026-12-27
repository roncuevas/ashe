# Developer pain points and Ashe's response

**Evidence date:** 2026-12-27. This report does not treat language survey popularity as technical proof.

**Current-state note:** survey/code observations are dated. Main now includes generated-module symbols (#104) and top-level declaration references (#114, merge `d012895`). This does not provide a full reference/rename service or incremental IDE engine. Earlier PR-head/check details remain historical; see [`README.md`](README.md).

## Executive summary

Across systems and application languages, recurring developer friction centers on build latency, confusing diagnostics, dependency/build complexity, async cancellation and error flow, debugging generated or optimized code, interop ownership, and APIs whose hidden costs are hard to predict. Public surveys measure use and satisfaction; issue threads reveal specific failures but are selection-biased. The evidence supports these as recurring topics, not a universal ranking.

Ashe has already made good foundational choices: deterministic checked integer behavior, explicit recoverable errors, static typing, tested cleanup paths, structured tasks, a small native package workflow, JSON diagnostics, and a bounded C/Rust/Swift bridge. Its largest gaps are language completeness, product-scale ecosystem, debugger/tooling, broad borrowing, incremental build experience, distribution, and mature cross-platform evidence. Several roadmap items are explicitly planned and should not be proposed again as “new” features; the immediate value lies in completing their finite gates.

## Method

Reviewed official language documentation, public issue/discussion repositories, Stack Overflow Developer Survey methodology/results, and Ashe's code and roadmaps. Forum and survey evidence is descriptive. It cannot establish causality, the prevalence of a complaint across all developers, or that a competing design is superior. The pain-point categories below are therefore qualitative, with source examples rather than invented percentages.

## Recurring pain points

| Pain point | What developers encounter | Ashe status | Roadmap location | Evaluation |
|---|---|---|---|---|
| Ownership and borrowing learning curve | Errors may be correct but difficult to map back to intent; lifetimes and aliasing are non-local | PARTIAL: explicit ownership forms and supported move/borrow checks; no general place-sensitive or async lifetime checker | CORE Language II §3, `MEMORY_MODEL.md`, v0.3 roadmap | Safety is a strength only if diagnostics explain the conflicting use and source path. Measure correction attempts, not just compile pass rate. |
| Slow edit-to-diagnostic loop | Large dependency graphs, cold builds, macro expansion, and linking dominate | NEEDS EVIDENCE: small CLI baselines exist; no general incremental compiler | `ROADMAP.md` cross-cutting; AI-Native AI-7; `performance.md` | Keep frontend, LLVM emission, external optimizer, linker, and Rust workspace builds separately measured. |
| Complex async/runtime model | Runtime selection, cancellation, task lifetime, blocking, and errors vary across libraries | PARTIAL: structured taskgroup slice; bounded external IO provider work is still experimental | `CONCURRENCY.md`, `V0.4_RUNTIME_DESIGN.md`, IO roadmap | Current contracts are unusually explicit. Real substitution and saturation behavior need conformance evidence. |
| Poor errors and panic/trap confusion | Users cannot tell input failure from programmer bug or resource failure | PARTIAL: stable JSON diagnostics and typed `Result`/throws for supported subset | `DIAGNOSTICS.md`, `OPEN_QUESTIONS.md`, CORE roadmap | Keep trap, recoverable error, cancellation, transport and OOM categories distinct. Improve suggestions with verified fixes only. |
| Package and build reproducibility | Toolchain, registry, lockfile, scripts, and native dependencies produce different results | PARTIAL: local packages, deterministic graph lock, `--locked`; dependency contents not hashed, no remote registry | v0.5 + deferred package backlog | Do not run arbitrary manifest code. A remote registry is not necessary to finish local package ergonomics. |
| Cross-language integration | ABI, allocators, error translation, async, callbacks and mobile packaging are costly | PARTIAL: scalar C, Rust wrappers, Swift module slice; no broad importer or stable ABI | `INTEROPERABILITY.md`, v0.6–v0.9 | Focus on a small explicit ABI and real consumer tests. Automatic arbitrary library imports remain a long-term objective. |
| Debugger source fidelity | Optimizations and coroutine lowering complicate stepping and variable visibility | PARTIAL: DWARF line data, not full variable/type/scope info; dynamic tests are platform limited | `ENGINEERING_GUIDELINES.md` §2.7, runtime roadmap | Treat emitted metadata and actual LLDB behavior as separate evidence. |
| Hidden memory and binary costs | ARC/COW, GC, templates, static linking, and runtime dependencies surprise users | PARTIAL: selected build/link measurements; allocation counts and broad project-size evidence remain limited | `performance.md`, `reuse-decisions.md`, IO contracts | Report RSS semantics and artifact/dependency size, not source/IR size alone. |
| API discoverability and refactoring | Users rely on IDE semantic indexes, references, documentation, and rename | PARTIAL: read-only `ashe-query` provides symbols and top-level declaration references, including generated modules. Local-reference coverage, rename/refactor and incremental service remain absent. | AI-Native AI-2–AI-8 | Keep semantic query API as shared infrastructure; do not mistake symbols output for an LSP/refactor engine. |
| Dynamic-to-static transition | Ruby/Python users face annotations, build setup, and interop friction | NOT YET ADDRESSED at product level | `VISION.md`, package/tooling future work | A scripting compatibility mode is not justified; target familiar syntax and helpful diagnostics, not dynamic semantics. |
| Representation for AI edits | Agents can emit malformed or broad patches; shorter text may not use fewer tokens | PLANNED: one semantic model, possible second syntax after AI-4 and measurement; no agent syntax | `AI_NATIVE_ROADMAP.md` AI-4–AI-7 | Measure successful edits, semantic correctness, retries, tokens, and source maps. Do not preselect a grammar. |

## Language-specific reasons and costs

- **Rust:** chosen for explicit low-level control, no-GC ownership, and a broad native ecosystem. Common friction includes borrow-checker learning, compile times, async ecosystem fragmentation, and diagnostics that sometimes expose implementation details. Ashe should preserve the guarantee model but aim for a narrower, better-supported borrow surface and clear stage boundaries.
- **Swift:** attractive for expressive APIs, inference, value types, and first-class Apple integration. Costs include ARC cycles, evolving concurrency/sendability rules, and platform/toolchain dependence. Ashe should borrow ergonomic API design while keeping ownership and provider/runtime boundaries explicit.
- **Ruby:** attractive for low ceremony, readable domain code, and mature web tooling. Costs include dynamic errors, runtime/GC predictability, and deployment/runtime dependence. Ashe can adopt direct syntax and coherent APIs without adopting dynamic dispatch or a GC.
- **Go:** attractive for simple builds, standard tooling, deployment, and goroutine ergonomics. Costs include GC, interface/runtime trade-offs, and a deliberately smaller type abstraction surface. Ashe should study simple tooling and cancellation conventions, not copy goroutines without the same runtime contract.
- **Zig:** attractive for explicit allocations, cross-compilation, and compile-time programming. Costs include manual lifetime burden and ongoing language/tooling evolution. Ashe can learn from transparent costs and explicit target handling while retaining managed ownership in the supported subset.
- **Kotlin:** attractive for platform integration and concise application code. Costs include JVM/Native distinctions, coroutine library semantics, and build complexity. Ashe's mobile goal requires real consumer packaging; syntax similarity does not provide interoperability.

## Why people leave or avoid a language

The following are recurring categories seen in language issue trackers and developer survey free-text/reporting, but their importance varies by domain:

1. A toolchain that is slow or unreliable on ordinary edits.
2. Unclear ownership of dependencies, licenses, build scripts, or deployment artifacts.
3. Debugging and IDE support lagging behind compiler features.
4. Concurrency APIs that make cancellation and resource lifetime implicit.
5. A small ecosystem requiring too much custom infrastructure.
6. Version churn without a migration path.
7. Performance claims that do not match application-level outcomes.

For Ashe, the first five are delivery risks. The solution is not feature-count parity. A narrow, dependable native slice with formatter/LSP/testing/package experience can be more compelling than an incomplete large standard library.

### Selected issue evidence (examples, not a prevalence sample)

- Rust issue [#117234, “Borrow checker unhelpful diagnostic”](https://github.com/rust-lang/rust/issues/117234) (opened 2023-10-26) gives a concrete case where the compiler's borrow explanation points at a closure call rather than the earlier closure that keeps the loan live. The author proposes a more informative span. This supports treating diagnostic location/causal explanation as a real engineering concern; one issue does not measure how often it happens.
- Rust issue [#62445, “Build with up-to-date incremental cache slower than without incremental compilation”](https://github.com/rust-lang/rust/issues/62445) records a specific historical workload and toolchain where incremental was slower. It is old and not a current Rust performance result; its relevance is that caching adds overhead and must be compared with a clean/no-cache control.
- Rust issue [#137560, “Incremental compilation on Windows is slow because of hard links”](https://github.com/rust-lang/rust/issues/137560) uses compiler profiling to attribute time in a particular Windows build to artifact copying from the incremental cache. This is a concrete platform-specific cost, not a general incremental-compilation verdict.
- Go issue [#81830, `cmd/go: build cache management`](https://github.com/golang/go/issues/81830) is a current discussion area around cache behavior and management. It shows cache size/retention are user-facing policy questions; it does not imply Go's cache design is wrong.

These threads were selected to ground categories from the roadmap in reproducible project discussions. They are issue author reports and maintainer discussion, not controlled studies. Stack Overflow survey data reports self-selected population trends and broad satisfaction/use; it does not identify causality. The earlier first-phase note that HN access failed TLS is superseded by the verified HTTPS Algolia results in the phase 2 source register. Reddit still returned HTTP 403; no Reddit findings are used.

## Evidence limits and references

- Stack Overflow Developer Survey pages and methodology: <https://survey.stackoverflow.co/>. Survey responses are self-selected; language use/satisfaction are not causal explanations for adoption or abandonment.
- Rust survey reports: <https://blog.rust-lang.org/> (annual survey posts and raw data links). Respondents are not the whole Rust population.
- GitHub issue trackers for concrete examples: <https://github.com/rust-lang/rust/issues>, <https://github.com/swiftlang/swift/issues>, <https://github.com/ruby/ruby/issues>, <https://github.com/golang/go/issues>, <https://github.com/ziglang/zig/issues>, <https://github.com/JetBrains/kotlin/issues>.
- Official design and tooling documentation referenced in [`LANGUAGE_COMPARATIVE_RESEARCH.md`](LANGUAGE_COMPARATIVE_RESEARCH.md).
- First-phase Ashe status was `0c8ba5dc7c14e788f4c428929869b5280eea943b`; phase 2 rechecked integrated main `1b88ca44c62417b3aee0ef969d46e9658fd84526`. #97, #104 and #110 later integrated; #114 then integrated top-level references at `d012895`. The AI-2 query remains a bounded tool, not a general IDE/refactoring service.

## Recommendations

- **ADOPT:** make diagnostics, debugger validation, build phase attribution, and package reproducibility acceptance criteria rather than polish.
- **ADAPT:** Rust's explicit ownership rules and Swift's value-oriented API design, while rejecting hidden copies and unbounded implicit sharing.
- **PREPARE:** reusable contract tests for runtime and IO implementations; stage them with the functionality rather than as abstract framework work.
- **EXPERIMENT:** measure borrow-error repair effort and edit-to-diagnostic latency on real tasks.
- **DEFER:** remote package registry, dynamic mode, broad FFI importer, and large standard-library coverage until a target user group and distribution story justify them.
- **REJECT:** using survey percentages as a feature priority list or treating syntax familiarity as evidence of a shorter learning curve.

## Open questions

- Which users should be the first externally supported audience, and what project size is the initial target?
- Which current diagnostics cause repeated repair cycles?
- What platform/toolchain matrix can the project sustainably support?

## Phase 2: survey and community evidence

**Repository comparison baseline:** integrated `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526` (2026-12-27). **Evidence captured:** 2026-12-27. Where a survey is self-selected, its results describe respondents and not all developers.

### Method and access limits

The most reliable evidence here is language-team surveys and primary issue trackers. Hacker News is used to find and characterize public production reports, not to estimate prevalence. Stack Overflow questions are similarly case studies. Survey percentages are only quoted with the survey population and denominator stated by the original report. No aggregate rank below is represented as a statistically established industry-wide top 20.

The public Hacker News Algolia API returned results over HTTPS with normal certificate validation. The Stack Exchange API returned search metadata over verified HTTPS, but direct question pages returned HTTP 403 in this environment; no question-body claims are based on those pages. Reddit's public search endpoint returned HTTP 403; the environment's Python TLS store also failed certificate validation for endpoints that curl could reach. TLS validation was never disabled. Reddit is therefore a documented access gap, not a source used to support a claim. Reddit findings should be added only after access through a normal, authenticated/authorized route or a trusted public archive with intact TLS.

### Source register

| ID | Source, date and population | Evidence quality and limit |
|---|---|---|
| R1 | [2024 State of Rust survey results](https://blog.rust-lang.org/2025/02/13/2024-State-Of-Rust-Survey-results/), published 2025-02-13; respondents to the 2024 annual survey | Official Rust Team report; self-selected Rust community. It reports employer motivations and reported productivity challenges, not causal effects. |
| R2 | [Rust compiler performance survey 2025 results](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results/), published 2025-09-10; over 3,700 responses | Official focused survey. Reported estimates apply to respondents and workflows described there; the report separates incremental, IDE/type-check and clean/CI builds. |
| R3 | [2025 State of Rust survey results](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/), published 2026-03-02 | Official annual report; resource usage and storage remain reported concerns. Year-over-year response composition and other surveys can affect comparisons. |
| R4 | [Rust debugging survey 2026 results](https://blog.rust-lang.org/2026/09/07/rust-debugging-survey-2026-results/), published 2026-09-07 | Official focused survey. Debugger usage and async-debugging comments describe its respondents, not universal debugger quality. |
| G1 | [Go Developer Survey 2024 H1 results](https://go.dev/blog/survey2024-h1-results), published 2024-04-09; 6,224 responses recruited from Go blog, VS Code Go and GoLand prompts | Official Go Team report, broader recruitment than a single forum but still a Go-oriented sample. It reports 93% satisfaction and learning/tooling topics. |
| G2 | [Go Developer Survey 2024 H2 results](https://go.dev/blog/survey2024-h2-results), published 2024-12-20; 4,156 responses | Official Go Team report. 93% satisfaction, deployment/API preferences and team consistency/performance/resource problems are respondent reports. |
| S1 | [2025 Stack Overflow Developer Survey](https://survey.stackoverflow.co/2025/), 49,000+ responses from 177 countries across 62 questions | Large but opt-in survey. Reported tool/language admiration and AI friction do not establish why someone chose a language. |
| J1 | [JetBrains State of Developer Ecosystem 2025](https://www.jetbrains.com/lp/devecosystem-2025/), published 2025 | Industry survey and editorial summary. Useful for general developer-experience measures, not direct evidence of Ashe-language demand. |
| H1 | [HN discussion: “Improving Rust compile times to enable adoption of memory safety”](https://news.ycombinator.com/item?id=34639070), 2023-02-03; 241 points at capture | A surfaced discussion and linked report, not a representative poll. The linked report should be read for technical details; HN points only indicate discussion activity on HN. |
| H2 | [HN discussion: “I Improved My Rust Compile Times”](https://news.ycombinator.com/item?id=39762807), 2024-03-20; 139 points at capture | Single-user production report. Useful as an optimization case, not language-wide performance evidence. |
| H3 | [HN discussion: 1,000-crate Rust compile-time reduction](https://news.ycombinator.com/item?id=43715235), 2025-04-17; 143 points at capture | One production organization and its build graph; its workload and intervention cannot be generalized to Ashe. |
| Q1 | [Stack Overflow: “Fighting with the Rust borrow checker”](https://stackoverflow.com/questions/32443697/fighting-with-the-rust-borrow-checker), metadata returned by Stack Exchange API; 2015-09-07 | Direct question page returned HTTP 403 from this environment; only API title/date/score/link were retrieved. It is an old title-level example, not a content analysis or prevalence evidence. |
| Q2 | [Stack Overflow: “Rust Borrow Checker Issues”](https://stackoverflow.com/questions/78569605/rust-borrow-checker-issues), metadata returned by Stack Exchange API; 2024-06-03 | Direct question page returned HTTP 403 from this environment; only API title/date/score/link were retrieved. Score and age do not establish frequency. |
| W1 | [Swift Forums search: compile time](https://forums.swift.org/search.json?q=compile%20time), query run 2026-12-27; examples include “Best practices for acceptable compilation times?” (2021-10-09) and “Swift Compile-Time Values” pitch (2025-01-24) | Official community forum indexed through Discourse JSON. Search result is a sample of discussions, not a survey. Swift Evolution pitches record design questions, not accepted features unless the proposal status says so. |
| I1 | [Rust issue #102527](https://github.com/rust-lang/rust/issues/102527), opened 2022-09-30, exponential compile time for a chained return-position `impl Trait` case | Primary issue report; particular source/revision, not a general claim. |
| I2 | [Rust issue #167907](https://github.com/rust-lang/rust/issues/167907), opened 2026-12-20, compile-time regression for small async functions in a new solver | Live current issue. Its title is not a resolved root-cause finding; re-check before using as a closure claim. |
| I3 | [Swift issue #70606](https://github.com/swiftlang/swift/issues/70606), opened 2023-12-22, compile-time increase for large dictionary literals | Primary compiler issue; workload-specific. |
| I4 | [Swift issue #52649](https://github.com/swiftlang/swift/issues/52649), opened 2019-03-31, compile-time regression report | Historical issue; evidence that regression reporting matters, not current performance. |
| T1 | [Swift Evolution](https://github.com/swiftlang/swift-evolution) and [Swift Forums](https://forums.swift.org/) | Proposals and discussion document alternatives and trade-offs. A pitch is not a shipped capability; check proposal status and the target Swift version. |

### Twenty developer needs with the strongest support in this sample

This is a synthesized shortlist, not an exact cross-language survey ranking. “Value” means an explicit reason for choosing/adopting a language, a positive satisfaction report, or a repeatedly requested workflow capability in the cited evidence.

| # | Need developers value | Evidence and language | Existing solution and limitation | Ashe status, roadmap and opportunity |
|---:|---|---|---|---|
| 1 | Correctness and fewer bugs | R1 reports that building relatively correct, bug-free software is the most common employer motivation for Rust. | Rust ownership/checking helps, but compile friction and unsafe/FFI boundaries remain. | PARTIAL: tested ownership subset, not a universal soundness proof. `ROADMAP.md` v0.3 and `CORE_LANGUAGE_II.md` ownership stages. Differentiation: understandable guarantees backed by finite tests and diagnostics. |
| 2 | Native runtime performance | R1 places performance second among employer motivations for Rust; G1/G2 identify performance as a reason teams use Go and as an operational concern. | AOT and native code are mature in Rust, Swift, Go and Zig; performance still depends on workload and tooling. | AOT through LLVM/Clang exists. `ROADMAP.md` v0.1/v0.9 and `performance.md`. Claim only measured workload results. |
| 3 | Simple, readable language | G1/G2 open comments and satisfaction themes repeatedly mention Go simplicity; these are language-team survey responses. | Go achieves a small core and standard conventions but has a narrower type abstraction surface. | Swift-inspired readable syntax is a design goal (`VISION.md`, `SYNTAX.md`); user task studies are missing. Opportunity: low ceremony with static errors and ownership help. |
| 4 | Predictable compatibility | G2 names Go's promise of backwards compatibility among things respondents value. | Go’s compatibility promise is backed by a mature release policy; it restricts breaking evolution. | Ashe is experimental, with no stable compatibility promise (`release-gates.md`, v1.0). Defer the promise; document breaking changes clearly until then. |
| 5 | Coherent integrated toolchain | G2 respondents call the Go toolchain a favorite; the Go toolchain makes formatting/build/test workflows consistent. | Mature default tools reduce team choice but can constrain customization. | CLI, package and test commands are partial (`CLI.md`, `ROADMAP.md` v0.5). Keep build/test/format behavior coherent before expanding syntax. |
| 6 | Easy deployment and native executables | G2 reports ease of deployment as a favorite aspect of Go cloud use. | Go has a runtime and standard deployment conventions; binary size and platform details still matter. | Ashe native executables exist, but clean-consumer distribution and cross compilation are not complete (`ROADMAP.md` v0.9/v1.0, `PLATFORMS.md`). Measure artifact and runtime dependency footprint. |
| 7 | Fast edit-to-feedback cycle | R2 found incremental rebuild waiting to be its most common complaint; H1-H3 show active production work on build time. | Rust uses incremental compilation and compiler optimizations; cache invalidation and cold builds remain separate costs. | No general Ashe-program incremental engine. AI-7 and `ENGINEERING_GUIDELINES.md` §2.1. First establish representative edit traces and clean-build equivalence. |
| 8 | Responsive IDE/type checking | R2 calls type checking/IDE latency a major workflow; Rust Analyzer memory/latency is reported by respondents. | `rust-analyzer`, Swift IDE tooling and Go plugins reuse semantic/compiler services, with resource trade-offs. | `ashe symbols` is a narrow semantic query; AI-2/3/8/9 are planned. Opportunity: one semantic service, not duplicate rules. |
| 9 | Useful compiler diagnostics | R1 describes developers learning through rustc errors/Clippy; R2 identifies type-check latency rather than requiring weaker checking. | Rust and Swift have rich diagnostics, but complex generic/ownership diagnostics can be hard to connect to intent. | Source-located JSON diagnostics exist (`DIAGNOSTICS.md`); suggestions and causal borrow spans are incomplete. CORE ownership and diagnostics work. Measure error repair tasks. |
| 10 | Debugging that preserves source intent | R4 reports over 46% currently use Rust debuggers; open feedback asks for async state-machine stepping and clearer stack traces. | LLDB/GDB and DWARF help; optimized coroutines and generated code complicate fidelity. | Statement line tables exist; broad variable/type/scope metadata and cross-platform LLDB evidence remain limited (`ROADMAP.md` cross-cutting, `ENGINEERING_GUIDELINES.md` §2.7). |
| 11 | Low-memory, low-storage development | R1/R3 report compiler artifact storage and resource use; R2 reports rust-analyzer memory as limiting for some users. | Rust has artifact cleanup and IDE caching; these controls add policy and rebuild trade-offs. | Compiler RSS/build cache policy not a complete Ashe guarantee (`performance.md`, `AI-7`). Measure compiler peak memory separately from generated programs. |
| 12 | Practical interoperability | R1 respondents ask for improved interop; R4 says many respondents debug mixed-language programs (C dominates that set). | C ABI is universal but manual; Swift/Rust/Kotlin bindings add ownership, error and async mapping work. | Bounded scalar C/Rust/Swift slices only (`INTEROPERABILITY.md`, `V0.8_A_DATA_BOUNDARY.md`). Preserve explicit ABI and real foreign consumers; no general import promise. |
| 13 | Good canonical documentation | R1/R3 say official documentation is a preferred learning/reference source. | Rust has The Book and docs.rs; Go has spec, user manual and Effective Go. Docs can still lag implementation. | Ashe has substantial docs but found current-state drift in `COMPILER_ARCHITECTURE.md`/roadmaps. `ROADMAP.md` cross-cutting: docs must be tied to integrated code evidence. |
| 14 | Discoverable, reusable libraries | G1 reports Go AI workload blockers centered on libraries/docs, not core language/runtime; broader Go survey describes standard APIs. | Mature ecosystems lower project startup cost; APIs can still be inconsistent by provider. | Ashe has bundled std sources and local package graph; no broad ecosystem/registry. `ROADMAP.md` v0.5 and deferred package backlog. Build a small useful standard library before remote registry. |
| 15 | Reproducible builds and packages | G1/G2 discuss tool/environment workflow; R2 finds CI clean-build performance a significant blocker for a subset. | Cargo/Go modules offer lock/version mechanisms; CI caching can be stale or expensive. | Local lock graph exists; remote immutable identities/cache policy are deferred (`ROADMAP.md` deferred backlog). Keep dependency identity, build result and cache invalidation explicit. |
| 16 | Consistent code in mixed-experience teams | G2: 58% of respondents report standards consistency as a team challenge; 21% selected it as the most beneficial problem to solve. | `gofmt`/idioms reduce choice but don't eliminate training differences. | No formatter yet (AI-4); syntax aliases and inferred code may need consistent formatting. Prepare formatter contract after grammar/round-trip policy. |
| 17 | Operational visibility into CPU/memory | G2 reports identifying runtime performance issues (58%) and resource inefficiencies (57%) as common team problems. | Profilers and runtime observability exist but need domain knowledge. | Ashe's current benchmark corpus is compiler/runtime-focused; user-facing profiler tooling is absent (`ROADMAP.md`, tooling). Defer a profiler product, but expose deterministic debug metadata and benchmarkable outputs. |
| 18 | Effective AI assistance that remains reviewable | S1 reports LLMs as a learning route; G1/G2 show AI assistants used for code explanation, tests and generation; SO S1 reports 69% of agent users agree agents improved productivity. | Agents speed bounded tasks but can produce plausible errors; 2025 SO reports 66% frustration with near-correct AI results and 16.3% difficulty understanding generated code. | AI-2 semantic query exists; AI-3 onward planned. Differentiate through diagnostics, semantic context and structured edits before syntax/token claims. |
| 19 | Testable behavior and regression confidence | G2 reports teams struggle with consistency/performance; SO S1 records common AI uses writing tests. | Mature frameworks and conformance tests catch behavior changes, but line coverage alone does not prove invariants. | Unit/integration/fuzz/sanitizer coverage exists for bounded areas. `acceptance-tests.md`, AI-7 and IO contracts. Expand testable invariants per feature. |
| 20 | Portable development across platform and ecosystem | G1 recruitment includes common editor setups; R1 interop and Go deployments highlight mixed toolchains. These are indirect signals rather than a direct portability ranking. | Rust/Go/Zig support multiple targets but platform SDKs, linkers and ABI remain practical constraints. | Verified macOS ARM64/Fedora subset; no macOS hosted CI (`PLATFORMS.md`). Continue only supported platform evidence; do not promise universal targets. |

### Twenty recurrent pain points

These are issue/survey themes backed by one or more sources above. They are not twenty independent estimates of prevalence.

| # | Pain point | Evidence | Why current solutions do not remove it | Ashe implication and roadmap |
|---:|---|---|---|---|
| 1 | Slow incremental rebuilds | R2; H2 | Dependency invalidation, macro/generic work and linker cost may dominate different edits. | AI-7 after an edit workload; no cache before clean-equivalence tests. |
| 2 | Slow clean and CI builds | R2; H3 | Cold dependency builds and CI cache/artifact behavior differ from local edits. | Separate frontend, Clang, linker and workspace builds in `performance.md`. |
| 3 | Slow type check/IDE queries | R2 | Reusing compiler analyses is complex; stale answers are correctness bugs. | AI-2/3/7, single semantic model, explicit stale-result behavior. |
| 4 | IDE memory pressure | R2 | Caches trade latency for retained state. | Measure RSS per process and cache policy before incremental architecture. |
| 5 | Compiler artifact disk growth | R1/R3 | Debug info and duplicated dependency builds enlarge caches. | Record build artifacts and binary sizes; defer cache eviction policy until cache exists. |
| 6 | Hard-to-debug async state | R4 | Futures/coroutines lower into state machines that generic stepping obscures. | Keep DWARF/debug validation on actual generated programs, not just IR. |
| 7 | Error location not showing causal lifetime | Q1/Q2; broad concern in R1 | A local conflict can be caused by an earlier capture/borrow. | Ownership UX needs origin and conflicting-use spans; no lifetime syntax change from this evidence. |
| 8 | Borrowing complexity and non-local reasoning | Q1/Q2 | Safety constraints can require restructuring even when program intent is sound. | Preserve safety; test correction effort and diagnostic explanation in CORE. |
| 9 | Exponential/large generic or async type-check work | I1/I2 | Type inference/solver complexity can grow nonlinearly in specific shapes. | Instrument semantic phase; no speculative complexity rewrite without reproduced Ashe workload. |
| 10 | Swift expression type-check time | I3/I4 and W1 | Overloaded literals and inference can generate large search space. | Avoid ambiguous overload expansion; record maximum fixture growth as features are added. |
| 11 | Interop setup and ownership friction | R1/R4 | C ABI is narrow; high-level ownership and async types do not cross language ABIs directly. | Keep scalar C boundary and generated adapters explicit (`INTEROPERABILITY.md`). |
| 12 | Missing domain libraries | G1 | A pleasant core cannot replace Python- or ecosystem-specific package maturity. | Do not broaden core syntax to compensate; prioritize useful, maintainable stdlib slices. |
| 13 | Documentation gaps during adoption | G1, R1/R3 | New users need idioms and ecosystem examples, not only grammar. | Roadmap docs and API docs need current code references and target-user examples. |
| 14 | Learning language-specific idioms | G1 | Prior language experience maps imperfectly to new conventions. | Keep few canonical idioms; formatter and diagnostics can reduce divergent style. |
| 15 | Team style divergence | G2 | Mixed experience creates non-idiomatic or inconsistent patterns. | AI-4 formatter/lint contracts; avoid syntax alternatives that multiply style surface without value. |
| 16 | Resource inefficiency difficult to diagnose | G2 | Runtime profiles and system-level metrics require tools and expertise. | Do not claim predictable performance without full program measurements. |
| 17 | Dependency/cache behavior and trust | R2, current project package backlog | Cache/registry behavior introduces invalidation, retention and supply-chain risk. | Keep locked local dependency semantics; remote registry is deferred. |
| 18 | AI code is plausible but almost correct | SO S1 | Partial semantic understanding increases repair/debug effort; token reduction alone doesn't solve it. | Agent affordance must include compile/diagnostic/test loops and semantic context, AI-3–AI-8. |
| 19 | AI-generated code is harder to understand/debug | SO S1 | A generated patch may pass syntax but obscure intent. | Measure human review and correction, not only generation speed or tokens. |
| 20 | Reddit/community evidence is unavailable through this environment | HTTP 403 on public Reddit search | Login/rate-limit policy prevents automated collection; disabling TLS or scraping around access controls is not acceptable. | Evidence remains UNKNOWN from Reddit. This does not block conclusions supported by primary surveys/issues; revisit via authorized access. |

### What this evidence says about Ashe

There is no evidence that Ashe should trade away static safety, adopt GC, freeze an ABI early, or implement broad feature parity. Strongest evidence-backed product bets are: (1) good native performance with predictable semantics; (2) reduce edit-to-diagnostic latency and resource pressure; (3) make ownership errors teachable; (4) offer first-party tooling, documentation and a practical small ecosystem; (5) make interop/debugging and AI edits reviewable. The report does **not** establish that an agent syntax or JIT would address these needs.

The new evidence does not change official roadmap priority. It makes AI-7's need for a representative edit trace and compiler phase accounting more urgent, and reinforces CORE's need for finite ownership/error UX tests. The Go and Rust surveys also show that toolchain, docs and libraries can be larger barriers than core syntax; Ashe should not respond to every adoption problem with new language constructs.

## Phase 3: needs tested against the compiler

The needs above come from surveys. This table checks how Ashe behaves for them. Evidence is in [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

| Need | Best current reference | How it does it, and the cost | Ashe today | Could Ashe do better? |
|---|---|---|---|---|
| Know why a program stopped | Rust | Panic message with location; adds code size | Silent exit, earlier output lost | Match it first |
| Fast builds | Go | Simple language and own toolchain; fewer optimizations | About 0.2–0.5 s for small programs; can reach 17 s with many fallible calls | Yes, once cleanup is shared |
| Fix several mistakes per run | Rust, Swift | Parser recovery; some follow-on errors | Semantic errors: yes. Syntax errors: one | Match |
| Memory safety without lifetimes | Swift, Hylo | Reference counts or call-scoped borrows; no stored references | Call-scoped borrows for whole locals | **Yes. This is the clearest opening** |
| Compose errors across layers | Swift, Zig | Untyped or inferred errors; less exact types | Exact match only | Yes, with declared conversion |
| Close resources reliably | Rust | Destructors on non-copyable types | Automatic for built-in memory only | Match |
| Predictable run time | Rust | No collector; explicit costs | Matches Rust on integer and array loops here | Match |
| Everyday text handling | Ruby | Rich library; dynamic and collected | Interpolation only; no `+` or length | Needs library work |

**Verdicts.** Earlier themes are CONFIRMED. The Rust compiler survey was checked again: over 3,700 responses, 55% waiting more than ten seconds per rebuild. The twenty-item list is a synthesis and not a measured ranking, as it already says. Other survey percentages were not checked again. Demand for Ruby-like syntax remains INSUFFICIENT EVIDENCE.

**New pain points to track:** silent traps, error conversion between layers, and compiler crashes on deeply nested input.
