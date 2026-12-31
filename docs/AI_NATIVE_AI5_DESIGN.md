# AI-5 research and design: the agent representation of Ashe

**Status:** general design approved by the user on 2026-12-31, with the decisions of section 14. Research and design only; nothing here is implemented and no grammar is selected. Only phase 5.1 is authorized to be implemented, in a separate pull request. Measured on `main` after #210. It continues [`AI_NATIVE_ROADMAP.md`](AI_NATIVE_ROADMAP.md) (AI-5), ADR-001 and ADR-002, and the architecture proposal in [`COMPILER_ARCHITECTURE.md`](COMPILER_ARCHITECTURE.md#syntax-representations-and-a-shared-semantic-frontend--design-proposal). Full examples, raw results and the measuring scripts are in [`research/AI5_EVIDENCE.md`](research/AI5_EVIDENCE.md).

Claims are marked **[M]** measured here, **[V]** read in the cited primary source (abstract, README or documentation page), **[I]** inferred from those, **[H]** hypothesis not tested.

## 1. Direction and vision

Approved by the user on 2026-12-31: **a second representation, designed for agents, is a requirement of Ashe.** It is not an optional token optimization. Its format, grammar, architecture and processing are open. AI-5 decides which it should be and how to build it.

Ashe has:

- a human representation, the official one, optimized for readability, expression and ergonomics;
- an agent representation, optimized for efficiency, precision, comprehension, generation and modification by agents;
- **one semantic authority** and one internal representation: no second resolver, type system, ownership checker or analyzer, and no second language;
- deterministic correspondence between the two, and conversion in both directions that preserves meaning;
- one backend and runtime;
- agent infrastructure that is optional, modular and replaceable. Ashe compiles and runs without it, offline, with no AI service. **AI-native, not AI-dependent.**

Three lines of work, independent, complementary and combinable. None replaces another.

| Line | What it changes | Section |
|---|---|---|
| T1 | What `ashe-query` and `ashe-context` answer | 4 |
| T2 | The layout of the human representation, for reading | 5 |
| T3 | A representation designed for agents | 6 |

## 2. Where the evidence stands

**No agent was run.** Nothing here says how well a model understands, writes or edits any form. Tokens are counted with `cl100k_base`, `o200k_base` (tiktoken 0.14.0) and `Qwen2.5-Coder-7B` (pinned by hash). **These are proxies**: no commercial model's own counter was used.

Preliminary results, kept as experimental baselines and not as universal figures [M]:

| Result | Measured on |
|---|---|
| About **25 %** fewer tokens by layout alone | Median per file of 84 files (23.4 to 24.4 %), and 5 example programs (24.6 to 25.3 %). The **total** over the 84 files falls 14.1 to 17.3 % |
| About **32 %** fewer with the experimental abbreviated syntax | **One** program, written by hand, with one local renamed (6.2) |
| **45 to 53 %** fewer with plain-text `context` responses | Median of queries on two packages with very small declarations |

None of the three selects or discards a representation.

## 3. Outside work

### 3.1 Research

| Source | Reports [V] | Limit for Ashe [I] |
|---|---|---|
| [Pan et al., 2508.13666](https://arxiv.org/abs/2508.13666) | Without formatting, 24.5 % fewer input tokens with performance maintained, in fill-in-the-middle on four languages, ten models | Completion, not agents editing files |
| [SimPy, 2404.16333](https://arxiv.org/abs/2404.16333) | A second Python grammar with the same AST saves 13.5 % (CodeLlama) and 10.4 % (GPT-4), performance maintained or better | The closest precedent for T3. Python, and tasks smaller than a repository |
| [Grammar prompting, 2305.19234](https://arxiv.org/abs/2305.19234) | Giving the grammar in context helps models generate DSLs | DSLs; costs input tokens, which a pilot must count |
| [DSL-Bench, 2611.05168](https://arxiv.org/abs/2611.05168) | 18 DSLs: mean syntax pass 31 %, semantic 12 %; the language explains more variance than the model | What an unfamiliar notation can cost in generation |
| [CangjieBench, 2603.14501](https://arxiv.org/abs/2603.14501) | Direct generation is poor in a low-resource general language; constraining syntax is the best trade-off | One language |
| [Let Me Speak Freely, 2408.02442](https://arxiv.org/abs/2408.02442) | Format restrictions such as JSON degrade reasoning, more when stricter | Reasoning tasks |
| [Diff-XYZ, 2510.12487](https://arxiv.org/abs/2510.12487) | The best edit format depends on model size; search-replace leads for larger models | Text diffs, not node operations |
| [Copy-as-Decode, 2604.18170](https://arxiv.org/abs/2604.18170) | Edits as a two-operation grammar (copy line range, generate) round-trip on 482 cases | A decoding mechanism, needs control of the serving stack |
| [Flutter edits, 2609.05779](https://arxiv.org/abs/2609.05779) | Small models do better writing whole files than diffs | Models of 100M and 0.5B parameters |
| [Skip the Compressor, 2610.21073](https://arxiv.org/abs/2610.21073) | At equal budget, verbatim files resolve more issues than compressed text, because edits apply | Argues against lossy views of what will be edited |
| [Compressing code context, 2603.28119](https://arxiv.org/abs/2603.28119) | A trained compressor saves tokens and raises resolution | Needs a trained model |
| [RepoGraph, 2410.14684](https://arxiv.org/abs/2410.14684), [LocAgent, 2503.09089](https://arxiv.org/abs/2503.09089) | Explicit code graphs improve localization and repository tasks | Supports explicit relations (C6 below) |
| [RepBench, 2606.25356](https://arxiv.org/abs/2606.25356) | AST plus dependence graphs beat raw source (83.2 % against 53.5 %) for vulnerability reasoning | Detection in C/C++, not generation |

### 3.2 Languages and projects

README, documentation and repository metadata were read, not their code.

| Project | Observation [V] | Lesson [I] |
|---|---|---|
| [Rust](https://doc.rust-lang.org/nightly/rustdoc/unstable-features.html) | `rustdoc --output-format json` is experimental | A machine format is a versioned contract |
| [Swift](https://github.com/swiftlang/swift-syntax) | A source-accurate syntax library to inspect, transform and generate code | Structured edits rest on a lossless model |
| Zig | Not examined enough to report; the search found only third-party agent tooling | |
| [Go](https://go.dev/gopls/features/mcp) | `gopls` has an experimental built-in MCP server with instructions for the model | The compiler team owns the agent interface; no second syntax |
| [Ruby Prism](https://github.com/ruby/prism/blob/main/docs/serialization.md) | A compact binary serialization of the tree, with offsets into the source the consumer keeps | A binary tree serves programs, not prompts |
| [Nim/Nimony](https://nim-lang.org/araq/sexpressions.html) | NIF: textual S-expressions with tags, symbols and source locations as the compiler's intermediate representation | The strongest precedent for a textual structured form with provenance |
| [Mojo](https://github.com/modular/skills) | The vendor publishes agent skills | Teaching is part of the interface |
| [Goose](https://github.com/aardappel/goose) | A C/Rust-like human syntax; compiler written almost entirely with AI; no agent form in the README | |
| [Blood](https://github.com/anomalyco/blood) | An agent skill, incremental checks and test selection | Feedback speed matters as much as size |
| [Rattle](https://github.com/anthropics/rattle) | Skills for agents; the aim is machine-checked correctness | Verification is a second route to reliability |
| [zerolang](https://github.com/vercel-labs/zerolang) | Agents write machine code plus spec and proofs; people review an intent file | The far end: the machine form is not meant for people. Ashe keeps the human one official |

In the material read, none of these has two textual syntaxes of one language. Ashe would have to produce its own evidence [I].

## 4. T1: responses of `ashe-query` and `ashe-context`

### 4.1 Where the tokens go [M]

`o200k`, median per response of `ashe context --budget 8000`. Categories overlap slightly and do not add exactly.

| Component | 4-module project | 82-file package |
|---|---|---|
| Response as printed | 554 | 281 |
| Indentation | 184 | 83 |
| File digests (SHA-256) | 74 | 40 |
| Fixed metadata (schema, command, budget, origin, flags) | 52 | 44 |
| Identifiers (`id`, `target`) | 36 | 24 |
| File paths | 34 | 16 |
| Byte ranges | 30 | 10 |
| **Source text** | **37** | **23** |
| Long property names, over one-letter ones | 5 | 4 |
| Escaping of source text | 4 | 1 |

- Renaming JSON properties is not worth it. Indentation, digests and metadata are.
- Across the requests of one session, 17 % of tokens repeated items already sent and 19 % file entries already sent (4 requests, small project); 7 % and 6 % (12 requests, 82 files).
- `ashe symbols` on the 82-file package is **148,965 tokens** printed (94,176 minified), against 24,181 for all its source. It lists everything with full records. This is the largest single cost measured.
- `--budget` counts bytes of source, not of the response: 300 bytes "used" arrived as about 550 tokens. An agent cannot bound what it receives.
- Reading beats asking on tiny projects: all 4 files are 143 tokens, one response 554. With 82 files it is 24,181 against 281.

### 4.2 Options

Reducing serialization is not removing information; the two are kept apart. **JSON stays the structured format for programs.**

| | Option | Information | Saving [M] |
|---|---|---|---|
| R1 | Minified JSON | All | 30 to 33 % |
| R2 | Compact text: header once, files numbered, one line per item, source unescaped. A local number means nothing outside its response; requests keep taking full identifiers | All (empty lists and nulls implied) | 45 to 53 % |
| R3 | The caller states what it holds (file digests, item identifiers); unchanged ones come back as references | All, spread over the session | Up to the repetition above [I] |
| R4 | Ask for fields or a detail level (names only, signatures, source) | Less, on request | Depends [H] |
| R5 | Compact text whose source items are in the agent representation | All | Small for short items, larger as source grows [I] |

R3 keeps the server stateless and never assumes what a model remembers: the caller says it. The full example of R2 beside its JSON is in the evidence document.

## 5. T2: compacting the human representation

No change of grammar or meaning, **for reading**. Over 84 files, each variant was checked to give the same token sequence and the same AST as the original, through the existing lexer and parser [M]:

| Variant | `cl100k` | `o200k` | Qwen |
|---|---|---|---|
| Comments removed | −0.8 % | −0.8 % | −0.7 % |
| Also without indentation | −9.2 % | −8.9 % | −7.5 % |
| Only the spaces the lexer needs | −17.3 % | −17.0 % | −14.1 % |

What must not be assumed:

- Ashe's lexer emits no line-break token, so removing breaks kept the tokens in all 84 files. That is a property to check on every conversion, not to trust.
- A `//` comment needs its line break. The one-line form removes comments; a form that keeps them keeps their breaks. Comments are intent and, at 1.5 % of this corpus's bytes, not worth removing. The corpus is mostly test programs; documented code would differ.
- Triple-quoted strings keep their content, breaks included: only tokens are touched.
- `ashe fmt` **does not restore** the layout: it keeps the author's line breaks (AI-4 F1), and on a one-line file it exits 0 and changes nothing. The view is semantically reversible and textually not. It must never be written back.
- [#218](https://github.com/roncuevas/ashe/issues/218): a comment containing `)` inside an interpolation is mis-scanned, so conversion checks would accept text that does not mean what it says.

## 6. T3: the agent representation

### 6.1 What it must improve

Fewer total tokens per task, less ambiguity, fewer generation errors, easier comprehension, precise identification and modification of nodes, structured edits, less repeated context, all language features, equivalence with the human form, low cost to convert, build and maintain. **A moderate token saving can be worth it if errors or iterations fall.**

### 6.2 Candidate G1: the experimental abbreviated syntax, preserved

The original, verbatim. Human source (`benchmarks/ai-native/corpus/single/errors_throws_do_catch.ashe`):

```ashe
enum ParseError {
    case empty
    case negative(Int)
}

fn parse(value: Int) throws ParseError -> Int {
    if value == 0 {
        throw ParseError.empty
    }
    if value < 0 {
        throw ParseError.negative(value)
    }
    return value * 2
}

fn main() {
    do {
        const doubled = try parse(4)
        print(doubled)
        print(try parse(-3))
    } catch error {
        print("error \(error)")
    }
}
```

G1:

```text
E ParseError{empty negative(Int)}f parse(value:Int)!ParseError>Int{?value==0{^ParseError.empty}?value<0{^ParseError.negative(value)}<value*2}f main(){d{c d=$parse(4)print(d)print($parse(-3))}k error{print("error \(error)")}}
```

Rules as the example uses them:

| Human | G1 | Human | G1 |
|---|---|---|---|
| `enum` | `E` | `throw e` | `^e` |
| `case` in an enum | omitted | `return e` | `<e` |
| `fn` | `f` | `do { }` | `d{ }` |
| `throws T` | `!T` | `catch name { }` | `k name{ }` |
| `-> T` | `>T` | `const` | `c` |
| `if c { }` | `?c{ }` | `try e` | `$e` |

Spaces only between two words. No statement separators.

Result [M]: 424 to 224 bytes; 111 to 76 tokens (−32 %) with each tokenizer. **What it does not show:**

- The example also renames the local `doubled` to `d`, which loses the name and is not reversible, and `d` is then both a variable and the `do` word. Keeping the name, the mechanical rules give 78 tokens (−30 %).
- On 84 files, those word substitutions applied to every token give −18.1 %, −17.8 % and −14.7 %: **0.6 to 0.8 points over layout alone**. In Ashe every keyword is already one token in the three tokenizers (`taskgroup`, `typealias` and, alone, `concurrent` are two), so shorter words save almost nothing; the gain on this example comes largely from punctuation that happens to merge. This is a size estimate: the output is not a parseable grammar.
- Nothing parses G1. It has no grammar beyond the table.

Ambiguities found by inspection [I], none tested by a parser:

1. `<e` as return: with no separators, `g()<x` reads as a comparison.
2. `^e` as throw: `^` is exclusive or.
3. `?c` as `if`: `?` also marks optional types and `??` is an operator.
4. `E`, `f`, `c`, `d`, `k` are legal identifiers.
5. `>T` as result type meets generics (`>>` is one token).

Opportunities: keep the words that are already one token and spend the grammar on removing structure and repetition instead; add explicit statement boundaries; choose symbols with no operator meaning; reserve nothing that is an identifier. Strengths: far from the human form only in words, so conversion is a token-level mapping plus a parser for the result. Weakness: the gain measured so far is small and the notation is unknown to models. **It stays a candidate for the trials with real agents**, in its original form and, if approved, a corrected one (G1.1), reported separately.

Extension to the rest of the language (proposed, untested) is in 6.7.

### 6.3 Other candidates

The examples of each are in the evidence document. C1 to C6 are not mutually exclusive.

| | Candidate | Idea | Parser needed to read it back |
|---|---|---|---|
| C1 (G1) | Abbreviated text | Above | A new one |
| C2 | Human tokens, node-addressed | Minimal layout, one unit per line, each with a response-local handle | The existing one; handles are stripped |
| C3 | Outline with explicit relations | Declarations as records: handle, signature, what it calls, uses and throws; bodies on demand | Existing parser for bodies; records are read-only |
| C4 | Edit operations on handles | The agent writes `replace @7 …`, `insert after @3 …`, `rename …`, not files | A small operation reader; code fragments use an existing grammar |
| C5 | Tree notations (S-expressions, JSON, NIF-like) | The AST as text | A decoder to the AST |
| C6 | Semantic relations | Resolved types, ownership and references attached to handles | None: read-only |
| C7 | Binary | Serialized tree | Not text a model reads; only between tools |

Measured [M]:

| Form | Effect on tokens |
|---|---|
| C2, a handle on every declaration and statement | **+2.9 %, +2.4 %, +9.3 %** against current source: handles cost more than layout saves. Send them on request, on the units to be edited |
| C5 S-expressions, one hand-written example | −3 % |
| C5 minified JSON, the same example | +120 to +142 % |

C2 to C4 aim at precision rather than size: naming the node to change instead of quoting text avoids ambiguous anchors [H].

### 6.4 What each candidate is

ADR-005 requires a **complete** representation: any Ashe program can be written in it, and converted to and from the human form with the same meaning. **A partial view does not satisfy it by itself**, however useful.

| Candidate | Kind | Can carry a whole program | Role |
|---|---|---|---|
| G1 | Representation | Intended; only the constructs of one example have rules | Candidate for ADR-005, and the unmodified experimental baseline |
| G1.1 | Representation | Required of its design (6.5) | Candidate for ADR-005 |
| C2 | Addressing on the human grammar | Yes: it is the human tokens | Navigation; with C4, an edit protocol. As a second representation it is weak: it differs only in layout and handles |
| C4 | Edit protocol | No: it changes an existing program | Editing; needs a representation for the code fragments it carries |
| C3 | Partial view | No | Navigation |
| C5 | Representation (tree notation) | Yes, if every node is covered | Candidate if a structured form proves justified |
| C6 | Partial view | No | Analysis facts |
| C7 | Encoding between tools | Yes | Not a form for a model |

Further structured forms may join if the research justifies them.

### 6.5 G1.1: a structural grammar to research

G1 shortens words. G1.1 asks what can be **removed**, without selecting a grammar yet. All of the following are hypotheses [H], to be measured on the corpus before any parser exists.

| Source of repetition or redundancy | Mechanism to evaluate | What it must not lose |
|---|---|---|
| Keywords and braces implied by position | A common outer structure per declaration kind, whose slots say what each part is | Declaration order across kinds; unambiguous end of each construct |
| Delimiters | One boundary rule for statements and blocks instead of several | No dependence on layout the agent can easily break |
| Repeated names: `ParseError.negative`, a type qualifying its cases, one receiver many times | A declaration table with local indexes, or a scoped default | The human name must be recoverable; errors must point at it |
| Repeated types in signatures | Local type aliases scoped to the unit | They must not become `typealias` declarations of the program |
| Repeated relations: conformances, constraints, `throws` of a group | State once for a group of declarations | The group must expand to the same AST, in the same order |
| Information the compiler already infers | Omit only what the human language also lets an author omit | Ownership, visibility and effects stay explicit where the language requires them |

**Whole programs, not summaries.** Each mechanism is evaluated for generation and modification as well as reading:

- an agent writes a complete unit (a declaration or a file) that decodes on its own;
- local indexes and aliases are declared inside that unit, so writing it needs no earlier response;
- replacing one declaration does not renumber the others;
- a decode error names the construct and position;
- decoding yields the shared AST, and section 7 checks it.

Method: (1) count, over the corpus, how many tokens each source of repetition costs, which bounds what removing it could save; (2) write the programs of the evidence document by hand in each surviving design; (3) propose a grammar only for designs whose bound justifies a parser. G1 stays unchanged for comparison.

### 6.6 Criteria

| Criterion | C1 | C2 | C3 | C4 | C5 | C6 |
|---|---|---|---|---|---|---|
| Source tokens | −30 % one example; −15 to −18 % corpus estimate [M] | Slightly worse with all handles [M] | Smaller by omitting bodies [I] | Saves output on edits [H] | None to much worse [M] | Adds tokens, may save requests [H] |
| Ambiguity | Several (6.2) | None added | Low | Low if handles are checked | None | None |
| Generation errors | Likely high at first [H] | As human syntax | n/a | Operation errors instead of anchor errors [H] | Likely high [H] | n/a |
| Comprehension | Unknown | Handles may help reference [H] | Helps navigation [V, graphs] | n/a | JSON risk [V] | Mixed evidence [V] |
| Node precision | Positions only | Explicit | Explicit | Explicit | Explicit | Explicit |
| Comments | Need their breaks or a form of their own | Kept | Declaration comments only | Must state ownership on replace | Must be modelled | n/a |
| Textual reversibility | No | No (layout) | No | Edits apply to the original text: **the rest stays byte-identical** | No | n/a |
| Build | Parser, printer, diagnostics, fuzzers | Printer | Printer over query facts | Applier and validation (AI-6) | Schema, printer, decoder | Exposure of analysis facts |
| Upkeep per language change | **Every construct, twice** | None | Signatures | Low | Schema entry | Per fact |

### 6.7 Coverage of the language

The AST is small enough to enumerate. Every representation that claims completeness covers this list; four verified programs and a package exercise most of it in the evidence document (not `@export`, `concurrent` or triple-quoted strings).

| Construct | Difficulty for a compact form [I] | G1 extension (proposed) |
|---|---|---|
| Functions, labels, expression bodies | External and internal labels and `_` are meaning | `f`; labels unchanged |
| Bindings, tuples, patterns | | `c`, `var`; unchanged |
| Structs, enums, typealias, protocols | Declaration order across kinds (7) | `E`; others unchanged |
| Generics, constraints, conformances | `<>` next to `>T` | Unchanged |
| Ownership: borrow, borrow mutable, own, copy | Meaning, never omitted beyond the language's own default; `borrow mutable` is two tokens | Unchanged |
| Copyable and non-Copyable, moves | Not written in syntax: a relations view (C6) could show them | Unchanged |
| `throws`, `throw`, `try`, `do`/`catch` | | `!`, `^`, `$`, `d`, `k` |
| `async`, `await`, `taskgroup`, `concurrent`, `task`, `async const` | `concurrent` and `taskgroup` are one AST node: the spelling is lost through the AST | Unchanged |
| Actors, channels, timeouts, cancellation handlers | Not implemented in Ashe: nothing to represent yet | Open |
| `if`, `if const`, `switch`, `default`, `case _` | `default` and `case _` are one node | `?`; others unchanged |
| `while`, `do while`, `for`, `break`, `continue` | `do` is two constructs | `d` for both |
| Imports, visibility, packages | Manifest is separate syntax | Unchanged |
| `foreign "C"`, `unsafe`, `@export` | ABI strings are meaning | Unchanged |
| Strings, interpolation, triple-quoted | Code inside a literal token; content must be byte-exact | Unchanged |
| Closures | Not implemented | Open |

Where each representation helps most [H]: C3 and C6 on ownership, concurrency and error flow, which are spread over signatures; C4 on changes that touch a few nodes in large files; C1 where a whole file must be read or written.

## 7. Equivalence and correspondence

- **One authority.** Every representation becomes `ashe_ast::Program` before analysis, or is a read-only view of it.
- **Equivalence check**, run on every conversion, rejecting on any difference:
  1. the two ASTs are equal ignoring spans;
  2. the **order of top-level declarations** is equal. The AST is not enough: `Program` keeps one list per kind, so swapping a `struct` and a `fn` leaves it equal. Compare the sequence from `NodeIndex`;
  3. comments: same texts, same owner nodes;
  4. names are kept: no renaming.
- **Correspondence.** With equal trees and equal order, the k-th node of one `NodeIndex` pairs with the k-th of the other. No persistent identifier is needed. Synthetic and interpolated nodes are already marked.
- **Positions and diagnostics.** Each representation keeps its own source and ranges; a diagnostic is projected by node, not by offset. `Analysis` stays keyed by the spans of the parse it analyzed, which is always one representation.
- **Both directions.** Human to agent form is a printer over tokens, `NodeIndex` and query facts. **Agent form to human source has a gap: Ashe has no printer from the AST, and `ashe fmt` does not add line breaks** (F1). A token-level mapping (G1, C2) recovers the tokens but yields unbroken lines; a tree notation recovers nothing without a printer. Any candidate that writes whole files needs a layout printer for human source, which is new work and a maintenance cost. C4 avoids it for everything it does not replace.
- **Rejection.** A conversion that fails the check above is refused and nothing is written.
- **Reversibility.** Textual round-trip is promised only within one representation's lossless tokens. Across representations it is semantic: redundant parentheses, `or`/`||`, `concurrent`/`taskgroup`, `default`/`case _` and layout may change unless the target keeps the token. Editing human source through C4 avoids the conversion altogether.

**Is `NodeIndex` enough?** For views, addressing and pairing: **yes, as far as this design goes** [I]. It does not say which child a node is (condition or block) nor which nodes an edit may replace. C4 needs the second, which is AI-6's work. No extension is proposed until a candidate demonstrates the need. No persistent IDs, no concrete tree.

## 8. Architecture and modularity

Reusable as they are: `ashe-lexer` (lossless), `ashe-parser` (positions table, `NodeIndex`), `ashe-ast`, `ashe-query` (identities, references, `Snapshot::nodes`), `ashe-context` (selection and tiers).

Invariants for whatever is chosen:

- no compiler path depends on the agent representation, and `scripts/check_architecture.py` enforces it;
- no cost when unused: nothing is computed during `check`, `build`, `run`;
- it depends on the frontend and queries, never the reverse;
- versioned, replaceable without touching semantics;
- local and offline; no provider in it. MCP and LSP adapt it later and add no rules.

Where it lives is **not decided**:

| Option | For | Against |
|---|---|---|
| Response formats inside `ashe-query`'s serialization | T1 only; smallest | Not a home for a grammar |
| A separate crate for representations (printers, decoder, equivalence check), used by CLI commands | Clear dependency direction; testable alone | One more crate; CLI still links it |
| A separate executable | The compiler never links it | Versions can drift; duplicated loading |

A new lexer or parser is neither assumed nor ruled out. C2, C3, C4 need none; C1 and C5 need a decoder, which under ADR-002 is a second frontend producing the same AST, with its own fuzzing and diagnostics. That cost is part of their evaluation.

Costs [M, AI-4C]: index build 1.6 to 2.3 times a parse, peak memory 1.8 to 2.0 times; 2 MB of source parses in 32 ms and indexes in 62 ms on the measuring host. Latency of printers and formats was **not** measured. Queries analyze the whole package per request today (AI-7).

## 9. Recommendation

1. **Pursue the three lines in parallel as designs; deliver T1 first**: it is the largest measured cost, needs no grammar and carries no semantic risk. Start with `symbols` and the digests and indentation of `context`.
2. **T2** as a read-only view, only if the pilot shows agents read it as well as the original.
3. **T3**: research G1.1 (6.5), take these candidates to the trials and select none before: **C1/G1** unchanged and **G1.1** as textual grammars; **C2 with C4**, handles on request and edit operations, as the precision-oriented form on the existing parser; **C3** as the navigation form. My hypothesis, to be falsified: the second wins on edits and the third on large-project tasks, and the gain of a grammar that only renames words is too small to pay for a parser. A grammar that removes structure or repetition has not been designed or measured yet, and designing it is the first open work of T3.
4. Do not pursue minified JSON ASTs as a form for models to write.

## 10. Evaluation with real agents

Designed, not run. No paid campaign without authorization.

**Arms:** A original human syntax; B compacted human syntax; C abbreviated syntax G1; D other candidates (G1.1, C2+C4, C3); E current JSON context; F compact context; G agent representation with compact context. Not the full product: E against F holds the source fixed; A to D hold the context fixed; G combines the best of each.

**Tasks**, each with hidden tests or an exact oracle, held out from any example shown: comprehension across modules; writing a program; fixing a diagnostic, ownership and concurrency included; refactoring with behaviour preserved; changing an existing function and its callers; navigating a project to locate behaviour; structured edits. The 15-program corpus is too small: it grows to multi-module packages that do not fit in one read. #116 limits packages and is noted per task.

**Controls:** same model and version, tools, instructions, budget and task; isolated tree per attempt; order alternated; several seeds; at least two model families; the grammar or format description is given in context and **its tokens are counted**. Models with no training in a form start behind; report first use and use with the description separately.

**Measures:** total input, output and cached tokens per task as billed; correctness; tasks completed; iterations; tool calls; syntax and semantic errors; wall time; cost; behaviour preserved. Full transcripts kept; failures stay in the denominator.

**Decision rule, fixed before running:** a candidate advances if success does not fall by more than an agreed margin and at least one of tokens per successful task, iterations or errors improves by an agreed amount. Margin, amounts and sample size come from a small pilot (D5). **Fewer tokens alone proves nothing about agent performance.**

## 11. Phases

| Phase | Content | Needs |
|---|---|---|
| 5.0 | This design | Approved |
| 5.1 | Compact responses (R1, R2), opt-in; a budget that counts the response | Authorized, separate pull request |
| 5.2 | Experimental printers and the equivalence check of section 7 for C2, C3, G1 and any surviving G1.1 design, outside the compiler; study of the human layout printer | D3 |
| 5.3 | Decoders only for candidates that need one, with fuzzing | D3 |
| 5.4 | Pilot, then the campaign | D5, D6 |
| 5.5 | Selection, with the evidence | D7 |
| 5.6 | Production implementation of the chosen representation | Separate authorization |

This differs from the roadmap's AI-5 gate in one point: views (T1, T2, C3) are not "a reversible prototype that parses to the language model". The gate keeps applying to the agent representation itself.

## 12. Risks

| Risk | Mitigation |
|---|---|
| Two grammars drift | One AST, the equivalence check on a corpus in CI, coverage by AST kind |
| A language change breaks the second form | Exhaustive matches, as the walker does; count the upkeep in the selection |
| Models cannot write an unseen notation | Measure first use; prefer forms on the existing grammar where equal |
| A compact view is written back | Read-only; never accepted as input |
| Human code returned by an agent form loses its layout | A layout printer, or edits by node (C4); section 7 |
| A format hardens before it is proved | Versioned and marked experimental |
| Proxy tokenizers mislead | Provider counts in the pilot |
| Small or synthetic corpus | Grow it before concluding |
| Agent-written input crashes the frontend | #139 blocks untrusted input |
| MCP widens access | #102 first |

## 13. Tracked issues (all open on 2026-12-31)

| Issue | Bearing |
|---|---|
| #102 allowed roots before MCP | Blocks MCP exposure, not the CLI |
| #116 binding annotations in packages | Limits task programs |
| #129 TSan race | Concurrency tasks may be flaky |
| #133 unstable A/A control | Latency of any format inherits it |
| #139 deep nesting aborts | **Blocker for untrusted input**, agent output included |
| #194 `fmt` memory | Bears on converters that format large files |
| #206 argument subtrees copied | Parse cost of generated code |
| #218 comments in interpolations | Equivalence checks would accept a mis-scanned program |

## 14. Decisions

Taken by the user on 2026-12-31.

| # | Decision | Outcome |
|---|---|---|
| D1 | Candidates | **Approved, extended:** G1 original, G1.1 (new structural grammar), C2+C4, C3, and other structured forms the research justifies. Partial views, navigation and edit protocols are told apart from complete representations (6.4) |
| D2 | Compact responses | **Approved:** minified JSON and compact text, additional and optional. Current JSON stays the default with its contract |
| D3 | Prototypes outside the compiler | **Direction approved.** Printers and decoders need authorization in their phases |
| D4 | Response budget | **Approved:** an additional budget over the whole response; the existing budget keeps its meaning |
| D5 | Pilot size, margin, success criteria | **Pending**, fixed before any agent runs |
| D6 | Paid model calls | **Pending. Not authorized** |
| D7 | Selection of the representation | **Approved:** after experimental evidence |
| D8 | G1.1 as a distinct structural candidate | **Approved** |

Implementation of 5.2 and later needs its own authorization. #139 blocks untrusted input; #218 is a risk for equivalence between representations.
