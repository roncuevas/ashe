# AI-2 integration contract: `ashe symbols` (schema version 1)

**Status:** approved by the CORE owner on 2026-12-25 for decisions 1–7 in section 12. This document is the single specification for AI-2 slice 1. It supersedes every earlier version of this file.

- Phase 0a (loader extraction, no behavior change): merged to `main` through PR #73 (merge commit `e78307a87`). Adds `load_project_sources` and `LoadedProject` for queries.
- PR #79 (package collision rules, merge commit `56b62c0`): packages now reject `fn` with `foreign fn` and `protocol` with `typealias` of one name, with `module.duplicate_declaration`, as a single file does. Section 4 describes the merged rules.
- Slice 1 (`ashe symbols --format json <package-root>`): merged to `main` through PR #78 (squash commit `42bfc23`), in the `ashe-query` crate and the CLI. Corrections found while implementing it are in section 13.
- Phase 0b (generated-module listing): **closed**. Merged through PR #104 (squash commit `150d52d`); post-merge CI (Ubuntu 24.04, Fedora 44) and the three fuzz targets passed. Decisions D1, D2a and D3 are in section 12; accepted limitations are in section 14.
- Slice 2 (references and types): design in [`AI_NATIVE_AI2_SLICE2_DESIGN.md`](AI_NATIVE_AI2_SLICE2_DESIGN.md). Phase 2a (top-level references, `ashe references`) is **closed** through PR #114 (`d012895`); phase 2b is [designed](AI_NATIVE_AI2_SLICE2B_DESIGN.md); 2b-1 (parameters and locals) is closed through PR #118 (`69bbc5f`); [phase 2b-2](AI_NATIVE_AI2_SLICE2B2_DESIGN.md) is closed through PR #126 (`e118411`); 2c (expression types, `ashe types`) is closed through PR #136 (`6f880d1`), which closes the functional scope of AI-2 ([review](AI_NATIVE_AI2_REVIEW.md)).
- No grammar, AST, `Analysis`, or diagnostic code changes in slice 1.

## 1. Goals and non-goals

`ashe symbols --format json` lists the top-level declarations of a package with stable identities, visibility, signatures, and source locations. It is read-only, runs no external process, never writes `Package.lock`, and never lowers to IR or LLVM.

Non-goals for slice 1: references, expression types, members (enum cases, struct fields, protocol requirements), overloads, and any partial output.

## 2. Pipeline

```
ashe_loader::load_project_sources(root, LockPolicy::Ignore, generated)  -- file reads only; returns LoadedProject
  -> LoadedProject::modules()                                              -- pristine ModuleSource.program per module
  -> LoadedProject::clone().resolve()                                      -- resolution gate on a copy; original modules untouched
  -> ashe_semantics::analyze / analyze_library                   -- semantic gate
  -> declarations(pristine programs)                             -- read-only AST walk
  -> identities, signatures, ranges, locations                   -- sorted, rendered
  -> JSON on stdout (success) or diagnostic envelope on stderr (failure)
```

Rules:

- Names, signatures, and spans come from the **pristine** per-module programs that `LoadedProject` keeps until `resolve` consumes them. The CLI path calls `load_project`, which resolves the same value without copies, so queries pay for a clone only when they need one. The resolver rewrites declaration names to `canonical_name` in the bundled program and shifts spans to global offsets (`crates/ashe-modules/src/resolver.rs`). The bundled program is used only for the semantic gate.
- Spans are file-local in the pristine programs. `range` is relative to the file.
- The query never calls `ashe_ir::lower`, `ashe_codegen_llvm`, `clang`, `dsymutil`, or any process. A test asserts that `cargo tree -p ashe-query -e normal` contains neither `ashe-ir` nor `ashe-codegen-llvm`.
- The query writes nothing. `LockPolicy::Ignore` neither reads nor writes `Package.lock`. A test compares the lockfile and the whole tree before and after the query.
- Fail closed: if loading, resolution, or analysis reports any error, the query prints the existing diagnostic envelope on stderr and exits 1. It prints no symbol list.
- The semantic gate is `ashe_semantics::analyze`, the same call `ashe check` makes for a package, with one exception: the missing `fn main()` error is dropped, so a library package can be listed (section 13). `ashe check` also runs IR lowering after analysis; `symbols` does not. A package that passes analysis but fails lowering is therefore listed by `symbols` and rejected by `check`. This is a deliberate limit of the gate, not a parity guarantee.

## 3. Loader and dependency decisions

- Crate `ashe-loader` (approved), depending on `ashe-modules`, `ashe-package`, and `ashe-parser`. No new external dependency. Measured closures: `ashe-package` → `ashe-lexer`; `ashe-parser` and `ashe-modules` → `ashe-ast`, `ashe-lexer`; `ashe-semantics` → `ashe-ast`. None reaches `ashe-ir` or `ashe-codegen-llvm`.
- `LoadedProject` (phase 0a, PR #73): `load_project_sources` returns the unresolved modules; `resolve(self)` consumes them. This is how the query reads the original AST without extra work on the CLI path.
- `LockPolicy { Write, Verify, Ignore }` (approved). The CLI computes the policy from the command exactly as before: `command != "check" || locked` selects a lockfile action, `--locked` selects `Verify`, otherwise `Write`; `check` without `--locked` selects `Ignore`. The loader never compares command names.
- `LoadError` is structured and prints nothing. The CLI maps each variant to the output it printed before, so the existing diagnostics are byte-identical.
- Bundled `Std` modules (`Math`, `Text`, `Collections`) move with the loader to `crates/ashe-loader/std/` (approved).
- Generated-module discovery (Rust-API and bridge recipes) stays in the CLI behind the composition hook that `check` uses (D1). Move it only when a second consumer exists. Process-running code (`cargo`, `rustup`) is never part of the query.
- The loader calls the hook for the root package only, as for `check`. Recipes in direct or transitive dependencies are ignored by both commands (D2a); importing a module they would generate fails with `module.unknown_import`.
- Discovery verifies the generated files against their recorded hashes and hands consumers the hashed bytes; the `.ashe`, `.asheffi` and generation record are not interpreted from a second read. The hashes detect accidental or partial modification. They do **not** prove authenticity: whoever can write a generated file can rewrite its recorded hash.

## 4. Declarations and collision rules

The compiler checks names in three namespaces. The matrix below was checked by hand against `ashe check` on 2026-12-26 with a debug build of PR #73. Each row must become a regression test before slice 1 merges; none exists yet.

The codes below are for a **single file**. Package modules use the rules in "Package modules" that follow the table.

| Kind | Namespace | Diagnostic code on collision (single file) |
|---|---|---|
| `function` | value | `semantic.duplicate_function` |
| `foreign_function` | value | `semantic.duplicate_function` (with a `fn` in the same module); two foreign symbols with one name emit both `semantic.duplicate_foreign_symbol` and `semantic.duplicate_function` |
| `struct` | type | `semantic.duplicate_struct` |
| `enum` | type | `semantic.duplicate_enum` (enum with enum); `semantic.duplicate_struct` (enum with struct) |
| `typealias` | type and protocol | `semantic.duplicate_type_alias` with a struct, enum, another alias, or protocol of the same name |
| `protocol` | protocol | `semantic.duplicate_protocol_declaration` |

Rules that follow from the matrix:

- Types (`struct`, `enum`, `typealias`) conflict with one another in one module, including a clash with a built-in type name (`struct Int` is rejected with `semantic.duplicate_struct`).
- A `typealias` also conflicts with a `protocol` of the same name (`protocol P` with `typealias P` is rejected with `semantic.duplicate_type_alias`).
- Functions and foreign functions conflict with one another (one value namespace). Repeated base names are rejected, so overloads are not listed.
- Protocols conflict only with protocols and with type aliases. `protocol P` with `struct P`, `enum P`, or `fn P` is accepted.
- Cross-namespace pairs are accepted: `struct P` with `fn P`, `enum P` with `fn P`, `typealias P` with `fn P`, `foreign fn f` with `struct f`, `protocol P` with `struct P`, `protocol P` with `enum P`, `protocol P` with `fn P`.

Therefore one module can contain `struct Point` and `fn Point`. Identity must separate them by kind.

### Package modules

In v0.5 one source file is one module (`docs/PACKAGES_AND_MODULES.md`). A module never spans several files, so:

- The same name in two files of one package is **not** a collision. The files are different modules. `fn f` in `main.ashe` with `foreign fn f` in `other.ashe` is valid, and so is `protocol P` in one module with `typealias P` in another.
- Within one file, a package applies the same collision rules as a single file, and reports `module.duplicate_declaration` instead of `semantic.duplicate_*`. The resolver emits this code for every package collision, so one code covers the package path.
- Two pairs are rejected in packages only since PR #79, which makes the package path match the single-file rules: `fn` with `foreign fn` of one name, and `protocol` with `typealias` of one name, in either order. Packages that declared one of these pairs before PR #79 no longer compile. The single-file behavior is unchanged.
- A foreign function is private to its module, like a private `fn`. From another module, `g()` after an import reports `module.inaccessible_symbol`, and without an import it reports `semantic.unknown_function`. Two modules that declare one C symbol still report `semantic.duplicate_foreign_symbol`; whether they may share one is an open decision.
- A reserved builtin type name declared as `struct`, `enum`, or `typealias` (`Int`, `UInt8`, `Float64`, `Bool`, `Result`, `Error`, and the other names in `ashe_ast::reserved`) gets the single-file code in a package too: `semantic.duplicate_struct`, `semantic.duplicate_enum`, or `semantic.duplicate_type_alias`. A package does not report `semantic.recursive_struct` for such a declaration; a genuinely recursive struct still does.
- A reserved builtin protocol name (`Copyable`, `Equatable`) gets `semantic.unsupported_protocol` in a package too.
- Not decided, and unchanged in both forms: `protocol Int` and `fn Int` (and the other builtin type names used as protocol or function names) are accepted. Changing that policy requires an explicit decision.

## 5. Identity

Structured form (Rust, in `ashe-query`):

```text
SymbolId {
    package: String,          // ModuleId.package, never a path
    module: Vec<String>,      // ModuleId.logical_path, non-empty
    namespace: Namespace,     // value | type | protocol
    kind: Kind,               // function | foreign_function | struct | enum | typealias | protocol
    name: String,             // declared identifier
    discriminator: Option<String>,  // reserved for overloads; always None in v1
}
```

Canonical text: `{package}.{module joined by '.'}#{kind}:{name}`, with the discriminator appended as `({...})` only when present. In v1 it is always absent.

Examples: `ModulesBasic.Geometry.Point#struct:Point` and `ModulesBasic.Geometry.Point#function:Point` are different symbols.

Canonical text appends `(discriminator)` only when `discriminator` is present. The field is part of `SymbolId`, is always `None` in schema version 1, and is never printed in v1 output.

Uniqueness: identifiers cannot contain `.`, `#`, `:`, or `(`, package names are normalized to `[A-Za-z0-9_]`, and `(kind, name)` is unique within a module by section 4. The canonical text is therefore unambiguous. Tests must assert uniqueness across the matrix.

## 6. Listed declarations and visibility

| Kind | Source | `visibility` value |
|---|---|---|
| `function` | `Program.functions` | AST `Visibility` as `private`, `package`, or `public` |
| `foreign_function` | `Program.foreign_blocks[].functions` | `null` (the AST has no visibility for foreign functions) |
| `struct` | `Program.structs` | AST `Visibility` |
| `enum` | `Program.enums` | AST `Visibility` |
| `typealias` | `Program.type_aliases` | AST `Visibility` |
| `protocol` | `Program.protocols` | AST `Visibility` |

`typealias` has namespace `type` in the output. Section 4 says the alias "occupies type and protocol", but schema version 1 gives each record exactly one namespace. The namespace field records the type role; the conflict with a protocol of the same name is enforced by the compiler and is part of the collision matrix (section 13).

Not listed in v1: imports (they define no name), enum cases, struct fields, protocol requirements, and any declaration nested in a function body.

### Generated declarations

The root package's generated modules are listed like any other module. A symbol is generated when its `file` starts with `Generated/`; schema version 1 has no other marker.

**Their bodies are placeholders, not behaviour.** A generated `.ashe` function declares a signature for an adapter. Its body only satisfies the type checker (`throw <Error>.<case>` in recipe v1, a `return` of a default value, or an empty body, in recipe v2); `build` replaces the call with the foreign adapter described by the `.asheffi` metadata. A consumer, including a future Ashe Semantic or Ashe Context view, must treat a `Generated/` declaration as a signature only: it must not summarize, execute or reason from its body, call graph or thrown values. `abi` and `library` are `null` for these records, so they do not identify the adapter.

Across regeneration `id`, `package`, `module`, `name`, `kind` and `namespace` are stable while module and names are unchanged, and `signature` and `visibility` while the bound signatures are unchanged. `file` is **not** stable, because it contains the recipe identity (v1) or the recipe identity and generation fingerprint (v2); `range` and `location` follow the generated text. Consumers key on `id`.

### What read-only and parity mean

The query writes nothing and starts no process. This is **not** a filesystem isolation guarantee: the package chooses which dependency paths are read, and a linked `Sources/` is followed (issues #100 and #102).

Parity with `check` covers discovery, loading, module resolution and semantic analysis. It does not cover IR lowering, adapter injection, LLVM or linking, so `check` can reject a package that `symbols` lists.

## 7. Signature rendering

Signatures are rendered from the AST, never from source text, so comments and formatting cannot change them. `signature` is `null` for types, protocols, and aliases.

Form for functions: `[async ]fn NAME[<GENERICS>](PARAMS)[ throws E][ -> T]`

- `PARAMS`: `LABEL NAME: MODE TYPE`, separated by `, `. `LABEL` is the external label, or `_` when the AST label is `None`. `MODE` is always written: `borrow`, `borrow mutable`, `own`, or `copy`. The AST cannot tell an omitted mode from `borrow` (its default), so the canonical form always writes it.
- `GENERICS`: `T` or `T: A & B` for each type parameter, separated by `, `.
- `TYPE`: `Name` or `Name<Arg, ...>` for named types, `(A, B)` for tuples, and a `?` suffix when the type is optional.
- `throws E` comes before `-> T`, following the specification form `throws JsonError -> String`. A `-> T` clause is omitted when there is no return type.

Foreign functions use the same form for the declaration. The ABI and library come from the enclosing block and are reported as fields `abi` and `library` (both strings), not in the signature.

Export attributes (`@export`) are not part of v1. They are omitted from the schema and can be added later as an additive field.

Example renderings from the fixture (section 9): `fn manhattan(_ point: borrow Point) -> Int` and `fn origin() -> Point`.

## 8. Output schema (version 1)

```json
{
  "schemaVersion": 1,
  "command": "symbols",
  "success": true,
  "symbols": [ /* SymbolRecord, sorted */ ]
}
```

`SymbolRecord`:

| Field | Type | Rule |
|---|---|---|
| `id` | string | canonical text (section 5) |
| `package` | string | package identity |
| `module` | string | logical module path joined with `.` |
| `namespace` | `"value" \| "type" \| "protocol"` | section 4 |
| `kind` | string | section 4 |
| `name` | string | declared name |
| `visibility` | `"private" \| "package" \| "public" \| null` | section 6 |
| `signature` | string \| null | section 7 |
| `abi`, `library` | string \| null | non-null only for `foreign_function` |
| `file` | string | path relative to the package root, `/` separators |
| `range` | `{ "start", "end" }` | half-open UTF-8 byte offsets in `file` |
| `location` | `{ "line", "column" }` | one-based; column counts Unicode scalar values; the location of `range.start` |

JSON object keys are emitted in alphabetical order, as the serializer sorts them. Section 8 specifies the fields and their types, not an order, so the output is valid, deterministic, and matches the schema. The worked example in section 9 shows a different key order, which is not normative.

Rules: relative paths only; byte-identical output for the same source across runs and hosts; sort order `(package, module, file, range.start)`; `range` is the AST `span` of the declaration, unmodified.

Measured fact (PR #73 test): the AST `span` of a declaration starts at its declaration keyword (`struct`, `fn`), after the visibility modifier. The visibility is reported in its own field, not in `range`.

## 9. Worked example (hand-computed)

Source: `benchmarks/ai-native/corpus/project/modules_basic/Sources/Geometry/Point.ashe` (package `ModulesBasic`). The three spans measured by the compiler are `[7, 46)`, `[55, 128)`, and `[137, 190)`. Each starts at the declaration keyword and ends just after its closing `}`. `location` is the line and column of `range.start`, so the column is 8 for each declaration.

```json
{
  "schemaVersion": 1,
  "command": "symbols",
  "success": true,
  "symbols": [
    {
      "id": "ModulesBasic.Geometry.Point#struct:Point",
      "package": "ModulesBasic",
      "module": "Geometry.Point",
      "namespace": "type",
      "kind": "struct",
      "name": "Point",
      "visibility": "public",
      "signature": null,
      "abi": null,
      "library": null,
      "file": "Sources/Geometry/Point.ashe",
      "range": { "start": 7, "end": 46 },
      "location": { "line": 1, "column": 8 }
    },
    {
      "id": "ModulesBasic.Geometry.Point#function:manhattan",
      "package": "ModulesBasic",
      "module": "Geometry.Point",
      "namespace": "value",
      "kind": "function",
      "name": "manhattan",
      "visibility": "public",
      "signature": "fn manhattan(_ point: borrow Point) -> Int",
      "abi": null,
      "library": null,
      "file": "Sources/Geometry/Point.ashe",
      "range": { "start": 55, "end": 128 },
      "location": { "line": 6, "column": 8 }
    },
    {
      "id": "ModulesBasic.Geometry.Point#function:origin",
      "package": "ModulesBasic",
      "module": "Geometry.Point",
      "namespace": "value",
      "kind": "function",
      "name": "origin",
      "visibility": "public",
      "signature": "fn origin() -> Point",
      "abi": null,
      "library": null,
      "file": "Sources/Geometry/Point.ashe",
      "range": { "start": 137, "end": 190 },
      "location": { "line": 10, "column": 8 }
    }
  ]
}
```

## 10. Failure policy

Fail closed, with no `partial` field in v1. Errors reuse existing codes: `semantic.unknown_name`, `module.inaccessible_symbol`, and the parse, package, and collision codes in section 4. A recipe whose generation is missing, stale, modified or invalid fails with `bridge.generated_module_invalid`, as in `check`. A recipe v2 package with no active generation is listed without the module, and importing it fails. The query never returns a partial list.

## 11. Tests and gates

- **Positive:** the `modules_basic` package (section 9 as the expected output, hand-written and not copied from program output) . The `v0.5-foundation` package is not tested yet.
- **Negative:** unknown name and private cross-module access fail with the existing codes; no symbol list on stdout.
- **Collisions:** every row of section 4 is tested on the package path with the package codes (section 13), including the two pairs that PR #79 made rejected. Standalone-file codes are pinned by `file_rules_keep_their_codes`. Accepted pairs yield distinct identities; rejected pairs yield the listed code and no symbol list.
- **Unicode:** a non-ASCII string literal before a declaration on the same line: ranges count UTF-8 bytes and columns count scalars (tested). Non-ASCII identifiers are not tested: the lexer rejects them today, so the rule is not exercised.
- **Determinism:** three consecutive runs and a copy of the tree in another directory give identical bytes.
- **Read-only:** the lockfile and the whole tree are unchanged after a query (tested); no process is spawned (`cargo tree` assertion in `crates/ashe-query/tests/isolation.rs` checks the dependency closure).
- **Isolation:** the `cargo tree` assertion in section 2.
- **Slice 1 gate.** Interleaved `ashe check` A/B of `68c327f` (this branch merged with `main`) against `main` `f7c5e48`, 5 warm-up and 60 measured rounds per class, both sides built from clean directories (`benchmarks/ai-native/ab_check_latency.py`). Every sample must print exactly `Checked <target>` with empty stderr. Results and host load are in `benchmarks/ai-native/results/ai2-slice1-ab-{release,debug}-2026-12-27.json`. Paired median deltas, candidate minus baseline, 95 % bootstrap intervals:
  - Release latency: small −0.237 ms [−0.268, −0.166]; medium −0.296 [−0.339, −0.208]; large −0.322 [−0.597, −0.226]. No class regresses; the cause of the negative deltas was not investigated, so no speedup is claimed. Load 6–11.
  - Release peak RSS: small +0.000 MiB [−0.016, +0.000]; medium −0.031 [−0.031, −0.016]; large −0.055 [−0.109, −0.031].
  - Debug latency: small +0.445 ms [−0.178, +1.016] (upper bound about 15 % of the 6.94 ms baseline p50); medium +0.209 [−0.458, +0.300] (about 4 %); large −0.757 [−2.732, +0.496] (about 0.8 %). Every interval includes zero, but the run was noisy (load 9–13), so it does not bound small debug regressions tightly.
  - Debug peak RSS: small +0.031 MiB [+0.031, +0.047]; medium +0.047 [+0.031, +0.047]; large +0.180 [+0.094, +0.250]. All three intervals exclude zero.
  - A later fix changed the semantic gate only for packages without `fn main`. Every measured workload has one, so none was measured again.
  - No budget is approved in `docs/performance.md`, so these are not gates. The 2026-12-26 files in the same directory measured an older head (`9c1f525` against `ae5625f`) and do not describe this one.
- **`ashe symbols` cost (release, `68c327f`, 5 warm-up and 60 rounds, `benchmarks/ai-native/measure_symbols.py`).** These measure the command's own cost; they are not token savings. Every sample must match an expected document that does not come from the binary under test (`benchmarks/ai-native/expected/` for small and medium, the generator's definition for large). Small (4 symbols, 2,041 B): p50 5.56 ms, p95 11.56 ms, median peak RSS 3.09 MiB. Medium (5 symbols, 2,611 B): p50 9.10 ms, p95 21.46 ms, 3.19 MiB. Large (961 symbols, 497,281 B): p50 17.63 ms, p95 26.03 ms, 21.00 MiB. Host load was 12–14, so compare these latencies with no other run. The large RSS is higher than `check` (about 15.9 MiB) because the query keeps a resolved copy for the semantic gate and builds the JSON in memory.
- **Performance (PR #73, measured):** two interleaved A/B runs of `ashe check` with 5 warm-up and 60 measured rounds per class, comparing a candidate from PR #73 with a baseline. Committed evidence: `benchmarks/ai-native/results/ai2-phase0a-ab-clean-debug-2026-12-26.json` (debug) and `…-ab-release-2026-12-26.json` (release). The harness is `benchmarks/ai-native/ab_check_latency.py`, which records binary SHA-256, the repository revision and the host in its output. The two committed files predate that field and contain only `repeats`, `warmup` and per-class samples and summaries. Run-log notes, not recorded in the committed files: the baseline was built from `origin/main` `411995b`; the debug run used clean target directories and the release run used incremental builds; an earlier +0.5 ms debug offset came from a run whose build state was not recorded, and the debug run above does not show it. Treat these results as a run summary, not as a reproducible artifact. Debug paired median deltas (candidate minus baseline, 95 % bootstrap interval): small +0.041 ms [−0.030, +0.080]; medium −0.004 ms [−0.075, +0.045]; large −0.002 ms [−0.437, +0.347]. Every interval includes zero. Release paired median deltas: small +0.040 ms [+0.008, +0.070], an interval that excludes zero in this single run and is not replicated; medium −0.034 ms [−0.084, +0.028]; large +0.021 ms [−0.105, +0.095]. The release p95 moves more than the median: small 6.40 → 7.47 ms, large 28.05 → 31.91 ms, medium 7.98 → 7.06 ms. Scope: `check` only, one host.

## 12. Decisions

Approved by the CORE owner on 2026-12-25:

1. Extract the loader in phase 0, in separate PRs, behavior-preserving.
2. Slice 1 reads `Program`, `ModuleSource`, `SourceFile`, and `analyze` without changes to them.
3. The canonical identity format in section 5.
4. Fail closed, and no `partial` field in schema version 1.
5. `foreign_function` is listed in schema version 1.
6. The `ashe-loader` crate, `LockPolicy`, `LoadError`, and the move of `Std` sources.
7. The interim `bridge.discovery_unavailable` error for packages with bridges until phase 0b. Phase 0b removed it.

Phase 0b (approved 2026-12-27): D1, discovery stays in the CLI hook; D2a, bridges in dependencies follow `check`; D3, schema version 1 is unchanged.

Still open, and to be proposed separately: references and expression types (slice 2), which need an extension of `Analysis`.

## 13. Corrections measured during implementation (2026-12-26)

Implementation found that the matrix in section 4 holds for standalone files (`ashe check <file>`), but a package goes through the resolver first. The query mirrors `ashe check <package>`, so for packages the matrix changes as follows. Package results were measured with `ashe check <package> --diagnostics json`, one `Sources/main.ashe` per case. Standalone-file results come from section 4; only the `fn`/`foreign fn`, `protocol`/`typealias`, and `fn`/`fn` rows were re-measured on standalone files in this work.

| Pair | Package result (`check`, `symbols`) | Standalone file result | Status |
|---|---|---|---|
| `fn f` + `fn f` | rejected, `module.duplicate_declaration` | `semantic.duplicate_function` | code differs |
| `foreign fn f` twice (one or two blocks) | rejected, `semantic.duplicate_foreign_symbol` + `semantic.duplicate_function` | same | matches |
| `struct`/`enum`/`typealias` duplicates among themselves or with a struct/enum | rejected, `module.duplicate_declaration` | `semantic.duplicate_struct`, `semantic.duplicate_enum`, `semantic.duplicate_type_alias` | code differs |
| `struct Int` | rejected, `semantic.duplicate_struct` (after the reserved-name change on `main`, commit `992c58e`; before it was `semantic.recursive_struct`) | `semantic.duplicate_struct` | matches |
| `protocol P` twice | rejected, `module.duplicate_declaration` | `semantic.duplicate_protocol_declaration` | code differs |
| `fn f` + `foreign fn f` | rejected, `module.duplicate_declaration` (fixed by PR #79; before it was accepted) | rejected, `semantic.duplicate_function` | code differs |
| `protocol P` + `typealias P` (either order) | rejected, `module.duplicate_declaration` (fixed by PR #79; before it was accepted) | rejected, `semantic.duplicate_type_alias` | code differs |

Decisions and status:

- **Codes.** The query prints the codes `check` prints. Changing them is a compiler change, which slice 1 does not make. The tests in `crates/ashe-cli/tests/symbols/collisions.rs` assert the package codes above.
- **Divergences: resolved.** The two accepted pairs were a defect of the package pipeline in `check`/`build`. PR #79 (merge `56b62c0`) fixed it in the compiler. The two tests that had been ignored are now active, with `module.duplicate_declaration` as the expected package code. The query needed no rule of its own.
- **Entry point.** `ashe_semantics::analyze` requires `fn main()`. Library mode (`analyze_library`) skips that requirement and also the signature checks of an existing `main` (async, parameters, generics). The query therefore uses `analyze` when the resolved program has a `main` function and `analyze_library` when it has none. Filtering `MissingEntryPoint` out of `analyze`'s errors is not equivalent: with any error in the list, `analyze` skips generic instance expansion, so a library with a recursive generic instantiation was listed. Tests cover an invalid `main` signature, a semantic error in a library, a recursive generic instantiation in a library, and a library without `main`.
- **Entry module name.** A package's entry point is the module `main` (`Sources/main.ashe`). A file named `Main.ashe` has no entry point; this is how `check` behaves and is not specific to the query.

## 14. Phase 0b: accepted limitations (2026-12-27)

Measurements compare `4207751` with `e09b983` on macOS ARM64, 60 interleaved rounds, exact-output checks (`benchmarks/ai-native/results/ai2-phase0b-*-2026-12-27.json`). Later `main` merges were validated by CI but not measured again.

- `symbols-large` Release peak RSS is repeatably 0.8 MiB (4 %) higher. The cause is unknown.
- `symbols-medium` Release latency was observed 0.22 ms higher (paired median, interval excluding zero). The other Release intervals include zero, and A/A runs reach +0.45 ms. This does not show that there are no latency regressions.
- Generation by cross-compilation is not validated.
- The no-process test does not trace system calls.
- Some recipe v2 metadata is read more than once during validation. That is outside R2, which covers the bytes that are interpreted.
- `ashe-query` no longer depends on `ashe-package` (unused after the change; approved).
