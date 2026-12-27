# AI-2 phase 0b: generated modules and bridges in `ashe symbols` (proposal)

**Status:** proposal for CORE review. Nothing here is implemented or authorized.
**Base:** `main` `42bfc23`.

## 1. Problem

`ashe symbols` refuses every package graph that has `AsheBridge.toml`
(`bridge.discovery_unavailable`), although `ashe check` accepts the root package's
generated modules.

## 2. What exists today (read from code)

- The CLI passes `module_loader::discover_generated_modules` to
  `ashe_query::package_symbols`: the same function `check` uses.
- `load_project_sources` calls that hook for the **root package only**.
- Both discovery paths only read files and compare hashes. They start no process
  and write nothing:
  - recipe v1: `bridge_generator::discover_generated_modules` (marker, four file hashes);
  - recipe v2: `rust_api_bindings::discover_active_generation` (active record,
    input hashes, local dependency hashes, output hashes).
- A missing, stale or modified generation is an error
  (`bridge.generated_module_invalid`). A v2 recipe with no active generation
  yields no module, and an import of it then fails as an unknown module.
- `ashe-query` rejects any recipe before loading (`refuse_generated`).
- The listing contains only the root package's declarations.

So phase 0b needs no new discovery logic.

## 3. Proposal

Remove the refusal from `ashe-query` and let the loader call the injected hook,
as it already does for `check`. `symbols` then succeeds on the same module set
that `check` analyzes, and lists the root package's generated declarations.

Scope:

- delete `refuse_generated` and `bridge.discovery_unavailable`;
- make generated modules' `file` package-relative (see risk R1);
- update the contract (sections 3, 10 and 12) and the two fail-closed tests;
- tests with committed generated fixtures for v1 and v2.

Out of scope: running any generator, moving code between crates, dependency
bridges as a language feature, references (slice 2), schema changes.

No new crate, dependency or `LAYERS` entry.

## 4. Decisions for CORE

**D1. Where discovery lives.** The approved contract says it "stays in the CLI
through a composition hook until phase 0b", and the current error text says it
"moves into the loader". This proposal keeps it in the CLI.

| Option | For | Against |
|---|---|---|
| A. Keep the hook (recommended) | Smallest change; one discovery implementation; parity by construction | A consumer other than the CLI (LSP, MCP in AI-8) cannot reuse it yet |
| B. Move discovery into `ashe-loader` | Every loader consumer gets it | Moves recipe, fingerprint and verification code; adds `toml`, `sha2`, `serde_json` to the loader; splits code shared with the generators |
| C. New `ashe-bridge-discovery` crate | Clean boundary | New crate, `LAYERS` entry and the same move; no second consumer today |
| D. Run the generator from the query | Never stale | Starts Cargo; breaks the read-only rule. Rejected |

Recommendation: A now; revisit B or C when a second consumer exists.

**D2. Bridges in dependencies.** The compiler ignores them and the listing has no
dependency declarations.

- D2a (recommended): follow `check`. Accept the graph. A root import of a
  dependency's generated module fails in both commands.
- D2b: keep refusing dependency bridges. Stricter than `check`, and blocks
  listing a root package that does not use them.
- Loading dependency generators is a compiler change and needs its own proposal.

**D3. Marking generated symbols.** Recommended: no schema change in v1; the
`file` prefix `Generated/` identifies them. A `generated` field would be a
schema decision.

## 5. Risks

| Risk | Detail | Mitigation |
|---|---|---|
| R1. Absolute paths in output | v2 discovery canonicalizes the root, but `generated_module` strips the caller's root. With a relative or symlinked root the prefix does not match and the full local path is kept. Found by reading; not reproduced | Compare canonical paths; test through a symlinked root |
| R2. Change between verify and read | The source is hashed, then read again to parse. `check` has the same window | Accept and document; or return verified bytes from discovery (larger change) |
| R3. Unstable fields | For v2, `file` and `library` contain the generation fingerprint. `id` does not | Document that only `id` is stable across regeneration |
| R4. Recipe v2 without generation | Lists the package without the module, as `check` analyzes it | Test it, so it stays deliberate |
| R5. Gate weaker than `check` | `symbols` still does not lower; adapter checks in the backend are not run | Existing documented limit |
| R6. Untrusted package input | The query now reads recipes and generated files of a package it lists | Reuse the existing symlink and path checks; no new parser |

## 6. Acceptance criteria

1. A package with a valid v1 generation lists its foreign declarations with
   `abi`, `library` and a package-relative `file`; output matches a committed
   expected document. Same for v2.
2. Missing, stale or modified generation: exit 1, no symbol list, the same code
   as `check`.
3. Outcome parity with `check` for: valid, missing, stale, modified, symlinked,
   v2 without generation, dependency bridge (per D2).
4. No process is started and no file is written: the test compares the whole tree
   and runs with `cargo` and `rustup` absent from `PATH`.
5. Output is byte-identical through a relative, absolute and symlinked root.
6. Packages without `AsheBridge.toml` produce byte-identical output to today.
7. `ashe-query` dependencies are unchanged; architecture check passes.
8. `check` behaviour and diagnostics are unchanged.
9. Latency and RSS of `symbols` measured with the exact-output harness for the
   existing classes and one bridge package.
