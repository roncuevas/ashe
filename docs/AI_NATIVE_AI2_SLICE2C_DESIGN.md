# AI-2 slice 2c: expression types (design)

**Status:** H1–H5 approved on 2026-12-28 (section 8). **2c is closed** (PR #136, section 10). It details section 7 of [`AI_NATIVE_AI2_SLICE2_DESIGN.md`](AI_NATIVE_AI2_SLICE2_DESIGN.md) under the approved E1–E6. Partial analysis is not authorized; [AI-3](AI_NATIVE_AI3_DESIGN.md) was decided later.

## 1. Scope

`ashe types` reports the type the analyzer gave to expressions written in one source file of the root package.

Excluded: the type of a name that is not an expression (a binding, parameter or field at its declaration), signatures (already in `symbols`), dependency, `Std` and generated files, and any answer for a program that does not compile.

## 2. The only source of types

`analyze` and `analyze_library` already return `Analysis.expression_types: HashMap<Span, Type>`. The query runs that gate today and drops the result (`ashe-query`, `check`). 2c keeps it.

- No recorder, no new analyzer state, no second inference. `check`, `build`, `symbols` and `references` take the same paths as today.
- The query never derives a type. If the analyzer has none for an expression, the answer is that there is none.

Read at `e118411`:

| Fact | Where | Consequence |
|---|---|---|
| A type is inserted once per expression that has one | `analyzer/expressions.rs`, end of `expression_type_expected`, and the negated literal above it | The map is the whole answer |
| Inferred-return probes run on a clone whose map is cleared | `analyzer/signatures.rs` | Probes leave nothing behind |
| Keys are global spans of the bundled source | `SourceFile.global_start` | Subtract it; no second lexing |
| A callee that names a function is not typed as an expression | `analyzer/calls.rs` | That position has no type |
| Aliases resolve to their target type | `analyzer/declarations.rs`, `resolve_type_alias` | The alias spelling is not reported |
| Generic bodies are analyzed with type parameters | `analyzer/generics.rs` | Report `T`, never a specialization |

An earlier probe (slice 2 design, section 2) saw no span inserted twice over the workspace tests. That supports span keys and does not prove it; criterion 3 asserts it.

## 3. Surface

As approved in E1 and H4:

```text
ashe types --format json <root> --file <path> --offset <byte>
ashe types --format json <root> --file <path> [--start <byte> --end <byte>] [--limit <count>]
```

```text
{ "schemaVersion": 1, "command": "types", "success": true,
  "total": 1, "truncated": false,
  "types": [ { "range": {"start","end"}, "location": {"line","column"},
               "type": "Array<Point>", "symbols": ["Pkg.main#struct:Point"] } ],
  "files": [ { "file", "sha256" } ] }
```

- Offsets are UTF-8 bytes of the file; ranges are half open, `[start, end)`. `file` is relative to the root.
- Order: `(range.start, range.end)` ascending. Of two expressions that start together the inner one comes first. No two entries have the same range.
- Without a selector: every typed expression of the file. The CLI sets no limit by default.
- `--start` with `--end`: the typed expressions that lie wholly inside `[start, end)`. An expression that only overlaps it is left out. A range that holds none answers an empty list. `start > end`, or one flag without the other, is a usage error.
- `--limit n`, `n >= 1`: the first `n` entries in that order. `total` is the number that matched before the limit and `truncated` says whether any was left out. Both are always present.
- `--offset`: the one typed expression with `start <= offset < end` that is shortest; syntax ranges nest, so it is the innermost, and a tie (not expected) takes the later start. If none contains the offset: `query.no_type_at_position`. It takes neither `--start`/`--end` nor `--limit`. A position therefore is never ambiguous.
- A file that is not a source file of the root package: `query.unknown_file`.
- Schema version 1, paths, fail-closed behaviour, no writes and no processes: as `references`.

Mandatory limits on context and transport are **not** set here. They must be defined before the query is exposed through MCP.

## 4. Type text and identity

The vocabulary is the one diagnostics use (H2), but the query has **its own formatter**: an exhaustive match over `Type`, so a reworded diagnostic cannot change the contract and a new variant does not compile until it has a spelling. Every spelling is fixed by a test.

```text
type     = "Int" | "Int8" | … | "UInt64" | "Float64" | "Bool" | "Char" | "String"
         | "Unit" | "Error" | "OverflowError" | "DivisionError" | "BoundsError"
         | "ArithmeticError" | "ConversionError"
         | name                               (declared struct or enum, or type parameter)
         | "Array<" type ">" | "Result<" type ", " type ">"
         | "Future<" type [", " type] ">"     (value, then error if it can fail)
         | "(" type {", " type} ")"
         | type "?"
```

`Unit` and `Future<…>` describe a type; source code cannot write them.

`symbols` lists the canonical ids of the declared structs and enums that compose the type, without duplicates, sorted bytewise. Built-in types and type parameters have none. An alias is resolved by the analyzer before the type is recorded, so neither its name nor its id appears.

Identities come from `Type`, never from the text (H3):

- **Declared structs and enums** carry the name the resolver built. `ashe-modules` exports the function that builds it (`canonical_name`, private today); the query applies it to the declarations it already lists and looks the `Type` name up in that map. The text uses the source name, so two declarations with one name differ only in `symbols`.
- **`ArithmeticError` and `ConversionError`** are enums of the compiler with no declaration and no id; they keep their name.
- **Synthetic `Result` enums** are rebuilt from `Analysis.synthetic_enums`, recursively.

A name that neither map explains is a bug: the query fails instead of printing it.

The CLI diagnostics print internal names today (for example, `argument 1 of \`__ashe.Eq.main.fn.f0\``). That is outside 2c.

## 5. Correctness criteria

1. Expected documents are written from the fixtures, not produced by the binary under test.
2. Every expression form of `ExpressionKind` has a fixture that states its type or states that it has none. A new form without one fails the test.
3. Over every compiling fixture, no span is inserted twice (debug assertion) and every reported range lies in its file on character boundaries.
4. No output contains `__ashe` or `__Ashe`.
5. Parentheses, string interpolation, `??`, `try`, `await`, task blocks and generic bodies have explicit cases, with CRLF and multibyte text.
6. `symbols`, `references`, `check` and `build` outputs are byte for byte unchanged.
7. A program with errors yields diagnostics and no types.

## 6. Cost

The analysis already runs, so the added work is filtering one file's spans, naming types and writing JSON. The output grows with the file, which matters for AI-3; bytes per fixture are reported.

Budgets, measured with the method of the G4 budgets, Release:

| Measurement | Limit |
|---|---|
| `check`, `build`, `symbols`, `references` against `main`, latency | +0.25 ms (small, medium), +0.50 ms (large): **gate suspended** while #133 is open |
| The same commands, peak RSS | +0.5 MiB |
| `types --offset` against `symbols` on the same package | +2 ms, +2 MiB |
| `types` of a whole file with 1,000 typed expressions against `symbols` | +5 ms, +4 MiB |

Suspending the 0.25 ms gate (H5) keeps its measurements, A/A controls and accumulated evidence: they are still taken and reported. An inconclusive result is not evidence that there is no regression. The G4 figures of 2b-2 were measured before #125 was merged into it.

## 7. Delivery

One pull request: `ashe-query` (selection and rendering), `ashe-cli` (command), `ashe-modules` (one function made public), tests, docs. No change to `ashe-semantics` behaviour is expected; needing one means this design is wrong and goes back to review. Partial analysis and AI-3 are not part of it.

## 8. Decisions

Approved on 2026-12-28.

| # | Decision |
|---|---|
| H1 | Expression types only. A declaration is not an expression and has no type here |
| H2 | The existing spellings, including `Unit` and `Future<…>`, as a documented and deterministic format that diagnostic wording cannot change |
| H3 | Type text plus the canonical ids of the symbols composing it, taken from semantic information, never parsed from the text |
| H4 | Whole-file queries without a mandatory limit in the local CLI, plus range selection and an optional limit; limits for MCP are defined before that exposure |
| H5 | The 0.25 ms gate is suspended while #133 is open; the other budgets and all evidence stay |

## 9. Results (2026-12-28)

- **Delivered:** `ashe types` as in sections 3 and 4. `ashe-semantics` gains only the debug assertion of criterion 3, made at the end of an analysis that reported no error: recovery from an error may type a span twice (a method on the wrong receiver does), so an assertion at each insertion panicked in debug builds where diagnostics were due. Review found it; a regression test covers it. `ashe-modules` also gets a one-line fix: `SourceFile::local_offset` overflowed in debug builds for an offset before the file.
- **Criteria:** `crates/ashe-cli/tests/symbols/types.rs` covers 1–5 and 7. For 6, 467 `check`, `symbols` and `references` comparisons against `main` at `5b50a58` over the repository's `.ashe` files gave no difference; `build` behaviour is covered by the existing suite.
- **Cost**, taken against `main` at `4e8eea0`, before #135 was merged into this branch and before the assertion moved; Release, macOS ARM64, shared host under load, Rust 1.100.1; files `results/ai2-slice2c-*` under `benchmarks/ai-native/`:

| Measurement | Result (paired median) | Limit |
|---|---|---|
| `types --offset` against `symbols` | -0.14 ms, +0.08 MiB | +2 ms, +2 MiB |
| whole file, 1,000 typed expressions, against `symbols` | +1.51 ms, +0.25 MiB | +5 ms, +4 MiB |
| `check`, `build`, `symbols`, `references` against `main`, RSS | at most +0.09 MiB | +0.5 MiB |

- The first version built a JSON tree of the whole answer and used +4.21 MiB on the whole-file case, over the limit; entries are now serialized one at a time.
- **Latency against `main`** (gate suspended, H5) is inconclusive: small `check` read +0.25 ms (95% interval +0.12 to +0.51), while the A/A intervals of `check` and `symbols` in the same session spanned -0.55 to +0.24 ms. It is not evidence that there is no regression.
- **Output size:** 461 bytes for one expression and 193,729 bytes for the 1,000-expression file, about 194 bytes per entry.
- **Outside 2c:** diagnostics can still print internal names such as `__ashe…`; the queries' own output does not.

### Final measurement before merge

`4fea779` against `main` at `5b50a58`, Release, load 4–13; files `results/ai2-slice2c-final-4fea779-*`. The measurements above are kept as taken.

| Measurement | Result (paired median) | Limit |
|---|---|---|
| `types --offset` against `symbols` | +0.04 ms, +0.05 MiB | +2 ms, +2 MiB |
| whole file, 1,000 typed expressions, against `symbols` | +1.31 ms, +0.20 MiB | +5 ms, +4 MiB |
| `check` RSS, large | +0.44 MiB; +0.45 MiB when repeated (95% interval +0.44 to +0.48) | +0.5 MiB |
| `references` RSS, large | +0.36 MiB | +0.5 MiB |
| every other RSS delta of the four commands | at most +0.20 MiB | +0.5 MiB |

- **Narrow margin.** The budget passes. In a separate 30-sample run with `/usr/bin/time -l` on the large `check` fixture, peak memory footprint rose 0.50 MiB and RSS 0.47 MiB; a build with `ashe-semantics` as in `main` rose 0.18 and 0.15. So about 0.3 MiB comes from recording repeated typing for the debug assertion, in Release too, where nothing reads it. Why a flag costs that much is not established. Compiling the flag only under `debug_assertions` is left as technical debt.
- **Latency** of the existing commands stays **inconclusive** (gate suspended, #133): large `check` read +0.29 and +0.24 ms; `build` paired medians ranged from -3.7 to +2.1 ms with intervals several ms wide. Neither is evidence that there is no regression.
- **Raw data** of all `ai2-slice2c-*` files was scanned: no user or host names, home paths, addresses or credentials; they hold timings, hashes, the OS version and temporary binary paths.

## 10. Closure

PR #136 was authorized at `4fea779` on the condition of repeated measurements and gates, and merged as `6f880d1` from head `aaa8607`, which adds only documentation and benchmark data. On that head CI, Fedora 44, the three fuzzers, GitGuardian and Codex passed with no open thread. The push runs on `6f880d1` passed. Accepted with it: the `local_offset` fix, the `ashe-ast` test dependency and the entry-by-entry serialization.
