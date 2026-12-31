# Compiler architecture

Which components may be replaced, the coupling audit, and the conformance contract are in [`SUBSTITUTABLE_COMPONENTS.md`](SUBSTITUTABLE_COMPONENTS.md). No component is declared substitutable yet.

## High-level pipeline

```text
.ashe source (current human representation)
    |
    v
Source loading / UTF-8 validation
    |
    v
Lexer -> parser (current path)
    |
    v
Language AST
    |
    v
Semantic analysis / type checking
    |
    v
Ashe IR
    |
    v
LLVM IR
    |
    v
Clang (LLVM code generation, optimization, assembly and linking)
    |
    v
Native executable
```

The frontend and language semantics must remain independent of LLVM. This is the implemented path today; the syntax-neutral boundary proposed below permits more than one parser to produce the same language AST. Rust, LLVM, Clang, Tokio and libc are current implementation choices, not requirements of Ashe's language semantics. Their replaceability is a separate question and is not established merely by keeping them behind crates or ABIs.

## Current implementation

The workspace has `ashe-ast`, `ashe-lexer`, `ashe-parser`, `ashe-semantics`, `ashe-ir`, `ashe-codegen-llvm`, and `ashe-cli`. The codegen crate emits textual LLVM IR; the CLI invokes `clang` to compile and link it. Ashe currently uses no Rust LLVM binding and does not expose LLVM as a language-level dependency. macOS Apple Silicon passes local checks. Linux-only GitHub Actions run 49594865626 passed the Fedora 44 container checks on commit ab73a45, and fuzz run 49594864170 passed both Linux targets. The user reports that `bash scripts/test-fedora.sh` passed natively on Fedora Linux 45 Workstation Edition x86_64 for the current `feat/v0.3-memory-safety` tree; the evidence is recorded in [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md). See [`PLATFORMS.md`](PLATFORMS.md) for scope and limits.

## Current and planned workspace

```text
ashe/
├── Cargo.toml
├── crates/
│   ├── ashe-cli/
│   ├── ashe-lexer/
│   ├── ashe-parser/
│   ├── ashe-ast/
│   ├── ashe-loader/
│   ├── ashe-semantics/
│   ├── ashe-ir/
│   ├── ashe-codegen-llvm/
│   └── ashe-runtime/
├── tests/
├── examples/
└── docs/
```

The compiler crates listed above are implemented. The v0.5 bundled standard-library sources live under `crates/ashe-loader/std/`, and `ashe-loader` loads package and module sources without printing; the CLI maps its errors to diagnostics; `ashe-runtime` and broader examples remain planned. Keep this sketch aligned with the actual workspace as it evolves.

### AI-Native crates

Dependencies run one way: `ashe-cli` → `ashe-query` → loader, resolver and analyzer. `ashe-query` is the shared semantic engine of the query commands. Its `Snapshot` loads and analyzes once and answers several questions from that text. The optional `ashe-context` sits between `ashe-cli` and `ashe-query` ([AI-3 design](AI_NATIVE_AI3_DESIGN.md)): the query layer states what a declaration names and who uses it, and `ashe-context` only orders, cuts and measures that. No compiler crate depends on these, on MCP, on LSP or on an AI provider, and Ashe works fully without them.

`ashe context` flows as: one `Snapshot` load and analysis (`ashe-query`), the declaration's direct relations from the resolver's records (`Snapshot::neighborhood`), ordering and byte budget (`ashe-context`), JSON (`ashe-cli`). There is no reference index or cache; each request starts again. Lossless lexing and a formatter are planned in the [AI-4 design](AI_NATIVE_AI4_DESIGN.md); a concrete syntax tree is deferred there.

`references` and `context` place names from a list the parser records while the loader parses each module (`ModuleSource::names`); they do not build the node index ([AI-4C](AI_NATIVE_AI4C_DESIGN.md)). The index is opt-in and built per file when `Snapshot::nodes` asks for nodes, whose handles are valid for one file and one text of it. `check`, `build`, `run`, `fmt` and `symbols` record no names and build no index.

## Responsibilities

### `ashe-cli`
- Parse CLI commands.
- Select the command and connect source loading, frontend, semantic and backend results.
- Display diagnostics.
- `check`, `build`, and `run` are implemented; `init`, package management, `test`, and `publish` remain future commands.

### `ashe-loader`
- Read and validate source files and load project/package modules without printing diagnostics.
- Return loaded source/module data to callers; keep command policy and presentation in the CLI.
- It currently feeds the human `.ashe` parser; no representation-selection API is defined.

### `ashe-package` and `ashe-modules`
- `ashe-package` parses package manifests and resolves package dependency graphs. The manifest currently reuses the Ashe lexer but has its own small parser and schema.
- `ashe-modules` owns module identity, import/visibility checks and package source bundling. It currently receives parsed human-syntax `Program` values and rewrites names while preserving source spans.
- Neither crate is a syntax-independent import/semantic interchange format yet.

### `ashe-lexer`
- Convert source text to tokens.
- Track byte offsets and line/column spans.
- Report lexical errors.
- Current tokens represent significant human-syntax tokens; comments/trivia are skipped rather than retained in a lossless token stream.
- Have no LLVM dependency.

### `ashe-parser`
- Parse the current human-syntax token stream directly into `ashe-ast` values; there is no persistent CST layer.
- Report recoverable parse diagnostics.
- Have no LLVM dependency.

### `ashe-ast`
- Define backend-independent language declarations, expressions, statements, patterns and source spans.
- Normalize some equivalent spellings at parse time (for example, `taskgroup`/`concurrent` and the switch catch-all spellings) into shared AST forms.
- AST nodes carry byte `Span`s into the input representation; comments, whitespace and original token spellings are not preserved.
- Avoid embedding backend-specific LLVM types.

### `ashe-semantics`
- Name resolution.
- Scope handling.
- Type checking and inference.
- Supported ownership, move, borrowing and async-capture checks; this is not a general borrow checker for every place or across arbitrary suspension.
- Visibility and module validation.
- Consume AST and source text for diagnostics, not lexer tokens. `Analysis` currently keys expression facts, ownership transfers, task captures and several other results by source `Span`, so positions are part of the current handoff contract.

### `ashe-ir`
- Define an internal, backend-independent representation.
- Lower typed AST into IR.
- Keep room for ownership and concurrency semantics.
- Preserve source spans for diagnostics/debug locations; these are source positions, not stable semantic node identities.

#### Ownership and cleanup contract direction (proposed; not implemented)

Research found a cleanup-route scaling concern, but the shared DAG prototype is not the selected representation and its measurements are not current-main performance claims. The IR should explicitly carry the ownership/initialization state and cleanup obligations a backend needs, so LLVM does not infer source semantics. A future IR verifier should check valid moves, initialization, exact-once destruction, transfer, join compatibility, exits and cleanup ordering before LLVM emission. It must validate IR/lowering invariants without duplicating source-level type or borrow analysis. Compare cleanup scopes/trees, shared DAG nodes and CFG blocks using reproducible growth, compile-time, semantic-equivalence, maintainability and sanitizer evidence; include early return, error routes, temporaries, async, cancellation and taskgroups before choosing.

### `ashe-codegen-llvm`
- Convert Ashe IR to LLVM IR.
- Currently emit textual LLVM IR for a tested initial subset.
- The CLI currently invokes `clang` for native assembly/linking.
- Native host compilation and release/debug optimization flags are implemented through Clang. Cross-compilation and a stable object/ABI interface remain future work.
- Generated programs call a small internal C runtime surface for allocation, strings, and output. Its supported signatures, layouts, ownership rules, and limits are recorded in [`C_RUNTIME_BOUNDARY.md`](C_RUNTIME_BOUNDARY.md); this is not Ashe's public or stable ABI.

### `ashe-runtime`
- Runtime support required by generated programs.
- Keep host-specific code behind platform abstractions.

## Syntax representations and a shared semantic frontend — design proposal

**Principle:** Ashe is one semantic language with multiple possible source representations. Human syntax and agent-oriented syntax are first-class ways to express the same declarations and behavior; they are not separate language dialects and do not receive separate type, ownership, or lowering rules. The human syntax is the only implemented source syntax today. No agent syntax, abbreviations, file extension, or CLI selector is decided here.

### Current boundary audit

| Layer | Current implementation | Representation coupling and consequence |
|---|---|---|
| Source loading | `ashe-cli` and `ashe-loader` read UTF-8 sources and package/module inputs; `ashe-modules` bundles parsed modules. | Loading is separable from grammar, but the current path calls one human-syntax `parse` entry point. `ModuleSource` carries source text and a parsed program. |
| Lexer and tokens | `ashe-lexer` produces significant `TokenKind`s and byte spans; the package manifest reuses that lexer with its own parser. | Token kinds encode the current human spelling. `ashe-lexer::Span` and `ashe_ast::Span` are distinct Rust types; the parser currently converts token offsets to AST ranges. Comments are skipped, so tokens cannot reconstruct the original text. LLM tokens are a separate measurement layer. |
| Parser and CST | `ashe-parser` parses directly to `ashe-ast::Program`. On request, `NodeIndex` adds the ranges of nodes and names and the owners of comments, over the lossless tokens of the lexer. | No CST or recovery tree exists, so only files that parse have an index. `ashe fmt` works from the tokens and the AST. Syntax errors belong to this parser and need not match errors from a future syntax. |
| AST | `ashe-ast` defines declarations, types as written, expressions, statements, patterns, ownership modes and spans. Some aliases already normalize to the same node. | Many AST nodes carry byte offsets into their source representation; those offsets are location data, not semantic identity. The AST contains no syntax-neutral node IDs or comments/docs channel. |
| Name/module resolution | `ashe-modules` resolves imports and visibility, then rewrites names in a bundled AST. `ModuleId` is distinct from display paths. | It accepts AST values rather than tokens, but names and declaration structure are still string/AST based; a general semantic symbol graph is not present. |
| Semantic analysis | One `ashe-semantics` analyzer consumes AST and source text. Types, moves, current borrowing rules and async captures are checked here. | It does not depend on lexer tokens or keyword spelling. `Analysis` stores expression types, constant integers, generic call targets, ownership transfers, exact conversions, task captures and task error types keyed by `Span`; equal semantics in differently sized text therefore have different keys/locations unless provenance is mapped. Semantic diagnostics also carry `Span`. There is no second analyzer. |
| Ownership/borrowing | Ownership and supported borrow/capture checks are in semantic analysis and move analysis; lowering and `ashe-ir` apply/verifiably preserve drops. | Ownership forms arrive as AST enums, so a second parser can map to the same forms. Do not claim a general borrow checker or relax any current restrictions to accommodate another syntax. |
| IR and diagnostics | `ashe-ir::lower` consumes AST plus `Analysis`, produces typed structured IR, and retains spans used by diagnostics and DWARF. The CLI maps module-local/global spans into source ranges; `ashe-query` (PR #78) also serializes top-level declaration ranges. | They are independent of token kinds but not of source offsets. Equivalent IR comparison must normalize location/provenance fields while retaining them for diagnostics and debugging. The query is not a second syntax frontend or cross-syntax identity service. |

`ashe-modules` rebases module spans when it bundles programs and keeps `SourceFile` ranges and `ModuleId`s to map them back. This means a range is meaningful only together with its source snapshot/module mapping. The same declaration rendered with different whitespace, comments or syntax will not in general have the same byte `Span`.

### Proposed common contracts

The earliest useful convergence point is the language AST, followed by the existing resolver, semantic analyzer, ownership checks, lowering and IR. A future frontend may use its own lexer/parser or decode a structured representation, but it must produce the same canonical language constructs before semantic analysis. Reuse the current lexer/parser only where their tokenization or grammar actually fits; do not force an agent syntax through human token spellings.

| Contract | Proposed invariant |
|---|---|
| Representation and source snapshot | Each input has a representation identity/version plus an immutable source snapshot and module identity. Selection is an input to frontend dispatch; no extension or CLI spelling is chosen. Avoid ambiguous content heuristics. |
| Declarations and references | Canonical declarations use language/module identity and semantic namespace, not source offset or display path. Resolved references point to semantic declaration identity. Preserve the AI-2 symbol identity contract; do not pretend its current top-level names are persistent IDs for every local node. |
| Types and expressions | Parsed type syntax lowers to the same semantic `Type`; expressions and operators lower to the same AST variants and typed facts. `TypeName` syntax remains frontend output, not a second type system. Semantic `Type` and IR `Type` are distinct existing representations connected by lowering; frontends do not introduce another type model. |
| Statements and control flow | Equivalent surface forms produce equivalent AST statement/control constructs. If a representation cannot express a construct, that is a frontend capability gap, not a different semantic rule. |
| Patterns and ownership | Pattern bindings, `own`, `borrow`, `borrow mutable`, `copy`, moves and conditional cleanup map to the same AST/semantic forms. Each representation must preserve all ownership-relevant distinctions. |
| Concurrency | `async`, `await`, task groups, child tasks, throws and cancellation map to the existing AST/effect model. The alternate frontend does not introduce different scheduling or lifetime semantics. |
| Node identity and source locations | Separate semantic identity from a byte `Span`. No identity representation is selected here. Any initial correspondence may be scoped to one immutable source snapshot; persistent identity across edits is a later measured AI-7 decision. Keep current `Analysis` span-keying until a concrete consumer and migration proof exist. |
| Diagnostics | Semantic diagnostic kind and related-node identity are shared; labels/ranges are projected through the input's source map. Lexical and grammatical errors may differ by representation, but must be deterministic and source-local. |
| IR | Both frontends enter one semantic and lowering path and produce equivalent normalized typed IR. Source locations are carried as provenance metadata and excluded only from semantic-equivalence comparison, never discarded from diagnostics/debugging. |

### Losslessness and conversion

- **Semantic reversibility** means `parse(A) -> canonical -> print(B) -> parse(B)` preserves declarations, types, expressions, control flow, ownership, effects and execution. It does not promise identical whitespace or tokens.
- **Textual round-trip** means parsing and printing the same representation can reproduce its exact bytes. This requires a lossless CST/token stream with comments, documentation and trivia; the current lexer/AST cannot do it.
- Cross-representation conversion must keep comments and documentation attached to stable syntax/semantic nodes or explicit trivia anchors. Do not silently drop comments when a target formatter cannot place one unambiguously; report/retain them as conversion metadata.
- Per-representation CSTs and formatters may differ. A shared source-map contract must preserve ranges and correspondences for diagnostics, symbols, references, edits and debugger locations. Formatting output can be canonical for its representation without claiming textual identity across representations.
- `NodeId`s used for correspondence are scoped to a source snapshot initially. A stable cross-edit identity algorithm is not selected; names and spans alone are insufficient for shadowed declarations or moves.

### Correspondence alternatives and `Span` migration

The existing implementation has two distinct needs that must not be collapsed: semantic facts need to attach to the right node, while diagnostics and debug information need exact text locations. `Span` currently serves both as an AST/IR source range and as a key for facts in `Analysis`; it is not a durable identity.

| Alternative | How equivalence is established | Advantages | Risks and cost |
|---|---|---|---|
| Keep `Span` only within each parse | Continue to use source-local spans for current `Analysis`; differential fixtures carry explicit pairs of equivalent nodes for comparison. | No new identity mechanism; minimal change for the existing frontend. | Not a general cross-representation key. Source-map/fixture correspondence is still required, and spans do not survive edits. |
| Transcode to one canonical source syntax | A new representation converts to a canonical textual form, then uses the existing parser and semantic pipeline. | Avoids a second analyzer and can reuse current span-based facts. | Adds parse/conversion cost, source-map and trivia complexity; it makes one syntax operationally privileged and may conflict with the first-class frontend goal. |
| Structural canonical-tree correspondence | Compare normalized AST paths/shapes and pair matching nodes, excluding spelling and spans. | No public or persistent ID; useful for differential fixtures and equivalence tests. | Duplicate subtrees, reordering and shadowing make naïve matching ambiguous. Robust matching needs parent/field/ordinal and declaration-scope context; unsuitable as an implicit runtime key. |
| Frontend-produced correspondence map | Each frontend returns canonical nodes plus an explicit map from canonical node positions/handles to its CST/source ranges. | Preserves diagnostics and comments per source; makes cross-representation comparisons explicit; can start snapshot-local. | Adds frontend contract and validation work; every construct and error-recovery path must maintain mappings. It does not by itself create persistent identities. |
| Snapshot-local canonical `NodeId` | Assign an identity while producing the canonical tree and key internal facts by it, with separate source maps per representation. | Separates fact lookup from byte offsets; supports type/ownership/diagnostic correlation for equivalent snapshots. | Requires coordinated AST/Analysis/IR migration and duplicate-node mapping; IDs are invalidated/rebuilt with snapshots. This is a proposal, not an implementation decision. |
| Persistent IDs across edits | Reconcile nodes between snapshots using syntax-aware incremental matching. | Can support incremental queries and structured edits across revisions. | Highest complexity and ambiguity for moves, clones and shadowing; not needed for cross-representation equivalence within one compile. Defer to AI-7 after measurements. |

The low-risk first step is to define differential-test correspondence for paired fixtures, then evaluate a frontend-produced map or snapshot-local IDs at AI-4. Do not key shared semantics by names, textual serialization, debug formatting, or raw offsets from different representations.

When comparing equivalent sources, compare semantic error codes and map each related node to its source-local span; compare type/effect/ownership facts by paired nodes; compare normalized typed IR with source locations omitted only from the equality projection; and compare execution for supported fixtures. Keep the actual spans and source maps in each result so diagnostics, references and DWARF still point to that representation's original source. `ashe-query` currently identifies only package-level declarations by package/module/kind/name; it has no local symbol/reference identity and does not solve this mapping problem.

For `ashe-query`, future references and edits need declaration/reference correspondence beyond its current top-level `SymbolId`. Incremental compilation and AI-Native tools need invalidation and cache keys tied to a source snapshot and semantic dependencies; persistent IDs are optional and must be justified separately. No `Analysis` refactor or ID scheme is authorized by this proposal.

### Shared tools and dispatch

`ashe check` and `ashe build` should dispatch source units to a frontend, then use the same module resolver, semantic analysis, ownership validation and lowering. `ashe symbols`, references and context should use the same semantic identities and source maps; LSP, MCP, refactoring and incremental queries should call those shared services rather than reimplementing language rules. Formatters can be representation-specific. The source-selection mechanism (project metadata, explicit API input, or another unambiguous discriminator) remains open; this design does not establish a file extension or public CLI option.

Runtime and archive selection must depend on the program's semantic/IR requirements, never on which frontend parsed it. The current CI proposals #92 and #94 check workspace and private-bridge dependency graphs; #94 explicitly does not prove link-time archive selection in emitted executables. They do not provide differential frontend conformance coverage.

### Validation before adopting a second syntax

Use paired fixtures generated from one language-level test case and assert:

1. Both parsers yield equivalent canonical declarations, types, expressions, statements, patterns and ownership modes.
2. The shared resolver and analyzer produce equivalent symbol/type/effect/move/ownership facts; diagnostics have the same semantic code and map to corresponding source nodes.
3. Normalized typed IR is equivalent and native execution agrees for supported programs.
4. Same-representation CST round trips preserve comments, documentation, trivia and text when exact losslessness is claimed; cross-representation conversion preserves attached comments and semantic meaning.
5. Source ranges and declaration/reference correspondence remain correct after formatting and edits.
6. Malformed inputs never panic; each parser has independent fuzz coverage, and generated-equivalent inputs have differential/property-based checks.

Do not require identical parser-error text for different grammars. Keep shared semantic diagnostics comparable and test parser recovery within each frontend.

### Evidence gate for agent efficiency

The existing AI-0/AI-1 tokenizer report characterizes human syntax only; it does not establish savings or reliability for an agent representation. Reuse its pinned tokenizer tools and metadata, then compare equivalent held-out tasks after a candidate representation exists:

| Measure | Required comparison |
|---|---|
| Token and context cost | Count complete, behavior-equivalent files/projects with at least the pinned `cl100k_base`, `o200k_base` and selected open-model tokenizer identities. Record tokenizer/version/vocabulary hashes. Measure source and full agent context separately; do not assume fragment token counts add exactly. Character count is not token count. |
| Edit precision and generated errors | Use the same task, model/version, prompt budget and tools; record successful first edits, semantic and syntax errors, retries/corrections, tool-call/input/output tokens and wall time. Report unsupported providers or counters rather than substituting estimates. |
| Frontend and conversion | Measure parse latency, peak memory, allocations where available, conversion latency, source-map construction and exact round-trip cost on normal and malformed inputs. Compare equivalent source and fixtures. |
| Diagnostics and queries | Check semantic diagnostic code/identity and source mapping; measure symbol, reference and context query latency/results on the same modules. Include output size and omitted/incorrect references. |

Use multiple representative tasks, interleaved runs and a held-out corpus. Preserve exact source hashes, expected semantic results, model/tokenizer/tool versions and all samples. No grammar, abbreviations, numeric target or dependency is selected until both semantic-equivalence gates and agent-task evidence pass review.

### Reuse and stage coordination

The current recursive-descent/Pratt parser remains the human frontend. `docs/AGENT_OPTIMIZATION.md` already records Rowan, rust-analyzer, SwiftSyntax, Prism and JuliaSyntax as research references; this proposal adopts no dependency. Rowan/rust-analyzer are candidates for lossless trees and syntax/semantic separation at AI-4; SwiftSyntax and Prism are references for source-accurate trees/trivia and diagnostics. Recheck exact versions, licenses, platform fit and measured migration cost before selecting anything. Do not build a generic parser framework or a general optimizer for this proposal.

CORE owns canonical language constructs, AST/type/ownership semantics, and grammar approval. IO owns transport behavior but must express APIs through the shared language model; IO3-B2 is an integrated documentation proposal, not accepted public syntax or HTTP implementation. AI-Native owns symbol/context contracts and agent-task measurements. CI owns bounded parser fuzzing, differential test runtime and cache/resource policy. Cross-component contracts become dependencies only after sequential PR integration into `main`; agents do not coordinate directly or depend on unmerged branches. This document authorizes none of these changes.

### Related architecture proposals and current status

The following proposals overlap at boundaries but make different claims. Status below is an audit snapshot; check live PR state before integration.

| Boundary | Status | What is and is not established |
|---|---|---|
| Human source loading, lexer/parser, AST, semantic analysis and lowering | Implemented for the current human syntax. | This proves one working path, not a generic frontend plugin API or substitutability of any stage. |
| Alternative syntax frontend and lossless CST/source maps | Proposed. | No second frontend, shared CST contract, conversion tool or differential conformance suite is implemented. |
| `ashe-query` symbol and reference queries | Top-level symbols by #78, and parameter/local references by #118, are integrated. | IDs for parameters and locals are valid only for the analyzed version. Cross-syntax node correspondence, persistent identity and safe rename are not established. |
| Executor/provider boundary and allocator contract | Existing IO0 boundary plus the P4 candidate contract from #95. | One private Tokio bridge exists. A second provider, alternative scheduler or allocator has not passed the contract and is not demonstrated as substitutable. |
| Workspace/bridge dependency guard | Implemented in main by #92 (`804704c`) and #94 (`e6a96aa`). | Static dependency graphs are checked, including explicit `ashe-query` classification (used by #78) and the private bridge variants. Source-to-IR equivalence and binary-level archive selection remain outside those checks. |

`SUBSTITUTABLE_COMPONENTS.md` in #93 is a companion audit, not proof that any compiler/runtime component is replaceable. `EXECUTOR_AND_MEMORY_CONTRACTS.md` in #95 is a candidate contract, not an implementation. The source representation must not leak into either contract: lowering derives the same operation requirements; runtime/archive selection follows semantic/IR use; providers receive only the existing external-operation contract and no frontend identity.

| PR | Scope and relation to this proposal | Integration constraint |
|---|---|---|
| #78, #114, #117, #118, #120, #126, #136 | AI-2 uses the current human frontend and shared analyzer. #114 integrated top-level references; #117 recorded the 2a closure and 2b design; #118 integrated root-package parameter/local references (2b-1); #120 integrated the 2b-2 design and its recorded implementation authorization and conditions; #126 integrated field, case and protocol-requirement references with direct `relatedTo` links (2b-2); #136 added expression types (2c) and closed the functional scope of AI-2. | Parameter/local IDs remain snapshot-local. 2b-2 does not establish persistent IDs, cross-syntax correspondence, safe rename, or an agent syntax; partial analysis remains unauthorized; AI-3 is [designed](AI_NATIVE_AI3_DESIGN.md) with only its snapshot authorized. Keep AI-2 separate from AI-5. |
| #92 | Integrated CI check of workspace dependency layering (`804704c`). | `ashe-query` is explicitly classified and was integrated by #78. The check retains fail-closed behavior for unclassified crates. |
| #94 | Integrated bridge dependency audit (`e6a96aa`), originally stacked on #92. | It checks workspace and bridge dependency graphs, not runtime selection or syntax equivalence. |
| #93 | Substitutable-component audit and this syntax-independent frontend architecture proposal. Its §8 describes the current `.ashe` implementation, classifies `ashe symbols` as a query, and leaves future source authority open. | Compatible with the first-class alternate-syntax principle. The original `b2e5d67` content was recovered locally and its five-document change is present in this proposal; remaining measurements and reviews are listed as backlog. |
| #95 | Merged executor, scheduler and memory contracts audit (`66205ea`). | It treats syntax as out of scope. Runtime/provider and archive choice follow semantic/IR use, never frontend identity. It separates round-robin strategy from the semantic earliest-failure rule. |
| #87 | Integrated IO3-B2 Bytes/HTTP documentation proposal; its official roadmap update is in `main`. | It does not accept public API details, implement `Bytes`/HTTP, authorize public streaming, define a source representation, or require a syntax-specific runtime. |

The AI-Native sequence remains staged: AI-2 reuses the current human frontend and shared semantic index; AI-3 selects context from shared identities; AI-4 (closed) gives lossless lexing, the formatter and an opt-in node index over the AST, without a concrete tree; AI-5 may prototype a measured agent syntax; AI-6 performs structured edits; AI-7 evaluates incremental identity/caches; AI-8 exposes the shared engine through MCP/LSP. This advances the boundaries, not AI-5 implementation or grammar approval.

## Source organization

- `ashe-semantics/src/lib.rs` defines the public semantic types and entry point. Diagnostics and generic type inference live in `diagnostics.rs` and `generic_inference.rs`; declaration collection, signatures, statements, expressions, calls, protocols, generics, and type resolution are grouped under `src/analyzer/`. Semantic regression tests are grouped by feature under `src/tests/`.
- `ashe-codegen-llvm/src/lib.rs` owns module setup and shared IR types. DWARF metadata, generated runtime text, and module-level emission helpers live in `debug.rs`, `runtime.rs`, and `module_emitter.rs`. `function_*.rs` files divide function emission by expressions, arrays, aggregates, strings, control flow, error paths, and cleanup. Backend tests are grouped under `src/tests/`.
- CLI integration tests under `crates/ashe-cli/tests/` are split by compiler behavior, language feature, diagnostics, and runtime ownership. Shared temporary-file, fixture, and ASan/UBSan execution helpers live in `tests/common/mod.rs`; broader sanitizer probes and focused checked-result paths are kept in separate test files.
- Keep these boundaries aligned with code ownership. Split further when a file grows past roughly 1,000 lines or combines responsibilities; prefer cohesive 200–500 line modules where reasonable, and avoid one-use forwarding layers.

## Build strategy
- Frontend crates remain independent of LLVM and can be tested without LLVM-specific Rust bindings.
- Native compilation discovers `clang` on `PATH`; do not add host-specific executable paths to shared configuration.
- Cross-compilation requires target-specific Clang, linker, and sysroot support and must be validated separately from host compilation.

## LLVM integration
- LLVM/Clang 22.1.8 is used on macOS ARM64 and in Ubuntu 24.04 and Fedora 44 CI. Native Fedora 45 provides Clang 23.1.6; its full functional validation passes. Performance reports record the exact Clang version, and comparisons require matching toolchains.
- LLVM integration is through textual IR and the Clang executable; Inkwell is not selected or required.
- Keep Clang/LLVM versions consistent within a comparison and record the exact version in every benchmark report. Fedora's native release toolchain may differ from the CI toolchain.
