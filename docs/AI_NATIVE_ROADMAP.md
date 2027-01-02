# AI-Native roadmap (proposal)

**Status:** AI-0 and AI-1 are closed. AI-2 slice 1 contract was approved by CORE on 2026-12-25 (decisions in `AI_NATIVE_AI2_CONTRACT.md`, section 12); phase 0a is integrated through PR #73 (`e78307a87`) and package collision rules through PR #79 (`56b62c0`). Slice 1 (`ashe-query`/`ashe symbols`) is integrated through PR #78 (`42bfc23`) and is not a cross-syntax identity layer. Phase 0b is closed through #104. In slice 2, 2a is closed through #114 and documented by #117; 2b-1 (parameters and locals) is integrated through #118. The 2b-2 design is integrated through #120 and records its own implementation authorization and conditions; 2b-2 is closed (#126) and 2c through #136, which closes the functional scope of AI-2 ([review](AI_NATIVE_AI2_REVIEW.md)). Partial analysis remains unauthorized; AI-3 has an [approved design](AI_NATIVE_AI3_DESIGN.md) and is closed: the reusable snapshot (#150) and `ashe context` (#155). AI-4 has an [approved design](AI_NATIVE_AI4_DESIGN.md); 4A (lossless lexing, #165) and 4B (formatter, #172) are closed. 4C (node index, #210) is closed with the exceptions of its [design](AI_NATIVE_AI4C_DESIGN.md), section 13, so **AI-4 is closed**. AI-5 implementation is authorized slice by slice: 5.1, 5.2a and 5.2b are closed; [5.2c](AI_NATIVE_AI5_2C_DESIGN.md) goes slice by slice: 5.2c-1 is closed and 5.2c-2 is authorized.
**Evidence:** [`AI_NATIVE_AI0_AI1_REPORT.md`](AI_NATIVE_AI0_AI1_REPORT.md).
**Evidence scope:** the tokenizer and latency results are historical measurements pinned to the commits and tool versions recorded in the report. They characterize the current human syntax; they do not measure an agent-oriented grammar.

Authoritative sources that this roadmap references and does not duplicate: [`AI_NATIVE_DESIGN.md`](AI_NATIVE_DESIGN.md), [`AGENT_OPTIMIZATION.md`](AGENT_OPTIMIZATION.md), [`reuse-decisions.md`](reuse-decisions.md), [`DIAGNOSTICS.md`](DIAGNOSTICS.md), [`CLI.md`](CLI.md), [`ROADMAP.md`](ROADMAP.md), [`STATUS.md`](STATUS.md), and [`CORE_LANGUAGE_II.md`](CORE_LANGUAGE_II.md). Where this proposal and a confirmed decision disagree, the confirmed decision wins.

## Architecture decision record

### ADR-001: One semantic language; Semantic and Context come before another syntax

- **Decision.** Ashe has one semantic language and may have more than one first-class source representation. Human-readable `.ashe` is the only implemented representation and remains the current repository serialization. Agent-facing value is delivered first by read-only views derived from the compiler's own analysis (Semantic, then Context). A second, agent-oriented representation is evaluated only after those shared contracts exist; it must parse to the same language model and remain deterministic and semantically reversible. Whether both representations may be stored as primary source in Git remains open.
- **Why.** The existing tokenizer baseline measures syntax, not agent cost. Fixture counts show Ashe is not uniformly cheaper than the other languages; for example, canonical `invoice` is 173 tokens in Ashe versus 83 in Ruby under `cl100k_base`. Shorter source also does not reduce the agent's need to discover signatures, callers, ownership and diagnostics, which the compiler already knows. A compact form that is not authoritative would also create a second artifact to keep in sync.
- **Consequences.** No new syntax, keywords, or abbreviations are proposed by AI-0/AI-1 or this architecture update. No `let`, `=>`, or new reserved words. Operator aliases (`?? / otherwise`, `|| / or`) and ownership forms stay unchanged. Token savings alone do not approve a representation. This document does not select or unlock Caveman or any agent grammar.
- **Revisit when.** AI-4 has specified lossless trees and source maps, and the AI-5 gate has agent-task measurements, not token counts alone.

### ADR-002: One semantic pipeline, multiple frontend implementations

- **Decision.** AI-native queries and future source representations reuse `ashe-modules`/`ashe-package` resolution and `ashe-semantics::analyze` / `analyze_library`. A representation may need an independent lexer/parser, but it must produce the shared canonical language model and must not add a second name resolver, type system, ownership checker or semantic analyzer. The human `ashe-lexer`/`ashe-parser` remain the only implemented frontend.
- **Why.** `crates/ashe-cli/src/commands/emit.rs` already runs `parse`, then `analyze`, then lowering. The earliest reusable point for a read-only query is the value returned by `analyze`, before `ashe_ir::lower` and LLVM emission.
- **Gap for references and alternate source maps.** `Analysis` keys expression types by byte `Span` and records generic instances, ownership transfers, and task captures. The integrated `analyze_recording` path records references to root-package parameters and locals, with binding indices and IDs valid only for the analyzed version; it does not provide persistent or representation-independent node identity. Slice 1 (declaration listing) does not need reference identity: it reads the AST, module identities from `ashe-modules` and the existing `analyze` gate. The top-level `SymbolId` from PR #78 remains package/module/kind/name identity; neither it nor the local/parameter IDs from #118 establish correspondence between nodes in another syntax. Cross-representation locations still need explicit, reviewed semantic identity/provenance rather than comparing source offsets.
- **Loader dependency.** `ashe-loader` is now integrated through PR #73 at merge commit `e78307a87119728b0499a04ed7f625b551e4d2e4`. It is reusable for source loading; it currently feeds the one human-syntax frontend. See [`AI_NATIVE_AI2_CONTRACT.md`](AI_NATIVE_AI2_CONTRACT.md).

### ADR-003: No new production dependency during AI-0/AI-1

- **Decision.** No crate or Python package is added to the compiler workspace. The measurement harness uses the existing pinned `tiktoken 0.14.0` and `tokenizers 0.23.3` (MIT and Apache-2.0).
- **Why.** The reuse candidates (Rowan, Salsa, tree-sitter, etc.) would each change frontend or build behavior, and CORE owns those layers now. Evaluation stays documentary and measured until AI-4 and AI-7 are approved.

### ADR-004: Concrete tree (CST) and incremental engines are deferred

- **Decision.** Do not adopt Rowan or Salsa now. Re-evaluate at AI-4 (formatter, trivia, source maps) and AI-7 (incremental checks) with measurements.
- **Why.** The formatter and lossless-tree requirements are not yet specified for Ashe. Adopting either engine before the CORE grammar stabilizes would conflict with the coordination rule in the plan.

### ADR-005: A second, agent-oriented representation is required

- **Decision (user, 2026-12-31).** Ashe will have a representation designed for agents besides the human one. This is an architectural goal, not only a token optimization. The human representation stays official, the compiler builds and runs without any agent infrastructure, and both share one semantic authority, internal representation, backend and runtime. Where ADR-001 says Ashe *may* have more than one representation, this decides that it will; ADR-001's order of delivery and ADR-002 stand.
- **Open.** Its format, grammar, architecture and processing. AI-5 determines them; see [`AI_NATIVE_AI5_DESIGN.md`](AI_NATIVE_AI5_DESIGN.md). Nothing is selected or implemented.

## Phases and authorization

| Phase | Scope | Status |
|---|---|---|
| AI-0 | Audit, reuse comparison, coordination, ADRs | Done in this line; proposal only |
| AI-1 | Reproducible token baseline, corpus, and latency baseline | Done for the Ashe-only corpus (15 entries verified), `ashe check` latency and RSS, and the savings decomposition. Cross-language corpus extension and the agent campaign are pending. |
| AI-2 | Read-only semantic index and CLI queries | Phase 0a (#73), package collision rules (#79), slice 1 (#78), and generated-module listing (#104) are integrated; top-level references (2a) closed in #114 and documented in #117; parameters/locals (2b-1) integrated in #118; members and protocol requirements (2b-2) integrated in #126, with the design and authorization recorded in #120; 2c integrated in #136. **Functional scope closed** ([review](AI_NATIVE_AI2_REVIEW.md)); partial analysis stays unauthorized |
| AI-3 | Budgeted context selection | [Design approved](AI_NATIVE_AI3_DESIGN.md) (I1-I6); **Closed**: 3a, snapshot (#150); 3b, `ashe context` (#155) |
| AI-4 | Lossless syntax tree, formatter, source maps | [Design approved](AI_NATIVE_AI4_DESIGN.md): 4A lossless lexing closed (#165); 4B formatter closed (#172), with P4 accepted as not met for this phase and memory use in #194; 4C node index and positions closed (#210), with [accepted exceptions](AI_NATIVE_AI4C_DESIGN.md#13-closure). **Closed**; the concrete tree stays deferred |
| AI-5 | Agent-oriented source representation, measured and reversible | Required (ADR-005). [Design approved](AI_NATIVE_AI5_DESIGN.md) (D1-D4, D7, D8; D5, D6 pending). 5.1, compact query responses, is closed (#224); [5.2a](AI_NATIVE_AI5_2_DESIGN.md), the token bridge and human layout printer (#229), and [5.2b](AI_NATIVE_AI5_2B_PROTOCOL.md), edits by node handle (#243), are closed, outside the compiler, with their recorded exceptions; [5.2c](AI_NATIVE_AI5_2C_DESIGN.md), the complete agent representation, has its first slice (5.2c-1: codec contract and G1-complete) closed (#255), with its recorded exceptions, and its second (5.2c-2: terminators and closing names) in review: no agent grammar is selected and no second frontend exists. Same canonical AST/semantics, no grammar selected |
| AI-6 | Structured edits and refactors | After AI-2/AI-4 and a security review |
| AI-7 | Incremental queries, caches, affected tests | After a measured baseline |
| AI-8 | MCP, LSP and agent skills over one engine | After a stable CLI |
| AI-9 | Integrated evaluation and maintenance | Final gate |

### Future phase gates

| Phase | Dependency | Acceptance condition before advancing |
|---|---|---|
| AI-4 — lossless syntax and provenance | CORE confirms the supported human grammar and shared AST boundary; integrated AI-2 identities cover top-level declarations, parameters and locals for one analyzed version only. | Specify a CST/token-trivia contract per representation, source snapshots and source maps. Demonstrate same-representation exact round trips for comments, documentation and trivia where losslessness is claimed; verify source-local diagnostics and formatter idempotence. Do not infer persistent IDs or cross-representation correspondence from current IDs. |
| AI-5 — agent representation evaluation | AI-4 contract and AI-Native task corpus/model/tool protocol. | A reversible prototype parses to the shared language model and uses the same resolver, types, ownership analysis and lowering. Held-out paired tasks show measured benefit in tokenizer-specific token cost, successful edits/first-pass precision and correction effort without semantic, safety or runtime divergence. Fuzz malformed inputs and preserve all samples/hashes. Passing this gate does not by itself authorize production implementation or choose a grammar. |
| AI-6 — structured editing | Shared source maps/CST plus AI-5 evidence and security review. | Edits identify intended semantic nodes, reject stale or ambiguous mappings, preserve comments/docs/trivia, and reparse/reanalyze to the expected shared semantics. Demonstrate no change to ownership or diagnostics outside the edited nodes. |
| AI-7 — incremental queries and identity | A measured query/edit workload and explicit invalidation model. | Reused results match clean full analysis after edits and module changes; benchmark cache hit/miss cost, memory and invalidation. Select persistent IDs only if they beat snapshot-local correspondence on demonstrated workloads and handle moves, clones and shadowing correctly. |
| AI-8 — MCP/LSP exposure | Stable shared query and source-map contracts plus security review. | MCP/LSP and CLI return equivalent semantic identities, diagnostics and source ranges for the same snapshot; protocol adapters do not duplicate parsing, name resolution, type checking or ownership rules. |

## AI-2 slice 1: read-only semantic index

The single specification is [`AI_NATIVE_AI2_CONTRACT.md`](AI_NATIVE_AI2_CONTRACT.md). This roadmap does not repeat it. Summary of what the contract fixes:

- Command: `ashe symbols --format json` for a package, read-only, no external process, no write to `Package.lock`.
- Scope: `function`, `foreign_function`, `struct`, `enum`, `typealias`, `protocol`. Imports, enum cases, fields, and requirements are not listed.
- Identity: `{package}.{module}#{kind}:{name}`, with namespace separating value, type, and protocol names. Discriminator reserved and empty in v1.
- Fail closed: any load, resolution, or analysis error prints the existing diagnostic envelope and no symbol list. No `partial` field in schema version 1.
- Dependencies: `ashe-loader` (phase 0a, merged), `ashe-semantics` for the gate, `ashe-modules`, `ashe-package`, `ashe-ast`. No `ashe-ir` or `ashe-codegen-llvm`.

Phase order: 0a (#73), slice 1 (#78), 0b (#104), references and types ([design](AI_NATIVE_AI2_SLICE2_DESIGN.md)): 2a closed (#114, with closure/design record #117), 2b-1 integrated (#118), 2b-2 closed (#126; design and authorization in #120), 2c closed (#136). AI-3 closed (#150, #155); partial analysis remains unauthorized. AI-4: [design approved](AI_NATIVE_AI4_DESIGN.md), 4A closed (#165) and 4B closed (#172); 4C closed (#210), which closes AI-4. Slice 1 is a query service and does not select, parse or define another source syntax. Corrections measured during slice 1 are in `AI_NATIVE_AI2_CONTRACT.md`, section 13.

## Coordination and integrated contracts

AI-Native, CORE, IO and CI/CD work independently from `origin/main`. Cross-component contracts become shared dependencies only after sequential integration in `main`; agents do not communicate directly, wait on another agent, or depend on an unmerged branch. An independent work unit may continue when another contract is absent, and must state the missing integrated contract as a limit. This document tracks AI-Native scope; cross-cutting phases and dependencies are in [`ROADMAP.md`](ROADMAP.md).

Before each slice, inspect current PR state and the integrated tree. The integrated AI-2 baseline includes the parameter/local reference recording from PR #118. Open proposals do not change AI-4/AI-7 gates or authorize a second syntax, persistent IDs, or production implementation.

## Risks

| Risk | Mitigation |
|---|---|
| Analysis lacks identities; a naive index would guess references | Add identities as an explicit extension; slice 1 has no references; the slice 2 design records identities inside the existing analysis |
| Token savings are overstated from syntax counts | Report agent-level outcomes separately; no savings claim without a campaign |
| CORE churn invalidates the baseline | Pin binary hash and commit in every report; re-run the reproduction on each change |
| Fixture corpus does not cover modules, async, HTTP or multi-file tasks | Extend the corpus before drawing conclusions (AI-1 item 2) |
| Upstream licenses or maintenance change | Re-check the license and last-push date before any adoption |
| Dependency on a shared machine's toolchain | Record toolchain versions; mark skipped languages explicitly |
