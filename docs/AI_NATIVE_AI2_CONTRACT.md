# AI-2 integration contract (for CORE review)

**Status:** proposal for review by the CORE owner. No code has been written for AI-2. Nothing here changes a public grammar, AST, `Analysis`, diagnostic code, or CLI behavior.
**Scope of slice 1:** `ashe symbols --format json` only, read-only, with declaration identities.
**Base:** `origin/main` at `411995b`. Reviewed against CORE on 2026-12-25; corrections are marked **[Review]**.

## 1. Finding that changes the earlier plan

The AI-0 report expected a declaration-identity extension inside `ashe-semantics` before any query could be built. Reading the code shows that slice 1 does not need one:

- The AST already carries what a declaration listing needs: names, `visibility`, `FunctionDecl.parameters` with `external_label`, `ParameterOwnership`, and `TypeName`, and a `span` on each declaration (`crates/ashe-ast/src/lib.rs`).
- **[Review]** `ashe_modules::resolve` rewrites declaration names and type names to the resolver's `canonical_name` (`crates/ashe-modules/src/resolver/rewrite.rs`, `local_symbol`), and it does so in the **bundled** `ResolvedModules.program`. Names and signatures for listing must therefore come from each `ModuleSource.program` captured **before** `resolve` runs. `ResolvedModules.files: Vec<SourceFile>` carries each module's `ModuleId` and global byte range, so file and module follow from a span through `SourceFile::local_offset`.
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

1. **[Review] Split into two phase-0 PRs, both behavior-preserving.** Phase 0a: loader for `Sources/` packages and bundled `Std`. Phase 0b: read-only generated-module discovery (section 10.3). See section 10 for the dependency audit.
   - **[Review] Lockfile policy is explicit.** Today `load_project` calls `update_lockfile` whenever `command != "check" || locked`. A new `symbols` command would therefore write `Package.lock`, which breaks the read-only rule. The extracted loader takes a `LockPolicy` (`Write`, `VerifyOnly`, `Ignore`) chosen by the caller and never compares command names. The query uses `Ignore`. The CLI keeps `Write`/`VerifyOnly` and its current output.
   - **[Review] Bundled `Std` moves with the loader.** `bundled_standard_modules` embeds `crates/ashe-cli/std/{Math,Text,Collections}.ashe` through `include_str!`. Those three files move with `git mv` to the loader crate so history is kept.
   - Former text, still valid for phase 0a: Move the loader into a library function that returns structured errors and does not print. The CLI keeps its current output by mapping those errors to the existing reporting functions. Tests and fixtures must pass unchanged. This is a refactor, so it needs its own commit and CORE sign-off.
2. **Target location.** Proposed: `ashe-package` or a small `ashe-loader` crate. Neither depends on `ashe-codegen-llvm` or `ashe-ir`.
3. **Proposed signature** (illustrative):
   `pub fn load_sources(path: &Path, locked: bool) -> Result<LoadedSources, Vec<LoadError>>`, where `LoadedSources` holds `Vec<ModuleSource>`, direct dependency map, entry package, and the entry-point kind.

Until phase 0 is approved, AI-2 does not start.

## 4. Query pipeline (read-only)

```
load_sources(path)            -- phase 0 loader; file I/O only
  -> resolve_package(...)     -- ashe_modules, unchanged; run on clones, names are read from pristine ModuleSource.program
  -> analyze / analyze_library -- gate: any semantic error stops the query
  -> declarations(resolved)   -- new read-only walk of resolved.program
  -> identity + file/range    -- SourceFile::local_offset per declaration span
  -> JSON on stdout
```

Forbidden in this path: `ashe_ir::lower`, `ashe_codegen_llvm`, any `clang` or `dsymutil` call, loading or executing generated code, and any write to the project. A test must assert that `cargo tree -p ashe-query` does not include `ashe-ir` or `ashe-codegen-llvm`.

Failure policy: fail closed. If loading, resolution, or analysis reports an error, slice 1 prints the existing diagnostic envelope on stderr and exits 1. It prints no partial symbol list. This keeps `partial` out of the first schema.

## 5. Identity

**[Review]** The earlier version of this section was wrong. The compiler **accepts** a struct and a function with the same name in one module (`public struct Point` next to `public fn Point()` passes `ashe check`), and it **rejects** a repeated function name (`semantic.duplicate_function`) and a repeated type name across struct, enum, protocol, and type alias (`struct Point is declared more than once or conflicts with another type`). So identity must include a namespace.

- **Namespaces** (verified by the compiler's rules): `value` for `function` and `foreign_function`; `type` for `struct`, `enum`, `protocol`, `typealias`. Names are unique within a namespace per module.
- **Identity** is `(package, logical module path, namespace, kind, name, discriminator)`.
  - `package`: `ModuleId.package`, never an absolute path.
  - `logical module path`: `ModuleId.logical_path` joined with `.`.
  - `kind`: `function`, `foreign_function`, `struct`, `enum`, `protocol`, `typealias`.
  - `discriminator`: reserved for overloads. `docs/ARGUMENT_LABELS.md` defines overload identity as base name, arity, ordered external labels, and parameter types. Overload resolution is not implemented and repeated base names are rejected, so the discriminator is empty in schema version 1.
- **Canonical string** (proposed): `{package}.{module}#{kind}:{name}`, for example `ModulesBasic.Geometry.Point#struct:Point` and `ModulesBasic.Geometry.Point#function:Point`. Identifiers cannot contain `.`, `#`, or `:`, and the package name is normalized to `[A-Za-z0-9_]`, so the separators are unambiguous.
- **[Review] `import` is not a kind.** An `ImportDecl` defines no name in the module's scope, so it is not listed.
- **[Review] Members are not listed in slice 1.** Enum cases and struct fields are members of their owner, not top-level symbols. A later schema can add them with the owner in the identity.
- **Open:** whether `foreign_function` declarations (inside `foreign "C" from ...` blocks) are listed in schema version 1 or excluded until a decision. Recommendation: list them with kind `foreign_function`.

Test collisions: `struct Point` with `fn Point` in one module must produce two identities; two `fn f` in one module must be rejected by the compiler and must produce no list.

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

## 9. Decisions requested from the CORE owner (updated)

Items 1 and 3 changed after review; see section 10.

1. Accept the phase 0 loader extraction as a separate, behavior-preserving PR, and name the target crate.
2. Confirm that slice 1 may read `Program`, `ModuleSource`, `SourceFile`, and `analyze` without changes.
3. Confirm the canonical identity format in section 5.
4. Confirm the fail-closed policy in section 4 and the absence of `partial` in schema version 1.
5. Confirm that references and expression types (slice 2) will be proposed separately, with their own extension of `Analysis`.

## 10. Review against CORE and dependency audit (2026-12-25)

**Verdict:** the integration is feasible without changing grammar, AST, `Analysis`, or diagnostics, but the contract as written is not implementable without the corrections above. The loader extraction must be split into two phase-0 PRs.

### 10.1 Requirements check

| Requirement from CORE | Status in this proposal |
|---|---|
| Behavior-preserving refactor | Phase 0a and 0b, separate PRs. CLI output and existing integration tests must pass unchanged. |
| Explicit read-only query policy | `LockPolicy::Ignore` for `symbols`; the query writes nothing (section 3). |
| No `Package.lock` change during queries | Enforced by the explicit policy, not by comparing the command name (section 3). |
| Keep the original AST for names and signatures | Names and signatures come from pristine `ModuleSource.program` captured before `resolve` (section 1, corrected). |
| Identities that separate namespaces and kinds | Namespace and kind are part of identity (section 5, corrected). |
| Reuse resolver, packages, generated-module discovery | Resolver and package graph: reused. Generated-module discovery: phase 0b (section 10.3). |
| No LLVM or IR in the query library | Verified below. |
| No grammar change, no CORE interference | No grammar, AST, `Analysis`, or diagnostic code change in slice 1. |

### 10.2 Dependency audit: where the library goes

Measured with `cargo tree --offline -e normal` on `411995b`:

| Crate | Workspace dependencies (normal) | LLVM / IR / codegen |
|---|---|---|
| `ashe-package` | `ashe-lexer` | none |
| `ashe-parser` | `ashe-ast`, `ashe-lexer` | none |
| `ashe-modules` | `ashe-ast`, `ashe-lexer` | none |
| `ashe-semantics` | `ashe-ast` | none |

Decision: **new crate `ashe-loader`**, depending on `ashe-package`, `ashe-modules`, and `ashe-parser`. Reasons:

- `ashe-package` is the manifest and graph crate. Adding `ashe-parser` and `ashe-modules` would give every package consumer the source-loading closure and mix two responsibilities.
- A new crate adds no external dependency. It adds one workspace member to `Cargo.lock`.
- `ashe-query` then depends on `ashe-loader` and `ashe-semantics`, and neither reaches `ashe-ir` or `ashe-codegen-llvm`. The isolation test is `cargo tree -p ashe-query -e normal` containing neither name.

### 10.3 Phase 0 plan

**0a: sources and lockfile policy (first, bounded).**
- Move from `crates/ashe-cli/src/module_loader.rs` to `crates/ashe-loader`: `load_project` (minus the bridge steps), `load_graph_sources`, `collect_sources`, `module_path`, `package_identity`, `source_root`, and the `Std` bundling with its three `.ashe` files.
- Return pristine `Vec<ModuleSource>` plus graph data. Return structured errors (`LoadError`) instead of printing; the CLI maps each variant to today's `report_*` functions.
- `LockPolicy` (`Write`, `VerifyOnly`, `Ignore`) is passed by the caller.
- Gate: existing `ashe-cli` tests pass unchanged; `ashe check`/`run` output is byte-identical on `modules_basic` and `std_modules_foundation`; `measure_check_latency.py` shows no regression beyond the 5 % noise in the AI-1 baseline.

**1 (AI-2 slice 1): `ashe symbols --format json`** after 0a, for packages without `AsheBridge.toml`. A package that has one fails closed with a stable error until 0b. The new error code is a public diagnostic and needs a decision (proposed: `bridge.discovery_unavailable`).

**0b: read-only generated-module discovery (separate, after 0a).**
- Move the read-only part of `bridge_generator::discover_generated_modules` (v1), `bridge_recipe::BridgeRecipe::parse`, `rust_api_recipe::RustApiRecipe::parse`, and the read-only half of `rust_api_discovery` (`read_recipe`, `parse_active_record`, `validate_parent_chain`) into `ashe-loader`.
- Keep process execution in the CLI. `rust_api_discovery.rs` uses `std::process::Command` for `rustup`, and `bridge_generator.rs` uses `cargo` in later functions. Those must stay out of the library, so the file must be split first. Current size of the bridge and Rust-API group is about 6,900 lines in `crates/ashe-cli/src`, which makes this the riskiest step.
- Gate: same as 0a, plus existing bridge and Rust-API tests pass unchanged.

**1b:** `symbols` on packages with generated bridges, after 0b.

### 10.4 Corrected decisions for the CORE owner

1. Approve the crate `ashe-loader` and phase 0a, with `LockPolicy` and structured `LoadError`.
2. Approve moving `crates/ashe-cli/std/*.ashe` into `ashe-loader`.
3. Approve the fail-closed interim error for packages with `AsheBridge.toml` until phase 0b, and its code name.
4. Approve the canonical identity `{package}.{module}#{kind}:{name}` and the namespace rule (section 5).
5. Confirm that `foreign_function` is listed in schema version 1.
6. Confirm the fail-closed policy and the absence of `partial` in schema version 1.
7. Confirm that references and expression types (slice 2) will be proposed separately, with their own extension of `Analysis`.

No refactor has been started. Phase 0a waits for CORE sign-off and coordination with the AI-Native line.
