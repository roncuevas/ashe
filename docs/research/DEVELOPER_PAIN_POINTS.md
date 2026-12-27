# Developer pain points and Ashe's response

**Evidence date:** 2026-12-27. This report does not treat language survey popularity as technical proof.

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
| API discoverability and refactoring | Users rely on IDE semantic indexes, references, documentation, and rename | PARTIAL: read-only `ashe-query`/`ashe symbols`; top-level declarations only. PR #104 is open for generated modules. | AI-Native AI-2–AI-8 | Keep semantic query API as shared infrastructure; do not mistake symbols output for an LSP/refactor engine. |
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

These threads were selected to ground categories from the roadmap in reproducible project discussions. They are issue author reports and maintainer discussion, not controlled studies. Stack Overflow survey data reports self-selected population trends and broad satisfaction/use; it does not identify causality. A live Hacker News/Reddit sample was not verified in this environment because the available external requests failed normal certificate validation; TLS verification was not disabled. Accordingly, no Reddit/HN statement is treated as evidence here.

## Evidence limits and references

- Stack Overflow Developer Survey pages and methodology: <https://survey.stackoverflow.co/>. Survey responses are self-selected; language use/satisfaction are not causal explanations for adoption or abandonment.
- Rust survey reports: <https://blog.rust-lang.org/> (annual survey posts and raw data links). Respondents are not the whole Rust population.
- GitHub issue trackers for concrete examples: <https://github.com/rust-lang/rust/issues>, <https://github.com/swiftlang/swift/issues>, <https://github.com/ruby/ruby/issues>, <https://github.com/golang/go/issues>, <https://github.com/ziglang/zig/issues>, <https://github.com/JetBrains/kotlin/issues>.
- Official design and tooling documentation referenced in [`LANGUAGE_COMPARATIVE_RESEARCH.md`](LANGUAGE_COMPARATIVE_RESEARCH.md).
- Ashe status at main SHA `0c8ba5dc7c14e788f4c428929869b5280eea943b`; PR #97 and #104 were open during the snapshot and are not assumed integrated.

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
