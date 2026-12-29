# AI-4 design: lossless syntax, formatter and source maps

**Status:** proposal for review. **Nothing of AI-4 is implemented**, and nothing may be until this design is approved. It adds no dependency and changes no grammar. It follows [ADR-004](AI_NATIVE_ROADMAP.md) (re-evaluate a concrete tree at AI-4) and the AI-4 gate of the roadmap.

## 1. What AI-4 has to give

1. A formatter whose output means the same program and loses no comment.
2. A lossless view of a source file: every byte accounted for.
3. A mapping between source positions and syntax that later stages (structured edits, another representation) can rely on.

Not in AI-4: a second grammar, an agent representation (AI-5), structured edits (AI-6), incremental analysis (AI-7), LSP or MCP (AI-8).

## 2. The frontend today

| Fact | Consequence |
|---|---|
| `ashe-lexer` discards whitespace and `//` comments; tokens carry byte spans | Trivia can be recovered from the gaps between tokens, but nothing represents it |
| `ashe-parser` is one hand-written parser (recursive descent, Pratt) and returns at the first syntax error | No tree exists for a file that does not parse |
| The AST has no node for parentheses | Printing from the AST cannot keep grouping as written |
| `or`/`||`, `otherwise`/`??`, `concurrent`/`taskgroup` become the same nodes | Printing from the AST would rewrite confirmed, equivalent spellings |
| String and character literals are stored decoded | Escape spellings are lost |
| Declaration spans start at the keyword, after `public`, `package` and `@export` | A declaration's span is not all of its text |
| Interpolations are lexed again inside a string token, with shifted spans | Positions inside strings need their own rule |
| `>>` closing two generic lists is split by the parser | Only the parser knows what such a token means |

So a formatter that prints from today's AST would be wrong. It has to print from tokens, or from a tree that holds them.

## 3. What others do

"Read" says what was actually inspected on 2026-12-28; nothing was built or run.

| Language | Approach | Read | Standing |
|---|---|---|---|
| Rust, `rustfmt` | Prints from the compiler AST and recovers comments from the text between spans; reproduces what it cannot format | [`Contributing.md`](https://docs.rs/crate/rustfmt-nightly/1.0.2/source/Contributing.md), [`missed_spans.rs`](https://doc.rust-lang.org/nightly/nightly-rustc/src/rustfmt_nightly/missed_spans.rs.html) | Mature |
| Rust, `rust-analyzer` | A separate lossless tree (`rowan`); lossless even for invalid input; extra input becomes `ERROR` nodes; errors kept outside the tree; trees are not kept for all files | [`syntax.md` at `7840703`](https://github.com/rust-lang/rust-analyzer/blob/7840703b44/docs/book/src/contributing/syntax.md) | Mature |
| Swift, `swift-syntax` | Source-accurate tree with trivia; recovery adds missing nodes and keeps unexpected ones | [repository at `54fe234`](https://github.com/swiftlang/swift-syntax/tree/54fe234b79) README; recovery from source excerpts found by search | Mature |
| Zig | Compact token and node arrays; ordinary comments are not in the tree and the renderer recovers them from the source | [`Ast.zig` at `18ce961`](https://github.com/ziglang/zig/blob/18ce961fca/lib/std/zig/Ast.zig), [the layout change](https://github.com/ziglang/zig/pull/7920) | Mature; the mirror read may trail upstream |
| Go | AST with comments placed by position; `CommentMap` associates them afterwards; keeping them while editing the tree is a known open problem | [`commentmap.go` at `0b51a87`](https://github.com/golang/go/blob/0b51a875be/src/go/ast/commentmap.go), [issue 20744](https://go.dev/issue/20744) | Mature |
| Nim | `nimpretty` lays out tokens. `nph`, third party, prints from an AST and documents trouble placing comments | [`layouter.nim` at `83d1d23`](https://github.com/nim-lang/Nim/blob/83d1d23c73/compiler/layouter.nim), [`nph` FAQ](https://arnetheduck.github.io/nph/faq.html) | `nph` describes itself as an experiment |
| Ruby, Prism | Hand-written, error-tolerant: inserts missing tokens and nodes, skips what it cannot read; comments returned apart from the tree | [`design.md` at `5880c66`](https://github.com/ruby/prism/blob/5880c66e58/docs/design.md) | Mature parser; its document calls the recovery design still in flux |
| Mojo | `mblack`, a fork of Python's Black with its own `lib2to3`-style tree, apart from the compiler's parser | File listing of [`modular` at `30aec89`](https://github.com/modular/modular/tree/30aec89727/Mojo/tools/mblack) only | The design is inferred from the file names |
| Goose ([`aardappel/goose`](https://github.com/aardappel/goose/tree/55c1b442f6)) | `goose format` prints the file's own tokens and comments, keeps the author's line breaks, asks the parser what each token is, and checks that the result has the same tokens, comments and parse. The parser recovers per statement and declaration | `src/format.h`, `src/parser.h` | Young (created 2026-08); several unrelated projects are called Goose, and this one is assumed |
| Blood ([`anomalyco/blood`](https://github.com/anomalyco/blood/tree/81796dcecd)) | Lexer skips `//` comments as trivia and reads `///` as documentation. No official formatter: [issue 1166](https://github.com/anomalyco/blood/issues/1166) asks for one. Community ones exist | `compiler/syntax/parse/lex.blood`, the issue | Young; formatter is a proposal |
| Rattle ([`anthropics/rattle`](https://github.com/anthropics/rattle/tree/3237c1496b)) | Parser proved against an executable grammar that covers only valid input, so recovery may change freely; one packed array behind typed views; bodies parsed on demand; no recursion | [`rattle/compiler/syntax/README.md`](https://github.com/anthropics/rattle/blob/3237c1496b/rattle/compiler/syntax/README.md) | Young. No official formatter was found in the directories listed; third-party pages mention one |

What carries over:

- Printing from an AST and recovering comments works, but each construct must remember to do it (`rustfmt`, Go, `nph`).
- Printing the file's own tokens cannot drop a comment by construction, and is checkable (Goose, `nimpretty`).
- A lossless tree pays off where tools edit or analyze broken code (`rust-analyzer`, Swift), not for formatting valid files alone.
- A formatter with its own parser can drift from the language (the Mojo case is the risk, not an observed defect).

## 4. Options

| | A. AST plus comment table | B. Token stream with trivia, plus the parser's roles | C. Lossless tree from the existing parser | D. As C, on `rowan` |
|---|---|---|---|---|
| Comments and spaces | Reattached by position | Kept by construction | Kept by construction | Kept by construction |
| Lossless | No: groupings and spellings lost | Yes, as tokens | Yes, as a tree | Yes, as a tree |
| Node to position | AST spans only | AST spans only | Every node | Every node |
| Error recovery | None | Can format nothing that does not parse | Possible later | Possible later |
| Change to the parser | Parentheses and spellings added to the AST | Reports token roles | Emits events for every node | Emits events for every node |
| Memory | Smallest | Tokens and trivia | A node per construct and token | Shared nodes; second tree while walking |
| Dependency | None | None | None | `rowan` and its dependencies |

## 5. Recommendation

**B first, and C only when a consumer needs it.** One lexer and one parser throughout.

1. **Lossless tokens.** A second lexer entry point also returns comments and whitespace. `lex` and its result do not change. Property: tokens and trivia in order are the source, byte for byte.
2. **Source snapshot.** The text, its digest, its line index and its tokens, addressed by byte offsets. This is the source map of one representation. A correspondence between representations is by semantic identity, never by offsets (ADR-002), and is left to AI-5.
3. **Formatter.** As Goose's: keep the author's line breaks; normalize indentation, spaces between tokens, runs of blank lines, trailing space and the final newline; never reorder, never rewrite a spelling, never touch the inside of a literal. It asks the existing parser what a token is (generic `<` or comparison, unary or binary `-`).
4. **Self-check before writing.** Same tokens (bar an approved trailing comma), same comments in order, and an AST equal apart from spans. Otherwise the file is left untouched and the failure reported. The token comparison covers what the AST cannot see, such as parentheses.
5. **A file that does not parse is not formatted.**

**The concrete tree is a later gate.** It becomes necessary if the formatter must reflow lines, if AI-6 needs a node to own its trivia, or if AI-8 needs trees for broken files. If so, the parser emits start and finish events over the same tokens into a flat array; `rowan` is then compared with that array on real measurements. The parser is not duplicated, and no new recursion is added while #139 is open.

**Why not `rowan` now.** Nothing in step 1 to 5 needs a tree. `rowan` (main at `e3640be`) is a maintained generic library under a permissive license, with untyped nodes and several dependencies; adopting it now would choose a tree layout before knowing what reads it. This is a deferral, not a rejection.

**What B gives up.** No line reflow; no formatting of broken files; no node-level trivia ownership; editors get nothing new.

## 6. Modules

`ashe-lexer` gains trivia. `ashe-parser` can report token roles when asked, at no cost when not asked. A new crate `ashe-format` depends on the lexer, parser and AST only; `ashe-cli` adds the command; `scripts/check_architecture.py` enforces that no compiler crate depends on it. It does not need name resolution or types, so it works on one file.

## 7. Cost

Measured with `ashe-lexer` as it is (macOS ARM64, sizes from `size_of`):

| Input | Source | Tokens | Whitespace runs | Comments |
|---|---|---|---|---|
| The repository's 102 `.ashe` files that lex | 48,727 B | 11,440 | 4,979 | 10 |
| The 80-module benchmark fixture, 82 files | 68,424 B | 18,254 | 13,690 | 0 |

A `Token` is 24 bytes, a `Span` 16, an AST `Expression` 64 and a `Statement` 232. At 24 bytes per token and per trivia run, option B holds about 0.4 MB for the first input and 0.77 MB for the second, 8 to 11 times the source, and a formatter needs only one file at a time. This is arithmetic from the counts, not a measured peak; a packed `u32` form would be smaller. The cost of a concrete tree was **not** measured: that belongs to its gate.

The corpus has only 10 comments, far too few to test a formatter's central promise. Slice 4b needs comment fixtures written for it.

Budgets are fixed before implementation, in this document, with the method proposed in #133: several equivalent binaries, A/A controls, interleaved runs and a rule for inconclusive fixed in advance. Proposed: `check`, `build`, `run` and the queries show no added peak memory beyond the spread between copies of one build; formatting the 80-module fixture takes at most 1.5 times `ashe check` of it and no more peak memory than `check`.

## 8. Delivery and evidence

| Slice | Content | Evidence |
|---|---|---|
| 4a | Trivia, source snapshot | Round trip of every `.ashe` file in the repository; a fuzz target (any accepted input rebuilds byte for byte); Unicode, CRLF and tabs |
| 4b | `ashe-format` and the command | Hand-written expected outputs; idempotence; the self-check on every file in the repository; every comment present; examples still run with identical output; fuzzing |

Each is one reviewable pull request.

## 9. Decisions for review

| # | Question | Recommendation |
|---|---|---|
| F1 | Keep the author's line breaks, or choose them | Keep them in the first version |
| F2 | May the formatter change any token | Only add the trailing comma of a list whose closing bracket starts a line, and only where the grammar accepts it today |
| F3 | Indentation and width | Four spaces, as the examples; no line limit while breaks are the author's |
| F4 | Command | `ashe fmt <file-or-package>`, with `--check` to report without writing. A new public command: needs approval |
| F5 | Options | None. One style |
| F6 | Files that do not parse | Refused with the parser's diagnostic |
| F7 | A concrete tree | Deferred to the gate of section 5 |

Open: whether generated modules are ever formatted (recommended: no), and how the style follows CORE-3 grammar such as `extension` when it lands.
