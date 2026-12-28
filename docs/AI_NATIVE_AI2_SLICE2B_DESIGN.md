# AI-2 slice 2b: references to locals, parameters and members (design proposal)

**Status:** approved on 2026-12-27 (F1–F6, section 11). **2b-1 is closed** (PR #118, squash commit `69bbc5f`; section 14). 2b-2 is designed in [`AI_NATIVE_AI2_SLICE2B2_DESIGN.md`](AI_NATIVE_AI2_SLICE2B2_DESIGN.md); G1–G5 are approved; its implementation is authorized and completed in its own pull request, not integrated, and not to be merged without authorization. 2c, partial analysis and AI-3 are not authorized.

## 1. Scope

Uses, in the root package, of:

- local bindings and function parameters;
- struct fields, enum cases and protocol property requirements.

Not included, because Ashe does not support them: closures and methods. Not included by choice: built-in members (`count`, `append`, `checkedAt`, the wrapping, saturating and checked operations, `Result.success`/`failure`), tuple indices, argument labels, generic type parameters, expression types (2c), partial analysis, AI-3.

## 2. One authority

The semantic analyzer already decides all of these, and then discards the decision. An opt-in recorder, off by default, writes `name range -> target` where each decision is taken. Nothing re-derives a scope or a member outside the analyzer. `move_analysis` keeps its own name maps for ownership; it is **not** a source of records.

| Decision today | Where (`ashe-semantics/src/analyzer`) |
|---|---|
| Parameter introduction | `statement_bindings.rs`, `check_function` |
| Pattern bindings, `switch` payloads | `statement_bindings.rs`, `bind_pattern` |
| Named `const`/`var`, `if const`, `for`, `catch` | `statements.rs` |
| Identifier lookup and task capture | `expressions.rs` (`ExpressionKind::Identifier`), `statements.rs` (`Task`) |
| Field access, enum case value | `expressions.rs` (`MemberAccess`) |
| Assignment to a field | `statement_bindings.rs`, `check_assignment` path |
| Enum constructor, built-in members | `calls.rs` |
| Protocol property through a bound | `protocols.rs`, `protocol_property_type` |

The list is where to start reading, not proof of completeness; section 9 is how completeness is tested.

**What the recorder needs.** A `LocalBinding` is a type, mutability and a constant, keyed by name in a map that is cloned per scope. It does not know where it was declared, and the task-capture entry copied from it does not either. The alternatives, with sizes measured on macOS ARM64 at `d012895`:

| Alternative | Size per binding | Cost when recording is off | Assessment |
|---|---|---|---|
| A. A `Span` field | 80 → 96 bytes | every clone of every scope copies 20 % more | simple, permanent cost |
| B. A 4-byte definition index; definitions live in a table that exists only when recording | 80 → 80 bytes (fits existing padding) | a field write, no allocation | **preferred** |
| C. A side map kept only when recording, parallel to the scopes | 80 bytes | none | must copy and drop with every scope; it would be a second implementation of scoping |

B keeps one authority: the index travels with the binding through the analyzer's own maps. 2b-1 adds a test that fixes the size and measures `check` anyway; if B turns out unclear or wrong, clarity and correctness win over its size.

**Member owners.** The analyzer knows the receiver's type by canonical name. The resolver exports `canonical name -> (module, kind, name)`; the query must not parse `__ashe.` strings.

## 3. Lexical scopes and shadowing

Scopes come only from the analyzer's maps. Measured with `ashe check` on `d012895`:

| Case | Result |
|---|---|
| `const x` in a nested `if` block under an outer `x` | rejected, name already declared |
| `switch` payload binding over an outer local | rejected |
| `if const x = x` | accepted: shadows |
| `for i in …` over an outer `i`, or over a parameter `i` | accepted: shadows |
| `catch e` over an outer `e` | accepted: shadows |
| Same name in sibling blocks, or declared after an inner block | accepted: distinct bindings |

So a name does not identify a binding, and neither does name plus function. In `if const x = x`, the value is a use of the outer `x` and the block's uses belong to the new one.

## 4. Captures

Ashe has no closures. The only captures are by `task` blocks, inside `taskgroup`/`concurrent`, of immutable bindings from the surrounding scopes. A captured name is a **use of the outer definition**, not a new symbol; nested tasks chain to the same definition. Two kinds are accepted and both are recorded: a `Copyable` value is copied, and a non-`Copyable` value such as a `Future` is moved into the task on its last use (`task_block_moves_a_non_copyable_future_capture_once`). A rejected capture, such as a mutable binding or a use after that move, fails analysis, so no records exist. `async const` introduces an ordinary binding.

## 5. Identity

| Target | Canonical text | Notes |
|---|---|---|
| Parameter | `{function id}/parameter:{name}@{start}` | |
| Local | `{function id}/local:{name}@{start}` | pattern, `if const`, `for`, `catch`, `switch` payload |
| Field, case, requirement | `{owner id}.{name}` | owner id is a slice 1 `SymbolId`; a discriminator is reserved for overloads and absent |

`{start}` is the byte offset of the defining name in the module of the function. `.` and `/` cannot occur in identifiers.

**Stability.** Local and parameter ids are valid **only for the analyzed version**: any edit before the definition changes them. The `sha256` list of the response lets a consumer detect that; a consumer must discard local ids when a hash changes. Member ids are as stable as their owner's id and name.

**Generics.** A generic body is analyzed once, with type parameters. Records name the generic declaration; specializations never appear. A field reached through a generic bound is a protocol requirement, not the field of whichever type is instantiated.

**Owner of a member.**

- Field access on a concrete struct: that struct. Through a `typealias`, the underlying struct, which is the type the analyzer computed.
- Enum case in a value, constructor or `switch` pattern: the enum.
- Property on a generic receiver: the protocol requirement. Two bounds may declare the same property (`T: A & C` is accepted); the use is reported under each requirement that the analyzer's resolution actually establishes (F2).
- A concrete field and a protocol requirement are always two identities. When a conformance check links them, `relatedTo` states that relation, apart from `references`, which holds direct uses only (F3). No relation is inferred from equal names.
- `references` is **not** a safe rename mechanism by itself, for any target.

## 6. Name ranges

As in 2a, the existing lexer only supplies ranges for a decision already taken: the name before `:` in a parameter, the identifier after `for` or `catch`, the name after `.` in a case pattern, the last matching token of a member access (which may end in `)`), the label of a struct literal field.

**Technical debt.** `for`, `catch`, switch cases, members, parameters and every slice 2a reference would get their ranges from name spans in a future AST/CST (AI-4), removing this repeated lexing. Recorded; not a change to make for this slice, since CORE owns the AST.

## 7. Interaction with known compiler defects

- #111: in a package, `f()` calls a function even if a local `f` is in scope. The analyzer never sees a local use there, so none is recorded. The same rewrite applies to a local named like a visible enum used with `.`; records follow what the package compiler does.
- #116: binding annotations naming declared types fail analysis, so such packages have no records.

Neither is fixed here, and no test pins either behaviour: tests assert agreement with `check`.

## 8. Surface and phases

`references` keeps its two selectors. Locals and members are not listed by `symbols`, so a consumer obtains their ids with `--file`/`--offset`.

**Schema (F4).** Version 1 gains `target.kind` and `target.name`. No existing field changes its name, type or meaning, and ids of top-level declarations are unchanged. Consumers must ignore fields they do not know; this is stated in `CLI.md`. A consumer that compares whole documents byte for byte does see a difference: in this repository that is `measure_references.py`, updated in the same change. 2b-1 tests that every field of a 2a response is still present with the same value.

| Phase | Content | Compiler change | Status |
|---|---|---|---|
| 2b-1 | Parameters and locals, captures included | definition index on bindings; recorder | closed (sections 13 and 14) |
| 2b-2 | Fields, cases, requirements and their relations | recorder at member decisions; owners by declaration span ([design](AI_NATIVE_AI2_SLICE2B2_DESIGN.md), which replaces the resolver table of section 2) | implemented, not yet integrated |

Each is one pull request with its own gate.

## 9. Acceptance criteria and tests

1. Hand-written expected definition and uses for every introduction form and every member form in section 2, including each row of section 3, copied and moved captures, nested tasks, `unsafe` blocks, string interpolation, parentheses and comments, generic functions, and root packages that use dependency types.
2. Metamorphic rename of each local and parameter with exactly its uses: `check` still passes and the renamed symbol has the same uses. Not a completeness proof; with shadowing an omitted use can still compile.
3. Completeness check: over every fixture, each identifier expression and member access the analyzer accepts has a record or is in an explicit list of excluded kinds (built-ins, tuple indices, top-level names recorded by 2a). A new expression form without a record fails this.
4. A record key (module, name range) has one target, except the requirement case of F2; a debug assertion checks repeat visits.
5. Recording off: identical `Analysis` and diagnostics. Recording on: the same errors in the same order.
6. No internal name (`__ashe`, `__Ashe`) in any output.
7. Fail closed, determinism, no writes, as in 2a. Ubuntu on the pull request and Fedora run manually.

## 10. Performance

- `check`, `build` and `symbols` against `main`, Debug and Release, latency and peak RSS, exact output, with an A/A control. The host could not resolve Debug `check` below 1 ms in 2a; say so again if it persists.
- `references` on a local-dense and a field-dense fixture, expected documents not produced by the binary under test.
- Report the cost of the binding field separately (off), since it is paid by every compilation.

## 11. Decisions

Approved on 2026-12-27.

| # | Decision |
|---|---|
| F1 | 2b-1 (locals, parameters) then 2b-2 (members, protocol relations); only 2b-1 now |
| F2 | Report every link that semantic resolution establishes; none by name coincidence |
| F3 | Separate identities for fields and requirements; `relatedTo` for semantic relations; no claim of rename safety |
| F4 | Add `kind` and `name` to schema version 1, compatibly |
| F5 | Generic type parameters and argument labels are excluded |
| F6 | `{function id}/parameter\|local:{name}@{start}`, valid only for the analyzed version |

## 12. Pending work

- References to generic type parameters.
- References to argument labels.
- Name spans from a future AST/CST (section 6).

## 13. 2b-1 implementation (2026-12-27)

`analyze_recording` returns the unchanged `Analysis` plus the definitions and uses, recorded where `analyzer` introduces and looks up bindings. Storage is alternative B; a test fixes `LocalBinding` at 80 bytes. `references` records locals only when the query can name one (a position, or an id containing `/`). Bindings of dependency, `Std` and generated modules are not targets.

Evidence: hand-annotated expectations for every introduction form, shadowing, copied and moved captures; unmarked offsets name no binding; rename of each binding; a text sweep over the repository's single-file programs that every token spelling a binding is accounted for; identical `Analysis` and errors with and without recording. The sweep and the rename are not proofs of completeness.

Measurements: macOS ARM64, 60 interleaved rounds, exact output, load average 5 to 20, baseline `a8eb9df`; raw data in `benchmarks/ai-native/results/ai2-slice2b1-*`. **Correction (2026-12-27):** `ab_check_latency.py` read the load it records as `loadavg_before_run` after the measured rounds, so the load quoted here for `check`, `build` and `symbols` is the load at the end of each run, not at its start. These runs are not equivalent to later ones, which record both ends and are gated on the load at the start (slice 2b-2).

| Comparison | Release | Debug |
|---|---|---|
| `check`, paired median delta | −0.11 to −0.03 ms | −0.02 to +0.21 ms |
| `build` | −0.19 to +0.18 ms, intervals include zero | −0.04 to +0.16 ms, intervals include zero |
| `symbols` | −0.06 to 0.00 ms, intervals include zero | −0.02 to +0.09 ms |
| `references`, local against its function (1000 bindings, 3000 occurrences) | 8.6 against 7.6 ms p50, +0.9 MiB | 34.1 against 27.1 ms p50, +0.8 MiB |

Limits:

- An A/A control (two copies of the Debug baseline) showed +0.65 to +0.73 ms for `check`. Debug differences below about 1 ms cannot be resolved on this host, including the +0.21 ms of large `check`.
- With recording off, peak RSS of Release `symbols` on the large package was +0.42 MiB (about 2 %). Cause not determined; Debug did not show it.
- The local-query cost covers recording, identity and rendering together, not recording alone.

## 14. 2b-1 closure (2026-12-27)

Merged through PR #118. The 4-byte definition index in `LocalBinding` was approved, keeping the observed size of 80 bytes.

Accepted limitations:

- Peak RSS of Release `symbols` on the large package, with recording off, was +0.42 MiB (about 2 %). Cause unknown.
- Debug measurements cannot resolve differences below about 1 ms on the measurement host.
- Querying a local costs more than querying its function: +1.0 ms and +0.9 MiB in Release on the 1000-binding fixture.
- The tests do not guarantee that no use can be missing.
- The 80-byte size is an observation on the tested 64-bit targets (macOS ARM64, Linux x86_64), not a layout guarantee for every platform. The test that fixes it may need revisiting on another target.
