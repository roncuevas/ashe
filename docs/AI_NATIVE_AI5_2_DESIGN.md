# AI-5.2 design: experimental representations, conversion and equivalence

**Status:** general direction approved by the user on 2026-12-31, with the decisions of section 10. AI-5.2a (section 12) and AI-5.2b ([protocol](AI_NATIVE_AI5_2B_PROTOCOL.md)) are implemented and closed; 5.2c is [proposed](AI_NATIVE_AI5_2C_DESIGN.md) and not authorized. No representation is selected and no agent was run. It details phase 5.2 of [`AI_NATIVE_AI5_DESIGN.md`](AI_NATIVE_AI5_DESIGN.md), whose decisions stand. Scripts, raw output and examples are in [`research/AI5_2_EVIDENCE.md`](research/AI5_2_EVIDENCE.md).

Claims are marked **[M]** measured, **[I]** inferred, **[H]** hypothesis not tested.

## 1. What AI-5.2 has to answer

1. Can each candidate carry any Ashe program there and back with the same meaning?
2. What does it cost in tokens, and in code that follows every language change?
3. Which candidates are worth a decoder (5.3) and a place in the trials with agents (5.4)?

It does not answer whether agents work better with any of them. Only 5.4 can.

## 2. Three different things

| Kind | Carries a whole program | Written by the agent | Satisfies ADR-005 |
|---|---|---|---|
| Complete representation: G1, G1.1 | Yes, both directions | Yes | Yes |
| Edit protocol: C4 | No: it changes a program that exists | Yes, operations | No |
| Partial view: C3, C6 | No | No, read only | No |
| Addressing: C2 | Yes, as Ashe tokens plus handles | Handles only | Weakly: same grammar |

A view or a protocol is never counted as the representation, however useful.

## 3. G1.1: what can be removed

### 3.1 Upper bounds [M]

Each row removes one source of redundancy from 94 `.ashe` files of the repository (9 more are rejected by the parser) and counts again. **These are ceilings**: what is removed must normally be replaced by something, and rows overlap. Base: the same files with only the spaces that keep tokens apart, which already saves 17.4 %, 17.2 % and 14.3 % against current source.

| Removed from the base | `cl100k` | `o200k` | Qwen |
|---|---|---|---|
| All `{` `}` | 2.7 % | 2.7 % | 2.2 % |
| All parentheses | 10.8 % | 14.6 % | 8.5 % |
| Commas; colons | 0.2; 1.1 % | 0.2; 0.5 % | 0.2; 0.9 % |
| `fn`, `enum`, `struct`, `case`, `const`, `var`… | 4.2 % | 4.1 % | 3.3 % |
| `Enum.` before a case | 0.2 % | 0.2 % | 0.2 % |
| Argument and parameter labels | 9.0 % | 12.2 % | 7.2 % |
| Later mentions of a type in signatures | 0.3 % | 0.3 % | 0.4 % |
| Later mentions of any name, as `x` | 15.6 % | 18.5 % | 17.3 % |
| **All structure** (braces, parentheses, commas, colons, keywords, qualifiers) | **20.7 %** | **23.5 %** | **16.4 %** |
| All structure and repeated names | 30.7 % | 33.2 % | 29.3 % |

One mechanism can be measured as it would really be written: **a name table per file**, header included, saves **7.0 %, 6.1 % and 9.9 %**. String and number literals are 24 to 34 % of the base and cannot be shortened.

### 3.2 The same program in several designs [M]

`errors_throws_do_catch.ashe`, written by hand. One program: an illustration, not a result.

| Form | Idea | Bytes | `cl100k`, `o200k`, Qwen |
|---|---|---|---|
| Current source | | 423 | 111 |
| Base | Spaces only | 293 | 83 |
| G1 | The original, unchanged | 224 | 76 |
| G1.1-A | Ashe expressions; drop `case` and empty `()` | 281 | 81 |
| G1.1-C | Arguments by juxtaposition with `;`, no commas | 281 | 80 |
| G1.1-B | Prefix notation with explicit arity, no parentheses | 342 | **116** |

### 3.3 What this says

- **Explicit arity costs more than the parentheses it replaces** [M, one program]: the prefix form is longer than current source. It is not pursued on size. A uniform prefix form could still be argued on generation errors [H]; nothing supports that yet.
- **Juxtaposition saves almost nothing** (80 against 83) and opens ambiguities: is `parse -3` a call or a subtraction?
- **Keeping Ashe expressions caps a structural grammar at a few percent over layout** [I]: the large rows are parentheses and labels, which live in expressions and signatures.
- **Omitting what the compiler could recover is not available.** Dropping labels or qualifiers needs the callee's declaration or the expected type, so the decoder would have to resolve names and types: a second resolver, which ADR-002 forbids. It would also stop a unit from decoding on its own. Labels stay.
- **A name table is the only mechanism measured with a real gain over layout that stays self-contained** (6 to 10 %). It replaces names with indexes, which may hurt comprehension and generation [H]. It can be added to any form and measured as its own arm.
- **The budget for teaching a new form is small.** The base averages about 130 `o200k` tokens per file here, so a 20 % gain is under 30 tokens per file, and a grammar description of 1,000 tokens needs dozens of files per task to pay for itself [I]. These are small test programs; larger files repeat more and would shift this.

**Conclusion.** No structural design found so far is much smaller than layout plus the word changes of G1. G1.1 does not yet have a design that justifies a decoder. This is a result about **size**; a form could still earn its place by reducing errors or making edits precise, and the research continues on those terms. G1.1 is not discarded: the juxtaposition and the arity variants, the ceilings and the alternatives above stay on record.

**The name table** stays as an experimental mechanism of its own, to be combined with G1, G1-complete or a later form. Its evaluation counts the alias declarations and fixes their scope and deterministic resolution (by position in the text, never by name or type resolution in the decoder), and measures the burden on the agent, which tokens do not show.

### 3.4 What a next G1.1 design must show

| Requirement | Why |
|---|---|
| A top-level declaration decodes on its own; aliases are declared inside it | Writing needs no earlier response; replacing one does not renumber others |
| One boundary rule for all blocks and statements, independent of layout | A regular form is the plausible route to fewer errors [H] |
| Every Ashe token sequence is representable, including `or`/`\|\|`, `concurrent`/`taskgroup`, `default`/`case _` | Equivalence by tokens (6) |
| Beats the base by more than G1 does, or states a measurable non-size hypothesis | Otherwise a decoder is not paid for |

## 4. The other candidates

**G1.** Stays verbatim as the experimental baseline. It has rules for one program only, and five ambiguities (AI-5, 6.2). Carrying a whole program needs rules for every construct and repairs for those ambiguities, which changes it. The completed grammar is therefore named **G1-complete**, its deviations from G1 are listed, and the two are reported apart. It is approved as an experimental direction (D11) and not yet authorized for implementation. It must resolve the ambiguities, cover everything Ashe implements today, keep names and meaning, carry whole programs both ways, and have explicit deterministic rules. G1 itself stays as documented.

**C2 with C4: handles and operations.** No new program grammar.

- A handle names a statement, member or declaration of one file (the units `NodeIndex` already gives comments to) and is valid for one file digest. A stale digest rejects the whole request. No persistent identifiers.
- Handles are sent on request and only for the units asked: on every node they cost 2.4 to 9.3 % [M, AI-5].
- Operations to prototype: `replace`, `insert before`, `insert after`, `delete`. Renaming needs references and belongs to AI-6.
- They apply to the **original text**, so everything outside the operation stays byte-identical and no printer is needed.
- An operation that would lose a `Free` comment is refused, as AI-4C already rules. The result must parse and pass `check`, or nothing is written. Writing to disk is AI-6; the prototype prints the new file.

**C3: declarations and relations.** Read-only records from facts `ashe-query` already has: handle, kind, signature, conformances, what it calls and references, what it throws. Bodies on request, as source. Versioned schema; no new analysis. A missing fact is left out, not guessed.

**C5 and others.** Tree notations measured −3 % (S-expressions) to +142 % (JSON) [M, AI-5]; they stay unbuilt unless a structured writing form shows fewer errors.

## 5. Conversion: through Ashe tokens

```text
agent text --decoder--> Ashe token text --existing parser--> ashe_ast::Program
Ashe source --lexer + NodeIndex--> printer --> agent text
```

The decoder does **not** build an AST. It writes Ashe tokens and the existing parser reads them.

| | Through tokens (proposed) | Own AST-building parser |
|---|---|---|
| Frontends to keep in step | One, plus a token mapping | Two |
| Equivalence | Compare token sequences | Compare trees |
| Spellings, parentheses, declaration order | Kept | Lost in the AST unless recorded |
| Diagnostics | Map token positions back | Direct |
| Limit | Only forms that map onto Ashe tokens in order | Any form |

The limit is acceptable for G1, C2 and every G1.1 sketch above. A form that reorders or merges constructs would need the second route, and should have to show why; the bridge does not close that question. ADR-002 allows a second lexer and parser; reusing the parser is narrower and was approved (D9).

- **Positions.** The decoder records, for each token it writes, the range of the agent text it came from. A diagnostic is moved through that map.
- **The printer works from tokens and `NodeIndex`, never from the AST**, which has no parentheses, no comments, no spellings and one list per declaration kind.
- **Strings are one token** and are copied byte for byte, interpolated code included.

### 5.1 Human source from the agent form

Ashe has no layout printer: `ashe fmt` keeps the author's line breaks. The proposal is small because the lexer emits no line-break token:

1. take the decoded token text;
2. insert a break where `NodeIndex` starts a statement, member or declaration, and inside block braces;
3. run the existing formatter, which indents, spaces and checks its own output.

A throwaway probe over the 94 files [M]: **62 came out identical** to `ashe fmt` of the original, and **90 % of the lines** (1,467 of 1,624) were recovered, comments excluded. The differences inspected are blocks the author kept on one line (`enum Failure { case failed }`).

So a line-breaking **policy** is needed and the author's choices cannot be recovered from tokens. To settle in 5.2a:

| Point | Proposed |
|---|---|
| Short blocks | Always broken: deterministic, no width measure |
| Blank lines | One between top-level declarations; others are lost |
| Comments | Kept with their line break, placed by their owner from `NodeIndex::comments` |
| Long lines | Left alone |

The probe did not handle comments, blank lines or `else` placement beyond what `fmt` accepts. Editing through C4 avoids all of this for untouched code.

## 6. Equivalence

Three properties, never used for one another:

| Property | Means | Claimed when |
|---|---|---|
| Token equivalence | The same token kinds and texts, in order | Every conversion |
| Semantic equivalence | The same program for the compiler | Follows from token equivalence; the AST confirms it |
| Textual reversibility | The same bytes | Only within one form's canonical output. **Never** for a conversion that changes layout |

A conversion is checked every time and writes nothing if the check fails.

1. **Tokens**, their values included. This keeps identifiers, declaration order, spellings and parentheses. A form that normalizes something lists it; by default only a trailing comma added by `fmt`.
2. **Comments.** The same contents, in the same order, each with a corresponding owner node.
3. **Nodes.** The k-th node of one `NodeIndex` pairs with the k-th of the other, with the same kind. Top-level declarations are in the same order.
4. **AST**, equal ignoring spans, as a second oracle. It adds no semantic rule.

Round trips required of each complete representation:

| Trip | Must give |
|---|---|
| human → agent → human | The same tokens and comments; layout by the policy of 5.1 |
| agent → human → agent | **Byte-identical** agent text: the printer is canonical |
| Twice the same direction | The same bytes |

Positions differ between forms, so diagnostics are compared by node, not by offset.

- **#218.** A comment inside an interpolation is mis-scanned by the lexer, so token equality could accept it. Conversion **refuses** any file with a comment inside an interpolation until #218 is fixed.
- **#139.** Deep nesting aborts the parser. A decoder bounds nesting before parsing. This does not make agent input trusted: #139 still blocks untrusted input.

## 7. Where the code lives

A Cargo package outside the workspace, `benchmarks/ai-native/representations/`, like `benchmarks/query-infra`, with path dependencies on `ashe-lexer`, `ashe-parser` and `ashe-fmt`. `ashe` never links it, so `check`, `build` and `run` cannot gain a cost, and no command, syntax or format of the product changes. Moving anything into `crates/` is a later decision with the selection (D7).

## 8. Slices

Each is its own pull request, needs authorization, and can stop the line.

| Slice | Content | Accepted when |
|---|---|---|
| 5.2a | Token bridge, equivalence check, human layout printer | Every corpus file with no comment inside an interpolation round-trips; mutated outputs are rejected by the check; `fmt` accepts every printed file |
| 5.2b | C2 handles and C4 operations | Operations on corpus files leave all other bytes identical; stale digest, lost comment and unparsable result are refused |
| 5.2c | G1-complete printer and decoder (if D11) | Every construct of AI-5 6.7 round-trips; agent → human → agent is byte-identical; deviations from G1 listed |
| 5.2d | C3 records | Every record traces to a query fact; schema tests |
| 5.2e | One G1.1 design, only if it meets 3.4 | As 5.2c |

The order is by dependency and risk, not by interest: G1.1 research goes on beside all of them, on paper and with the scripts, at no cost to the compiler. Fuzzing of decoders is part of 5.3, before any of them reads agent output.

**Upkeep** is counted, not assumed: for each slice, the lines that change when a construct is added, with an exhaustive match over `NodeKind` and `TokenKind` so that a new construct fails the build until it has a rule.

## 9. Limits of this research

- No agent was run. Size is all that was measured, and with proxy tokenizers.
- The corpus is mostly small test programs. It does not show what large files or projects repeat.
- The sketches were written by hand and no parser reads them.
- The printer probe is a script, not the printer.

## 10. Decisions

Taken by the user on 2026-12-31.

| # | Decision | Outcome |
|---|---|---|
| D9 | Decode to Ashe tokens and reuse the parser; no second AST or semantic analysis | **Approved.** Another architecture may be evaluated if a later form shows the bridge is not enough |
| D10 | Equivalence | **Approved** as section 6 states it |
| D11 | G1-complete beside an unchanged G1 | **Approved** as an experimental direction. Implementation is a later phase |
| D12 | AI-5.2a alone | **Authorized**, after AI-5.1 closes and this design is merged, as one complete pull request that is not merged without authorization |

D5 (pilot size and criteria) and D6 (paid calls, not authorized) stay pending.

## 11. AI-5.2a: scope, budgets and method

Fixed before implementation. **In:** the token bridge, the equivalence check, the human layout printer, and tests of conversion and correspondence. **Out:** any G1, G1-complete or G1.1 decoder, any new production grammar, the edit operations (C4, 5.2b and AI-6), MCP and LSP. No change to the grammar, to semantics or to the policy of `ashe fmt`; no new external dependency.

In this slice the input of the bridge is Ashe tokens in any layout, which is the form the later decoders will write. The printer's output must be valid, readable Ashe; recovering the author's layout is not required, and the 62 files and 90 % of the probe are a reference, not a criterion.

| | Criterion | Over |
|---|---|---|
| Q1 | Every accepted input passes the four checks of section 6 | Every `.ashe` file of the repository the parser accepts, in current and in minimal layout |
| Q2 | Comments, documentation, multi-line strings, interpolations and Unicode are kept | Written cases for each |
| Q3 | Two runs give the same bytes; printing printed text changes nothing; the output is a fixed point of `ashe fmt` | The same files |
| Q4 | Each wrong conversion is rejected and names what differs: a token dropped, added or changed; a name changed; declarations reordered; a spelling swapped; a comment lost, changed or moved | One mutation of each kind |
| Q5 | Every `NodeKind` and every `TokenKind` the language produces occurs in the tested inputs; a new one fails the tests until it has a rule | A coverage test |
| P1 | Wall time of print and check, median over `ashe fmt` on the same input: at most 4 | Generated input at 1x and 16x |
| P2 | Peak memory, over `ashe fmt` on the same input: at most 4 | The same |
| P3 | 16x against 1x: at most 20 | The same |
| P4 | No cost to `check`, `build` or `run`: no file under `crates/`, the workspace manifest or its lock changes | The diff. If one must change, stop and report it |

One campaign: 30 interleaved rounds, release builds, exact outputs verified before timing, p50, p95 and 95 % bootstrap intervals. A budget is met only when the interval is within it; a crossing interval is reported as inconclusive. No campaign is repeated for a better number.

## 12. Results of AI-5.2a

Implemented in [`benchmarks/ai-native/representations/`](../benchmarks/ai-native/representations/README.md). macOS ARM64, release builds, 30 interleaved rounds. Review found that `compact` read `1 .0` as the float `1.0`, which the check refused; spacing is now decided from the tokens alone. That changed the cost of `print`, so it was measured again: [`ai5-2a-printer-spacing-20261231.json`](../benchmarks/ai-native/results/ai5-2a-printer-spacing-20261231.json), with the [earlier campaign](../benchmarks/ai-native/results/ai5-2a-printer-20261231.json) kept.

| | Result | Evidence |
|---|---|---|
| Q1 every accepted input passes the checks | Met | `tests/corpus.rs`, current and compact layout |
| Q2 comments, multi-line strings, interpolations, Unicode | Met | `tests/conversion.rs` |
| Q3 deterministic, idempotent, fixed point of `fmt` | Met | `tests/corpus.rs` |
| Q4 wrong conversions rejected and named | Met | One mutation of each kind |
| Q5 every node and token kind converted | Met | 42 node kinds; every token kind but `Eof` |
| P1 time over `ashe fmt`, at most 4 | Met | 2.73 (16x), 95 % interval 2.66 to 2.81 (earlier code: 2.34) |
| P2 peak memory over `ashe fmt`, at most 4 | Met | 2.07 (16x) (earlier code: 2.10) |
| P3 16x against 1x, at most 20 | Met | 7.5, 7.2 to 7.8 (earlier code: 4.0) |
| P4 no cost to the compiler | Met | No file under `crates/`, the workspace manifest or its lock changes |

- The generated input at 1x has 799 lines and at 16x 12,799. Times are of whole processes, so start-up weighs on the small one.
- The host was noisy in the earlier campaign (p95 up to 2.4 times p50) and quieter in the second (up to 1.5), so their P3 values are not a comparison of the two codes. The verdicts are far from their limits.
- The agreement measured is of tokens, comments, nodes and trees. Nothing here says anything about agents.
