# AI-5.2c design: the complete agent representation

**Status:** proposal. Nothing here is implemented or authorized, no grammar is selected and no agent was run. It details slice 5.2c of [`AI_NATIVE_AI5_2_DESIGN.md`](AI_NATIVE_AI5_2_DESIGN.md), whose decisions D9 to D11 stand. Evaluation is local, deterministic and costs nothing.

Claims are marked **[M]** measured, **[I]** inferred, **[H]** hypothesis not tested. **No decoder exists, so no rule or benefit below has been checked by one.**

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
| G1-complete with aliases, tokenizer-chosen (upper bound) | −23.4 % | 223 |
| G1-complete with aliases, fixed rule | −20.4 % | 223 |
| Explicit statement ends, added to G1-complete | +1.7 % (+1.4 to +1.7 % across tokenizers) over G1-complete | not written |
| Named declaration closers, added to G1-complete | +2.0 % (+1.6 to +2.0 %) over G1-complete | not written |

**[M]** Almost all the saving is layout, which 5.2a already gives without a grammar. The word substitutions add under one point. With target-only reading, the instructions of G1-complete make `modify` 44 % dearer than human source. The alias gain is 5.5 points at best on the corpus and about none on the generated projects, where the fixed rule does worse than minimal layout.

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

**Node correspondence.** Equal token and comment sequences give equal `NodeIndex`, so the k-th node is the k-th node: a handle means the same in both forms, for one file digest. A diagnostic goes token → span map → agent range, and is compared by node, not by offset. An alias table adds no node.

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
| C1 | Every corpus file 5.2a accepts goes human → agent → human with the four checks passing |
| C2 | Agent → human → agent is byte-identical for every one |
| C3 | Every construct and every `TokenKind` is covered; a new one fails the tests |
| C4 | Each rule of 3.2 and each addition of G1.1-E has a case it decides and a mutation it rejects |
| C5 | A decode error names the rule and the agent-text position; a check error maps back to it |
| C6 | Nesting is bounded; files with comments in interpolations are refused (#218) |
| C7 | A bounded deterministic fuzz run: no panic, no non-canonical round trip claimed |
| C8 | **Mutation measure:** every single-token deletion, duplication and swap of neighbours in every corpus file, for human, minimal, G1-complete and G1.1-E. Reported: rejected by the decoder, rejected by `check`, **accepted with a different program**, accepted with the same one; and for rejections, whether the error falls in the mutated declaration |
| C9 | Token cost of source and instructions with the three tokenizers, per form |
| C10 | Time and peak memory of decode plus check against `check` of the human source: at most 1.5x, as for 5.2b; a crossing interval is inconclusive |

C8 measures how forgiving a grammar is to corruption. It says nothing about which mistakes a model makes, and is not success with agents.

**Selection.** None in 5.2c. A form is not preferred for tokens alone: G1.1-E costs more than G1-complete and could still be the better candidate.

## 8. Limits

- #139: no decoder makes deep input safe; agent text is not trusted input.
- #218: equivalence is not claimed for comments inside interpolations.
- One file; no imports are resolved.
- The corpus is small programs. The token figures come from scripts that are local and not committed.

## 9. Decisions to take

| # | Question | Recommendation |
|---|---|---|
| D18 | Authorize 5.2c-1 (contract and G1-complete) | Yes: it is approved as a direction (D11) and builds what every later form needs |
| D19 | Take G1.1-E to a decoder as 5.2c-2 | Yes, judged by C8; drop it if C8 shows no difference |
| D20 | Aliases | Not now: the gain depends on repetition and the risk is a silent wrong name |
| D21 | R5, structured declarations | Keep on record; decide after C8 |
| D22 | C10 budget | 1.5x, as above |
| D23 | Commit the measurement scripts | Yes, in a separate pull request, so that the figures can be reproduced |
