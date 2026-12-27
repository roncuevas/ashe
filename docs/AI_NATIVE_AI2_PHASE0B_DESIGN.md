# AI-2 phase 0b: generated modules and bridges in `ashe symbols` (design)

**Status:** D1, D2a and D3 are approved as design decisions by the maintainer
(2026-12-27). Implementation is **not authorized**.
**Base:** `main` `42bfc23`.

## 1. Problem

`ashe symbols` refuses every package graph that has `AsheBridge.toml`
(`bridge.discovery_unavailable`), although `ashe check` accepts the root
package's generated modules.

## 2. What exists today

- The CLI passes `module_loader::discover_generated_modules`, the function
  `check` uses, to `ashe_query::package_symbols`.
- `load_project_sources` calls that hook for the **root package only**.
- Recipe v1 (`bridge_generator`) and recipe v2 (`rust_api_bindings`) discovery
  read files and compare hashes. They start no process and write nothing.
- `ashe-query` rejects any recipe before loading (`refuse_generated`) and hands
  the loader an empty generator.

Phase 0b therefore needs no new discovery logic.

## 3. Decisions

| | Decision |
|---|---|
| D1 | Discovery stays in the CLI behind the existing hook. No new crate and no move. Revisit when a second real consumer exists (MCP or LSP) |
| D2a | Follow `check` for bridges in dependencies. The compiler's capabilities do not grow |
| D3 | Schema version 1 unchanged. Generated symbols are identified by the `Generated/` prefix of `file` |

## 4. Scope

1. `ashe-query`: remove `refuse_generated` and `bridge.discovery_unavailable`;
   pass the injected hook to the loader.
2. `ashe-cli`: make generated modules' paths package-relative (R1) and parse the
   verified bytes (R2).
3. Update `AI_NATIVE_AI2_CONTRACT.md`: sections 3, 10 and 12 (the refusal, the
   "moves into the loader" wording and the dependency sentence), and the two
   fail-closed tests.
4. Add tests (section 7).

Out of scope: running a generator, moving discovery, dependency bridges,
references (slice 2), AI-3, AI-5, schema changes, changes to generation.

`ashe-query` keeps its dependencies; no `LAYERS` entry changes.

## 5. Parity with `ashe check`

Parity covers **discovery, loading, module resolution and semantic analysis**.
It does **not** cover IR lowering, adapter injection, LLVM or linking: `check`
runs those and `symbols` does not, so `check` can still reject a package that
`symbols` lists.

For generated declarations, `abi` and `library` are `null`: the generated
`.ashe` files are ordinary `pub fn` and `pub enum` declarations, and the ABI
data lives in `.asheffi`, which the query does not read. Only the root package
is listed.

## 6. Evidence

Method: a throwaway worktree of `42bfc23` with only `ashe-query` changed (no
refusal, hook passed to the loader), release build with Rust 1.100.1, macOS
arm64. v1 used the `serde_json` recipe of `bridge_generation.rs`; v2 used the
`rust_api_generation` fixture with one binding (`add`). The spike is not
committed and is not an implementation.

| Scenario | `check` | `symbols` |
|---|---|---|
| v1, v2 generated | 0 | 0, generated `enum` and `fn` listed |
| v1 missing generation; stale recipe; symlinked source file | `bridge.generated_module_invalid` | same |
| v2 modified source | `bridge.generated_module_invalid` | same |
| v2 without generation, module not imported | 0 | 0 |
| v2 without generation, module imported | `module.unknown_import` | same |
| Dependency with v1 bridge, not imported; ordinary module imported | 0 | 0 |
| Dependency with v1 bridge, generated module imported | `module.unknown_import` | same |
| v1, **`Sources/` directory** replaced by a symlink out of the package | 0 | 0 |
| v1, source and marker rewritten consistently | 0 | 0, lists the added function |

Also observed: with `cargo` and `rustup` absent from `PATH`, `symbols` succeeds
for both; the v1 and v2 package files are byte-identical before and after.

Not tested: v2 stale inputs and local-dependency drift, v2 symlinks, a v2 recipe
for another target, Fedora.

## 7. Risks

### R1. Absolute paths (reproduced, blocks implementation as it stands)

For recipe v2, a relative or symlinked root makes `file` the full local path.
Only an absolute canonical root gave `Generated/...`. v1 was relative in all
three forms. Cause: v2 discovery canonicalizes the root, while
`generated_module` strips the caller's root and falls back to the full path.
This breaks the contract's "path relative to the package root", leaks local
directories and makes output depend on how the command was typed.

Fix: in `generated_module`, strip the caller's root or the canonical root; if
neither matches, fail with `bridge.generated_module_invalid`. Remove the
fallback. Do not canonicalize the source file itself. This also makes `check`
diagnostics inside generated files relative.

Failure messages may still echo the root as the user typed it, as `check` does.

### R2. Change between hash verification and parsing (by reading, not reproduced)

Verification reads and hashes each file; `generated_module` then reads the
`.ashe` file again. A writer that changes it in between gets unverified
declarations listed. Nothing is executed by `symbols`, and the generators do not
rewrite a verified generation in place (v1 refuses differing files; v2
directories are addressed by fingerprint), so it needs an outside writer.

It does weaken the guarantee that listed content was verified. Minimal fix:
verification returns the `.ashe` bytes it hashed and `generated_module` parses
those. No new read, dependency or abstraction; `check` gets the same fix.

### R3. Stability across regeneration (measured for two cases)

| Field | Across regeneration |
|---|---|
| `id`, `package`, `module`, `name`, `kind`, `namespace` | Stable while module and names are unchanged |
| `visibility`, `signature` | Stable while the bound signatures are unchanged |
| `file` | **Not stable**: it contains the recipe identity (v1) or the recipe identity and generation fingerprint (v2) |
| `range`, `location` | Follow the generated text; not guaranteed |

Changing a v1 recipe limit, or a comment in a v2 local dependency, changed only
`file`. Consumers must key on `id`.

### R4. Weaker than `check` after analysis

See section 5. Accepted and already documented for slice 1.

### R5. Untrusted package input

The query will read recipes and generated files of the listed package. It adds
no parser. Two existing behaviours of `check` would be inherited:

- **Symlinked `Sources/` directory accepted (v1).** `V0.8_B_GENERATOR.md` says
  the CLI rejects symlinked generated-path components. Discovery checks the file
  and the directories down to the generation root, not `Sources/`. This is a
  gap in existing code, not introduced by 0b.
- **The marker is self-consistency, not authenticity.** Whoever can write the
  generated file can rewrite its hash. Hashes detect accidental or partial
  modification only, and documentation must not claim more.

The first should be fixed in the bridge code in its own PR, so `check` and
`symbols` change together.

## 8. Contract alignment

| Contract | Result |
|---|---|
| AI-2 contract, read-only and no process | Holds (section 6) |
| AI-2 contract, package-relative `file` | Violated today by v2 paths until R1 is fixed |
| AI-2 contract, refusal of bridge packages | Ends with 0b; text must be updated |
| `V0.8_B_GENERATOR.md`, `check` does not invoke Cargo or write | Holds |
| `V0.8_B_GENERATOR.md`, symlinked components rejected | Gap, see R5 |
| `V0.8_C2_WRAPPER_GENERATION.md`, `check` is read-only | Holds |
| `PACKAGES_AND_MODULES.md`, dependency sources never rewritten | Holds; nothing is written |
| `SUBSTITUTABLE_COMPONENTS.md` | Bridges stay "Not demonstrated". D1 adds no coupling below the CLI. P5 (generator contract) stays open and 0b does not satisfy it |
| `AI_NATIVE_ROADMAP.md` | 0b stays an independent PR from `main`, before references |

Representation and runtime are unaffected: the query reads the human frontend,
adds no agent syntax and selects no runtime component.

## 9. Acceptance criteria

1. A valid v1 and a valid v2 package list their generated declarations; output
   equals a committed expected document.
2. Output is byte-identical through relative, absolute and symlinked roots, and
   no success output contains an absolute path.
3. Same exit status and diagnostic code as `check` for every discovery, loading,
   resolution and semantic row of section 6, plus v2 stale inputs, local
   dependency drift and symlinks. No symbol list on failure.
4. A test shows that the parsed bytes are the verified ones.
5. No process starts (`PATH` without `cargo` and `rustup`) and the whole package
   tree is unchanged.
6. Packages without `AsheBridge.toml` produce byte-identical output to `42bfc23`.
7. `ashe-query` dependencies and the architecture check are unchanged.
8. `check` exit status and codes are unchanged; only generated-file paths in its
   diagnostics become relative.
9. Latency and peak RSS, measured with the exact-output harness
   (`benchmarks/ai-native/measure_symbols.py`): existing classes before and after,
   interleaved, with 95% bootstrap intervals and load recorded; plus one v1 and
   one v2 class as a first baseline, with fixture and binary hashes.

Generated fixtures for v2 depend on the pinned nightly toolchain and host
target, so they are generated in the test, as the existing v2 tests do.

## 10. Pending

- Authorization to implement.
- The `Sources/` symlink gap: fix in a separate PR before or after 0b.
- No blocker for the design. Implementation must include R1.
