# Ashe language and architecture research

This folder preserves two complementary research passes and the evidence behind them. It is a decision input, not a language specification, release gate, or authorization to implement.

## Original state at PR A preparation

- `origin/main`: `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5` (initial 2026-12-27 UTC snapshot).
- Research branch tip before PR A corrections: `7f654cfff3e883615454b248607d17e31294d869`.
- Since the architecture code audit at `1bd8b21393bde5621a15779b0ab7352fcee4a2fd`, current main integrated AI-2 design/documentation work (#110) and CI policy documentation (#113); no compiler crate changed in that range. This does not make research-time measurements current-main measurements.
- At the initial preparation snapshot, draft #114 was the only open PR and its checks/report were still in flight; that historical observation was superseded when #114 merged as `d012895`. PR #115 is the research integration PR and is described by live GitHub state, not this historical line.
- Research records that #104/#110 and earlier PR statuses as historical snapshots. Current AI-2 status must be read from main and refreshed PR state, not inferred from those dated passages.

## Main update after initial integration review

`origin/main` advanced to `d012895` through PR #114 while PR #115 was open. That PR integrated AI-2 slice 2a: the read-only `ashe references` query reports references to supported top-level declarations using the existing resolver/query pipeline. It does not implement local references, expression types, a lossless CST, persistent identities across edits, refactoring, or a second semantic analyzer. Earlier statements that #114 was open are preserved as dated snapshots, not current status. The present PR #115 branch includes this main commit by normal merge; no research code depends on the PR #114 branch.

## How to read the research

| Document | Role |
|---|---|
| [`LANGUAGE_COMPARATIVE_RESEARCH.md`](LANGUAGE_COMPARATIVE_RESEARCH.md) | Language design comparisons and evidence limits |
| [`DEVELOPER_PAIN_POINTS.md`](DEVELOPER_PAIN_POINTS.md) | Survey/community evidence, separated from technical claims |
| [`ARCHITECTURE_COMPARATIVE_AUDIT.md`](ARCHITECTURE_COMPARATIVE_AUDIT.md) | Current code boundaries, coupling, and conformance proposals |
| [`COMPILER_OPTIMIZATION_OPPORTUNITIES.md`](COMPILER_OPTIMIZATION_OPPORTUNITIES.md) | Ashe-specific opportunities and measurement ranking |
| [`BLOOD_COMPARATIVE_RESEARCH.md`](BLOOD_COMPARATIVE_RESEARCH.md) | Pinned Blood source review; no independent build/benchmark reproduction |
| [`RATTLE_COMPARATIVE_RESEARCH.md`](RATTLE_COMPARATIVE_RESEARCH.md) | Pinned Rattle assurance review; no independent proof/benchmark run |
| [`ROADMAP_GAP_ANALYSIS.md`](ROADMAP_GAP_ANALYSIS.md) | Dated roadmap snapshots and discrepancies; official roadmaps remain canonical |
| [`STRATEGIC_RECOMMENDATIONS.md`](STRATEGIC_RECOMMENDATIONS.md) | Strategic synthesis and ranked options |
| [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md) | Second, independent pass; preserves disagreements and later corrections |
| [`ARCHITECTURE_TARGET.md`](ARCHITECTURE_TARGET.md) | Proposed target boundaries, cleanup IR and verifier |
| [`ARCHITECTURE_DECISION_MATRIX.md`](ARCHITECTURE_DECISION_MATRIX.md) | Approved directions, open details, evidence and authorization limits |
| [`A1_UNARY_PRECEDENCE_SPEC.md`](A1_UNARY_PRECEDENCE_SPEC.md) | Unary `-` and `+` precedence, approved 2026-12-28: grammar with `%`, literal and conversion rules, compatibility, required tests; corrects an earlier claim |
| [`ROADMAP_CHANGE_PROPOSAL.md`](ROADMAP_CHANGE_PROPOSAL.md) | Proposed changes to existing phases and independent work units |
| [`EXPERIMENTAL_RESEARCH_PLAN.md`](EXPERIMENTAL_RESEARCH_PLAN.md) | Measurement protocol and known limitations |
| [`LANGUAGE_SUCCESS_METRICS.md`](LANGUAGE_SUCCESS_METRICS.md) | Proposed metrics; not numerical release targets |
| [`experiments/README.md`](experiments/README.md) | Historical fixtures/scripts, run conditions and limits |

## What was found, recommended, and not demonstrated

- **Found in code:** one semantic authority and typed IR are useful existing foundations; cleanup/ownership responsibilities still cross `ashe-ir` and LLVM emission; the backend has one production implementation; alternate frontend/backend/provider substitution is not demonstrated.
- **Measured in the recorded macOS ARM64 sample:** cleanup build `16.8 s` versus `0.46 s` for a throwaway prototype at 400 fallible calls; enum memory rising to about 1,067 MB for 1M 64-case values; one string-interpolation workload about 4× the matched Rust result. These are scoped research measurements, not implementation results or broad language rankings.
- **Recommended:** keep the architecture without a rewrite; make cleanup/ownership obligations explicit in typed IR; compare tree, DAG and shared CFG options; validate IR invariants before LLVM; reproduce on Linux and expand semantic coverage.
- **Not demonstrated:** Linux reproduction; complete cleanup correctness; current-main performance improvement; end-to-end formal verification; a user study of “easy as Ruby”; general performance superiority; or replacement of LLVM, scheduler, provider, or standard-library implementation.

The first and second investigation passes retain their differing judgments in their source documents. The synthesis does not erase those disagreements; where later analysis corrected an earlier classification, the correction is labeled and the original dated evidence remains.

## Provenance and safety

External language claims link to official documents, pinned repositories, surveys, issue discussions, or named community sources in each report. Blood and Rattle were inspected at pinned commits, but their suites and benchmarks were not independently reproduced. Ashe experiment programs and harnesses are research-authored; `cleanup-chain-prototype.patch` is a throwaway prototype patch, not production code. The run host/tool versions and raw results are in `experiments/results.json`.

The prior research session reported overwriting a pre-existing `/tmp/x`; original contents are unknown. No recovery or modification was attempted. This is a provenance limitation for any artifact that may have been there. Future experiments must use a fresh `mktemp -d` directory and must not overwrite or remove existing artifacts.
