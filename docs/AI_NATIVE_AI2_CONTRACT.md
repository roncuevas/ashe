# AI-2 integration contract (for CORE review)

**Status:** proposal for review by the CORE owner. No code has been written for AI-2. Nothing here changes a public grammar, AST, `Analysis`, diagnostic code, or CLI behavior.
**Scope of slice 1:** `ashe symbols --format json` only, read-only, with declaration identities.
**Base:** `origin/main` at `834b01f`.

## 1. Finding that changes the earlier plan

The AI-0 report expected a declaration-identity extension inside `ashe-semantics` before any query could be built. Reading the code shows that slice 1 does not need one:

- The AST already carries what a declaration listing needs: names, `visibility`, `FunctionDecl.parameters` with `external_label`, `ParameterOwnership`, and `TypeName`, and a `span` on each declaration (`crates/ashe-ast/src/lib.rs`).
- `ashe_modules::ResolvedModules` returns the bundled `Program` together with `files: Vec<SourceFile>`. Each `SourceFile` carries its `ModuleId` (package and logical path) and the global byte range of its source. A declaration's file and module follow from its span with `SourceFile::local_offset`.
- `ashe_semantics::analyze` already runs before lowering in `crates/ashe-cli/src/commands/emit.rs`. The query can call it unchanged as a gate.

Identities for **references** (slice 2) still need semantic data that `Analysis` does not expose. That extension is deferred and will be proposed separately.

## 2. Reused public functions (no change)

| Need | Existing API | Location |
|---|---|---|
| Parse one source | `ashe_parser::parse(&str) -> Result<Program, _>` | `crates/ashe-parser` |
| Semantic gate, executable package | `ashe_semantics::analyze(&str, &Program)` | `crates/ashe-semantics/src/lib.rs:213` |
| Semantic gate, library package | `ashe_semantics::analyze_library` | `crates/ashe-semantics/src/lib.rs:218` |
| Resolve modules and visibility | `ashe_modules::resolver::resolve`, `resolve_package` | `crates/ashe-modules/src/resolver.rs:69,77` |
| Module identity and file ranges | `ModuleId`, `ModuleSource`, `SourceFile`, `ResolvedModules` | `crates/ashe-modules/src/lib.rs` |
| Package graph and lockfile | `ashe_package::resolve_graph`, `update_lockfile` | `crates/ashe-package/src/graph.rs` |
| Diagnostic envelope and codes | `docs/DIAGNOSTICS.md` schema v1 | docs |

## 3. Required change before slice 1: extract the module loader

The loader that turns a path into `Vec<ModuleSource>` is in `crates/ashe-cli/src/module_loader.rs`: `load_for_source` (line 11), `load_project` (line 140), `load_graph_sources`, `bundled_standard_modules`, and `collect_sources`. Its functions are `pub(super)` and print diagnostics through the CLI.

The query needs exactly this logic. Duplicating it would create a second loader that could disagree on file order, standard-module bundling, or identity. The contract therefore requires:

1. **Phase 0, separate PR, behavior-preserving.** Move the loader into a library function that returns structured errors and does not print. The CLI keeps its current output by mapping those errors to the existing reporting functions. Tests and fixtures must pass unchanged. This is a refactor, so it needs its own commit and CORE sign-off.
2. **Target location.** Proposed: `ashe-package` or a small `ashe-loader` crate. Neither depends on `ashe-codegen-llvm` or `ashe-ir`.
3. **Proposed signature** (illustrative):
   `pub fn load_sources(path: &Path, locked: bool) -> Result<LoadedSources, Vec<LoadError>>`, where `LoadedSources` holds `Vec<ModuleSource>`, direct dependency map, entry package, and the entry-point kind.

Until phase 0 is approved, AI-2 does not start.

## 4. Query pipeline (read-only)

```
load_sources(path)            -- phase 0 loader; file I/O only
  -> resolve_package(...)     -- ashe_modules, unchanged
  -> analyze / analyze_library -- gate: any semantic error stops the query
  -> declarations(resolved)   -- new read-only walk of resolved.program
  -> identity + file/range    -- SourceFile::local_offset per declaration span
  -> JSON on stdout
```

Forbidden in this path: `ashe_ir::lower`, `ashe_codegen_llvm`, any `clang` or `dsymutil` call, loading or executing generated code, and any write to the project. A test must assert that `cargo tree -p ashe-query` does not include `ashe-ir` or `ashe-codegen-llvm`.

Failure policy: fail closed. If loading, resolution, or analysis reports an error, slice 1 prints the existing diagnostic envelope on stderr and exits 1. It prints no partial symbol list. This keeps `partial` out of the first schema.

## 5. Identity

A symbol identity is `(package, logical module path, kind, name, discriminator)`:

- `package`: the package identity from `ModuleId.package`; never an absolute path.
- `logical module path`: `ModuleId.logical_path`, joined with `.`.
- `kind`: `function`, `struct`, `enum`, `protocol`, `typealias`, or `import`.
- `name`: the declared name.
- `discriminator`: reserved for overloads. `docs/ARGUMENT_LABELS.md` defines overload identity as base name, arity, ordered external labels, and parameter types. That policy is confirmed, but overload resolution is not implemented, and Ashe currently rejects any repeated function base name. Therefore every function's discriminator is empty today. Other kinds also use an empty discriminator.

The canonical string is `package.module.name`. When overload resolution is approved, functions will append `(label1:label2:...|Type1,Type2)`, with `_` for unlabeled parameters; that format is not part of schema version 1 and needs a separate decision. Two declarations that share a module and name are rejected by the compiler today (`semantic.duplicate_function` or `semantic.duplicate_name`), so the query never lists both. A test must confirm the rejection rather than assume it.

## 6. Output schema (version 1)

Illustrative example (values not measured; the `range` is a placeholder):

```json
{
  "schemaVersion": 1,
  "command": "symbols",
  "success": true,
  "symbols": [
    {
      "id": "ModulesBasic.Geometry.Point.manhattan",
      "kind": "function",
      "name": "manhattan",
      "package": "ModulesBasic",
      "module": "Geometry.Point",
      "visibility": "public",
      "signature": "fn manhattan(point: borrow Point) -> Int",
      "file": "Sources/Geometry/Point.ashe",
      "range": { "start": 0, "end": 0 },
      "location": { "line": 1, "column": 1 }
    }
  ]
}
```

Rules: relative paths only; ranges are the same half-open UTF-8 byte offsets as `DIAGNOSTICS.md`, relative to the file; locations are one-based; sort order is `(package, module, file, range.start)`; output is byte-identical across runs and hosts for the same source. Visibility defaults to `private` as the AST records it. Signatures are rendered from the AST, not from source text, so comments and formatting do not change them.

## 7. Coexistence with CORE

- Slice 1 adds no field, variant, or function to `Program`, `Analysis`, `Type`, or any lexer or parser type. It reads them only.
- The loader extraction (phase 0) moves code out of `ashe-cli`; it changes no behavior and no CLI output.
- CORE work that changes declaration shapes (new declaration kinds, new fields) breaks the query's exhaustive match. The query uses an exhaustive match on purpose so that such a change fails to compile instead of being silently omitted, and the owner of that change updates the query in the same PR.
- Rebase only the AI-2 branch, and only with permission.

## 8. Tests and gate

- Positive: `benchmarks/ai-native/corpus/project/modules_basic` and the `v0.5-foundation` package produce expected JSON, hand-written, not copied from the output.
- Negative: an unknown name or a private cross-module access fails closed with the existing codes (`semantic.unknown_name`, `module.inaccessible_symbol`) and no symbol list on stdout.
- Collisions: two modules with the same declaration name are distinct identities; two functions with the same base name in one module are rejected by the compiler and the query lists neither. Label-based distinction is tested only after overload resolution is approved.
- Unicode: identifiers accepted by the lexer keep their scalar values, and ranges count UTF-8 bytes.
- Determinism: three consecutive runs and a copy of the tree in another directory give identical bytes (paths are relative).
- Isolation: the `cargo tree` assertion above; `ashe check` latency and RSS, measured with `measure_check_latency.py`, do not regress beyond the noise seen in the baseline (run-to-run p50 difference under 5 % in the AI-1 data).

## 9. Decisions requested from the CORE owner

1. Accept the phase 0 loader extraction as a separate, behavior-preserving PR, and name the target crate.
2. Confirm that slice 1 may read `Program`, `ModuleSource`, `SourceFile`, and `analyze` without changes.
3. Confirm the canonical identity format in section 5.
4. Confirm the fail-closed policy in section 4 and the absence of `partial` in schema version 1.
5. Confirm that references and expression types (slice 2) will be proposed separately, with their own extension of `Analysis`.
