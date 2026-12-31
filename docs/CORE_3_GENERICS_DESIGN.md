# CORE-3: generics design

Status: **approved architectural decisions (owner, 2026-12-28), design document only.** Base: `main` at `13f6d90` (CORE-2 closed by PR #148 and PR #153). Implementation is authorized only for CORE-3a, the canonical identity and deterministic mangling infrastructure (§11). Everything else in this document is planned, not authorized.

Related: `CORE_LANGUAGE_II.md` §3.1 (monomorphization), `CORE_2_NUMERICS.md`, `ARGUMENT_LABELS.md`, `MEMORY_MODEL.md`, `docs/research/core-3/` (reproducible scripts and raw results).

## 0. Executive summary

Approved decisions:

| ID | Decision | Section |
| --- | --- | --- |
| D-G1 | Explicit generic arguments in function calls are **deferred**. Option D: contextual inference first. Explicit arguments in type positions are kept | §2 |
| D-G1d | No `type_arguments` field in call nodes. Inferred arguments live in the semantic model | §2.4 |
| D-G2 | `Result` stays builtin. Inferred `.success` and `.failure` are the CORE-3 target. No ABI change | §3 |
| D-G3 | Contextual inference from arguments, expected types, return types, literals, `nil`, and struct and enum constructors. Deterministic, no implicit conversions | §4 |
| D-G4 | Public limits of 512 instances and 16 levels are withdrawn. Structural detection stays where correct. Internal, evidence-based guards are required for termination and resources | §5 |
| D-G5 | `extension Box: Equatable where T: Equatable`. Rules in §8 | §8 |
| Identity | Canonical semantic identity of specializations, and deterministic mangling, before generic structs | §7, §11 (CORE-3a) |
| Codegen | Monomorphization. Semantic identity, specialization, layout and codegen stay separate layers | §7 |
| Security | #139 and #152 are independent. Blocker assessment for exposing generic surfaces to untrusted input is in §9 | §9 |

Key evidence behind the decisions:

- **No purely syntactic rule makes `name<T>(args)` a generic call and keeps every current comparison.** `g(a < b, c > (d))` is valid and runs today as two comparisons (`4a13d90`, output `false`). Reading `ident<list>(` as generic changes that program. Blood 0.0.26 reads it as generic and fails later, in name resolution.
- The owner's motivations match this evidence: compatibility, no relational ambiguity, a parser independent of declarations and of semantic resolution, no turbofish, no second bracket syntax.

## 1. What exists today

Measured on `main` `13f6d90` (the code of `4a13d90`, release CLI, macOS ARM64).

| Area | State | Evidence |
| --- | --- | --- |
| Generic functions `fn f<T>(...)` | Implemented, monomorphized | `identity<T>` builds and runs with a user struct argument, §6 |
| Instance registry | Implemented | `register_generic_instance` in `crates/ashe-semantics/src/analyzer/generics.rs`: key `(name, type arguments)`, names `name$ashe$N` (discovery-order ordinal), hash index above `GENERIC_INSTANCE_INDEX_THRESHOLD = 64` (a lookup index, not a semantic limit) |
| Type-growing recursion | Rejected, finitely | `fn wrap<T>(value: T, depth: Int)` calling `wrap([value], depth - 1)` → `recursive generic instantiation of 'wrap' changes type arguments and cannot be monomorphized finitely` at depths 4, 16 and 64. Source: `crates/ashe-semantics/src/diagnostics.rs:444` |
| Inference from arguments | Implemented | `generic_inference.rs`, `generic_calls.rs` |
| Constraints `T: Copyable`, `T: Equatable` on functions | Implemented | runs |
| Generic functions across `await` | Implemented | `async fn echo<T>(value: own T)` awaited in a `taskgroup` |
| Generic `struct` / `enum` | Not implemented | `struct Box<T> { value: T }` → `expected '{' after struct name, found Less` |
| Explicit type arguments `f<Int>(x)` | Not implemented | parsed as a comparison → `unknown name 'first'` |
| Result | Builtin, one synthetic enum per `(T, E)` (`__AsheResultN`) | `result_enum_type` |
| `Optional` parameters `T?` | Partial | `pick(4)` works; `pick(nil)` cannot infer `T` |
| `main` signature | No return type | `fn main() -> Int` → `main must not declare a return type` |

Marginal cost of an instance is in §6.

## 2. D-G1: explicit generic arguments

### 2.1 Evidence

| Input | Ashe `4a13d90` (release) | Blood 0.0.26 (`blood check`) | Swift (`test/Parse/generic_disambiguation.swift`) |
| --- | --- | --- | --- |
| `first<i64>(7)` / `first<Int>(x)` | Unknown name (read as comparison) | accepted | Parsed as generic. Swift 6 rejects explicit specialization of a global function (`generic<Int>(0)`) |
| `first::<i64>(7)` | — | **syntax error** ("type arguments follow the name directly") | — |
| `g(a < b, c > (d))` | **valid, comparisons, runs** | **`type_argument: local binding 'a' takes no type arguments`** (resolved later) | Parsed as generic (the test's comment: "Parses as generic because of lparen after '>'") |
| `g((a) < b, c > (d))` | — | accepted | — |
| `g(a < b, c > d)` | valid, comparisons | accepted | comparison |
| `a << 2`, `c >> 1`, `(a < b) == (c > d)` | valid | accepted | comparison |

Simulation (`docs/research/core-3/rule_simulation.py`, a token-level model, not Ashe's parser): rules that let `f<T>(x)` work with bare `<` (R1–R3) all change `g(a < b, c > (d))`; `f[T](x)` (R4) changes `table[i](x)` unless names are consulted; `f::<T>(x)` (R5) and no explicit arguments (R6) keep every current meaning. R3 caps **nesting depth** at 64 (not total tokens; a 33-argument list is still recognized). Its cost on `a < a < …` is linear: 511,904 steps at N=4000, against 16,004,000 for R1. The bound removes the quadratic cost, not the change in meaning. Raw output: `docs/research/core-3/rule_simulation.results.txt`.

### 2.2 Decision (approved: option D)

- **Deferred:** explicit generic arguments in function calls (`f<Int>(x)`, `f::<Int>(x)`, `f[Int](x)`). No spelling is chosen. No turbofish. No second bracket syntax for generics.
- **Kept:** explicit generic arguments in **type positions** (`Box<Int>` in annotations and in other types), which the parser already reads and which are needed by CORE-3b.
- **Not a shortcut:** a name-based or same-file guard is not an option (§13).

Three separate concepts are kept apart:

| Concept | Example | Status |
| --- | --- | --- |
| Type specialization | `Box<Int>` in `const b: Box<Int>` | Planned for CORE-3b (type position parsing) |
| Generic value construction | `Box(value: 1)` with inferred `T` | Planned for CORE-3b, inference per §4 |
| Generic function call | `identity(x)` with inferred `T` | Implemented today; explicit-argument form deferred |

### 2.3 How to resolve insufficient inference without explicit arguments

When inference cannot determine a parameter, the programmer uses one of these, in this order. Each is covered by a negative test (§11):

1. **Typed binding:** `const v: Int8 = identity(1)`. The expected type supplies `T` (D-G3).
2. **Typed argument:** a value of the wanted type, or an annotated binding passed in: `const seed: Int8 = 1` then `identity(seed)`.
3. **Return context:** a function whose declared return type fixes `T`: `fn pick8() -> Int8 { return identity(1) }`.
4. **Otherwise:** a diagnostic naming the parameter and listing these three options.

The explicit form is revisited only when a real use case fails all three. Its reopening criteria: a corpus program or a language-level feature (for example, returning-only parameters in CORE-5 protocols) that cannot be written with 1–3.

### 2.4 D-G1d: no AST field

- No `type_arguments` field is added to call nodes now. This avoids a speculative public AST change.
- Inferred arguments are recorded in the semantic model (`generic_inference.rs` output, keyed by call site identity), not in the syntax tree.
- The field is added only when the deferred explicit form is approved, in the same PR that uses it.

## 3. D-G2: `Result`

- `Result` stays builtin. It is not migrated to an Ashe prelude during CORE-3.
- Approved target for CORE-3d: `.success(value)` and `.failure(error)` inferred from the expected type. Without an expected type the constructor is an error, never guessed.
- Diagnostics print `Result<T, E>`, not `__AsheResultN`.
- One synthetic enum per `(T, E)` stays. Its ABI and representation do not change without demonstrated need.
- Migration path preserved: a later prelude can define `Result` as a generic enum in Ashe. That is CORE-5 work and is not authorized here.
- Not verified against Swift's standard library. No `Result` source was read.

## 4. D-G3: contextual inference

### 4.1 Sources and precedence

For each type parameter, sources are considered in this order. Only the sources listed are used:

1. **Argument types** (concrete types of the arguments, after their own inference).
2. **Expected type** of the expression: binding annotation, parameter type of the enclosing call, or the declared return type of the enclosing function.
3. **Constructor context:** a struct or enum constructor whose result is expected to have a known generic type.

Literals, `nil`, and `Optional` are handled as follows:

- An integer or float literal takes its concrete type from the first source that provides one. Without any source it keeps its default type (`Int` or `Float64`), as today.
- `nil` needs an `Optional` expected type. Otherwise it is an error. `pick(nil)` infers `T` from an expected `T?`.
- `.success(v)` and `.failure(e)` (CORE-3d) need an expected `Result` type.

### 4.2 Rules

- **Determinism:** unification is order-independent. The result must not change with argument order.
- **No implicit conversion** between established types. `Int8` to `Int` stays an error. A literal never widens across a concrete type.
- **No arbitrary inference:** a parameter with no source is an error. The diagnostic names the parameter and lists the three options of §2.3.

### 4.3 Diagnostics

| Case | Diagnostic content |
| --- | --- |
| Argument and expected type disagree (`identity(x)` where `x: Int` and the binding expects `Int8`) | Names both sources and both types; no partial result |
| Parameter not inferable (`make<T>() -> T?` used unannotated) | Names the parameter; lists the options of §2.3 |
| Incompatible constraints (`T: Copyable` with a non-`Copyable` argument, or conflicting bounds from two arguments) | Names the parameter, the constraint and the argument that fails it |
| `nil` without `Optional` expected type | Names the expected type or its absence |

Each row needs a negative test in CORE-3c or CORE-3d.

## 5. D-G4: recursion, expansion and resource limits

### 5.1 Five distinct cases

| Case | Example | Rule |
| --- | --- | --- |
| Same-instance recursion | `fn f<T>(x: T) { f(x) }` | Allowed. The instance is found in the registry |
| Independent specializations | N distinct struct arguments to `identity` | Allowed. Each is a separate instance. Bounded only by resources (below) |
| Recursive type expansion | `wrap<T>` calling `wrap([value])` | Rejected by the existing structural rule (§1) when it is correct. Not the only guarantee of termination |
| Infinite inline layout | `struct Node { next: Node }` | Rejected. Recursive layout needs indirection (`MEMORY_MODEL.md`) |
| Resource exhaustion | Very many or very large instances, deep expressions | Controlled by internal guards (below) |

### 5.2 Termination does not depend on the structural rule

The structural rule (`recursive generic instantiation ... cannot be monomorphized finitely`) is kept because it is correct where it applies. It is not sufficient to guarantee termination, because a finite-looking chain can still generate unboundedly many instances through paths it does not model. Termination therefore needs an internal guard as well.

### 5.3 Internal guards

- **Purpose:** keep the compiler terminating and within resource bounds. Not a language rule.
- **Form:** a per-compilation budget on specialization count and on specialization depth (the chain length of instances created from instances). Exceeding it reports a controlled diagnostic at the originating call site, with the instance chain. It never aborts.
- **Thresholds:** set from measurement on representative programs, recorded with host and toolchain. No threshold is documented as a language constant. The threshold is not visible in the public diagnostic text beyond the category.
- **Test-only overrides:** the budget can be lowered by a test-only configuration to prove the diagnostic path.
- **Stack:** deep expression recursion is outside this guard. It is covered by §9.

### 5.4 Withdrawn

The 512-instance and 16-level values are withdrawn as public constraints. They were not derived from measurement.

## 6. Scaling measurements

Generator and harness: `docs/research/core-3/scale_bench.py`. Two programs:

- **independent**: N distinct structs `S0..S(N-1)`, each passed to `identity<T>`. N unique specializations.
- **repeated**: one struct, N call sites. One specialization.

The harness generates the source, computes the exact expected stdout, builds with `ashe build --release`, runs the executable, and records a sample **only** when stdout equals the expected bytes, stderr is empty and the exit status is 0. Any failure aborts that configuration (no timing is recorded). Five samples per configuration.

Results (`docs/research/core-3/scale_results.tsv`, all PASS). Provenance recorded in the file header:

- Host: Darwin 27.3.1, arm64. Clang: Homebrew `clang version 22.1.8`. Ashe: `ashe 0.1.0`, binary SHA-256 `427d556b…56db16`, built from `4a13d90`.
- Per row, the TSV also records the source SHA-256, the executable SHA-256, and every sample.

| Mode | N | Build p50 (s) | Build p95 (s) | Peak RSS (MB) | Executable (bytes) | Unique specializations (`nm`) |
| --- | --- | --- | --- | --- | --- | --- |
| independent | 1 | 0.188 | 0.204 | 47.4 | 34,040 | 1 |
| independent | 10 | 0.200 | 0.209 | 47.5 | 35,048 | 10 |
| independent | 100 | 0.222 | 0.234 | 51.5 | 45,288 | 100 |
| independent | 512 | 0.324 | 0.364 | 76.5 | 92,632 | 512 |
| independent | 1000 | 0.466 | 0.494 | 103.7 | 165,192 | 1000 |
| repeated | 1 | 0.191 | 0.200 | 47.4 | 34,040 | 1 |
| repeated | 10 | 0.197 | 0.199 | 47.7 | 34,040 | 1 |
| repeated | 100 | 0.194 | 0.200 | 47.4 | 34,040 | 1 |
| repeated | 512 | 0.232 | 0.238 | 54.5 | 34,040 | 1 |
| repeated | 1000 | 0.264 | 0.270 | 63.0 | 50,568 | 1 |

Method:
- **Interleaved rounds.** Each of the five rounds measures every configuration once, in the same order. Host drift is spread across configurations; round identities are kept in the TSV (`round_samples_s`).
- p95 is nearest-rank over five values, so with five samples it is the maximum.
- Each sample is recorded only after stdout matches the expected bytes, stderr is empty and the exit status is 0.
- Single run on one host. Earlier runs on the same code gave different absolute times (up to 2× on this host). The table supports relative trends only, not a performance claim. Repeated runs on a fixed host state, and the cross-module and IR measurements, belong to CORE-3g.
- Peak RSS includes a fixed cost of about 47 MB, which dominates small N.
- The earlier "3 KB per instance" figure did not reproduce. Marginal size here is about 130 bytes per trivial instance, for this program only.
- **Pending for CORE-3g (approved requirement):** cross-module specializations, recursive expansion inside the guards of §5.3, IR size, compile-time per phase, and compiler memory on realistic bodies. Each needs a fixture and an emit or phase-timing option.

## 7. Architecture

### 7.1 Layers

Kept separate, so that a later hybrid model can be evaluated without rewriting them:

| Layer | Responsibility | Input | Output |
| --- | --- | --- | --- |
| Semantic identity | What a generic declaration and its normalized arguments are | Declarations, types | Canonical key |
| Specialization | Which instances exist and their semantic types | Canonical keys, call sites | Instance table |
| Layout | Size, alignment and field offsets of a concrete type | Instance table | Layout table |
| Code generation | IR for each instance | Instance table, layouts | LLVM IR |

Monomorphization is the approved strategy (§7.3). No dynamic metadata, no new witness tables, no mandatory type erasure, and no second execution model are introduced.

### 7.2 Canonical identity and mangling (CORE-3a)

Semantic identity of a specialization is a structured value, not a hash:

- Declaration identity: the package-qualified module path plus the declaration's **overload signature**, as defined in `ARGUMENT_LABELS.md` (base name, arity, ordered labels, parameter types). Source position, file order and internal names are not part of it, so reordering declarations does not change identity (property 5).
- Normalized type arguments: aliases resolved to their targets; nominal types by package-qualified declaration; `T?` normalized to `Optional<T>`; tuples and arrays in a fixed form; no source spelling, no spans, no ordinals.
- Two spellings of the same type (for example an alias and its target) produce equal keys.

Mangling is derived from the key:

- Form: `name$ashe$<digest>`, where the digest is a truncated SHA-256 of the canonical key's serialized bytes. The digest is a naming device.
- **The digest is never the identity.** The registry stores the full canonical key. Lookups compare keys, not digests.
- **Collisions:** if two different keys produce the same digest, the registry reports an internal compiler diagnostic with both keys. Tests inject a colliding digest function to prove the path. The fallback is to lengthen the digest deterministically, not to add a discovery-order counter.
- Discovery order does not affect names or identity. Debug output may show the ordinal, but it is not part of the mangled name.
- Mangling is internal. It is not an ABI guarantee. `@export` and FFI keep their current rules, and generic `@export` remains rejected.
- SHA-256 is an existing dependency to check before use (`docs/reuse-decisions.md`), not a new one.

Required properties, each with a test in CORE-3a:

1. Equal keys for equivalent aliases.
2. Distinct keys for distinct nominal types, including same-named types in different modules or packages.
3. Module and package separation.
4. Deduplication: one instance per key across call sites and across modules.
5. Determinism under reordering of discovery (same program, changed order of declarations and call sites, same names).
6. Reproducibility across compilations (same names on repeated builds, and on different working directories).
7. No dependency on memory addresses, absolute paths, or arbitrary counters.
8. Collision detection and treatment (injected collision).
9. The existing semantic behavior is preserved: the program corpus and existing generic tests give the same results and outputs.

**Implementation status (CORE-3a, PR #157).** The key and the name are implemented as above, with one deliberate gap. The declaration part of the key is currently the resolver's canonical function name (`__ashe.<package>.<module>.function.<name>`), which is unique per declaration because overload resolution is not implemented yet. Overload signatures are **not** part of the key. When overloading lands, the declaration part must include the full overload signature (base name, arity, ordered labels, parameter types, per `ARGUMENT_LABELS.md`) so that the key selects the declaration unambiguously; two overloads that share a canonical name must never share a specialization. That change alters names and requires its own review; it is not part of CORE-3a.

### 7.3 Code generation strategy

- **Monomorphization** for CORE-3. Each distinct key yields one instance.
- Measurements in §6 do not justify shared generic code.
- Layers in §7.1 keep the hybrid option open. The option is evaluated later from CORE-3g data, not designed now.

### 7.4 Alternatives considered for codegen

| Model | Used by | Fit now |
| --- | --- | --- |
| Full monomorphization | Rust, Zig, Nim (Nim verified only at parser level) | **Chosen** |
| Shared code with runtime metadata and witness tables | Swift (metadata records, witness tables per argument, `TypeMetadata.rst`) | Not approved now (§7.3) |
| Hybrid | Rattle (fuel-based copying, shared otherwise, run-time tables); Go (shape-based sharing with compile-time dictionaries) | Future option; evaluate after CORE-3g |

Go's gcshapes and dictionaries carry GC-related information. Ashe has no GC. Only the sharing idea transfers, keyed on layout and ownership operations.

### 7.5 Other architecture items

- **Specialized layout:** one LLVM named type per struct instance, from substituted fields (CORE-3b).
- **Ownership:** generic parameters carry the existing modes. `copy T` requires `T: Copyable` at the instance. Drop glue and owned-storage predicates work per concrete type. `Copyable` does not mean "no cleanup" (`AGENTS.md`).
- **Async:** the conservative rule (own or valid copy parameters) applies unchanged to generic parameters.
- **AI-native:** explicit type arguments in type positions live in the AST. Inferred arguments live in the semantic model. Instances live in the specialization table. `ashe-query` lists instances on demand and does not duplicate generic declarations in output.

## 8. D-G5: conditional conformance

### 8.1 Syntax

`extension Box: Equatable where T: Equatable`.

### 8.2 Rules

- **Conjunction only.** `where T: A, U: B` requires both. There is no disjunction in CORE-3.
- **Per instance.** A conditional conformance holds for an instance when its constraints hold for that instance's concrete arguments. It is checked when the instance is formed, or when a use requires the conformance.
- **Missing constraint:** a located error naming the conformance, the constraint and the instance (`Box<Own>` used as `Equatable` without `Own: Equatable`).
- **Synthesis:** `Equatable` is synthesized for a struct only if each field type conforms at the instance. `Copyable` is structural: an instance is `Copyable` when every substituted field is. Synthesis is never silent for an unconditional conformance on a generic type.
- **Explicit conformances on generic types** are written only as `extension ... where`. An unconditional conformance on a generic type is allowed only when no constraint is needed.
- **Coherence across modules:** a conformance `Box: P` may be declared only in the module that declares `Box` or the module that declares `P`. Otherwise it is rejected (orphan rule). The conformance set of an instance is the same regardless of which module asks, because the rule admits one declaring module per pair.
- **Overlapping conformances rejected:** two conformances for the same `(type, protocol)` pair are rejected even when their `where` clauses differ, unless they provably cannot both hold for any instance. CORE-3f uses the conservative form: any second conformance for the same pair is rejected.
- **Scope:** `Copyable` and `Equatable` only. `Hashable` and numeric protocols are not part of CORE-3 (they belong to CORE-5 and later).

### 8.3 Evidence

- Mojo (verified at `modular/modular@30aec8972`, `Mojo/docs/site/code/manual/parameters/index/conditional_conformance.mojo`): a method-level `[StrElementType: Writable & Copyable & Deinitable, //]` with `self: Container[StrElementType]`. Conditional behavior is written on the self type, not with `where`. Kept as an alternative, not chosen.
- Swift (search snippet, not a full page read): `extension Array: TextRepresentable where Element: TextRepresentable`.
- Rust and Blood: not verified for conditional conformances. No claims are made from them.

## 9. Compiler security and depth

Independent investigations, not fixed in CORE-3: **#139** (deeply nested parentheses abort) and **#152** (long binary-operator chains abort, between 5,000 and 10,000 terms in the release CLI).

Blocker assessment, as requested, for exposing generic surfaces to untrusted input (`ashe-query`, MCP, future AI-native interfaces):

| Surface | Affected by #139 or #152 | Blocker? |
| --- | --- | --- |
| `ashe check`, `ashe build` on untrusted files | Yes: a crash on valid-looking input | Not a blocker for local CLI use with trusted files. A blocker for any service that accepts untrusted source |
| `ashe symbols`, `ashe types`, `ashe references` (query) | Yes: the documented #139 reproduction aborts `symbols` and `types` too | Blocker for an MCP or LSP server that accepts untrusted packages. Not a blocker for trusted local use |
| Generic declarations in queries (CORE-3) | Same parser and analyzer paths | Inherits the same blocker |

Rules:
- Do not expose query or MCP access to untrusted source before #139 and #152 are fixed, or until the server runs each request in an isolated process with a crash boundary.
- Fixes to #139 and #152 are separate PRs, separate from CORE-3. Mixing them requires an explicit justification in that PR's description.
- CORE-3 generic expressions are expected to reach the same depth. The stage that adds generic expression parsing (CORE-3e, if ever authorized) waits for the depth fix.

## 10. Decisions and their status

| ID | Decision | Status |
| --- | --- | --- |
| D-G1 | Explicit generic arguments in calls: option D | **Approved.** Explicit form deferred with reopening criteria (§2.2) |
| D-G1d | No `type_arguments` field now | **Approved** (§2.4) |
| D-G2 | `Result` builtin; inferred `.success` and `.failure` as target | **Approved** (§3) |
| D-G3 | Contextual inference sources, rules, diagnostics | **Approved** (§4) |
| D-G4 | Withdraw public limits; internal evidence-based guards | **Approved** (§5). Thresholds pending measurement in CORE-3g |
| D-G5 | `extension Box: Equatable where T: Equatable` with the rules of §8 | **Approved** (§8) |
| Identity and mangling | Canonical semantic identity, deterministic mangling, collision handling | **Approved** (§7.2). **Integrated** in CORE-3a (PR #157, merge `e3ac036`) |
| Codegen | Monomorphization | **Approved** (§7.3) |
| Security | #139 and #152 independent | **Approved** (§9) |

## 11. CORE-3 plan (revised)

Each stage is a separate PR, validated on `main` before the next starts. CORE-3a is integrated. CORE-3b is integrated (PR #170, merge `acd6fc5`, §11.4). CORE-3c-1 (representation and identity) and CORE-3c-2 (opaque validation, substitution and instance registry) are integrated (PR #177, merge `97fc48f`, with iterative expansion and the measurements in [`research/core-3/CORE_3C_MEASUREMENTS.md`](research/core-3/CORE_3C_MEASUREMENTS.md)). CORE-3c-3 is authorized in a separate PR after that integration; CORE-3c-4, CORE-3c-5 and CORE-3d to CORE-3g are not authorized. The temporary rejection of generic `struct` stays until CORE-3c-4 and its gates pass.

### 11.1 Order change and reason

The approved first stage, canonical identity and deterministic mangling, was not a separate stage in the previous plan. Its dependencies were implicit in CORE-3b (layout names depend on mangling). It is now CORE-3a and comes before any parser or language change. The remaining stages are renumbered. Explicit call arguments are no longer a stage (D-G1 option D).

### 11.2 Stages

| Stage | Scope | Dependencies | Acceptance criteria | Tests |
| --- | --- | --- | --- | --- |
| **CORE-3a** (Integrated: PR #157, merge `e3ac036`) | Canonical identity of specializations (§7.2): semantic key, alias normalization, nominal identity by package and module, deterministic digest mangling, collision handling, registry keyed by full key. No language change | Approved §7.2; `reuse-decisions.md` entry for SHA-256 if a new dependency is needed | Properties 1–9 of §7.2 hold. Corpus and existing generic tests produce identical output. No public syntax, AST, ABI or diagnostic text change except the internal names | Unit tests for key normalization and collisions; cross-module and reordering tests; reproducibility test across two builds in different directories; existing `cargo test --workspace` |
| CORE-3b (Integrated: PR #170, merge `acd6fc5`, §11.4) | Parser: type parameters on `struct` and `enum`; `Name<Args>` in type positions. No expression change | 3a | Existing programs parse identically; no expression parse change | Parser unit tests; lexer and parser fuzzing; corpus probe |
| CORE-3c | Generic `struct`: inferred and annotated construction, field access, per-instance layout and drop | 3a, 3b, §4 | Runs in Debug and Release; layout probe matches Clang per instance | Language tests; ASan and UBSan on heap fields; negative tests of §4.3 |
| CORE-3d | Generic `enum` with payload bindings in `switch`; `nil` and `Optional` inference; `Result` constructors `.success`/`.failure` (D-G2) | 3c, §4 | Exhaustiveness per instance; `pick(nil)` infers; no expected type is an error; diagnostics print `Result<T, E>` | Per-instance tests; negative ambiguity tests; size measured |
| CORE-3e | Conditional conformance and synthesized `Equatable`/`Copyable` for instances (§8) | 3c, 3d | `Box<Int>: Equatable` holds; `Box<Own>` without `Equatable` fails with a located error; overlapping and orphan conformances rejected | Conformance tests; `symbols` fixtures |
| CORE-3f | Query and AI-native output for generic declarations and instances | 3c–3e; §9 blocker assessment for query exposure | Instances listed on demand; no duplication of declarations | `ashe-query` fixtures |
| CORE-3g | Measurements (§6): compile time per phase, IR size, executable size, compiler memory, cross-module and recursive cases, guard thresholds | 3c–3e | All samples, p50/p95, host and toolchain recorded; guard thresholds set from data | `docs/performance.md` method; exact-output checks |

### 11.4 CORE-3b status

Scope: syntax, public AST, resolver scope and a temporary semantic boundary. No semantic instantiation, layout, IR or backend change.

- **Integration (Integrated):** PR #170 merged into `main` as `acd6fc535451bc41e891c61475a835e4608cb268`, pinned with `--match-head-commit f8b00c81160b68af34658e60e6ca57a11df30d00` (reviewed head; `main` had no commits beyond it, so no sync). Gates on that head: merge state CLEAN, zero unresolved threads, the GitHub Codex bot review on `f8b00c8116` with no findings, Ubuntu 24.04 and GitGuardian green, and the `lexer`, `parser` and `package_manifest` fuzzers green. Post-merge on `acd6fc5`: `Frontend fuzzing` run `52593404086` (all three fuzzers success) and `CI` run `52593404311` (Ubuntu 24.04 and Fedora 44 success).

- **Integration of CORE-3a:** PR #157 merged at `e3ac036448e6ec5e3c701f4ed2550bbc1564f472`. Independent review by Codex CLI (`gpt-6-luna`, read-only) on the exact HEAD `21ccbf2` found no pending findings and confirmed the P2 thread fixed; the GitHub bot review did not respond to `cfa4f25` and was replaced by this exceptional review, as authorized for #157 only. Post-merge: Ubuntu 24.04, Fedora 44 and the `lexer`, `parser` and `package_manifest` fuzzers green on `e3ac036`.
- **Public AST change:** `StructDecl` and `EnumDecl` gain `type_parameters: Vec<TypeParameter>`, reusing the function representation. Non-generic declarations use an empty list. Span shifting covers the new spans. Consumers audited: the parser, the resolver (`ashe-modules`), the analyzer, and `ashe-query` (which reads names only and reaches declarations only through the analyzer, so it fails with the boundary diagnostic like the other semantic commands).
- **Recognized syntax:** `struct Box<T> { value: T }`, `struct Pair<T, U> { first: T, second: U }`, `enum Maybe<T> { case some(T) case none }`, constraints (`struct Container<T: Copyable & Equatable>`), and conformances after the parameter list (`struct Box<T>: Equatable`). The parameter list is shared with functions (`generic_type_parameters` in the parser). Struct fields keep their existing comma separator rule: `struct Pair<T, U> { first: T second: U }` is not accepted and the tests use commas.
- **Resolver:** parameters of a struct or enum are in scope for its fields, payloads, and constraints. They shadow module symbols inside that declaration only, and public interface validation accepts them.
- **Temporary boundary:** `semantic.generic_declaration_unsupported` (message: `generic struct|enum \`Name\` is not supported yet`). Analysis stops before any type is resolved, so no specialized layout, IR or backend code sees a generic declaration. `check`, `build`, `run`, `symbols`, `types` and `references` fail with the same code. Duplicate parameters are reported as `semantic.duplicate_type_parameter` by the analyzer, the same code as for functions. Removed in CORE-3c/3d when instantiation lands.
- **Limitations:** the analyzer reports only the generic-declaration diagnostics while any generic declaration exists; other errors in the same file appear after it is removed. Explicit generic arguments in expressions remain rejected (§2.2). Overload signatures are not part of the identity (§7.2).
- **Stack surface (#139, #152):** the new grammar adds a flat parameter list and reuses the existing type-argument parser. It does not add a new recursive production; nesting depth is the same as existing generic type arguments. Those issues are not fixed here.

Deferred, not a stage: explicit generic arguments in calls (§2.2). Reopened only by a real use case that §2.3 cannot express.

### 11.3 Dependency graph

```
3a identity ── 3b parse type params ── 3c struct ── 3d enum + Result ── 3e conformance ── 3f query
                                          └──────────────────────────────┘ 3g measurements
```

## 12. Risks

- **Silent meaning change.** Not applicable while explicit call arguments are deferred. Any future explicit-argument work repeats §2.
- **Stack depth.** Operator chains (#152) and parentheses (#139). Generic expression work waits for the fix (§9).
- **Identity mistakes.** Two spellings treated as different types, or two different types merged. Mitigated by the properties of §7.2 and by tests in 3a.
- **Digest collisions.** Mitigated by full-key storage and an injected-collision test. A collision in practice is reported, not silently merged.
- **Instance growth.** Costs measured for trivial bodies only. Realistic bodies are measured in 3g.
- **Guard thresholds.** Set from data in 3g. A threshold set too low would reject valid programs; the diagnostic must say that the limit is internal and how to reduce instances.
- **Unverified external claims.** Rust and Blood conditional conformances, Nim instantiation, Zig per-instance rule, and Swift's `Result` and conformance chapter are not verified. No decision depends on them.

## 13. Discarded alternatives

- **Same-file declaration guard.** Rejected by the owner. Moving a declaration between files would change parsing.
- **Turbofish `f::<T>()`** as the explicit form. Rejected by the owner.
- **`f[T]()` without names.** Indistinguishable from indexing (`table[i](x)`).
- **`F(T)` call-shaped generics.** Go rejected it for ambiguity with conversions and function types (`golang/proposal` 43651).
- **Turbofish-free `f<T>()` with a purely syntactic rule.** Changes valid programs (§2.1).
- **Runtime dictionaries or metadata now.** A second execution model. Not justified by measurements (§7.3).
- **Public instance and depth limits** (512 and 16). Withdrawn (§5.4).
- **Hash as identity.** Rejected: the digest is a naming device only (§7.2).
- **Discovery-order ordinals in names.** Rejected: names must not depend on discovery order (§7.2, property 5).

## 14. Verified sources

Each source was read in this investigation. SHAs are default-branch heads on 2026-12-28, unless stated.

| Language | Source | Commit | Verified |
| --- | --- | --- | --- |
| Rust | `compiler/rustc_parse/src/parser/path.rs` (`rust-lang/rust`) | `be2bf37fd7` | `PathStyle::Expr`: in expressions `x<y>` is a comparison by default; `x::<y>` is "unambiguously a path" |
| C# | `src/Compilers/CSharp/Portable/Parser/LanguageParser.cs` (`dotnet/roslyn`) | `3d56c95bad` | `ScanTypeArgumentList`: follow-token set after the closing `>`; identifier counts only in pattern, `is`, `out`, tuple contexts; token-based, no symbol lookup |
| Go | `src/go/parser/parser.go` (`golang/go`) | `54e67ef56b` | `parseIndexOrSliceOrInstance`: a single index is an index; instance recognized only with a comma list |
| Go | `design/43651-type-parameters.md` (`golang/proposal`) | `83ee2aaf9f` | "Why not `F<T>`": `w < x, y > (z)` cannot be decided without types |
| Go | `design/generics-implementation-dictionaries-go1.18.md` | `83ee2aaf9f` | gcshapes; compile-time dictionaries; instance cache per package; unbounded type creation unsupported |
| Swift | `test/Parse/generic_disambiguation.swift` (`swiftlang/swift`) | `6228f6664b` | `(a < b, c > (d))` tested as generic parse; `generic<Int>(0)` warning in Swift 5, error in Swift 6 |
| Swift | `lib/Parse/ParseType.cpp` | `6228f6664b` | `canParseAsGenericArgumentList`, `isGenericTypeDisambiguatingToken` |
| Swift | `docs/ABI/TypeMetadata.rst` | `6228f6664b` | Generic metadata stores per-argument metadata and witness tables |
| Swift | `docs/GenericsManifesto.md` | `6228f6664b` | Type arguments determined by inference; explicit `f<Int>` "not in scope" |
| Swift | `lib/Parse/ParseExpr.cpp` | `6228f6664b` | Postfix generic references use `canParseAsGenericArgumentList` |
| Nim | `compiler/parser.nim` (`nim-lang/Nim`) | `ec37ba09b7` | `[` after a primary is a suffix; instantiation versus indexing not verified past parsing |
| Zig | `doc/langref.html.in` (`ziglang/zig`) | `18ce961fca` (2026-12-09) | Generics as `comptime` parameters, for example `List(i32)`. Per-instance rule not located |
| Mojo | `Mojo/docs/site/code/manual/parameters/index/*.mojo`, `Mojo/docs/compiler/manual/ParameterSugar.md` (`modular/modular`) | `30aec89727` | `[ ]` parameters on declarations and calls; `_` partial binding; `//` inferred parameters; self-type conditional conformance. Separation from subscripting not verified |
| Blood | `compiler/syntax/parse/expr/type_args.blood` (`anomalyco/blood`) | read at `38d4a92c`; `dev` now `06ab12b334` | Token lookahead with no symbol lookup. Binary v0.0.26 (SHA256 verified); results in §2.1 |
| Rattle | `docs/REFERENCE.md`, `docs/GUIDE.md`, `compiler/backend/passes/quick-specialize/README.md`, `compiler/backend/abi/tables/README.md` (`anthropics/rattle`) | `3237c1496b` (2026-12-17, Apache-2.0) | "Generic code is compiled once"; fuel-based copying; run-time tables never freed. Research release. Compiler written in Rattle's own languages; LLVM only in notices |

Not verified: Rust and Blood conditional conformances, Nim instantiation, Zig per-instance rule, Swift `Result` and conformance chapter.

### 14.1 Adopt or avoid

| Language | Adopt | Avoid |
| --- | --- | --- |
| Rust | Turbofish reasoning; monomorphization | Angle-bracket calls in expressions without `::` |
| Swift | Inference-first scope; explicit function arguments deferred | Runtime metadata for now |
| Go | Documented parseability reasoning; compile-time dictionaries as a later model | `F[T]` without names |
| C# | Token-follow lookahead as a model | Treating an identifier after `>` as a generic cue |
| Zig | Comptime parameters as a future option for value parameters | Undocumented per-instance rules |
| Nim | Suffix parsing with `[` after a primary | Splitting indexing from instantiation without verified rules |
| Mojo | `[ ]` parameters, `_` partial binding, `//` inferred parameters | Syntax identical to indexing without verification |
| Blood | Token lookahead without symbol lookup | Reading `g(a<b,c>(d))` as generic and deferring the error |
| Rattle | Separation of compile-time and run-time costs | Never-freed runtime tables for Ashe's memory model |

## 15. Prototype and measurement record

- `proto/core-3-d-g1` (local, never pushed) contained a same-file speculative parser. Rejected by the owner. Superseded; must not be merged. Its negative results are recorded here: the unguarded rule was quadratic on `a < a < …` and overflowed at 1,600 terms in a 2 MiB test thread, and it misread `pair(x < y, z > (w))`.
- `docs/research/core-3/rule_simulation.py`: token-level comparison of R1–R6. Negative results: R1–R3 change valid programs; R3 needs a nesting bound.
- `docs/research/core-3/scale_bench.py` and `scale_results.tsv`: correctness-gated scaling harness and its output (§6). An earlier generator and single-sample run were superseded and removed.
- Negative result on Ashe syntax: `struct Box<T>` is not parseable; `wrap([value])` recursion is rejected finitely.

Pre-existing parser overflow is tracked by #139 and #152.
