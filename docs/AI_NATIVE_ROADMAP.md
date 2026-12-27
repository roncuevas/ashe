# AI-Native roadmap (proposal)

**Status:** AI-0 and AI-1 closed on this branch. AI-2 slice 1 contract approved by CORE on 2026-12-25 (decisions in `AI_NATIVE_AI2_CONTRACT.md`, section 12). Phase 0a is merged (PR #73, `e78307a87`). PR #79 (package collision rules, `56b62c0`) is merged. Slice 1 (`ashe symbols`) is implemented on `feat/ai2-symbols-slice1` as draft PR #78, merged with `main`. Phase 0b is registered as work after slice 1, for an independent PR from `main`; it is not implemented. Slice 2 (references) is not authorized.
**Evidence:** [`AI_NATIVE_AI0_AI1_REPORT.md`](AI_NATIVE_AI0_AI1_REPORT.md).
**Base:** the evidence was measured on `origin/main` `411995b`. The branch merges `origin/main` `0004d63`, whose only change is PR #69, which touches tests only, so that evidence still holds.

Authoritative sources that this roadmap references and does not duplicate: [`AI_NATIVE_DESIGN.md`](AI_NATIVE_DESIGN.md), [`AGENT_OPTIMIZATION.md`](AGENT_OPTIMIZATION.md), [`reuse-decisions.md`](reuse-decisions.md), [`DIAGNOSTICS.md`](DIAGNOSTICS.md), [`CLI.md`](CLI.md), [`ROADMAP.md`](ROADMAP.md), [`STATUS.md`](STATUS.md), and [`CORE_LANGUAGE_II.md`](CORE_LANGUAGE_II.md). Where this proposal and a confirmed decision disagree, the confirmed decision wins.

## Architecture decision record

### ADR-001: Source is authoritative; Semantic and Context come before a compact representation

- **Decision.** Human-readable `.ashe` source stays the only authoritative artifact in Git. Agent-facing value is delivered first by read-only views derived from the compiler's own analysis (Semantic, then Context). A compact textual form (Compact) is evaluated only after those exist and only as a deterministic, versioned, reversible-by-equivalence view.
- **Why.** The existing tokenizer baseline measures syntax, not agent cost. Fixture counts show Ashe is not uniformly cheaper than the other languages; for example, canonical `invoice` is 173 tokens in Ashe versus 83 in Ruby under `cl100k_base`. Shorter source also does not reduce the agent's need to discover signatures, callers, ownership and diagnostics, which the compiler already knows. A compact form that is not authoritative would also create a second artifact to keep in sync.
- **Consequences.** No new syntax, keywords, or abbreviations are proposed by AI-0/AI-1. No `let`, `=>`, or new reserved words. Operator aliases (`?? / otherwise`, `|| / or`) and ownership forms stay unchanged.
- **Revisit when.** The AI-5 gate in this roadmap is met with agent measurements, not token counts alone.

### ADR-002: One semantics and one frontend; no parallel analyzer

- **Decision.** Any AI-native query reuses `ashe-lexer`, `ashe-parser`, `ashe-modules`/`ashe-package` resolution, and `ashe-semantics::analyze` / `analyze_library`. It must not add a second parser, second name resolver, or a dialect with different semantics.
- **Why.** `crates/ashe-cli/src/commands/emit.rs` already runs `parse`, then `analyze`, then lowering. The earliest reusable point for a read-only query is the value returned by `analyze`, before `ashe_ir::lower` and LLVM emission.
- **Gap for references only.** `Analysis` keys expression types by byte `Span` and records generic instances, ownership transfers, and task captures. It has no symbol table and no reference list. Slice 1 (declaration listing) does not need either: it reads the AST, the module identities from `ashe-modules`, and the existing `analyze` gate. References (slice 2) will need an explicit, reviewed extension of `ashe-semantics`, proposed separately.
- **Loader dependency.** The module loader that the query must reuse is in `ashe-cli` (`module_loader.rs`, `pub(super)`). Slice 1 needs it extracted into a library function first, as a separate behavior-preserving change. See [`AI_NATIVE_AI2_CONTRACT.md`](AI_NATIVE_AI2_CONTRACT.md).

### ADR-003: No new production dependency during AI-0/AI-1

- **Decision.** No crate or Python package is added to the compiler workspace. The measurement harness uses the existing pinned `tiktoken 0.14.0` and `tokenizers 0.23.3` (MIT and Apache-2.0).
- **Why.** The reuse candidates (Rowan, Salsa, tree-sitter, etc.) would each change frontend or build behavior, and CORE owns those layers now. Evaluation stays documentary and measured until AI-4 and AI-7 are approved.

### ADR-004: Concrete tree (CST) and incremental engines are deferred

- **Decision.** Do not adopt Rowan or Salsa now. Re-evaluate at AI-4 (formatter, trivia, source maps) and AI-7 (incremental checks) with measurements.
- **Why.** The formatter and lossless-tree requirements are not yet specified for Ashe. Adopting either engine before the CORE grammar stabilizes would conflict with the coordination rule in the plan.

## Phases and authorization

| Phase | Scope | Status |
|---|---|---|
| AI-0 | Audit, reuse comparison, coordination, ADRs | Done in this line; proposal only |
| AI-1 | Reproducible token baseline, corpus, and latency baseline | Done for the Ashe-only corpus (15 entries verified), `ashe check` latency and RSS, and the savings decomposition. Cross-language corpus extension and the agent campaign are pending. |
| AI-2 | Read-only semantic index and CLI queries | Slice 1 in draft PR #78 (`ashe symbols` for packages); phase 0a merged (#73); package collision rules merged (#79); phase 0b registered after slice 1, not implemented; slice 2 not authorized |
| AI-3 | Budgeted context selection | After AI-2 gate |
| AI-4 | Lossless syntax tree, formatter, source maps | After CORE coordination and grammar stabilization |
| AI-5 | Compact representation, measured and reversible | After AI-4 and agent evidence |
| AI-6 | Structured edits and refactors | After AI-2/AI-4 and a security review |
| AI-7 | Incremental queries, caches, affected tests | After a measured baseline |
| AI-8 | MCP, LSP and agent skills over one engine | After a stable CLI |
| AI-9 | Integrated evaluation and maintenance | Final gate |

## AI-2 slice 1: read-only semantic index

The single specification is [`AI_NATIVE_AI2_CONTRACT.md`](AI_NATIVE_AI2_CONTRACT.md). This roadmap does not repeat it. Summary of what the contract fixes:

- Command: `ashe symbols --format json` for a package, read-only, no external process, no write to `Package.lock`.
- Scope: `function`, `foreign_function`, `struct`, `enum`, `typealias`, `protocol`. Imports, enum cases, fields, and requirements are not listed.
- Identity: `{package}.{module}#{kind}:{name}`, with namespace separating value, type, and protocol names. Discriminator reserved and empty in v1.
- Fail closed: any load, resolution, or analysis error prints the existing diagnostic envelope and no symbol list. No `partial` field in schema version 1.
- Dependencies: `ashe-loader` (phase 0a, merged), `ashe-semantics` for the gate, `ashe-modules`, `ashe-package`, `ashe-ast`. No `ashe-ir` or `ashe-codegen-llvm`.

Phase order: 0a (loader, merged), then slice 1 (draft PR #78), then 0b (generated-module discovery: an independent PR from `main`, registered after slice 1, not implemented), then references (proposal to follow). Corrections measured during slice 1 are in `AI_NATIVE_AI2_CONTRACT.md`, section 13.

## Coordination rules

1. Do not edit lexer, parser, AST, semantics, IR, formatter, or CLI production code while CORE changes those layers, unless the owner approves.
2. Do not edit CI workflows, release gates, `STATUS.md`, `ROADMAP.md`, or release checklists from this line.
3. Check open PRs before each slice. As of 2026-12-26, #73 (phase 0a loader) and #79 (package collision rules) are merged, and slice 1 is in draft PR #78.
4. Rebase only this branch, and only with permission.

## Risks

| Risk | Mitigation |
|---|---|
| Analysis lacks identities; a naive index would guess references | Add identities as an explicit extension; slice 1 has no references, and slice 2 is proposed separately |
| Token savings are overstated from syntax counts | Report agent-level outcomes separately; no savings claim without a campaign |
| CORE churn invalidates the baseline | Pin binary hash and commit in every report; re-run the reproduction on each change |
| Fixture corpus does not cover modules, async, HTTP or multi-file tasks | Extend the corpus before drawing conclusions (AI-1 item 2) |
| Upstream licenses or maintenance change | Re-check the license and last-push date before any adoption |
| Dependency on a shared machine's toolchain | Record toolchain versions; mark skipped languages explicitly |
