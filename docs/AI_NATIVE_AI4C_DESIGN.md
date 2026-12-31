# AI-4C design: syntax nodes, positions and correspondence

**Status:** direction approved by the user on 2026-12-30 with decisions C1-C6 (section 11); implementation of AI-4C authorized as a separate pull request, which needs its own approval to merge. Studied at `bbd2eaa`. It does not select an agent grammar (AI-5), design edit operations (AI-6) or authorize either. It continues [`AI_NATIVE_AI4_DESIGN.md`](AI_NATIVE_AI4_DESIGN.md), whose sections 3 to 5 compare formatter approaches and defer the concrete tree until a consumer needs it.

**Decision in one line:** no concrete tree yet. Add an opt-in **node index** over the existing AST and lossless tokens, in `ashe-parser`, with the few positions the AST does not keep.

## 1. What AI-5 and AI-6 need from syntax

Derived from the roadmap's phase gates. A requirement no gate or existing code asks for is not listed.

| # | Requirement | For | Today |
|---|---|---|---|
| R1 | Every byte, comment and spelling of one representation is kept | AI-4, AI-5 | **Met** by `lex_lossless` (4A) |
| R2 | A declaration, statement or expression has an exact text range, usable to replace it | AI-6 | **Partly** (section 2) |
| R3 | A name has its own range (declaration, reference, member, field, label) | AI-6, queries | **Missing** |
| R4 | A node can be named within one version of a file, and a stale name rejected | AI-6, AI-8 | **Missing** for nodes. Declarations have `SymbolId`; queries report file digests |
| R5 | Comments have a deterministic owner, so that they move or stay with code | AI-5, AI-6 | **Missing** |
| R6 | Nodes of two representations of the same program can be paired | AI-5 | Possible from the AST (section 4) |
| R7 | An edit changes only what it names | AI-6 | A text splice does so by construction; the check after it is missing |

Not demonstrated by AI-5 or AI-6: trees for files that do not parse, line reflow, identity across edits, incremental reparsing.

## 2. What the frontend gives today

A throwaway probe (section 10) parsed the repository's `.ashe` files at `bbd2eaa` and compared every span `Program::for_each_span` visits, except the file's own, with the lossless tokens. macOS ARM64, `rustc 1.99.1`.

| Measure | Result |
|---|---|
| Files parsed / rejected (they do not parse) | 94 / 9 |
| Source bytes, tokens, pieces, comments | 48,248 / 11,261 / 17,469 / 10 |
| Spans | 7,307 |
| Inside a string token (interpolations) | 84 (1.1 %) |
| Not on token boundaries | 12, all `switch` case bodies |
| Unbalanced `()[]{}`, or two ranges that cross | 0 |
| Ranges shared by several spans | 0 in this corpus; three in an added file with one `= expression` function |

So AST spans are already a good node extent: outside interpolations they nest, are balanced and begin and end on tokens, with one exception. The corpus is small and has 10 comments; it is not evidence for shapes it does not contain.

The gaps, from the parser and AST sources:

| Gap | Detail |
|---|---|
| G1 Names have no range | The AST keeps names as `String`. `ashe-query` recovers ranges by lexing again and searching for the text, with three rules (`spelled_name`, `name_before_colon`, `token_named` in `references.rs`) |
| G2 A declaration's range is not all of it | `public`, `package`, `private` and `@export` are outside it. Generic constraints are outside the type parameter's range. A `switch` case range covers its label; no range covers the whole case |
| G3 `case` body | Its range starts at the `:` and ends where the next token starts, so it takes in trailing space and comments |
| G4 A range does not identify a node | `fn f(x: Int) -> Int = x * x` puts a block, a `return` and an expression on one range. `for_each_span` yields spans without a kind |
| G5 Interpolations | Their nodes lie inside one literal token, so the token list alone does not split them |
| G6 Declaration order | `Program` groups declarations by kind. Two files that interleave them differently compare equal; source order comes from the spans |
| G7 Parentheses | A parenthesized expression's range includes them, but no node says they are there. Replacing the range removes them |
| G8 Bundles | `ashe-modules` renames and shifts spans. Positions for editing must come from the parse of one file |

## 3. Options

| | A. Spans as they are | **B. Node index (recommended)** | C. Own light tree | D. Own full typed tree | E. `rowan` |
|---|---|---|---|---|---|
| What it is | Each consumer compensates | Flat preorder list: kind, range, name range, parent | Parser emits start and finish events; flat array over tokens and trivia | A lossless typed tree from which the AST is derived | As C or D, on the library |
| R2, R3 | No | Yes, once the parser reports G1 to G3 | Yes | Yes | Yes |
| Trivia ownership | No | By rule over tokens (section 5) | By position in the tree | By position in the tree | By position in the tree |
| Files that do not parse | No | No | Needs recovery added to the parser | Same | Same; the library stores errors but does not recover |
| Parser change | None | Records a few positions when asked, as `TokenRoles` does | Every production emits events | Rewrite | Every production emits events |
| Ordinary `check` | Unchanged | Unchanged by design; to be measured | Unchanged only if events are off; to be measured | Changes | As C or D |
| Dependency | None | None | None | None | `rowan` and five crates |
| Size of the change | None | Small | Medium to large | Very large | Large |
| Upkeep | Duplicated heuristics | One list of kinds beside the AST walker | A second description of the grammar's shape | Same, plus typed wrappers | Same, plus following the library |

No option needs a second lexer or parser.

`rowan` at `e3640be` is `0.18.0-alpha.2`, MIT OR Apache-2.0, and depends on `rustc-hash`, `hashbrown`, `text-size`, `memoffset` and `countme`. It gives cheap structural sharing between tree versions, which pays off when trees are kept and edited repeatedly. No measured Ashe workload does that. This is a deferral, not a rejection.

## 4. The node index

**Contents.** For one file that parses:

- the source and its `Lossless` view (existing);
- nodes in source order: `kind`, the AST span, the full text range, `parent`, and how the node relates to the text;
- every name the parser read, with its range and role (declaration, parameter, label, binding, reference, member, conformance, constraint).

The `Program` is returned beside it.

**Where.** A module of `ashe-parser`, which already depends on the lexer and the AST: no new crate or dependency. It is built only when asked, never by `check`, `build`, `run` or `fmt`. `lex`, `parse` and their results do not change.

**One walker.** `for_each_span` is generalized to report the node's kind and keeps serving its current users. Its matches stay exhaustive, so a new kind of statement or expression does not compile without a node kind. The index adds no recursion of its own, while [#139](https://github.com/roncuevas/ashe/issues/139), [#152](https://github.com/roncuevas/ashe/issues/152) and [#183](https://github.com/roncuevas/ashe/issues/183) are open.

**Positions the AST lacks** (names, the start of modifiers, constraints, the extent of a `switch` case, parentheses) are reported by the parser in a side table when asked, as token roles are. The AST does not grow.

**A span does not make a node replaceable.** Each node says which of these it is:

| Case | Meaning |
|---|---|
| Own text | Its range is its own syntax |
| Synthetic | Made by the parser: the block and `return` of a `= expression` body. No text of its own |
| Interpolated | Lies inside a string literal token |
| Parenthesized | Its range includes parentheses that no node represents |

Several nodes may share one range; kind and position in the tree tell them apart. Which of these an edit may replace is AI-6.

**Order.** Nodes are sorted by where their text starts, so declarations keep the order of the file although `Program` groups them by kind. An equivalence check between representations must compare that order too.

**Identity.** Local to one file of one snapshot: the file's identity, the digest of its text and the node's index. The file identity is part of it, so two files with the same content are distinct. A handle for another file or for other content is refused. Nothing persists across edits, and `SymbolId` is unchanged. The index inside one `NodeIndex` is a plain integer; `ashe-query`, which already names files and hashes their bytes, forms the handle, so the parser needs no hashing dependency.

Comparable mechanisms: swift-syntax identifies a node by tree and index in preorder ([`SyntaxIdentifier.swift`](https://github.com/swiftlang/swift-syntax/blob/54fe234b79/Sources/SwiftSyntax/SyntaxIdentifier.swift)); Prism gives each node a `node_id` deterministic for the source ([`ast.h.erb`](https://github.com/ruby/prism/blob/5880c66e58/templates/include/prism/ast.h.erb)); rust-analyzer points at a node by its location in a transient tree ([`ptr.rs`](https://github.com/rust-lang/rust-analyzer/blob/fbe7817207/crates/syntax/src/ptr.rs)) and keeps separate, more stable ids for items because incremental reuse needs them ([`ast_id.rs`](https://github.com/rust-lang/rust-analyzer/blob/fbe7817207/crates/span/src/ast_id.rs)). Ashe has no incremental engine (AI-7).

**Positions are of the original file.** The index is built from the file's own text, never from a bundle of `ashe-modules`, whose spans are shifted and whose names are rewritten.

**Correspondence between representations (AI-5, not implemented).** If two files give equal programs once spans are cleared and declare in the same order, their nodes pair in order. No offsets are compared (ADR-002).

## 5. Comments

Ownership is a pure function of the tokens and the index, so nothing is stored:

1. A comment after code on the same line belongs to the outermost statement, member or declaration that ends right before it: only spaces and commas in between.
2. Comment lines directly above one, with no blank line between, belong to it. A `switch` case counts as a member.
3. Any other comment belongs to the enclosing block or file and stays where it is.

Approved as the first version (C3). Its hard cases, a comment inside a list or between operands, fall under rule 3 and must be in the tests: an edit that would drop such a comment is refused, not silently applied.

## 6. Reversibility

- **Textual, one representation:** the lossless pieces rebuild the file byte for byte (tested in 4A). The index adds nothing to this and must not copy text.
- **Semantic, across representations:** equality of programs without spans, plus declaration order. Spellings such as `or` and `||`, and redundant parentheses, are not preserved by conversion, only by staying in one representation.
- Neither is claimed for files that do not parse.

## 7. Cost and budgets

Nothing was measured when this was written. The estimate of 24 bytes per node and 3.6 times the source, from 0.65 spans per token in the probe's corpus, is arithmetic and is to be measured.

**Budgets, fixed before implementation and not changed after seeing results.** Base is the `main` the implementation starts from; release builds; one host; every run kept.

| # | Subject | Budget |
|---|---|---|
| B1 | `parse` without the index | allocations and bytes requested equal to base, on every input |
| B2 | `ashe check`, small, medium, large, large ×10 | latency ≤ +2 % of base's median; peak RSS ≤ +0.25 MiB |
| B3 | Building the index, against `parse` of the same file, same process | time ≤ 4 times; peak live heap ≤ 4 times; allocations ≤ `parse`'s + 200 |
| B4 | `ashe references` by symbol and by position, and `ashe context`, against base | latency and peak RSS ≤ +10 % |
| B5 | 1×, 10× and 100× of one generated file (about 20 kB, 200 kB, 2 MB) | each tenfold step: time ≤ 12 times, nodes and bytes requested ≤ 11 times |

Node counts, allocations and bytes requested are reported for every input.

**Method** (from [#133](https://github.com/roncuevas/ashe/issues/133) and AI-4B).

- Counts and bytes come from a counting allocator and do not depend on load; B1 and the allocation limits are judged on them alone.
- In-process times: one warm-up iteration, then the median of the same number of iterations for every size and variant, each in its own process.
- Process times and memory: paired, interleaved rounds in shuffled order with an A/A control; memory is the median over eight `LC_UUID` copies.
- **Valid and inconclusive.** A latency or RSS budget is judged only if the A/A difference, or its 95 % interval, is within the budget's margin. Otherwise it is **inconclusive**: not met, and not evidence of no regression. A wide A/A never widens the margin.
- At most two sessions per budget, the second only if the first was inconclusive. A budget over its limit in a valid session is reported as not met and is not rerun.

## 8. Delivery

One pull request, not merged without the user's approval:

1. The walker reports kinds; the parser side table; the index; comment ownership.
2. Handles local to a snapshot and file in `ashe-query`, and `ashe-query`'s three text searches replaced by the index's names. Current outputs are unchanged, except where a position was wrong: each such case is documented and tested as a correction.
3. Tests: over every repository file and a wider corpus (nested interpolation, modifiers, repeated names, Unicode, CRLF, comments inside constructs, `switch`, generics, synthetic nodes, parentheses, identical files, interleaved declarations); invariants in the parser fuzz target; measurements for B1 to B5.

## 9. When to move to a tree (C, then compare E)

Any one of these, shown by an approved consumer:

- queries or edits on files that do not parse (likely at AI-8 for editors);
- a formatter that reflows lines;
- comment or token ownership the rule of section 5 cannot express;
- many successive edits of one file where reparsing it is a measured cost (AI-7).

The index's kinds, ranges and identity carry over to a tree; consumers would not have to change what they name.

## 10. Limits of this study

- Nothing of B to E was built. Costs are from reading and arithmetic.
- The probe covers one small corpus on one host. It checks ranges, not names.
- The survey of other languages is section 3 of the AI-4 design (2026-12-28); only the sources on node identity and `rowan` were added. Mojo, Goose, Blood, Rattle, Zig, Go and Nim were not re-read here.
- The branch `docs/syntax-representation-architecture` (`b2e5d67`) is **superseded** (audit of 2026-12-30): [#93](https://github.com/roncuevas/ashe/pull/93) took in that commit and reconciled it with `main`. Its correspondence alternatives are in [`COMPILER_ARCHITECTURE.md`](COMPILER_ARCHITECTURE.md#correspondence-alternatives-and-span-migration), compatible with ADR-002; the lines of the branch that are not there verbatim are outdated statuses of pull requests. Nothing is left to recover, and it is not pending work. The branch was not merged or deleted.
- Observed while reading, not measured: `Parser::call` clones every argument subtree once, so deeply nested calls do repeated work.

### Probe

Run with the file list `git ls-files '*.ashe'`, from a throwaway crate depending on `ashe-lexer`, `ashe-parser` and `ashe-ast` by path. For each file that `parse` accepts it:

1. takes the `Token` pieces of `lex_lossless`, and collects their starts and ends;
2. collects the spans of `for_each_span` and drops the first (the file);
3. counts a span strictly inside a `StringLiteral` token as inside a string; otherwise one whose start is no token start or whose end is no token end as off boundaries; otherwise checks that `()[]{}` balance over its tokens;
4. sorts the distinct ranges and counts any that overlaps another without containing it.

## 11. Decisions

Approved by the user on 2026-12-30.

| # | Decision |
|---|---|
| C1 | An opt-in node index over the AST and lossless tokens. A concrete tree waits for a demonstrated need |
| C2 | The missing positions come from an optional parser side table; the AST of ordinary compilation does not grow |
| C3 | The comment rules of section 5, deterministic and conservative; an ambiguous edit that could lose a comment is refused |
| C4 | Moving `ashe-query` to the index is part of AI-4C |
| C5 | Closing AI-4 does not require trees for files that do not parse; revisited when an approved consumer needs them, likely AI-8 |
| C6 | `docs/syntax-representation-architecture` is superseded by #93 (section 10) |

**Risks.** The index may prove too weak for AI-6, and part of it would be rewritten; section 9 limits that. CORE-3 is changing the grammar in parallel, so the implementation starts from the `main` of its day. Deeply nested input still aborts the parser (#139): nothing here makes untrusted input safe.

## 12. Implementation

Built as sections 4 to 6 describe: `NodeIndex` and `parse_with_names` in `ashe-parser`, handles in `ashe-query` (`Snapshot::nodes`), and `ashe-query`'s three text searches replaced by the parser's names.

**Where it differs from the plan above.**

- `ashe-query` places names from a list the parser records, not from the whole node index. The first candidate built the index of each file that needed a name, which parsed that file a second time and failed B4. The loader now records the names during the parse it already does, only for queries that place names (`ModuleSource::names`). Bundled and generated modules are parsed for them on demand. `check`, `build`, `run` and `fmt` record nothing.
- [#204](https://github.com/roncuevas/ashe/pull/204) landed meanwhile and made the query tokenize a module only when it needs it. No query tokenizes now; its test checks the same property for the modules parsed on demand.
- A comment trails the statement, member or declaration that ends right before it (section 5, rule 1, as worded there).

**Behaviour.** 4,186 `symbols`, `references` and `context` requests over 99 packages gave byte-identical output on `main` (`d8343ba`) and on this change. No wrong position of the old searches was found. One suspected case, a generic struct that is bounded by and conforms to the same protocol, cannot be reached: the analyzer rejects generic structs.

**Recorded debt.** `Parser::call` copies every argument subtree ([#206](https://github.com/roncuevas/ashe/issues/206)). Deeply nested input still aborts the parser ([#139](https://github.com/roncuevas/ashe/issues/139)).

### Measurements

macOS ARM64, one host shared with other work. Raw results are in `benchmarks/ai-native/results/ai4c-*`; the probe and the session script in `benchmarks/ai-native/node-index/`.

| Budget | Result |
|---|---|
| B1 | **Met.** `parse` asks for the same allocations and bytes as base on all 97 inputs, in both probe runs |
| B3 | **Met.** On the three generated sizes: time 1.7 to 2.3 times `parse`, peak heap 1.8 to 2.0 times, 38 to 58 more allocations |
| B5 | Nodes and bytes **met** (9.1 to 9.9 times per step). Time: met in run 1 (10.5 and 11.8 times). Run 2 gave 9.9 and **22.7**, at load 40 with the host swapping, where `parse` without the index also scaled 17 times |
| B2, B4 | See below |

**Session 1** (first candidate, base `6a32e29`), valid: A/A within margin.

| B4 case | Latency | Peak RSS |
|---|---|---|
| `references`, one file with 4,000 users | +15 % to +23 % | +20.5 % |
| `references` by position, same file | +21 % | +20.9 % |
| `context`, same file | +13 % | +13.7 % |
| `references` by position, 80 modules | +12.5 % | +11.5 % |

**B4 was not met by that candidate.** The budget says a valid session over the limit is not rerun. The session that follows measures different code, against `main` at `d8343ba`; whether it may decide the budget is the reviewer's call.
