# AI-4 design: lossless syntax, formatter and source maps

**Status:** approved by the user on 2026-12-28 with decisions F1-F7 (section 9). **AI-4A**, the lossless lexical layer, is closed (#165, section 11), with the accepted exceptions listed there. **AI-4B**, the formatter, is closed (#172, sections 12 and 13), with the exceptions of its closing decision. **AI-4C**, the node index of its [design](AI_NATIVE_AI4C_DESIGN.md), is closed (#210), with the accepted exceptions of its section 13. **AI-4 is closed.** The concrete tree stays deferred (F7, C1), and refusing edits that would lose a comment is left to AI-6. It adds no dependency and changes no grammar. It follows [ADR-004](AI_NATIVE_ROADMAP.md) (re-evaluate a concrete tree at AI-4) and the AI-4 gate of the roadmap.

## 1. What AI-4 has to give

The aim is to prepare Ashe to preserve, format and transform source without losing information, as ground for a later compact agent representation and structured edits. One semantic authority; the existing frontend is reused; the compiler does not depend on agent or AI tooling. The human `.ashe` text stays the authoritative source.

**Textual reversibility is not semantic equivalence.** Rebuilding a file byte for byte says nothing about what two different texts mean; an equivalent syntax tree says nothing about the bytes. Each is claimed and tested separately.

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
| Goose ([`aardappel/goose`](https://github.com/aardappel/goose/tree/55c1b442f6)) | `goose format` prints the file's own tokens and comments, keeps the author's line breaks, asks the parser what each token is, and checks that the result has the same tokens, comments and parse. The parser recovers per statement and declaration | `src/format.h`, `src/parser.h` | Young (created 2026-08); confirmed as the intended project |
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
3. **Formatter.** As Goose's: keep the author's line breaks; normalize indentation, spaces between tokens and trailing space, keeping every line break as written, blank lines and the final one included (decision of 2026-12-29); never reorder, never rewrite a spelling, never touch the inside of a literal. It asks the existing parser what a token is (generic `<` or comparison, unary or binary `-`).
4. **Self-check before writing.** Same tokens (bar an approved trailing comma), same comments in order, and an AST equal apart from spans. Otherwise the file is left untouched and the failure reported. The token comparison covers what the AST cannot see, such as parentheses.
5. **A file that does not parse is not formatted.**

**The concrete tree is a later gate.** It becomes necessary if the formatter must reflow lines, if AI-6 needs a node to own its trivia, or if AI-8 needs trees for broken files. If so, the parser emits start and finish events over the same tokens into a flat array; `rowan` is then compared with that array on real measurements. The parser is not duplicated, and no new recursion is added while #139 is open.

**Why not `rowan` now.** Nothing in step 1 to 5 needs a tree. `rowan` (main at `e3640be`) is a maintained generic library under a permissive license, with untyped nodes and several dependencies; adopting it now would choose a tree layout before knowing what reads it. This is a deferral, not a rejection.

**What B gives up.** No line reflow; no formatting of broken files; no node-level trivia ownership; editors get nothing new.

## 6. Modules

`ashe-lexer` gains trivia. `ashe-parser` can report token roles when asked, at no cost when not asked. A new crate `ashe-fmt` depends on the lexer, parser and AST only; `ashe-cli` adds the command; `scripts/check_architecture.py` enforces that no compiler crate depends on it. It does not need name resolution or types, so it works on one file.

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

AI-4 is three deliveries, each one reviewable pull request. **AI-4 is not complete with a lossless lexer or a formatter alone.**

| Delivery | Content | State | Evidence |
|---|---|---|---|
| **4A** | Lossless lexical layer: tokens, comments, whitespace, tabs, line breaks, delimiters, literals and escapes; the source rebuilt byte for byte; spans over the original buffer without copying its text; opt-in, so ordinary compilation does not pay | **Closed** (#165) | Exact round trip; Unicode, LF, CRLF, empty files and span limits; valid and invalid inputs; the existing lexer and parser unchanged; properties and fuzzing; determinism and scaling; memory and latency against `main`, ordinary and lossless measured apart |
| **4B** | Formatter `ashe-fmt` and `ashe fmt`: deterministic and idempotent; syntax validated before and after; structurally equal AST; comments and content kept; `--check` strictly read-only; safe writing that detects concurrent modification | **Closed** (#172) | Hand-written expected outputs; idempotence; the self-check on every file in the repository; examples still run with identical output; fuzzing |
| **4C** | Concrete tree and node correspondence: own tree or `rowan`; tokens, nodes, AST and positions; memory, speed, preservation, error recovery, AI-5 and AI-6 | [Node index implemented](AI_NATIVE_AI4C_DESIGN.md), awaiting review | A full tree is not assumed if something lighter meets the demonstrated needs |

No second lexer, parser or grammar, and no change of public semantics. Performance budgets of 4A are fixed before its implementation, with the method proposed in #133; all results are kept, and noise is not presented as absence of regressions.

## 9. Decisions

Approved by the user on 2026-12-28.

| # | Decision |
|---|---|
| F1 | Keep the author's line breaks in the first version |
| F2 | The only token change is adding a trailing comma where the existing grammar accepts it and syntactic equivalence is shown. Operators, parentheses, literals, identifiers, comments and modifiers are never changed |
| F3 | Four spaces of indentation; no width limit at first |
| F4 | `ashe fmt` and `ashe fmt --check` |
| F5 | One official style, no options at first |
| F6 | A syntactically invalid file is refused and left unmodified |
| F7 | The full concrete tree and the choice about `rowan` wait; the lossless layer they would need is built now |

Goose is [`aardappel/goose`](https://github.com/aardappel/goose), as confirmed by the user. Not decided: the agent syntax, a second frontend, persistent node identifiers. Open for 4B: whether generated modules are formatted (recommended: no), and how the style follows CORE-3 grammar such as `extension`.

## 10. AI-4A: performance budgets

Fixed before implementation and not changed after seeing results. Release builds, one host, `main` against the branch. "Ordinary" is what `check`, `build` and `run` execute; "lossless" is the new opt-in view.

**Method** (proposed in #133). Memory on macOS: the median over eight copies of each build that differ only in `LC_UUID`, interleaved (`uuid_memory.py`). Latency: paired, interleaved rounds with the order alternating, with an A/A control in the same session. A latency budget is judged only if the A/A 95 % interval is narrower than the budget; otherwise it is **inconclusive**, which is neither met nor evidence of no regression. A memory budget over the limit is reported as not met. Every run is kept.

| # | Mode | Workload | Budget |
|---|---|---|---|
| L1 | Ordinary | `check`: small, medium, large and large ×10 | latency: paired median ≤ +2 % of `main`'s median |
| L2 | Ordinary | `check`: the same | peak RSS ≤ +0.25 MiB over `main` |
| L3 | Ordinary | `lex` alone, a generated file of about 2 MB | time ≤ +3 % over `main`; peak RSS ≤ +0.25 MiB |
| L4 | Lossless | The same file, against `lex` of it in the same build | time ≤ 2 times; added peak RSS ≤ 48 bytes per piece plus 1 MiB |
| L5 | Lossless | Inputs of about 20 kB, 200 kB and 2 MB | time and pieces grow no more than 1.2 times the input |

Determinism and exact reconstruction are tests, not budgets.

## 11. AI-4A: results

macOS ARM64, 2026-12-28, shared host. Two sessions, all runs kept in `benchmarks/ai-native/results/ai4a-*`:

- **First:** `main` at `9b9d6d1` against `28b0e7e`, load averages 22-78.
- **Final** (files with `-final`): `main` at `f02fa0d` against `0a07a17`, the branch with that `main` merged, after `main` changed the LLVM backend. Load averages 19-137 in the first tanda; the repeat of L3-L5 (`final-run2`) was started once the load dropped, between 19 and 44.

The harness of those runs did not check the probes' output. It now keeps a sample only with the expected token or piece count, empty stderr and success; the counts recorded earlier match the expected ones, stderr was not kept. A further run with the checking harness (`final-validated`, load 6-13, narrow A/A on every size) is the one to read for L3-L5.

Those reports carry binary hashes but no source revisions, compiler or input hashes. `ai4a-l345-lexer-provenance-2026-12-29.json` has all of them: probes rebuilt from clean checkouts of `f02fa0d` and `058c93a` (same Rust sources as `0a07a17`), load 5, narrow A/A. It meets L3 (+0.00 to +0.21 %), L4 (1.37-1.39 times; +0.2, +2.1, +19.9 MiB) and L5 (time ×9.67 and ×10.92).

| # | Verdict | Result |
|---|---|---|
| L1 | **Inconclusive** on all four sizes, both sessions | The A/A intervals are wider than 2 % of the median. The A/B medians have both signs, which is no evidence either way |
| L2 | Met on small, medium and large in both sessions. **Large ×10: not resolved** | First session: +0.56 MiB twice (A/A +0.16, -0.06), over the 0.25 limit. Final: -0.34 MiB, with an A/A of **+0.60**, itself over the limit. The measure cannot tell 0.25 MiB apart at 113 MiB, so the later figure does not cancel the earlier ones |
| L3 | Met in both sessions | Validated run: time +0.03 to +0.22 % (limit 3 %), peak RSS +0.00 MiB. The final first tanda was too noisy at 2 MB (A/A ±19 %) |
| L4 | Met | Validated run: 1.37-1.39 times, +0.2, +2.1 and +19.9 MiB. All runs: time 1.37-1.41 times `lex` when the A/A was narrow (limit 2; 1.54-1.58 in the loaded tanda); added memory 0.5-0.8, 2.1 and 19.9 MiB against 1.42, 5.08 and 40.8 |
| L5 | Met in four of five tandas, **over the limit in the loaded one** | Time ×10.73 (validated), ×10.84, ×10.92 and ×11.15 for ten times the input (limit 12); ×16.54 at load up to 137. Pieces ×9.7 always |

**What the first L2 excess is not.** A temporary counting allocator built into `ashe check` of both revisions of the first session gave the same number of allocations (1,810,377) and the same peak of live heap bytes (64,962,816) on large ×10; the total of bytes requested differs by 3 in 206 million. The program does not ask for more memory. Attributing resident pages to binary layout and the allocator is a reading of the evidence, not a measured cause.

**`lex` against `main`.** `benchmarks/ai-native/lex_equivalence.py` builds the crate at two revisions and compares tokens and errors on 3,000,000 seeded inputs (seed `0x123456789ABCDEF1`). `f02fa0d` against `cfb9c34` gives identical results, 600,576 valid and 2,399,424 invalid (`ai4a-lex-equivalence-2026-12-29.json`). It covers the fragments it mixes, not every input.

**Accepted by the user on 2026-12-29** for merging 4A: L1 inconclusive, L2 on large ×10 not resolved, L5 over the limit in the tanda under extreme load, the cost of the lossless view, and spans over the original buffer. These are accepted exceptions, not budgets met and not evidence of no regression. The limits of the measurement are recorded in #133.

## 12. AI-4B: contract and performance budgets

Fixed before implementation and not changed after seeing results. Authorized on 2026-12-29: crate `ashe-fmt`, `ashe fmt` and `ashe fmt --check`, on the existing lossless lexer and parser only, with no new dependency, no style options and no width limit.

**Method.** As section 10: release builds, `main` against the branch; memory as the median over eight `LC_UUID` copies, interleaved; latency paired and interleaved with an A/A control. **Rules for inconclusive, both fixed now:** a latency budget is judged only if the A/A 95 % interval is narrower than the budget; a memory budget is judged only if the A/A difference is within it. An inconclusive budget is neither met nor evidence of no regression. Every run is kept.

| # | Subject | Workload | Budget |
|---|---|---|---|
| P1 | `check` is not slowed | small, medium, large, large ×10 | latency ≤ +2 % of `main`'s median; peak RSS ≤ +0.25 MiB |
| P2 | `ashe fmt --check` against `ashe check`, same binary | the 80-module fixture, formatted | time ≤ 1.5 times `check`; peak RSS ≤ `check`'s |
| P3 | Formatting one file of about 2 MB | against parsing it (`ashe_parser::parse`) | time ≤ 5 times; peak RSS ≤ 6 times |
| P4 | Scaling | about 20 kB, 200 kB and 2 MB; and nesting and line length grown apart | ten times the input takes at most 12 times the time |

Determinism, idempotence and equivalence are tests, not budgets.

## 13. AI-4B: what was built and measured

`ashe-fmt` (a function of the text), `ashe fmt [--check]` in the CLI, and two small frontend changes: `ashe_parser::parse_with_roles` reports generic angles, `switch` labels and the lists that accept a trailing comma, only when asked; `Program::for_each_span` visits every position. The latter also visits the span of an `async const` binding, which `shift_spans` had skipped. The style and file rules are in [CLI.md](CLI.md#ashe-fmt). Generated modules (`Generated/`) and package manifests are not formatted. CORE-3 grammar is not in `main`; a new list form gets no trailing comma until the parser reports it.

Results, `main` at `1450eb8` against `b05be43`, macOS ARM64, 2026-12-29, load averages 3-30, raw files `benchmarks/ai-native/results/ai4b-*`:

| # | Verdict | Result |
|---|---|---|
| P1 latency | **Inconclusive** on all four sizes | The A/A intervals are wider than 2 % of the median |
| P1 memory | Met | +0.02, -0.03, -0.02, -0.33 MiB; A/A on large and large ×10 +0.03 and -0.11 |
| P2 | Met | `fmt --check` takes 0.58 times `check` and 0.19 times its peak RSS |
| P3 | Met | 2 MB: 2.03 times parsing (limit 5), 3.04 times its peak RSS (limit 6) |
| P4 | **Not met** | By size: ×40 and ×87 time for ×10 input. By line length: ×9.74 and ×11.66, within the limit. Nesting ×10 at equal input size: ×7.1 |

**Why P4 fails.** Parsing is quadratic in structs times interpolations (#171, present in `main`), and formatting parses twice. Without `struct` declarations the same inputs grow ×11.11 from 200 kB to 2 MB; that series is a diagnosis added with the harness, not the budget, and it does not cover 20 kB to 200 kB.

**A limit of the style.** The output grows with the square of the nesting depth, because every level adds four spaces to every line inside. A 60 kB file nested 500 deep takes 88 times its parse time and 213 MiB. The 213 MiB was not the cost of one run; see below. These results are kept as measured before #171.


### After #171 and the sizing of the output

`main` at `878c50d` against `8da36b9`, the same corpus (same input hashes) and the same budgets, unchanged; raw files `ai4b-*-post171-*`.

| # | Verdict | Result |
|---|---|---|
| P1 latency | **Inconclusive** on all four sizes | A/A wider than 2 % |
| P1 memory | Met on small, medium, large; **large ×10 inconclusive** | -0.02, -0.02, -0.02, -1.14 MiB; A/A large +0.15, large ×10 **+1.38** |
| P2 | Met | 0.60 times `check`'s time, 0.19 times its peak RSS |
| P3 | Met | 2 MB: 3.67 times parsing, 3.10 times its peak RSS. The ratio is higher than before because parsing is 78 times faster; formatting went from 7,292 to 168 ms |
| P4 | **Not met** | 20 kB to 200 kB: ×9.92; 200 kB to 2 MB: **×12.24** (limit 12; ×87 before #171). Line length: ×9.77 and ×11.51. Nesting at equal size: ×6.86 |

Comparing the two sessions (not paired), formatting long lines and struct-free inputs takes about 4 to 7 % more. The cause was not isolated experimentally and is not attributed.

#### The 60 kB file nested 500 deep

Peak live heap by phase, from a temporary counting allocator around each step (before the change; output 10,080,014 bytes):

| Phase | Peak added | Kept | Time |
|---|---|---|---|
| Lexing alone | 1.1 MiB | 0.8 MiB | 0.3 ms |
| Parsing (tokens, AST, roles) | 5.2 MiB | 4.4 MiB | 1.0 ms |
| Lossless view | 1.7 MiB | 0.9 MiB | 0.4 ms |
| Writing the text | **25.7 MiB** | 16.5 MiB (10 used) | 3.9 ms |
| Check: lexing the output | 3.5 MiB | 0 | 46 ms |
| Check: parsing the output | 5.2 MiB | 0 | 32 ms |
| All of `format` | 31.1 MiB | 0 | 84 ms |

- **The 213 MiB** was the peak of a probe process that formats 20 times. One run peaked at 26.5 MiB and `ashe fmt` on the file at 27.5 MiB. The process grew about 10 MiB per repetition while live Rust bytes returned to zero.
- **Avoidable:** the output buffer grew by doubling. It is now sized by a first pass that only counts, and 20 repetitions peak at 30.5 MiB.
- **Avoidable:** `--check` kept the original and formatted text of every file that would change. It now keeps the path; on ten such files it peaks at 30.7 MiB against 116.7 MiB for `ashe fmt`.
- **Inherent:** the text itself grows with the square of the depth, and 92 % of the time is the check lexing and parsing it. The check stays.
- **Limit:** because the text is inherent to the style, `format` refuses over 64 MiB, before allocating it, with or without `--check`. It is a limit of the formatter only.

Nesting is also bounded by the parser and later stages on their own: `check` and `fmt` abort with a stack overflow at about 3,640 nested blocks, the same in `main`. That is not a recoverable diagnostic and is not addressed here: it is [#139](https://github.com/roncuevas/ashe/issues/139), which blocks exposing the parser to untrusted input without other protection.

The RSS of the other scaling inputs comes from processes with 20 repetitions and is not the cost of one run; P3 uses one.

### Definitive head (`3feaece`, `main` at `b3ca727`)

Same corpus and budgets; raw files `ai4b-*-final-*`. **P4 is not met by more than before:** 200 kB to 2 MB **×14.62** (×13.22 by minimum), line length 20k to 200k **×12.26**, struct-free 200 kB to 2 MB ×12.03 (limit 12). 20 kB to 200 kB ×10.34 and line 2k to 20k ×9.96 are within it. The load average rose from 6 to 29 during the run, and the 2 MB inputs vary widely (A/A -9 to +9 % on `size-2m`). The lexer, parser, AST and formatter sources are unchanged since the previous session apart from tests; that the load explains the difference is not demonstrated.

P1 latency is **inconclusive** on all sizes. P1 memory: +0.02, -0.02, -0.03, -0.70 MiB; large ×10 is **inconclusive** (A/A -0.60). P2 is met (0.57 times, 0.20 times the peak RSS) and P3 is met (3.71 times, 3.11 times the peak RSS).

### P2 to P4 remeasurement: protocol fixed before measuring

Fixed on 2026-12-30, before the runs it judges. The corpus, repeats, samples per input, metrics and budgets of section 12 are unchanged; the metric stays the ratio of median `format` times, not of minima.

- **Schedule.** Every round runs all inputs in a shuffled order. The 2 MB input keeps its eight samples, spread over the twenty rounds. A second `format` variant is added as the A/A control of the judged value.
- **Start.** AC power, low power mode off, 1-minute load under 4.
- **A session is valid** when power stays so; the load sampled before each round has a median of at most 5 and a maximum of at most 8 (eight cores); every A/A ratio of medians is within 5 %; and the interquartile range of each `format` series is at most 20 % of its median. No condition looks at a ratio between sizes.
- **Attempts.** At most two valid sessions and at most four attempts. All are kept. The two sessions use the same binaries.
- **Verdict.** P4 is met only if both valid sessions meet it: at most ×12.24 from 200 kB to 2 MB (the exception approved earlier, not a change of the budget) and at most ×12 elsewhere; P2 and P3 must also hold in both. Contradicting sessions count as not met. With fewer than two valid sessions the limitation is reported.

The probe binary of the sessions that gave ×12.24 and ×14.62 is byte for byte the same (`16c3f99015d3…`), so the code does not explain that difference. Both ran without recording the power state.


### No session under the protocol

The runner waited eight hours for AC power without low power mode and a 1-minute load under 4. Neither came, so no attempt ran: P4 has no valid verdict. A two-round smoke test of the harness, on battery and marked invalid by it (`ai4b-p234-fmt-smoke-2026-12-30.json`), gave ×12.41 by size and ×12.15 by line length. It is not a session.

### Per-phase diagnosis (exploratory)

Made after that, to look for superlinear work with measures that barely depend on the load. Procedure and limits: [`benchmarks/ai-native/fmt-phases/`](../benchmarks/ai-native/fmt-phases/README.md); raw data `ai4b-diag-phases-*`, two sessions on battery, low power mode on, 1-minute load about 8 to 13. **Times here are not results for any budget.** The figures are from the second session (the committed procedure), medians of five warm iterations.

Growth per phase for ten times the input, by size:

| Phase | Share of instructions, 2 MB | Instructions, 200 kB to 2 MB | Cycles | Instructions, 2 MB to 20 MB | Cycles |
|---|---|---|---|---|---|
| Lossless lexing | 10.7 % | ×10.22 | ×10.88 | ×9.96 | ×10.03 |
| First parse | 22.2 % | ×10.09 | ×11.10 | ×10.05 | ×10.19 |
| Sizing the output | 13.8 % | ×10.53 | ×11.37 | ×10.38 | ×11.37 |
| Writing the text | 6.6 % | ×9.75 | ×9.67 | ×9.77 | ×9.67 |
| Lexical check | 14.6 % | ×10.28 | ×11.15 | ×9.88 | ×9.78 |
| Second parse | 22.3 % | ×10.08 | ×10.57 | ×9.98 | ×10.36 |
| Comparing the ASTs | 2.0 % | ×9.82 | ×16.19 | ×12.33 | ×13.35 |
| Freeing the AST | 7.7 % | ×9.74 | ×10.30 | ×9.81 | ×10.40 |
| **All** | | **×10.16** | **×10.91** | **×9.99** | **×10.55** |

(The shares are from the first session.)

- **Scaling up to 20 MB.** Total instructions grow ×9.8 to ×10.5 per decade by size (20 kB to 20 MB) and by line length (2k to 2m items). Quadratic work would give about ×100.
- **One phase is not flat.** Comparing the ASTs reaches ×12.3 to ×14.9 in instructions in the last decade (first and second sessions, both series), where page faults first appear in that phase. The code visits each node a fixed number of times; why the counter grows more was not established.
- **Allocations.** Only the two parses allocate in proportion to the input, about 487,000 each at 2 MB; the other phases make two or none. Over all phases 116 to 137 bytes are requested per input byte in the size series and 294 to 413 on one long line.
- **Copies by reallocation** (first session): 14 to 34 bytes per input byte by size, up to 114 on the short line inputs, not growing with size.
- **Traversals**, read from the code, not counted: the text is lexed four times (twice the source, twice the output), laid out twice (sizing and writing) and parsed twice; both ASTs have their spans cleared, are compared once and are freed.
- **Sizes.** `Token` and `Piece` 24 bytes, the formatter's `Code` 32, `Expression` 64, `Statement` 232; the 2 MB input has 445,000 tokens and 869,000 pieces.

**Expected complexity:** O(n log n) in the input plus O(output). The logarithm comes from sorting and binary searches over roles and struct names. This is what the code reads as and what these inputs show; it is not a proof for every program.

**Cold against warm.** The P4 harness times the 2 MB input as one formatting in a new process (`repeats` 1) and the 200 kB input as the median of 20 in one process. In the first diagnostic session, warm against warm gave ×9.42 in time and cold 2 MB against warm 200 kB ×11.10. That may inflate the judged ratio; it was not tested under valid conditions, and the metric was not changed.

**Limits.** One host, macOS ARM64, not quiet. The corpus does not exercise every shape (no token pair that needs `would_merge` to allocate, for one). Cycles and times grow more than instructions in several phases; no cache or memory counters were read, so no cause is assigned. Between repeats, total time varied up to 49 % and instructions up to 5.5 %.

No algorithmic defect was identified, and no code was changed.

### Memory use

Three different measures, one formatting:

| Input | Peak live heap | Peak process RSS |
|---|---|---|
| 200 kB | 16 MiB | 20 MiB |
| 2 MB | 152 MiB | 207 MiB |
| 20 MB | 1,532 MiB | 1,692 MiB |
| 4 MB, one line of 2m items | 732 MiB | 1,038 MiB |

Peak live heap is the most bytes allocated and not yet freed, the source included; it is not the sum of all bytes requested, which is larger. RSS is what the process kept resident. **The 64 MiB limit bounds the output of one file, not memory:** the 20 MB input needs over 1.5 GiB and stays under it. Recorded as separate technical debt in [#194](https://github.com/roncuevas/ashe/issues/194).

### Closing decision

Accepted by the user on 2026-12-30, on the diagnosis above: P1 latency inconclusive; P1 memory on large ×10 inconclusive; **P4 not met in the measurements available and without a valid final verdict**. The exception is for this phase. The budgets are unchanged and P4 is not reclassified as met. P2 and P3 keep their reported results, with the same experimental limits. Warm-up equivalence and instruction and allocation counts as complementary evidence are recorded in [#133](https://github.com/roncuevas/ashe/issues/133).
