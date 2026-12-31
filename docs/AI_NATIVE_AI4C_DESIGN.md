# AI-4C design: syntax nodes, positions and correspondence

**Status:** closed. Direction approved by the user on 2026-12-30 with decisions C1-C6 (section 11); integrated through [#210](https://github.com/roncuevas/ashe/pull/210) (merge `3cbe7f9`, head `f172d89`) with the exceptions the user accepted (section 13). Studied at `bbd2eaa`. It does not select an agent grammar (AI-5), design edit operations (AI-6) or authorize either. It continues [`AI_NATIVE_AI4_DESIGN.md`](AI_NATIVE_AI4_DESIGN.md), whose sections 3 to 5 compare formatter approaches and defer the concrete tree until a consumer needs it.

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

Built as sections 4 to 6 describe: `NodeIndex` and `parse_with_names` in `ashe-parser`, handles in `ashe-query` (`Snapshot::nodes`), and `ashe-query`'s three text searches replaced by the positions the parser reports. No query tokenizes or searches source text for a name.

**Where it differs from the plan above.**

- `ashe-query` places names from a list the parser records during the loader's parse (`ModuleSource::names`), not from the node index. Modules that are not read from disk (bundled, generated) are parsed for their names on demand.
- [#204](https://github.com/roncuevas/ashe/pull/204) made the query tokenize a module only when it needs it. Nothing tokenizes now; its test checks the same property for the modules parsed on demand.
- The lexer keeps a string literal whole, comments of its interpolations included, so the parser also records where each interpolated expression is and `comments()` applies the same rules inside it.
- A comment trails the statement, member or declaration that ends right before it (section 5, rule 1, as worded there).

**Decisions of section 11.**

| # | State |
|---|---|
| C1 | Met: opt-in index over the AST and lossless tokens; no concrete tree |
| C2 | Met: optional side table; no field was added to the AST. `ModuleSource` gained one, filled only for queries |
| C3 | Ownership met and tested. **Refusing** an edit that would lose a comment is **deferred to AI-6**, accepted by the user: there are no edit operations yet. Such comments are reported as `Free` |
| C4 | Met as amended at closure: `ashe-query` consumes the parser's **positions table** and does not build the index to place names; the three text searches are removed. The **full index** is available through `Snapshot::nodes` and has **no consumer in the CLI**. AI-5 has to validate that it is useful |
| C5 | Met: a file that does not parse has no index; no recovery was added |
| C6 | Met: recorded in section 10; the branch was neither merged nor deleted |

**What builds what.** With a temporary trace in `NodeIndex::parse` and `parse_with_names`, `check`, `build`, `run`, `fmt`, `fmt --check` (a package and a single file) and `symbols` called neither. `references` and `context` recorded names and built no index. The only caller of `NodeIndex::parse` outside the parser is `Snapshot::nodes`; calling it in a test fired the trace.

**CORE-3.** `main` up to #211 (`d29a84a`) was merged. It changes no file of the lexer, AST, parser, module or loader crates, so the walker, the index and the positions are unaffected; the walker's matches are exhaustive, so a new kind of node would not compile without a kind. [#211](https://github.com/roncuevas/ashe/pull/211) does change `ashe-query`: a query by top-level symbol identifier no longer builds the global index. It merged without conflicts and places names from the same recorded list.

**Behaviour.** 4,269 `symbols`, `references` and `context` requests over 102 packages gave byte-identical output from the merged head and from `d29a84a`. No wrong position of the old searches was found. One suspected case, a generic struct bounded by and conforming to the same protocol, cannot be reached: the analyzer rejects generic structs.

**Recorded debt.** `Parser::call` copies every argument subtree ([#206](https://github.com/roncuevas/ashe/issues/206)). Deeply nested input still aborts the parser ([#139](https://github.com/roncuevas/ashe/issues/139)): nothing here makes untrusted input safe.

### Correction after B4 failed

| | First candidate | Second candidate (current code) |
|---|---|---|
| For each file where a query places a name | Lex, parse again, lossless lex, walk the AST, sort nodes: `O(n log n)` time and, at its peak, about twice the memory of a parse | Nothing extra: binary search in the recorded names, then a scan of the span |
| During the load | Nothing | One entry per name, then one sort by position per file |
| Retained | An index per placed file | 24 bytes per name of **every** project module, also the ones a query never touches |

The base lexed each module it needed. The second candidate neither lexes nor parses again. The price is the last row: the load keeps names it may not use, which #204's laziness avoided for tokens. How that weighs on a large package where a query touches few files was measured only at 80 modules.

### Measurements

macOS ARM64, one host shared with other work. Raw results are in `benchmarks/ai-native/results/ai4c-*`; the harness in `benchmarks/ai-native/node-index/`.

**Budgets (section 7, unchanged).**

| # | Budget | Result |
|---|---|---|
| B1 | `parse` without the index: allocations and bytes equal to base | **Met** on all 97 inputs, in every probe run |
| B2 | `check`: latency at most +2 %, peak RSS at most +0.25 MiB | Latency **met** at the four sizes. RSS **met** at three; **inconclusive** at large ×10 (session 2, below). Not re-measured after merging #211 |
| B3 | Index against `parse`: time and peak at most 4 times, at most 200 more allocations | **Met**: time 1.6 to 2.3, peak 1.8 to 2.0, 38 to 58 more allocations (generated sizes); allocations within 200 on every input |
| B4 | `references`, `context`: latency and RSS at most +10 % | **Not met by the first candidate** (session 1). **Met** by the second (session 2). **Not evaluated on the merged head** |
| B5 | Each tenfold step: time at most 12 times; nodes and bytes at most 11 | Nodes and bytes **met** (9.1 to 9.9). Time of the second step **not met in the quietest run**: 12.09 |

Exceptions the reviewer has to decide: the B5 time step, the inconclusive RSS case of B2, and the lack of a B2 and B4 measurement of the merged head. Both sessions that B2 and B4 allow are used.

B5 time, 20 kB to 200 kB and 200 kB to 2 MB, in four runs: 10.5 and 11.8 (load 13); 9.9 and 22.7 (load 40, host swapping, `parse` alone scaled 17 times); 10.7 and 13.1 (load 48); 10.4 and **12.09** (load 4.4 at the start, `parse` alone scaled 11.2 times). The budget declares no validity rule for in-process times. That load inflated the second and third run is a hypothesis.

**Session 1**, first candidate against `6a32e29`, valid (A/A within margin). This failure stands for that candidate.

| B4 case | Latency | Peak RSS |
|---|---|---|
| `references`, one file with 4,000 users | +15 % to +23 % | +20.5 % |
| `references` by position, same file | +21 % | +20.9 % |
| `context`, same file | +13 % | +13.7 % |
| `references` by position, 80 modules | +12.5 % | +11.5 % |

**Session 2**, second candidate against `f6fc387`, before #211. It started at a 1-minute load of 4.3 (5 and 15 minutes: 8.6 and 13.9) and ran at 4.0 to 5.9. Latency is the paired median delta over the base median; RSS is the paired peak delta of the latency harness.

| Case | Latency | Peak RSS |
|---|---|---|
| `check`, one file | +0.6 % | +0.08 MiB |
| `check`, fixture project | +0.5 % | +0.13 MiB |
| `check`, 80 modules | +0.4 % | +0.03 MiB |
| `check`, 800 modules | -0.1 % | +0.20 MiB, inconclusive: A/A was -0.51 MiB (the separate memory harness gave -0.06) |
| `references`, one file / project / 80 modules / 4,000 users | +0.2 %, +1.3 %, +1.2 %, -2.1 % | +2.3 %, +3.6 %, +3.8 %, +2.9 % |
| `references` by position, same four | -0.2 %, +0.4 %, +0.1 %, -2.9 % | +1.4 %, +2.6 %, +4.2 %, +2.5 % |
| `context`, same four | +1.4 %, +1.3 %, +0.9 %, -0.1 % | +3.7 %, +4.0 %, +3.6 %, +3.0 % |

The A/A controls of every judged case were within the margin of its budget. The 800-module run also repeats the fixture project, whose A/A there (+0.104 ms) slightly exceeded 2 %; B2 judges that project in the other run.

**Instructions retired and peak memory footprint** (`/usr/bin/time -l`, median of 7). Supplementary: they judge no budget. Each candidate against its own base (`6a32e29`, then `f6fc387`).

| Case | First: instructions | First: footprint | Second: instructions | Second: footprint |
|---|---|---|---|---|
| `check`, 80 modules | +6.5 % (noise, see below) | +2.3 % | +0.2 % | -1.0 % |
| `check`, 4,000 users | -0.1 % | -3.7 % | -0.1 % | -2.3 % |
| `references`, 80 modules | -11.9 % | -2.5 % | +0.7 % | +4.1 % |
| `references` by position, 80 modules | +14.2 % | +13.7 % | -0.9 % | +3.1 % |
| `context`, 80 modules | -2.7 % | -4.0 % | +0.6 % | +2.7 % |
| `references`, 4,000 users | +18.0 % | +26.3 % | -3.9 % | +3.1 % |
| `references` by position, 4,000 users | +18.3 % | +37.4 % | -4.1 % | -2.9 % |
| `context`, 4,000 users | +10.4 % | +9.9 % | -0.6 % | -0.2 % |

Nine more runs of `check` per binary span 184 to 210 million instructions with medians within 1 % of each other. On the merged head against `d29a84a`, instructions changed between -4.4 % and +0.8 % and the footprint between -7.6 % and +5.5 % (`ai4c-counters-merged-head.json`). That the merged head stays within B2 and B4 is an inference from this and from session 2, not a result.

**Sizes and allocations (current parser).** A node is **48 bytes** and a name 24 (the estimate of section 7 was 24 per node).

| Source | Nodes | `parse`: allocations, peak | Names only: extra allocations, peak | Index: allocations, peak | Node array, per source byte | Peak per source byte: `parse`, index |
|---|---|---|---|---|---|---|
| 20 kB | 3,249 | 5,182, 0.70 MB | +11, 1.07 times | 5,220, 1.33 MB | 7.8 B | 35, 66 |
| 200 kB | 31,553 | 50,093, 6.91 MB | +14, 1.06 times | 50,140, 12.58 MB | 7.6 B | 35, 63 |
| 2 MB | 307,285 | 487,473, 62.77 MB | +18, 1.10 times | 487,531, 123.59 MB | 7.4 B | 31, 62 |

A peak is the highest live heap above what was live before the run, with the source already read; memory retained after building was not measured separately. The node array is nodes times 48 bytes, without its spare capacity.

## 13. Closure

The user accepted, on merging [#210](https://github.com/roncuevas/ashe/pull/210):

| Exception | What stays on record |
|---|---|
| B5, time of the second tenfold step | 12.09 times against a budget of 12: **over the limit**, accepted |
| B2, peak RSS at 800 modules | **Inconclusive**, not met |
| B2 and B4 | **No time or RSS measurement of the merged code** |
| Size | 48 bytes per node, and the memory measured in section 12 |
| C3, refusing an edit | Deferred to AI-6 |

After the merge, the run of `main` at `3cbe7f9` passed: [CI](https://github.com/roncuevas/ashe/actions/runs/52981533264) (Ubuntu 24.04 and Fedora 44) and [fuzzing](https://github.com/roncuevas/ashe/actions/runs/52981533227) (four targets).

No budget was changed. The split between the parser's positions table and the full index is approved; the size of the index is not to be optimized before a consumer shows a need.

A defect in how the parser finds the end of an interpolation, present before AI-4C, is tracked in [#218](https://github.com/roncuevas/ashe/issues/218) and matters to any equivalence check of AI-5.
