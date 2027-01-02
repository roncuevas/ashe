# AI-5.2c design: the complete agent representation

**Status:** slice 5.2c-1, the codec contract and G1-complete, is closed with the exceptions of section 10; slice 5.2c-2, the terminators and closing names of G1.1-E, is implemented and in review (section 11); aliases are not implemented. No grammar is selected and no agent was run. It details slice 5.2c of [`AI_NATIVE_AI5_2_DESIGN.md`](AI_NATIVE_AI5_2_DESIGN.md), whose decisions D9 to D11 stand. Evaluation is local, deterministic and costs nothing.

Claims are marked **[M]** measured, **[I]** inferred, **[H]** hypothesis not tested. Sections 2 to 7 are the design as proposed; the figures in them predate any decoder. Sections 10 and 11 say what the decoders showed.

## 1. Scope

A complete representation carries any Ashe program both ways and can be written by an agent (ADR-005). Handles and operations (5.2a, 5.2b) do not: they change a program that exists.

Out of this slice, each a later line of its own: updating handles after an edit, semantic rename, checked expectations, compiler views (ownership, relations).

## 2. What the measurements already say

96 ASCII `.ashe` files for the last two rows, 94 or 95 for the others; tokens counted with `cl100k`, `o200k` and Qwen. Full-file protocol.

| Form | Corpus, against human | Instructions (`o200k` tokens) |
|---|---|---|
| Minimal layout, no new grammar | −17.9 % | 27 (human: 13) |
| G1 | −18.6 % | 86 |
| G1-complete | −18.5 % | 162 |
| G1.1-A | −18.1 % | 45 |
| G1-complete with aliases, tokenizer-chosen (upper bound) | −23.3 % | 223 |
| G1-complete with aliases, fixed rule | −20.3 % | 223 |
| Explicit statement ends, added to G1-complete | +1.7 % (+1.4 to +1.7 % across tokenizers) over G1-complete | not written |
| Named declaration closers, added to G1-complete | +2.0 % (+1.6 to +2.0 %) over G1-complete | not written |

**[M]** Almost all the saving is layout, which 5.2a already gives without a grammar. The word substitutions add under one point. With target-only reading, the instructions of G1-complete make `modify` 44 % dearer than human source. The alias gain is 5.4 points at best on the corpus and about none on the generated projects, where the fixed rule does worse than minimal layout.

The two alias rows were corrected on 2027-01-01: the first figures, −23.4 % and −20.4 %, came from a script that dropped imports from the aliased forms and counted that as saving.

**[I]** Size does not justify a decoder. A form has to earn it by preventing errors or by making writing more reliable, and that has to be stated as something a local test can refute.

## 3. The candidates

### 3.1 G1, unchanged

The experimental baseline, as in [`AI_NATIVE_AI5_DESIGN.md`](AI_NATIVE_AI5_DESIGN.md) 6.2. It has rules for one program, five ambiguities and no decoder. It is not repaired: its repairs are G1-complete.

### 3.2 G1-complete

G1 with the fewest repairs that make it total. Every Ashe token not listed is written as Ashe writes it.

| Ashe | G1 | Ashe | G1 |
|---|---|---|---|
| `enum` | `E` | `throw` | `^` |
| `case` inside an enum body | omitted | `return` | `<` |
| `fn` | `f` | `do` | `d` |
| `throws` | `!` | `const` | `c` |
| `->` | `>` | `try` | `$` |
| `if` | `?` | `catch` | `k` |

The decoder keeps a stack of open braces and their kind, whether it is in a signature, the depth of generic angles there, and the previous token. It parses no expression and builds no tree.

A **statement position** is inside a body and after `{`, the `}` of a block, `;`, the `:` of a switch label, or a token that ends an operand.

A modifier (`async`, a visibility, `unsafe`, `@export(…)`) keeps the position it has for the word after it: `async c x` is `async const x`, and `public f` is `public fn`.

| # | Ambiguity | Rule | Added to the text |
|---|---|---|---|
| 1 | `<`: return or less-than | Return only after `{`, a block `}`, `;` or a label `:` | `;` when the statement before ends in an operand |
| 2 | `^`: throw or exclusive or | The same | The same |
| 3 | `?`: if, optional mark or `??` | The same; `?` in a type stays a type mark | The same |
| 4 | `E f c d k` are identifiers | `E`, `f` only where a declaration starts; `k` only after the block of a `d`; `c`, `d` at a statement position; `?c` is `if const` when a name follows | `` `c ``, `` `d `` for a variable of that name starting a statement |
| 5 | `>`, `>>`, `>=` in signatures | A `>` at generic depth 0 is the arrow; the decoder splits by depth | Nothing |

A `return` without a value takes `;` unless its block or case ends there.

**Deviations from G1, complete:** the separator `;` and the escape `` ` ``, both rejected by the Ashe lexer today. **[M]** 13 separators for 96 `if`, `throw` and `return`, and 2 escapes, in the corpus.

**Coverage.** Imports, visibility, typealias, struct, protocol, generics, ownership forms, `foreign`, `@export`, `unsafe`, tuple and discard patterns, groups and tasks (both spellings), `switch` with `case`, literals, strings, operators and comments are written as Ashe writes them. Closures, actors, channels and `else if` are not in Ashe.

### 3.3 G1.1

G1.1 asks what can be removed. A design must meet the four requirements of [`AI_NATIVE_AI5_2_DESIGN.md`](AI_NATIVE_AI5_2_DESIGN.md) 3.4.

| Variant | Result | State |
|---|---|---|
| A: Ashe expressions, drop enum `case` and empty `()` | −0.2 % on G1 **[M]** | On record; no decoder justified |
| B: prefix notation with explicit arity | Longer than current source: 116 against 111 tokens on one program **[M]** | Not pursued on size |
| C: arguments by juxtaposition | 80 against 83 on one program **[M]**; `parse -3` is ambiguous | On record |
| **E: explicit ends** (new) | About +3 to +4 % on G1-complete **[I]**: the sum of two mechanisms measured apart | Proposed below |

**G1.1-E** goes the other way: G1-complete in which every simple statement ends with `;`, and every top-level declaration closes with its name (`}parse`). Its non-size hypothesis, which section 7 can refute: **[H]** fewer single-token mistakes give a different program that is still accepted, and an error is reported inside the declaration that has it. No statement then follows an operand, so the conditional `;` of ambiguities 1 to 3 disappears. The decoder does not find statement ends itself: after the parse it requires a `;` at the end of every simple statement node of `NodeIndex` and nowhere else, and the same for the names that close declarations.

### 3.4 Structural alternatives

| Option | Idea | Size | Assessment |
|---|---|---|---|
| R2, explicit form | Write every default (ownership, visibility) | +1.6 to +2.0 % **[M]** | No new grammar: these are Ashe. Worth it as a printer option, not as the representation |
| R3, named closers | `}parse` | +1.6 to +2.0 % **[M]** | Taken into G1.1-E |
| R4, indented blocks | Layout instead of braces | +13 to +17 % **[M]** | Makes meaning depend on layout |
| R5, structured declarations | Signature as fields, body as Ashe text | +12 to +15 % **[M]** | The most different. Valid signatures under structured output **[H]**. Kept on record |
| R6, full tree | JSON or S-expressions | JSON +120 to 142 %, S-expressions −3 %, one program **[M]** | Not pursued |
| Removing labels, qualifiers or parentheses | | Up to 9 to 15 % **[M]** | Excluded: the decoder would need the callee or the expected type, a second resolver |

### 3.5 Experimental aliases

An optional layer over any textual form, and its own arm in every comparison. A declaration may start with `#[a=Name b=Other]`; inside it, every identifier token equal to an alias stands for that name.

- Scope: one top-level declaration, so each decodes alone and replacing one renumbers nothing.
- Resolution: by token text only; no name or type is resolved. Strings are not expanded.
- An alias is one letter that no identifier of the declaration uses, other than `c d E f k`. A duplicate, unused or also-plain alias is rejected.
- A diagnostic shows the real name.

The measured gains are upper bounds or depend on repetition, and nothing says an agent keeps a table straight **[H]**.

## 4. Equivalence and decoding

```text
Ashe source --tokens + NodeIndex--> encoder --> agent text
agent text --decoder--> Ashe tokens + span map --existing parser--> same pipeline
```

- The decoder writes Ashe tokens and builds no AST (D9). It records, for each token, the agent-text range it came from.
- It reads with `lex_lossless`, which keeps `;`, `` ` ``, `$` and `#` as error pieces; any other error piece is an error.
- The encoder needs from `NodeIndex` only where statements start and end, which `return` has no value and which `case` belongs to an enum.
- Comments travel as Ashe writes them, with their line break.

Every conversion is checked by the four checks of 5.2a (tokens, comments by owner, nodes and top-level order, AST) and writes nothing if one fails.

| Property | Promise |
|---|---|
| Semantic | Human → agent → human gives the same tokens, comments, nodes and AST |
| Textual, agent | Agent → human → agent is byte-identical **for canonical text** |
| Textual, human | Never: layout is rebuilt by the policy of 5.2a |
| Non-canonical agent text | Accepted with an informative diagnostic (D15), or rejected |

**Node correspondence.** Equal token and comment sequences give equal `NodeIndex`, so the k-th node of one form corresponds to the k-th node of the other. This is not handle identity: each representation has its own text and digest, a handle is valid only for the snapshot it was read from, and a correspondence between two snapshots is computed and validated, never assumed. A diagnostic goes token → span map → agent range, and is compared by node, not by offset. An alias table adds no node.

## 5. Structural errors

What each form can rule out **by construction or by rejection**. This is reasoning about the grammars **[I]**, not a count of agent mistakes; section 7 turns the testable part into a measurement.

| Mistake | Human Ashe | G1 | G1-complete | G1.1-E | Aliases |
|---|---|---|---|---|---|
| Statement boundary lost or moved | Possible | Possible, silently | Possible where no rule asks for `;` | Rejected when a `;` does not sit where the parse ends a statement | As its base |
| `return`/`throw` read as an operator | No | Possible | Rejected or `;` required | Ruled out | As its base |
| Extra or missing `}` absorbing the next declaration | Reported late | Reported late | Reported late | Reported at the declaration: the name does not match | As its base |
| Output cut off | Rejected if unbalanced | The same | The same | Rejected, naming the open declaration | As its base |
| Wrong name | Checker | Checker | Checker | Checker | **New:** a wrong letter may name another binding that type-checks |
| Wrong type, ownership or effect | Checker | Checker | Checker | Checker | Checker |

**A grammar does not remove semantic errors.** They come from types, ownership and effects, which no form changes. A new notation also adds errors of its own, which no local test measures.

## 6. Proposed slices

One pull request, one decision each.

| Slice | Content | Stops the line if |
|---|---|---|
| **5.2c-1** | The codec contract (`encode`, `decode` to tokens and span map), the shared checks, and **G1-complete** | A corpus file cannot round-trip without another deviation from G1 |
| **5.2c-2** | **G1.1-E** on the same contract, and the comparison of section 7 | It accepts as many wrong mutants as the base |
| 5.2c-3 | Aliases as a layer, only if asked | |

It lives in `benchmarks/ai-native/representations/`, outside the workspace. Nothing under `crates/` changes. Every match over `TokenKind` and `NodeKind` is exhaustive, so that a new construct fails the build until it has a rule, and the lines each codec needs are reported.

## 7. Acceptance criteria

Fixed before implementing.

| | Criterion |
|---|---|
| C1 | Every corpus file 5.2a accepts goes human → agent → human with equal tokens and values, AST without positions, nodes, names, comment text and owner, and declaration order |
| C2 | Agent → human → agent is byte-identical for every one |
| C3 | Every supported construct has its own case, beyond what the corpus happens to hold, and every `TokenKind` is covered; a new one fails the tests |
| C4 | Each rule of 3.2 and each addition of G1.1-E has a case it decides and a mutation it rejects |
| C5 | A decode error names the rule and the agent-text position; a check diagnostic is reported at an agent-text position |
| C6 | Nesting is bounded; files with comments in interpolations are refused (#218) |
| C7 | A bounded deterministic fuzz run: no panic, no non-canonical round trip claimed |
| C8 | **Mutation measure:** every single-token deletion, duplication and swap of neighbours in every corpus file, and mutations of the equivalent constructs of each form. Reported per form: rejected by the codec, by the parser, by semantic analysis; accepted with a different AST; accepted with no semantic difference the available oracles show. Counts and rates over the mutations of that form; for rejections, whether the error falls in the mutated declaration. A different AST is not necessarily different behaviour, and none of this is an agent error rate |
| C9 | Token cost of source and instructions with the three tokenizers, per form |
| C10 | Wall time and peak memory, as defined below: at most 1.5x |

**What C10 measures.** Two processes of the same release binary over the same program. Baseline: read the canonical human source, parse and check it. Candidate: read the agent text, decode it, then parse and check the result. Encoding, printing and code generation are outside both. Inputs are every corpus file and the large generated projects of the simulation. Rounds interleave the two and pair them; reported are p50 of each and a 95 % bootstrap interval of the median ratio. The budget is met if the whole interval is at or under 1.5, exceeded if it is all above, inconclusive otherwise.

C1 to C7, C9 and C10 apply to 5.2c-1. What compares with G1.1-E is judged in 5.2c-2.

C8 measures how forgiving a grammar is to corruption. It says nothing about which mistakes a model makes, and is not success with agents.

**Selection.** None in 5.2c. A form is not preferred for tokens alone: G1.1-E costs more than G1-complete and could still be the better candidate. It is not dropped on one measure either: where errors are reported, recovery, codec complexity and total instruction cost count too.

## 8. Limits

- #139: no decoder makes deep input safe; agent text is not trusted input.
- #218: equivalence is not claimed for comments inside interpolations.
- One file; no imports are resolved.
- The corpus is small programs. The token figures of sections 2 and 3 are reproduced by [`benchmarks/ai-native/simulation/`](../benchmarks/ai-native/simulation/README.md); those of 3.3 and 3.4 on one program by [`AI5_2_EVIDENCE.md`](research/AI5_2_EVIDENCE.md).
- #139 and #218 exclude inputs, so coverage of Ashe is not universal.

## 9. Decisions

| # | Question | Decision (2027-01-01) |
|---|---|---|
| D18 | Authorize 5.2c-1 (contract and G1-complete) | Approved: the common contract and G1-complete, the first functional experimental representation |
| D19 | Take G1.1-E to a decoder as 5.2c-2 | Approved as a later direction, in its own pull request after 5.2c-1 closes |
| D20 | Aliases | Postponed; alternatives and measurements stay on record |
| D21 | R5, structured declarations | Kept as an independent alternative; decided after the first representations are evaluated |
| D22 | C10 budget | 1.5x on time and memory, as defined in section 7 |
| D23 | Commit the measurement scripts | Yes, in a separate pull request, before the next comparison |

## 10. Results of 5.2c-1

C8 to C10 were measured with the compiler crates of `main` at `defa37f` and `6506657`; `main` has moved since, and the tests, not the measurements, were repeated on it.

### Where the implementation departs from section 3.2

| Rule | As implemented | Why |
|---|---|---|
| `E`, `f` where a declaration starts | Also only when an identifier follows | A top-level expression body can hold a name `f` right where a declaration could start |
| `;` | Accepted only where the parsed program has a statement, member or declaration start next, or before `}`, `case` or `default:` | Refuses `<;a()`, which would read as `return a()`, without copying the parser's rules |
| Generic `>` before the arrow or `=` | Written joined (`>>`, `>=`) and split by the decoder | As 3.2 says nothing is added |

**When an enum keeps `case`.** The canonical text omits it unless a comment, on its own line or at the end of one, stands between `case` and the name: the comment belongs inside that case, and without the keyword it would come to lead it. A comment before `case` keeps its owner either way and does not keep the word. The decoder accepts `case` written or omitted and never adds a second one; a `case` the rule would omit is accepted and reported as not canonical (D15).

The braces of `struct`, `protocol`, `enum` and `foreign` are not statement positions, so a field named `c` is written as it is. The `}` of `unsafe { }` ends an operand, not a block.

### Criteria

| | Result |
|---|---|
| C1 | Met: the 99 tracked sources that parse, `tests/g1c.ashe` among them. The other 9 `.ashe` files are package manifests and fuzz inputs |
| C2 | Met for the canonical text of each, and with a comment in every gap between tokens of the two written case files |
| C3 | Met: `spelling` is an exhaustive match, and the coverage test fails for a token or node kind no source uses |
| C4 | **Met with an exception.** Every rule has a case it decides. A misplaced `;` is refused, but dropping a required one is not always: before `<` or `^`, or after a bare `<`, what is left is another valid text (`a=x;<y` and `a=x<y`) |
| C5 | **Met with an exception.** Errors carry the step and a line and column of the agent text, and the map of positions is checked at every offset of every canonical text. A limit (nesting, #218) gives the line and column 1; a parse error names the parser's error, not a rule of the codec |
| C6 | Met: 64 levels; #218 refused |
| C7 | Met: 20,000 damaged texts, no panic, and every accepted one has a canonical form that says the same |
| C8 | **Measured on the 85 sources that check**, not every corpus file: a mutant of one that already fails cannot be classified. The comparison with G1.1-E is 5.2c-2 |
| C9 | Measured, below. The instructions measured omit two rules, both about rare text |
| C10 | Met on the 85 sources that check and the two generated projects |

**C8 [M].** 85 sources that check, every single-token deletion, duplication and swap ([table](../benchmarks/ai-native/results/ai5-2c-mutations-2027-01-01.md)):

| Form | Mutants | Rejected by codec | by parser | by semantics | Accepted, other AST | Accepted, same AST |
|---|---|---|---|---|---|---|
| Human | 32,244 | 0 | 85.6 % | 10.5 % | 3.8 % | 15 |
| Minimal | 32,211 | 0 | 85.6 % | 10.5 % | 3.8 % | 4 |
| G1-complete | 32,189 | 0.1 % | 85.7 % | 10.3 % | 3.8 % | 15 |

Over the constructs the form writes differently, other-AST acceptances are 5.7 % for human source (2,773 mutants) and 5.8 % for G1-complete (2,806). An omitted enum `case` counts as its keyword in human source and as the name it precedes in agent text. The first run of this comparison left `case` out (5.8 % and 5.6 %); the table of every token did not change. **G1-complete takes this damage as Ashe does: no measurable benefit and no measurable cost.** No compiler panic was seen. None of this is an agent error rate.

**C9 [M].** Source tokens against human, `cl100k` / `o200k` / Qwen: G1-complete −19.3 / −19.0 / −15.8 % on the 85 sources and −23.4 / −23.6 / −22.9 % on the generated XL project; minimal layout is within 0.9 points of it everywhere. The instructions of G1-complete are 149 tokens against 14 for minimal layout. They mention neither the escape of a name `E`, `f` or `k`, nor that `case` stays before a comment; no source outside the written cases needs either.

**C10 [M].** `check-agent` against `check-source`, both with `--no-emit` (parsing, analysis and lowering; no code generation), 30 paired rounds ([data](../benchmarks/ai-native/results/ai5-2c-codec-2027-01-01.json)):

| Input | Wall time, ratio and 95 % interval | Peak memory |
|---|---|---|
| 85 sources | 1.00 [0.99, 1.01] | 1.01 [1.00, 1.02] |
| L project | 1.06 [1.01, 1.09] | 1.04 [1.03, 1.04] |
| XL project | 1.09 [1.06, 1.15] | 1.14 [1.14, 1.15] |

macOS ARM64 under a load average near 5. Whole-process times on a shared machine: the paired ratios are the result, the absolute times are not. Both processes read their text into tokens, node index and tree and run analysis and lowering; only the candidate decodes first. The ratio is against this tool's reading of human source, not against `ashe check`.

Both runs predate two later fixes of diagnostic positions, which make the decoder's position map hold one more number per token and an entry for each copied space, line break and comment. It was not measured again: the highest bound above is 1.15 against a budget of 1.5.

Two measurements are kept:

| File | Commands ran | Use |
|---|---|---|
| [`ai5-2c-codec-2027-01-01.json`](../benchmarks/ai-native/results/ai5-2c-codec-2027-01-01.json) | `--no-emit`, no code generation | **Valid for C10** |
| [`ai5-2c-codec-2027-01-01-with-emission.json`](../benchmarks/ai-native/results/ai5-2c-codec-2027-01-01-with-emission.json) | Code emission included, load average near 15 | **Not valid for C10**: emission, shared by both sides, dilutes the ratio. Kept as the record of the first run |

Their token counts, instruction counts and source hashes are identical, so C9 holds in both.

### Closure

5.2c-1 was closed on 2027-01-02, merged through [#255](https://github.com/roncuevas/ashe/pull/255) (`f2479fb`). Ubuntu 24.04, Fedora 44 and the four fuzzers passed on `main`. The exceptions of C4 and C5 and the reduced scope of C8 were accepted. The figures above belong to the code that was measured, not to the merged one: C10 ran a binary without the two fixes of positions, and the compiler of `main` had moved by the merge. Those files stay as they are.

### What this leaves

- The grammar is 274 lines (`g1c.rs`) and the contract with encoder and decoder 460 (`codec.rs`); no rule parses expressions or resolves names.
- G1-complete earns nothing over minimal layout in size or in how it takes damage. It is the base G1.1-E is compared with, not a recommendation.
- #139 and #218 still exclude inputs.

## 11. Results of 5.2c-2

G1.1-E is two independent options of the same codec, so its two mechanisms are compared apart and together:

| Form | Flags | Adds to G1-complete |
|---|---|---|
| G1-complete | none | |
| G1c+ends | `--ends` | `;` after every statement that does not end with a block |
| G1c+closers | `--closers` | The name after the `}` of a top-level declaration: `}parse` |
| G1.1-E | both | Both |

G1 as first written stays as an alternative. It has no decoder, so only its size is counted.

Everything below was measured in one campaign, with the compiler of `main` at `f2479fb`, the 85 sources that check and the two generated projects. Human, minimal and G1-complete were measured again in it so that all forms share compiler, corpus and method; their C8 counts equal those of section 10. The files of 5.2c-1 are unchanged.

### Departures from section 3.3

| As designed | As implemented | Why |
|---|---|---|
| Every simple statement ends with `;` | Also `do … while`, and an `unsafe { }` used as a statement | `do … while` ends in its condition: without a `;` the next `<`, `^` or `?` could be read into it. Fields, imports and declarations take none |
| Every top-level declaration closes with its name | Only one whose body is in braces | An expression body, a `typealias`, an `import` and a `foreign` block have no `}` to name, or no name |
| The names are checked after the parse | Checked while braces are read | The state of the form already knows which brace ends a declaration, so a wrong name is reported before the parser sees it |

An error of a closing name is reported at the `}`, inside the declaration. With closing names, a parse error while a declaration is open names it.

### Criteria

| | Result |
|---|---|
| C1, C2 | Met for the four forms on every source that parses |
| C3 | Met: which node kinds take a `;` is an exhaustive match |
| C4 | **Met with an exception.** A `;` where none belongs is refused. A missing one is refused except possibly before `<`, `^` or `?`, which the `;` is what makes `return`, `throw` and `if`: `a=x;<y;` without it is `a=x<y;`, which is valid. Elsewhere the tokens are the same without the `;`, so the parse is too and the `;` is missed. A closing name has no exception in the cases written |
| C5 | Met with the exception of section 10 (limits and parse errors) |
| C6, C7 | Met: the same bounds, and 20,000 damaged texts for each form without a panic |
| C8 | Measured on the 85 sources that check, below |
| C9 | Measured, below |
| C10 | Met for the four forms |

### C8 [M]

[Table](../benchmarks/ai-native/results/ai5-2c2-mutations-2027-01-02.md). Every single-token deletion, duplication and swap:

| Form | Mutants | Rejected by codec | by parser | by semantics | Accepted, other AST | Rejections inside the declaration |
|---|---|---|---|---|---|---|
| Human | 32,244 | 0 | 27,597 | 3,395 | 1,237 (3.8 %) | 99.3 % |
| G1-complete | 32,189 | 27 | 27,587 | 3,325 | 1,235 (3.8 %) | 99.1 % |
| G1c+ends | 35,380 | 6,696 | 26,590 | 1,209 | 881 (2.5 %) | 99.2 % |
| G1c+closers | 32,750 | 1,322 | 26,853 | 3,325 | 1,235 (3.8 %) | 99.4 % |
| G1.1-E | 35,941 | 7,857 | 25,990 | 1,209 | 881 (2.5 %) | 99.4 % |

A form with more tokens has more mutants, which alone lowers its rates. On the same 10,933 deletions and 10,933 duplications of the tokens every form writes, other-AST acceptances are 1,159 (5.3 %) for G1-complete, 873 (4.0 %) with terminators, 1,159 with closing names and 873 with both. Human source has 11 mutants more of each kind, from tokens the lexer splits differently.

Over the mutants of braces, rejections inside the damaged declaration are 92.2 % for G1-complete, 92.4 % with terminators, 95.4 % with closing names and 95.3 % with both.

- **The terminators are what accepts less.** They take 354 fewer damaged texts as another program, about a quarter, and reject before semantic analysis much of what only the checker caught.
- **The closing names accept no fewer.** They move rejections from the parser to the codec and place errors of braces somewhat better.
- The stop rule of section 6, that G1.1-E accepts as many wrong mutants as the base, is not met.

Of the hypothesis of section 3.3, the first half (fewer mistakes accepted as another program) holds for this measure, through the terminators alone; the second (errors inside the declaration) improves little over an already high base. None of this is an agent error rate: a model that writes the form may make other mistakes, including in the `;` and names the form asks for.

### C9 [M]

Source tokens against human source, `o200k` ([data](../benchmarks/ai-native/results/ai5-2c2-codec-2027-01-02.json), with `cl100k` and Qwen):

| Form | 85 sources | XL project | Instructions |
|---|---|---|---|
| Minimal | −18.3 % | −22.8 % | 14 |
| G1 | −19.0 % | −24.1 % | 73, incomplete |
| G1-complete | −19.0 % | −23.6 % | 196 |
| G1c+ends | −17.7 % | −21.3 % | 200 |
| G1c+closers | −17.0 % | −17.3 % | 239 |
| G1.1-E | −15.7 % | −15.0 % | 243 |

Against G1-complete, on the 85 sources terminators cost +1.6 %, closing names +2.4 % and both +4.1 %; on the XL project +3.1 %, +8.2 % and +11.3 %. Section 2 expected about 2 % for each from the corpus; the closing names cost far more where declarations are many and short.

The instructions are now complete against the rules of each codec, so G1-complete's grow from the 149 of section 10 to 196. Their text is in [`instructions.py`](../benchmarks/ai-native/representations/instructions.py); no model has been given them.

### C10 [M]

`check-agent` of each form against `check-source`, all with `--no-emit`, 30 paired rounds, every command interleaved in each. Wall time and peak memory, ratio:

| Form | 85 sources | L project | XL project |
|---|---|---|---|
| G1-complete | 0.99 / 1.02 | 1.05 / 1.05 | 1.06 / 1.15 |
| G1c+ends | 1.00 / 1.02 | 1.04 / 1.07 | 1.04 / 1.16 |
| G1c+closers | 0.99 / 1.02 | 1.04 / 1.05 | 1.06 / 1.16 |
| G1.1-E | 1.00 / 1.02 | 1.02 / 1.06 | 1.06 / 1.16 |

The highest upper bound of a 95 % interval is 1.17, against a budget of 1.5. macOS ARM64, load average near 10 from other processes.

### What this leaves

- The two options add about 180 lines to the codec: `g1c.rs` 305, `codec.rs` 473, `encode.rs` 154. No rule parses expressions or resolves names; the terminators ask the existing node index where statements end.
- Terminators buy fewer damaged texts accepted for +1.6 to +3.1 % of source. Closing names buy better placed errors of braces for +2.4 to +8.2 % and 39 more instruction tokens.
- No form is selected or discarded. Whether a model writes any of them correctly is not measured, and is what would decide between them.
- #139 and #218 still exclude inputs.
