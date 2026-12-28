# AI-2 slice 2c: expression types (design)

**Status:** H1–H5 approved on 2026-12-28 (section 8). Implementation is **authorized** in its own pull request, which is not to be merged without authorization; it is **not implemented** yet. It details section 7 of [`AI_NATIVE_AI2_SLICE2_DESIGN.md`](AI_NATIVE_AI2_SLICE2_DESIGN.md) under the approved E1–E6. Partial analysis and AI-3 are not authorized.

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

One pull request: `ashe-query` (selection and rendering), `ashe-cli` (command), `ashe-modules` (one function made public), tests, docs. No change to `ashe-semantics` is expected; needing one means this design is wrong and goes back to review. Partial analysis and AI-3 are not part of it.

## 8. Decisions

Approved on 2026-12-28.

| # | Decision |
|---|---|
| H1 | Expression types only. A declaration is not an expression and has no type here |
| H2 | The existing spellings, including `Unit` and `Future<…>`, as a documented and deterministic format that diagnostic wording cannot change |
| H3 | Type text plus the canonical ids of the symbols composing it, taken from semantic information, never parsed from the text |
| H4 | Whole-file queries without a mandatory limit in the local CLI, plus range selection and an optional limit; limits for MCP are defined before that exposure |
| H5 | The 0.25 ms gate is suspended while #133 is open; the other budgets and all evidence stay |
