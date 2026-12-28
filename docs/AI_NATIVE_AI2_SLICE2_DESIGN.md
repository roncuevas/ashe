# AI-2 slice 2: references and expression types (design proposal)

**Status:** approved on 2026-12-27 with the conditions below (decisions E1–E6, section 11). Phase 2a is **closed** (PR #114, squash commit `d012895`; section 14). Phase 2b is designed in [`AI_NATIVE_AI2_SLICE2B_DESIGN.md`](AI_NATIVE_AI2_SLICE2B_DESIGN.md), 2b-1 closed (PR #118); [phase 2b-2](AI_NATIVE_AI2_SLICE2B2_DESIGN.md) is closed (PR #126). Phase 2c is [closed](AI_NATIVE_AI2_SLICE2C_DESIGN.md) (PR #136). With it the functional scope of AI-2 is closed ([review](AI_NATIVE_AI2_REVIEW.md)); partial analysis is not part of it and stays unauthorized. AI-3 has an [approved design](AI_NATIVE_AI3_DESIGN.md), with only its snapshot delivery authorized.

## 1. Goal and non-goals

Answer, for the root package of a program that passes analysis:

- where a declaration is used;
- what a name at a source position refers to;
- the type the compiler gave an expression.

Non-goals: a second lexer, parser, resolver, type checker or ownership analysis; partial results for programs with errors; persistent identities across edits; call graphs, context selection (AI-3), MCP/LSP (AI-8), refactoring (AI-6); any change to diagnostics, lowering or generated code.

## 2. What the compiler has today

Read at `150d52d`.

| Fact | Where | Consequence |
|---|---|---|
| Top-level names are resolved by one function, `resolve_symbol`, before module spans are shifted | `ashe-modules/src/resolver/rewrite.rs` | A record taken there is exact and module-local |
| The bundled program carries canonical names; `SourceFile` maps global offsets back to files | `ashe-modules/src/resolver.rs` | Analyzer facts can be returned to files |
| `Analysis.expression_types: HashMap<Span, Type>` | `ashe-semantics/src/lib.rs` | Types exist already, keyed by global span |
| Locals, parameters, captures, enum cases, members and built-in calls are decided inside the analyzer and then discarded | `analyzer/expressions.rs`, `calls.rs`, `statements.rs` | These need recording; they cannot be re-derived without copying the rules |
| `analyze` returns either `Analysis` or errors | `ashe-semantics/src/lib.rs` | No partial facts exist |
| Binding patterns carry name spans; most other declarations and type names do not | `ashe-ast/src/lib.rs` | Name ranges need section 6 |
| Generic bodies are analyzed once; specializations only add call targets | `analyzer/generics.rs` | Report the generic declaration, never a specialization |

A probe over the workspace tests recorded 1,597,968 expression types with no span inserted twice. That supports span keys; it does not prove uniqueness, so section 9 asserts it.

## 3. Reusing the analysis

One rule: **the query never decides what a name means.** It only reads decisions recorded where the compiler already makes them.

1. **Resolver (top-level names).** `resolve_symbol` optionally appends `(module, span, namespace, target)`, and declarations export `canonical name -> (module, kind, name)`. The query must not parse `__ashe.` strings.
2. **Analyzer (everything else).** An opt-in recorder, off by default, appends `span -> target` at the points that already choose: identifier lookup, capture lookup, enum case, member access, call dispatch. `analyze` and `analyze_library` keep their signatures and behaviour; a new entry point turns recording on.
3. **Query.** `ashe-query` joins both records with the slice 1 `SymbolId` table and maps spans to files.

Constraints on the implementation:

- There is one resolver and one semantic analyzer. No second AST, parser, lexer or resolution engine.
- A query reports decisions the compiler took. It does not reconstruct them with heuristics.
- `symbols`, `references`, `types` and a future Ashe Context share one query engine in `ashe-query`: one load, one resolution, one analysis gate, one identity and location type.
- A new dependency needs a written justification.

Rejected alternative: an AST walk in `ashe-query` with its own scopes. It would be a second resolver, and the precedence rules below show it would disagree with the compiler.

### Precedence the record must follow

Measured with `ashe check`:

- `Color.red`, with `enum Color { case red }` and a local `const Color`, is the enum case. The local field is not reachable.
- With `fn f` and `const f = 2`, `f()` is rejected in a single file ("this value cannot be called as a function") and **accepted in a package, where it calls the function**, because the resolver rewrites callees without looking at locals.

The second row is a pre-existing difference between the two compiler paths, filed for CORE as issue #111. It also happens with a parameter named like the function. This line does not fix it.

**It does not affect the correctness of references.** In a package the resolver replaces the callee with the function's canonical name, which no local can have, so the analyzer can only resolve it to that function; `run` confirms that the function is what executes. A reference to the function is therefore the compiler's real decision. A fix that moves the decision must move the record with it. Tests assert agreement with `check` (accepted: the reference points to the function; rejected: no records) instead of pinning either behaviour.

## 4. Identity

- Top-level declarations: the slice 1 `SymbolId`, unchanged.
- Members (phase 2b): the owner's full `SymbolId` canonical text, which already includes its kind and any discriminator, then `.{member}`, with a member kind of `field`, `case` or `requirement` and a discriminator reserved for future overloads and always absent today. Overloads are not implemented.
- Locals, parameters and generic parameters: **snapshot-local**, `{enclosing declaration id}@{file}:{start}` of the defining name. They are valid only for the analyzed version, and the schema must say so. No shadowing exists within a scope chain, but sibling blocks reuse names, so the offset is required.
- Built-ins (`print`, `Int`, conversions): `builtin:{name}`, with no definition location.
- Targets in dependencies or bundled `Std` get the same `SymbolId` form although `ashe symbols` lists the root package only.

## 5. Provenance

Each definition and reference carries `file`, `range`, and an origin:

| Origin | Meaning |
|---|---|
| `source` | written in the root package |
| `generated` | under `Generated/`; a signature with a placeholder body |
| `dependency` | another package of the graph |
| `std` | bundled `Std` module |
| `builtin` | defined by the compiler |

References inside generated bodies are omitted: the bodies are placeholders, not behaviour. References **to** generated declarations are reported.

## 6. Name ranges

A reference range covers the name only.

- Identifiers, callees, enum targets, type names and struct literals: the expression or type span can open with parentheses and comments (`(f)()`, `(P)`), so the name is the first such token when the **existing** `ashe-lexer` reads the span.
- Members: the last token of the expression span.
- Conformances, constraints and declarations: the matching identifier token, found with the same lexer over the pristine source.

Adding name spans to the AST is the alternative. It changes a layer CORE owns, so it is not proposed unless the token lookup proves ambiguous.

## 7. Expression types

- Source: `Analysis.expression_types`, filtered to one root file.
- Rendering must map canonical names to source spellings and synthetic `__AsheResultN` enums to `Result<T, E>`, reusing the slice 1 signature renderer where possible. No internal name may reach output; a test enforces it.
- Inside generic functions the types mention type parameters.
- A position query returns the smallest expression containing the offset.

## 8. Surface and phases

```text
ashe references --format json <root> --symbol <id>
ashe references --format json <root> --file <path> --offset <byte>
ashe types      --format json <root> --file <path> [--offset <byte>]
```

Same rules as `symbols`: schema version 1 per command, root package, fail closed, relative paths, UTF-8 byte offsets, deterministic order, no writes, no processes. `symbols` output does not change.

Each response lists the `sha256` of every file it mentions, computed over the bytes the compiler consumed, not over a second read. It detects a changed snapshot. It does **not** prove authenticity. `sha2`, already pinned in the workspace for `ashe-cli`, becomes a dependency of `ashe-query` for this.

| Phase | Content | Compiler change |
|---|---|---|
| 2a | Top-level declaration references | resolver record only |
| 2b | Locals, parameters, members, cases, built-ins | analyzer recorder |
| 2c | Expression types | none beyond rendering |

Each phase is one pull request with its own gate.

### Phase 2a response (implemented)

```text
{ "schemaVersion": 1, "command": "references", "success": true,
  "target":     { "id", "file", "range": {"start","end"}, "location": {"line","column"}, "origin" },
  "references": [ { "file", "range", "location", "origin" } ],
  "files":      [ { "file", "sha256" } ] }
```

- Every `range` covers the name only. `references` excludes the declaration and is sorted by file and offset.
- `origin` is `source`, `generated`, `dependency` or `std`. A dependency file is `Dependencies/{package}/...`, a bundled one `Std/...`.
- Uses are those in the root package. Uses inside generated bodies and inside dependencies are omitted.
- Errors add `query.unknown_symbol` and `query.no_symbol_at_position`.
- The record is `ashe_modules::resolve_package_recording`, taken in `resolve_symbol`; `resolve_package`, which `check` and `build` call, records nothing.

A limit found while implementing: in a package, a binding's type annotation is not resolved, so `const p: P = ...` with a declared `P` fails with `semantic.unknown_type` although the same text passes as a single file. Such programs fail analysis, so the query answers nothing for them; it never omits a use silently. It is not fixed here.

### Phase 2a measurements

Implementation `c0c0541`..`5988ece` against `main` `8117365`; the `references` rows were measured again after the parenthesized-name fix,, macOS ARM64, 60 interleaved rounds, exact output, load 6–19 (`benchmarks/ai-native/results/ai2-slice2a-*-2026-12-27.json`). Deltas are paired medians, candidate minus baseline. **Correction (2026-12-27):** `ab_check_latency.py` read the load it records as `loadavg_before_run` after the measured rounds, so the load quoted here for `check`, `build` and `symbols` is the load at the end of each run, not at its start. These runs are not equivalent to later ones, which record both ends and are gated on the load at the start (slice 2b-2).

- Release `check`, `build` and `symbols` latency: every 95 % interval includes zero.
- Debug `build` and `symbols` latency: every interval includes zero. Debug `check` came out 0.7–0.8 ms lower, but an A/A run with an identical binary at another path showed +0.5 to +0.6 ms, so neither a speedup nor a sub-millisecond regression can be claimed or excluded there.
- Peak RSS with recording off is higher in some cases: Release `check` large +0.26 MiB (1.6 %), Release `symbols` +0.13 to +0.14 MiB, Debug `symbols` large +0.69 MiB (3 %). Debug `check` is slightly lower. The cause was not determined; the Release binary grew by 88 KB.
- Recording on (`references`) against off (`symbols`) on the same package: medium 4.82 against 4.80 ms p50 (Release). The documents differ, so larger fixtures are not comparable that way. Reference-dense fixture (2,000 uses, 430 KB): p50 26.8 ms and 16.4 MiB in Release, 121.8 ms and 18.0 MiB in Debug.



1. **Metamorphic rename.** Rename a declaration to a fresh name and apply it to exactly the reported references: the result passes `check` and reports the same references under the new id. Omitting a reference is **not** assumed to fail, since another binding of the old name can make the program compile; so this is not proof of completeness on its own.
   Direct checks complement it: hand-written expected target and range for every construct in the matrix, and the same targets the compiler resolves (canonical names in the resolved program).
2. Each reference target exists; no record points outside its file; ranges slice to the expected name.
3. Matrix, as far as Ashe supports each today: shadowing; imports; type aliases; `package` and private visibility; dependencies and `Std`; recipe v1 and v2 declarations; generics and constraints; foreign functions; name collisions across modules and namespaces; protocols and conformances; enum cases; labeled calls turned into struct literals; string interpolation; non-ASCII strings before a reference. Phase 2b adds `taskgroup` captures, optional binding, `for`, `catch` and tuple patterns.
4. Recording off: `Analysis` and diagnostics are identical to today's. Recording on: the same errors, in the same order.
5. A record key is unique across files, modules, generated code and generics: resolver records are `(module, module-local span)`, analyzer records use the global span of the bundled program. Tests assert that no key is recorded twice with a different target or type, over multi-module, dependency, generated and generic fixtures.
6. No output contains `__ashe` or `__Ashe`.
7. Programs with any load, resolution or analysis error produce the existing diagnostic and no records.
8. Determinism across runs, root spellings and host (macOS and Ubuntu; Fedora on `main`); no writes; no `ashe-ir` or `ashe-codegen-llvm` in the dependency closure.
9. Fuzz targets run if lexer or parser are touched. They are not expected to be.

## 10. Performance

- `ashe check` and `ashe build` must not pay for recording: interleaved A/B against `main`, Debug and Release, exact output, p50/p95, peak RSS and intervals, with an A/A control. No repeatable regression is acceptable without an explanation and approval.
- Latency and memory are reported with recording off and on.
- New commands: latency and RSS on the small, medium and large fixtures plus a reference-dense one, with output compared to an expected document not produced by the binary under test.
- Output size in bytes per fixture, because AI-3 budgets depend on it. No token saving is claimed without an agent campaign.
- No budget is approved in `docs/performance.md`; numbers are reported, and a repeatable `check` regression blocks the phase until explained or accepted.

## 11. Decisions

Approved on 2026-12-27.

| # | Decision |
|---|---|
| E1 | Two new commands, `references` and `types`; `symbols` version 1 is unchanged |
| E2 | Phase 2a alone first: references to top-level declarations |
| E3 | Member identity is owner identity plus member name, with room for overloads and none implemented |
| E4 | Local identifiers are valid only for the analyzed version |
| E5 | A `sha256` per file over the bytes the compiler consumed; change detection, not authenticity |
| E6 | The shadowing difference is issue #111 for CORE; not fixed here |

## 12. Compatibility with Ashe Context (AI-3)

Context selection needs stable declaration ids, reference edges, types at positions, name ranges, origins and a way to detect staleness (E5). This design provides them as data and selects nothing. A consumer must:

- key declarations on `id`, never on `file`, which is unstable for generated modules;
- treat local ids as valid only for the snapshot that produced them;
- treat `generated` definitions as signatures only;
- expect no answer for a program that does not compile. Answering during a broken edit needs partial analysis, which is a separate design.

CLI, MCP and LSP must call the same `ashe-query` functions.

## 13. Risks

- Recording points are spread over the analyzer, which CORE changes often (bit operators landed on 2026-12-27). A new expression form without a record would silently lose references; criterion 1 must run over every fixture so this fails in CI.
- Rendering types from internal names is the likeliest source of leaks; criterion 6.
- Whether the resolver rewrites generic constraint names has not been verified; 2a must check it first.

## 14. Phase 2a closure (2026-12-27)

Merged through PR #114. Post-merge CI (Ubuntu 24.04, Fedora 44) and the three fuzz targets on `d012895` passed. `ashe-lexer` and `sha2` were approved as dependencies of `ashe-query`, on the condition that the lexer only supplies ranges and never reconstructs a semantic decision.

Accepted limitations:

- **Memory.** With recording off, peak RSS was higher in some cases (Release `check` large +0.26 MiB, 1.6 %; Debug `symbols` large +0.69 MiB, 3 %). Cause not determined.
- **Latency.** Debug `check` could not be resolved below 1 ms on the measurement host (A/A +0.5 to +0.6 ms). This neither claims nor excludes a sub-millisecond change.
- **Completeness.** The metamorphic rename and the hand-written matrix cover the tested constructs; they do not prove that no use can be missing.
- **Defects followed, not fixed.** #111 (shadowed calls) does not affect correctness. #116 (binding annotations) makes affected packages fail analysis, so they get no answer.

Technical debt: name ranges are found by lexing each reference span. A future AST/CST (AI-4) should carry name spans and remove that repeated work.
