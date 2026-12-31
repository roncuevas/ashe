# AI-4C design: syntax nodes, positions and correspondence

**Status:** proposal, 2026-12-30, base `bbd2eaa`. Nothing here is implemented or approved. It does not select an agent grammar (AI-5), design edit operations (AI-6) or authorize either. It continues [`AI_NATIVE_AI4_DESIGN.md`](AI_NATIVE_AI4_DESIGN.md), whose sections 3 to 5 compare formatter approaches and defer the concrete tree until a consumer needs it.

**Recommendation in one line:** no concrete tree yet. Add an opt-in **node index** over the existing AST and lossless tokens, in `ashe-parser`, with the few positions the AST does not keep.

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

## 4. Recommendation: the node index

**Contents.** For one file that parses:

- `source`, its SHA-256 and the `Lossless` view (existing);
- the `Program` (existing);
- a list of nodes in preorder: `kind`, `range` (full extent, modifiers included), `name` range if any, `parent`.

**Where.** A module of `ashe-parser`, which already depends on the lexer and the AST: no new crate or dependency. It is built only when asked. `lex`, `parse` and their results do not change.

**One walker.** `for_each_span` is generalized to report the node's kind, and keeps serving its current users. A second hand-written walker would drift from it. No new recursion beyond that walker while [#139](https://github.com/roncuevas/ashe/issues/139), [#152](https://github.com/roncuevas/ashe/issues/152) and [#183](https://github.com/roncuevas/ashe/issues/183) are open.

**Positions the AST lacks** (names, the start of modifiers, the `case` colon) are reported by the parser in a side table when asked, the way it reports token roles. Adding fields to the AST instead is simpler to read but costs memory in every compilation.

**Identity.** `(file digest, preorder index)`. It is valid for that exact text only. Any change to the file invalidates it, and a consumer must refuse it. It is not a symbol identity and does not replace `SymbolId`. Comparable mechanisms: swift-syntax identifies a node by tree and index in preorder ([`SyntaxIdentifier.swift`](https://github.com/swiftlang/swift-syntax/blob/54fe234b79/Sources/SwiftSyntax/SyntaxIdentifier.swift)); Prism gives each node a `node_id` deterministic for the source ([`ast.h.erb`](https://github.com/ruby/prism/blob/5880c66e58/templates/include/prism/ast.h.erb)); rust-analyzer points at a node by its location in a transient tree ([`ptr.rs`](https://github.com/rust-lang/rust-analyzer/blob/fbe7817207/crates/syntax/src/ptr.rs)) and keeps separate, more stable ids for items because incremental reuse needs them ([`ast_id.rs`](https://github.com/rust-lang/rust-analyzer/blob/fbe7817207/crates/span/src/ast_id.rs)). Ashe has no incremental engine (AI-7).

**Correspondence between representations (AI-5).** If two files give equal programs once spans are cleared, their preorder lists pair node by node. This needs no identifier shared between frontends and never compares offsets (ADR-002). Because of G6 the check must also compare declaration order. It pairs equivalent files only; matching a node across a change of meaning is edit tracking, not proposed here.

**Edits (AI-6), as far as this layer goes.** Splice the new text into the node's range, parse again, and require that the nodes outside the edited one are unchanged apart from positions. That catches a replacement that changes precedence (`c + d` for `b` in `a * b`) or swallows a neighbor. The bytes outside the range are untouched by construction. Which operations exist, and their semantic checks, are AI-6.

## 5. Comments

Ownership is a pure function of the tokens and the index, so nothing is stored:

1. A comment after code on the same line belongs to the outermost statement, member or declaration that ends on that line.
2. Comment lines directly above one, with no blank line between, belong to it.
3. Any other comment belongs to the enclosing block or file and stays where it is.

The rule is a proposal (decision C3). Its hard cases, a comment inside a list or between operands, fall under rule 3 and must be in the tests: an edit that would drop such a comment is refused, not silently applied.

## 6. Reversibility

- **Textual, one representation:** the lossless pieces rebuild the file byte for byte (tested in 4A). The index adds nothing to this and must not copy text.
- **Semantic, across representations:** equality of programs without spans, plus declaration order. Spellings such as `or` and `||`, and redundant parentheses, are not preserved by conversion, only by staying in one representation.
- Neither is claimed for files that do not parse.

## 7. Cost

**Not measured:** no option was prototyped, so there are no memory or latency figures for B to E.

Arithmetic only: the probe's corpus has 0.65 spans per token. A node of kind, two `u32` ranges and a `u32` parent is about 24 bytes, so B would add about 175 kB for these 48 kB of source, about 3.6 times the source, beside the AST and the lossless pieces. The ratio may differ for other code. Formatter memory is already tracked in [#194](https://github.com/roncuevas/ashe/issues/194); the index must not be built by `ashe fmt`.

Budgets to fix before implementation, with the method and the inconclusive rule of section 10 of the AI-4 design, taking [#133](https://github.com/roncuevas/ashe/issues/133) into account:

- `check`, `build` and `run`: no added peak memory or time beyond A/A spread;
- building the index, against `parse` of the same file;
- ten times the input takes at most 12 times the time and nodes, with equal warm-up.

## 8. Delivery, if approved

One pull request:

1. The walker reports kinds; the parser side table; the index.
2. `ashe-query` takes name ranges from it and drops its three text searches, with its current outputs unchanged. This is the proof that the index serves a real consumer.
3. Tests: over every repository file, each range starts and ends on a token outside interpolations, each name range spells the name, children lie inside parents; fixtures for G2 to G7 and for comment ownership; fuzzing of the index.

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
- The unmerged branch `docs/syntax-representation-architecture` (`b2e5d67`) compares correspondence alternatives in more detail. It predates 4A and 4B and is not an approved document. This proposal agrees with its advice to start snapshot-local and defer persistent ids.
- Observed while reading, not measured: `Parser::call` clones every argument subtree once, so deeply nested calls do repeated work.

### Probe

Run with the file list `git ls-files '*.ashe'`, from a throwaway crate depending on `ashe-lexer`, `ashe-parser` and `ashe-ast` by path. For each file that `parse` accepts it:

1. takes the `Token` pieces of `lex_lossless`, and collects their starts and ends;
2. collects the spans of `for_each_span` and drops the first (the file);
3. counts a span strictly inside a `StringLiteral` token as inside a string; otherwise one whose start is no token start or whose end is no token end as off boundaries; otherwise checks that `()[]{}` balance over its tokens;
4. sorts the distinct ranges and counts any that overlaps another without containing it.

## 11. Decisions needed

| # | Question | Recommendation |
|---|---|---|
| C1 | Is AI-4C the node index (B), with the tree deferred behind section 9? | Yes |
| C2 | Positions the AST lacks: parser side table, or AST fields? | Side table |
| C3 | Comment ownership rule of section 5 | Approve as the first version |
| C4 | Does AI-4C include moving `ashe-query` to the index? | Yes; without a consumer the index is speculative |
| C5 | Does closing AI-4 require trees for files that do not parse? | No; decide at AI-8 |
| C6 | `docs/syntax-representation-architecture`: integrate, rewrite or leave? | Owner's call; this work does not depend on it |

**Risks.** The kind list can fall behind the AST: the walker must match exhaustively so a new node does not compile without a kind. The index may prove too weak for AI-6, and part of it would be rewritten; section 9 limits that. CORE-3 is changing the grammar in parallel, so the implementation must start from the `main` of its day.
