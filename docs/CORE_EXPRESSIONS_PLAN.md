# Implementation plan for the expression decisions

Status: plan for [`CORE_EXPRESSIONS_DESIGN.md`](CORE_EXPRESSIONS_DESIGN.md) (#241). **No
card is authorized yet**: functional work starts after the owner reviews the design.

## 1. Compiler impact

| Area | Change |
| --- | --- |
| Lexer | A "preceded by a line break" flag per token; `$n` token. `$` is a lexical error today, so nothing changes meaning |
| Parser | Delimiter stack for line rules; block, closure, `fn` literal, trailing closure, `if`/`switch` expressions; reuse the `switch` statement branch parser |
| AST | `Block` (replaces `UnsafeBlock`, with an authorization flag), `Closure`, value `If` and `Switch` |
| Semantics | Brace classification, a "does not complete" result, final-value typing, diagnostic model, must-awaited dataflow, function types |
| IR | One value-block family; branch values with their cleanup; `Unsafe` disappears from node names |
| Backend | Value blocks reuse today's `unsafe` paths. Closures need a calling convention |
| Tools | `ashe-fmt` line rules; `ashe-query` traversal and node index; `ashe-modules` resolver rewrite; fuzz corpus |
| AI-Native | New node kinds affect node handles and the AI-5 representations and printers |

Implicit return should lower a final expression exactly as `return expr`, so ownership,
cleanup and async completion have one path.

### File size (1,000-line limit)

Near the limit today: `ashe-codegen-llvm/src/lib.rs` (993),
`ashe-semantics/src/move_analysis.rs` (991), `ashe-cli/tests/common/mod.rs` (987). A card that
must grow one of them is preceded by a behaviour-preserving split in its own PR. New features
get their own modules (closures, diagnostics, block values).

## 2. Cards

| Card | Work | Depends on | Done when |
| --- | --- | --- | --- |
| EXPR-01a | Reject in semantics (or compile correctly) every program of evidence §1.1: diverging blocks in any position, nested ones, `Unit` bindings | none | `ashe check` rejects each invalid one with a source location; none reaches clang |
| FUT-FIX-01 | A never-awaited lazy future fails to link (evidence §1.2) | none | builds and runs; no leak |
| DIAG-01 | Diagnostic model: severity, related locations, notes, help, fixes; text output. Delivers A10 | #238 merged (same files) | errors unchanged in v1 |
| DIAG-02 | `--diagnostics json-v2`; update `validate_corpus.py`, `diagnostic-scaling/compare.py` and AI-Native to read it where wanted | DIAG-01 | v1 bytes identical on the corpus |
| DIAG-03 | `--deny-warnings` | DIAG-01, first warning | §7.3 of the design |
| LINE-01 | Line-break rules, diagnostics with fixes, formatter equivalence, audit re-run with the real parser | DIAG-01 for fixes | design §3 table; corpus unchanged |
| RET-01 | Implicit return for plain final expressions | LINE-01, EXPR-01a | design §5.2 |
| BLOCK-01 | Behaviour-preserving rename `UnsafeBlock` → `Block` | #244 merged (same files) | identical IR for the corpus |
| BLOCK-02 | Bare blocks: value and statement | BLOCK-01, LINE-01 | design §4.2, §4.4 |
| UNSAFE-01 | `semantic.unnecessary_unsafe`; migrate tests that use `unsafe` as a block | BLOCK-02, DIAG-01 | design §6; suite without warnings |
| IF-01 | `if` expression, including as a final value | RET-01, BLOCK-01 | design §5.3 |
| SWITCH-01 | `switch` expression over enums (CORE-7 with the amended decision 10) | IF-01 | design §5.4 |
| FUT-01 | `semantic.future_replay`, `semantic.unused_future` | DIAG-01, FUT-FIX-01 | design §8; no false positive on loops or branches |
| CLOSURE-01 | Function types, non-capturing closures, all forms, `$n` (CORE-9 stage 1) | BLOCK-02, RET-01; CORE-3 for generic higher-order APIs | design §4.3 |
| CLOSURE-02 | Trailing closures | CLOSURE-01, LINE-01 | design §4.5 |
| CLOSURE-03 | Borrowing captures (CORE-9 stage 2) | CLOSURE-01 | non-escape proven; decision 9 |
| CHAIN-01 | Leading-dot chains over methods | LINE-01, CORE-4, CORE-11 | design §3.2 |
| PROP-01 | Read-only computed properties | CORE-4 receiver, RET-01 | design §5.5 |

Literal `case` patterns remain CORE-8. Warnings in the later phase get one card each.

### Dependencies on active work

Checked on 2027-01-01; re-check before starting a card.

| PR | Overlap |
| --- | --- |
| #238 CORE-3c-3.3 | Edits CLI and semantic `diagnostics.rs`, `analyzer/mod.rs`, `DIAGNOSTICS.md`: DIAG-01 starts after it |
| #243 AI-5.2b | Edits by node handle and re-prints source: its splices and printer must satisfy LINE-01, and new node kinds need handles |
| #244 #207 step 2 | Edits `function_expressions.rs` and `CONCURRENCY.md`: BLOCK-01 starts after it |
| IO3 | No contract dependency found. Keeping the `await` model means no change for HTTP futures |
| A3 / A4 | Value blocks and branches add exit paths to A3's matrix; A4 verifies that no `Unit` value slot is emitted |

## 3. Compatibility with existing code

| Change | Existing programs |
| --- | --- |
| Line breaks (D2) | Programs that split an operator across lines, or continue a line with `(`/`[`, stop compiling or change meaning |
| Braces, `$n`, `fn` literals, trailing closures | Syntax errors today, except a brace on the line after a call, which stays a block |
| Implicit return (D4) | Only programs rejected today can start to compile |
| `if`/`switch` as values | Statement forms unchanged |
| Warnings | Exit status and v1 JSON unchanged without `--deny-warnings`; text output gains warnings on stderr |
| `Future` | Unchanged |

**Audit of D2** (a text heuristic that does not run the compiler; `crates/` identical to `main`
`64213d1`; it covered 107 `.ashe` files and the programs embedded in Rust
strings, 904 sources in all, run on `413d404`): no program splits an operator, starts a line
with `(`/`[` in a way that changes meaning, or puts a `return` value on the next line. The
hits are Rust code, comments, and generic lists broken inside `<...>`, which the rule allows.
Code outside the repository was not seen; the scan must be repeated with the real parser in
LINE-01.

Migration: `ashe fmt` cannot format a program that no longer parses, so the diagnostic carries
a `safe` fix (move the operator to the previous expression inside parentheses). `ashe fmt`
must not change meaning: its verifier parses input and output and requires the same syntax
tree, ignoring positions, besides the token check it already does (added trailing commas
aside). Comparing raw line breaks would be too strict and comparing tokens alone too weak.

`SYNTAX.md`'s closure examples change status from rejected (`$0`) to approved.

## 4. Test plan

**Functional, per card:** parser and semantic tests with source locations; run tests in Debug
and Release; release-trace ownership tests (each value destroyed once); package builds.

**Negative:** every "Rejected" example of the design, plus: ambiguous overloads, `$n` nesting,
a trailing closure in a header, a closure capture in stage 1, divergent blocks in argument,
operand, element and nested positions, `--deny-warnings` with v1 and v2.

**Invariant:** for the corpus, the fuzz corpus and generated programs, *accepted by
`ashe check` implies accepted by clang and linked*. This catches the class of EXPR-01a.

**Matrix:** {block, `unsafe`, closure, `if`, `switch`, function body} × {initializer,
assignment, argument, operand, `return`, nested final value} × {`Int`, `String`,
`Array<String>`, struct, owned enum, `Future`, `Unit`} × {fall through, `return`, `break`,
`continue`, `throw`, failing `try`, trap}; async: `await` inside and before a value,
cancellation, failing sibling. ASan/UBSan, TSan for cancellation.

**Formatter and front end:** fmt idempotence and syntax-tree equivalence, with before/after
cases for operators, parentheses and leading-dot chains; `<` as comparison and as generic list
at line ends; replay cases with an `await` before a loop and only inside it; bounded
lexer, parser and format fuzzers.

**Performance:** identical IR for programs that use nothing new
(`research/experiments/a3_ir_audit`); IR bytes, frame size and build p50 with 1, 10, 50, 200
blocks and branches; `ashe check` latency with warning analyses on the existing fixtures;
closures add no allocation (allocation probe). macOS ARM64 and Linux CI.

## 5. Risks

| Risk | Mitigation |
| --- | --- |
| The same `{ ... }` means different things for `return` in a block and in a closure | Classification from syntax and expected type only (design §4.2); diagnostics say which one it read |
| A final expression silently becomes the return value | It must match the declared type; `Unit` functions never infer |
| D2 rejects outside code | Fix attached; pre-1.0; audit repeated at LINE-01 |
| `$n` hurts readability when nested | Inner brace owns its own `$n`; naming is always available |
| Closure work pulls in function types, ABI and captures | Staged cards; stage 1 captures nothing |
| A second JSON version to maintain | v1 frozen, one producer for both |
| Replay warning noise under strict mode | P3 |

## 6. Recommended order

1. EXPR-01a and FUT-FIX-01 (defects; no design needed).
2. DIAG-01 → DIAG-02 → FUT-01 → DIAG-03.
3. LINE-01 → RET-01.
4. BLOCK-01 → BLOCK-02 → UNSAFE-01.
5. IF-01 → SWITCH-01.
6. CLOSURE-01 → CLOSURE-02 → CLOSURE-03.
7. CHAIN-01 and PROP-01 after CORE-4.

Line rules come before every new brace form, so no later card has to redefine where an
expression ends. Each card is one PR, authorized separately.

## 7. Repository rules

Commits `c34fec9` and `2304e94` of this PR carry an AI co-author trailer, which `AGENTS.md`
forbids. History is not rewritten without the owner's authorization: **squash-merge with a
message without that trailer**. Later commits carry none.
