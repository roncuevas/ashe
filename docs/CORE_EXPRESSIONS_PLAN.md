# Implementation plan for the expression decisions

Status: plan for [`CORE_EXPRESSIONS_DESIGN.md`](CORE_EXPRESSIONS_DESIGN.md) (#241).
**Authorized: EXPR-01a and FUT-FIX-01 only**, once this document is merged and `main` is green;
each in its own PR, with regression tests, independent review and no new public behaviour, and
merged only with further authorization. Every other card needs individual authorization.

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
| AI-Native | New node kinds affect node handles and the AI-5 representations and printers. **Line breaks become meaningful**: the token bridge and one-line forms (AI-5.2a, in `main`) assume they are not |

**AI-Native and line breaks.** [`AI_NATIVE_AI5_2_DESIGN.md` §5.1](AI_NATIVE_AI5_2_DESIGN.md)
records that the lexer emits no line-break token, and the agent forms rebuild lines from node
starts. With D2, `const c = a` followed by a final `-b` written on one line means `c = a - b`.
Any lossless form must therefore keep the breaks that separate statements (at least before
`-`, `(`, `[` and `.`, and after `return`), and its equivalence check must compare syntax
trees. This is card AI-LINE, and LINE-01 is not done without it.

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
| EXPR-01a (**P1**, authorized) | Reject in semantics (or compile correctly) every program of evidence §1.1: diverging blocks in any position, nested ones, `Unit` bindings | none | `ashe check` rejects each invalid one with a source location; none reaches clang |
| FUT-FIX-01 (**P1**, authorized) | A program that creates a lazy future and contains no `await` passes `check` and fails to link (evidence §1.2) | none | builds and runs in Debug and Release; frame released |
| DIAG-01 | Diagnostic model: severity, related locations, notes, help, fixes; text output. Delivers A10 | #253 merged (same files) | errors unchanged in v1 |
| DIAG-02 | `--diagnostics json-v2`; update `validate_corpus.py`, `diagnostic-scaling/compare.py` and AI-Native to read it where wanted | DIAG-01 | v1 bytes identical on the corpus |
| DIAG-03 | `--deny-warnings` | DIAG-01, first warning | §7.3 of the design |
| LINE-01 | Line-break rules, diagnostics with fixes, formatter equivalence, audit re-run with the real parser | DIAG-01 for fixes | design §3 table; corpus unchanged |
| AI-LINE | Token bridge, layout printer, equivalence check and the `code` of AI-5.2b edits keep significant line breaks | with LINE-01 (same release) | corpus round-trips under the new rules |
| RET-01 | Implicit return for plain final expressions | LINE-01, EXPR-01a | design §5.2 |
| BLOCK-01 | Behaviour-preserving rename `UnsafeBlock` → `Block` | #244 merged (same files) | identical IR for the corpus |
| BLOCK-02 | Bare blocks: value and statement; divergent expressions in typing and definite return | BLOCK-01, LINE-01 | design §4.2, §4.4 |
| UNSAFE-01 | `semantic.unnecessary_unsafe`; migrate tests that use `unsafe` as a block | BLOCK-02, DIAG-01 | design §6; suite without warnings |
| IF-01 | `if` expression, including as a final value | RET-01, BLOCK-02 (same value blocks) | design §5.3 |
| SWITCH-01 | `switch` expression over enums (CORE-7 with the amended decision 10) | IF-01 | design §5.4 |
| FUT-01 | `semantic.future_replay`, `semantic.unused_future` | DIAG-01, FUT-FIX-01 | design §8; no false positive on loops or branches |
| CLOSURE-01 | Function types, non-capturing closures, all forms, `$n` (CORE-9 stage 1) | BLOCK-02, RET-01; CORE-3 for generic higher-order APIs | design §4.3 |
| CLOSURE-02 | Trailing closures | CLOSURE-01, LINE-01 | design §4.5 |
| CLOSURE-03 | Borrowing captures (CORE-9 stage 2) | CLOSURE-01 | non-escape proven; decision 9 |
| CHAIN-01 | Leading-dot chains over methods | LINE-01, CORE-4, CORE-11 | design §3.2 |
| PROP-00 | Stored `var`/`const` fields (parser, immutability, formatter, AI-Native) | the bare `name: Type` question | design §5.5 |
| PROP-01 | Read-only computed `var` properties | CORE-4 receiver, RET-01, PROP-00 | design §5.5 |
| PROP-02 | Compile-time computed `const` properties | constant-evaluation design (not written), PROP-00 | run-time dependencies rejected in semantics; no getter emitted |

P1 for the two defect cards: the compiler accepts programs it cannot build. Neither is
unsafe at run time, and neither depends on this design, so they can be authorized first.

Literal `case` patterns remain CORE-8. Warnings in the later phase get one card each.

### Dependencies on active work

Checked on 2027-01-01 against `main` `defa37f`; re-check before starting a card.

| PR | Overlap |
| --- | --- |
| #238 CORE-3c-3.3 (merged) | Added diagnostics in CLI and semantic `diagnostics.rs` and `analyzer/`; DIAG-01 starts from it. EXPR-01a edits the same semantic area |
| #243 AI-5.2b (merged) | Splices the sender's `code` and lays it out with the 5.2a printer: code sent on one line can merge statements under D2 (AI-LINE), and new node kinds need handles |
| #244 #207 step 2 (open) | Edits `function_expressions.rs`, other codegen files and `CONCURRENCY.md`: BLOCK-01 starts after it, and EXPR-01a and FUT-FIX-01 must check it before touching codegen |
| #245 package RSS, #246 AI-5.2c design (merged) | No code overlap; AI-5.2c representations must keep significant line breaks once LINE-01 exists (AI-LINE) |
| #253 CORE-3c-3.4 (open) | Edits CLI and semantic `diagnostics.rs`, `analyzer/` and `DIAGNOSTICS.md`: DIAG-01 starts after it, and EXPR-01a must check it before touching semantics |
| #254 loader perf (open) | No shared design area |
| #255 AI-5.2c-1 (open) | Agent representation, codec and layout printer: AI-LINE covers them |
| IO3 | Keeping the `await` model means no change for HTTP futures. Its provisional limits bound concurrent use (§4.2) |
| A3 / A4 | Value blocks and branches add exit paths to A3's matrix; A4 verifies that no `Unit` value slot is emitted |

## 3. Compatibility with existing code

| Change | Existing programs |
| --- | --- |
| Line breaks (D2) | Programs that split an operator across lines, or continue a line with `(`/`[`, stop compiling or change meaning |
| `return` followed by a line break (D2) | Today `return`, newline, `7` returns 7. It becomes a bare `return` and an unreachable `7`: a compile error in a value function (`missing return value`), and in a `Unit` function a following `Unit` call stops running, reported as unreachable |
| Braces, `$n`, `fn` literals, trailing closures | Syntax errors today, except a brace on the line after a call, which stays a block |
| Stored `var`/`const` fields (P4) | `var`/`const` in a struct body is a syntax error today. Bare fields are unchanged unless the owner decides otherwise |
| Implicit return (D4) | Only programs rejected today can start to compile |
| `if`/`switch` as values | Statement forms unchanged |
| Warnings | Exit status and v1 JSON unchanged without `--deny-warnings`; text output gains warnings on stderr |
| `Future` | Unchanged |

**Audit of D2** with the real lexer and parser
([tool](research/experiments/line_break_audit)), sources equal to `main` `64213d1`:

```sh
mkdir /tmp/audit-in && python3 -I docs/research/experiments/line_break_audit/extract.py /tmp/audit-in
cargo run --manifest-path docs/research/experiments/line_break_audit/Cargo.toml \
    --target-dir /tmp/audit-target -- /tmp/audit-in/*
```

Run on commit `7a17be5` (`main` `b0bb09b` merged into this branch); the extractor prints the
commit it reads. It is a **filtered sample**, not a proof of compatibility:

| Step | Count |
| --- | --- |
| `.ashe` files, Rust files scanned | 107, 381 |
| Rust literals skipped: no line break (cannot be affected) | 20,902 |
| Rust literals skipped: with line breaks but no `fn`/`struct`/`enum`/`protocol` | 1,383 |
| Distinct sources extracted | 962 |
| Did not parse, not analysed (negative tests, `format!` templates, fragments) | 190 |
| Analysed, with 7,220 line breaks between tokens | 772 |

One hit, a false positive (`[2]` as the statement after an `if` block). In the analysed
sources no program ends or starts a line with an operator outside parentheses, calls or
indexes across lines, or puts a `return` value on the next line.

Also not seen: generated sources, literals written with `\n` escapes that fail the same
filters, and code outside the repository. The tool applies the design's rules to today's
tokens, so it must be repeated with the LINE-01 parser.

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

**Line breaks:** every rule of design §3, including `return` followed by an expression on the
next line in value and `Unit` functions.

**Formatter and front end:** fmt idempotence and syntax-tree equivalence, with before/after
cases for operators, parentheses and leading-dot chains; `<` as comparison and as generic list
at line ends; replay cases with an `await` before a loop and only inside it; bounded
lexer, parser and format fuzzers.

**Performance:** identical IR for programs that use nothing new
(`research/experiments/a3_ir_audit`); IR bytes, frame size and build p50 with 1, 10, 50, 200
blocks and branches; `ashe check` latency with warning analyses on the existing fixtures;
closures add no allocation (allocation probe). macOS ARM64 and Linux CI.

### 4.1 Future scenarios (D7)

"Today" was executed on `64213d1` with `Int` results unless stated.

| Scenario | Today | Test asserts |
| --- | --- | --- |
| 1,000 independent futures, different inputs | runs (array of futures drained by index) | each result matches its input; every frame released |
| 1,000 independent futures, equal inputs | runs | 1,000 executions, not one; no shared result |
| Repeated `await` on one `Copyable` future | runs | body ran once; `future_replay` |
| Owned non-`Copyable` results | not run at scale | consumed once; second `await` rejected; dropped once |
| Futures created in loops | runs, awaited in the same iteration | no accumulation of frames |
| `task` or `async const` that stays pending across loop iterations | unsupported (`UnsupportedAsyncSyntax` for `task`) | depends on dynamic children |
| Never awaited | link failure without any `await` (FUT-FIX-01); runs otherwise | builds, never runs the body, releases the frame and its arguments |
| Move and destruction | move then use is rejected | one owner; destroyed once on every exit |
| Resources after completion | not measured | live allocations and provider permits return to baseline |
| Structured concurrency and cancellation | external cancellation unsupported; `return` with a value out of a `taskgroup` in a sync function gives `UnsupportedAsyncSyntax` | siblings cancelled and cleaned; no orphan |
| No contamination between instances | covered by the first two rows for `Int` | repeat with `String`, `Array`, struct and typed errors, shuffled completion |
| Large buffers | not measured | replay does not duplicate the buffer (allocation probe and peak RSS); copies counted for 1 KiB and 1 MiB |

Run in Debug and Release with ASan/UBSan, and TSan where wakes are external. No runtime check
is added to produce a warning.

### 4.2 Reference scenario: 1,000 image downloads

Three variants: sequential, unbounded concurrent and bounded concurrent. Measure results per
URL, failures, peak RSS, buffer copies, live futures and permits after completion.

It **cannot be written today**: there is no public HTTP or `Bytes` API, children cannot be
declared in a loop, and external cancellation is unsupported. IO3's provisional limits
([HTTP design](IO3_B2_BYTES_HTTP_API_DESIGN.md)) are 32 requests per runtime, 128 per
process and 1 MiB per response, so an unbounded variant must report exhausted capacity, not
queue silently, and a bounded one needs a limit of 32 or less.

Possible future surfaces, **not approved, with no syntax or implementation decided**:

```ashe
taskgroup(limit: 20) {
    for url in urls {
        task {
            const image = await downloadImage(url)
            saveImage(image)
        }
    }
}

const images = await urls.concurrentMap(limit: 20) {
    await downloadImage($0)
}
```

They belong to the concurrency roadmap with IO, not to EXPR or D7, and nothing here depends on
them. The current limits are not assumed to be defects: their reasons, costs and alternatives are
to be studied with IO. Before either is designed: the approved v0.4 direction already has `parallelMap` and
`parallel(workers: N)` for CPU work ([`CONCURRENCY.md`](CONCURRENCY.md)), so bounded I/O
concurrency must be reconciled with those names; the second also needs async closures (P6),
methods on collections (CORE-4, CORE-11) and a rule for partial failure and result order.

## 5. Risks

| Risk | Mitigation |
| --- | --- |
| The same `{ ... }` means different things for `return` in a block and in a closure | Classification from syntax and expected type only (design §4.2); diagnostics say which one it read |
| A final expression silently becomes the return value | It must match the declared type; `Unit` functions never infer |
| D2 rejects outside code | Fix attached; pre-1.0; audit repeated at LINE-01 |
| `$n` hurts readability when nested | Inner brace owns its own `$n`; naming is always available |
| Closure work pulls in function types, ABI and captures | Staged cards; stage 1 captures nothing |
| A second JSON version to maintain | v1 frozen, one producer for both |
| Replay warning noise under strict mode | Accepted (P3); per-code level can be added in the registry |
| Agent forms lose statement boundaries | AI-LINE ships with LINE-01 |

## 6. Recommended order

1. EXPR-01a and FUT-FIX-01 (defects; no design needed).
2. Diagnostic infrastructure: DIAG-01.
3. DIAG-02 (JSON v2) → FUT-01 (the first warnings) → DIAG-03 (strict mode needs a warning).
4. LINE-01 with AI-LINE.
5. RET-01.
6. BLOCK-01 → BLOCK-02.
7. UNSAFE-01.
8. IF-01 → SWITCH-01.
9. CLOSURE-01 → CLOSURE-02 → CLOSURE-03.
10. CHAIN-01 and PROP-00 → PROP-01 after CORE-4; PROP-02 after constant evaluation.
11. Async closures and later optimizations, not planned as cards yet.

The order may change on technical evidence or real dependencies. Line rules come before every new brace form, so no later card has to redefine where an
expression ends. Each card is one PR, authorized separately.

## 7. Repository rules

Commits `c34fec9` and `2304e94` of this PR carry an AI co-author trailer, which `AGENTS.md`
forbids. History is not rewritten without the owner's authorization: **squash-merge with a
message without that trailer**. Later commits carry none.
