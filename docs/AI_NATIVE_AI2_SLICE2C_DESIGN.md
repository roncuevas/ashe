# AI-2 slice 2c: expression types (design proposal)

**Status:** proposed, for review. **Not authorized and not implemented.** It details section 7 of [`AI_NATIVE_AI2_SLICE2_DESIGN.md`](AI_NATIVE_AI2_SLICE2_DESIGN.md) under the approved E1–E6. Partial analysis and AI-3 are not authorized.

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

As approved in E1:

```text
ashe types --format json <root> --file <path> [--offset <byte>]
```

```text
{ "schemaVersion": 1, "command": "types", "success": true,
  "types": [ { "range": {"start","end"}, "location": {"line","column"},
               "type": "Array<Point>", "symbols": ["Pkg.main#struct:Point"] } ],
  "files": [ { "file", "sha256" } ] }
```

- Without `--offset`: every typed expression of the file, sorted by `(start, end)`.
- With `--offset`: the smallest typed expression containing the byte, as a list of one. If none contains it: `query.no_type_at_position`.
- A file that is not a source file of the root package: `query.unknown_file`.
- Schema, ordering, paths, offsets, fail-closed behaviour, no writes and no processes: as `references`.

## 4. Rendering

The text is what diagnostics already print (`Display for Type`): `Int`, `UInt8`, `Array<T>`, `(A, B)`, `T?`, `Unit`, `Future<T>`, `Future<T, E>`.

`Display` prints internal names for two cases, which the query maps before printing:

- **Declared structs and enums** appear as `__ashe.<package>.<module>.<kind>.<name>`. The query never parses that string. `ashe-modules` exports the function that builds it (`canonical_name`, private today), and the query applies it to the declarations it already lists to build `canonical name -> record`. The text uses the source name; `symbols` carries the ids, so two declarations with one name stay distinct.
- **Synthetic `Result` enums** (`__AsheResultN`) are rebuilt from `Analysis.synthetic_enums` as `Result<T, E>`, recursively.

A name that neither map explains is a bug: the query fails instead of printing it.

The CLI diagnostics print these internal names today (for example, `argument 1 of \`__ashe.Eq.main.fn.f0\``). That is outside 2c.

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

Proposed budgets (H5), measured with the method of the G4 budgets, Release:

| Measurement | Limit |
|---|---|
| `check`, `build`, `symbols`, `references` against `main` | +0.25 ms (small, medium), +0.50 ms (large); RSS +0.5 MiB |
| `types --offset` against `symbols` on the same package | +2 ms, +2 MiB |
| `types` of a whole file with 1,000 typed expressions against `symbols` | +5 ms, +4 MiB |

The A/A control has failed in several sessions without an established cause. 2c should not be gated on a 0.25 ms limit until that is settled.

## 7. Delivery

One pull request: `ashe-query` (selection and rendering), `ashe-cli` (command), `ashe-modules` (one function made public), tests, docs. No change to `ashe-semantics` is expected; needing one means this design is wrong and goes back to review.

## 8. Decisions requested

| # | Proposal | Alternative |
|---|---|---|
| H1 | Report only expressions; declaration names have no type | Record binding types, which needs an analyzer change |
| H2 | Use the diagnostic spellings, including `Unit` and `Future<…>`, which source code cannot write | Another vocabulary, which would be a new public spelling |
| H3 | `type` as text plus `symbols` ids | A structured type tree: larger schema, no consumer yet |
| H4 | Whole-file answer without `--offset`, unbounded | Require `--offset`, or a limit with truncation |
| H5 | The budgets of section 6 | Report without gating |
