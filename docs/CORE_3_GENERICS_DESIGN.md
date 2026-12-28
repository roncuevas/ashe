# CORE-3: generics design

Status: **design proposal for owner review. No CORE-3 functionality is implemented or authorized.** Public syntax decisions D-G1 to D-G5 are open until the owner approves them. Base: `main` at `9bc8182` (CORE-2 closed on `main` once PR #148 merges; see `CORE_2_NUMERICS.md` §16.6).

Related: `CORE_LANGUAGE_II.md` §3.1 (monomorphization), `CORE_2_NUMERICS.md`, `ARGUMENT_LABELS.md`, `MEMORY_MODEL.md`.

## 1. What exists today

Measured on `main` `9bc8182` with the built CLI (macOS ARM64, Clang 22.1.8).

| Area | State | Evidence |
| --- | --- | --- |
| Generic functions `fn f<T>(...)` | Implemented, monomorphized | `fn first<T>(values: Array<T>) -> T` runs for `Int` and `String` |
| Instance registry | Implemented | `register_generic_instance` in `crates/ashe-semantics/src/analyzer/generics.rs`: key `(name, type arguments)`, names `name$ashe$N`, fixpoint expansion, hash index above 64 instances |
| Inference from arguments | Implemented | `generic_inference.rs`, `generic_calls.rs` |
| Constraints `T: Copyable`, `T: Equatable` on functions | Implemented | runs |
| Generic functions across `await` | Implemented | `async fn echo<T>(value: own T)` awaited in a `taskgroup` |
| `Optional` parameters `T?` | Partial | `pick(4)` works; `pick(nil)` cannot infer `T` |
| Generic `struct` / `enum` | Not implemented | `struct Box<T>` → parser error `expected '{' after struct name, found Less` |
| Explicit type arguments `f<Int>(x)` | Not implemented | parsed as comparison → `unknown name 'first'` |
| `Result<T, E>` | Builtin, one synthetic enum per `(T, E)` (`__AsheResultN`) | `result_enum_type` |
| User-written `Result` values | Not implemented | `.success(v)` → `expected an expression, found Dot` |
| Return-type-only inference | Not implemented | `make<T>() -> T?` assigned to `Int?` → `cannot infer generic type parameter 'T'` |
| Literal argument from binding type | Not implemented | `const x: Int8 = id(1)` → `expected type Int8, found Int` |
| User protocols | `var` requirements only | `fn` requirement → `expected 'var' property requirement` (CORE-4) |
| Builtin protocols | `Copyable`, `Equatable` | `BUILTIN_PROTOCOL_NAMES` in `crates/ashe-ast/src/reserved.rs` |
| FFI and `@export` with type parameters | Rejected by design | `ffi.rs` |
| Query tools | Generic functions shown | `symbols` prints `fn first<T: Copyable>(...)`; `types` prints `T`, `Array<T>` |

Observed cost, single host, indicative only (not a gate): `id<T>` with 1 instance, `build --release` 0.18 s, executable 34,040 bytes; with 13 instances, 0.46–0.59 s, 70,528 bytes. Roughly 3 KB and 30–40 ms per extra instance, including a `print` per instance.

## 2. Prototype evidence for D-G1 (explicit type arguments)

An isolated parser prototype (`proto/core-3-d-g1`, local worktree, not pushed, not for merge) adds a speculative rule to the postfix loop: an identifier followed by `<`, a comma-separated type list, a closing `>`, and then `(` is a generic call head. On failure the position and any split `>>` closer are restored, and no diagnostic is emitted.

Results:

| Probe | Result |
| --- | --- |
| 12 cases: explicit argument, zero arguments, `wrap<Array<Int>>(v)`, `wrap<Map<Int, Array<Int>>>(v)`, `a < c && d > (e)`, `a << 2`, empty list, trailing comma, unclosed call | All as expected |
| Repository corpus: 103 `.ashe` files, 94 parse as programs | 0 heads recognized. The 9 that do not parse are `Package.ashe` manifests and intentional malformed fixtures |
| Misread: `pair(x < y, z > (w))` with no generic declaration | Without a file-level guard: recognized as a head (wrong). With the guard below: correct comparison |
| Chain `a < a < … < b`, no declaration, rule without guard | Quadratic: 6.9 ms (n=200), 27 ms (400), 108 ms (800), 244 ms (1200). Stack overflow at n=1600 in a 2 MiB test thread |
| Same chain with the guard | Linear: 0.21 ms (200), 0.42 (400), 0.83 (800), 1.24 (1200) |
| Chain `first<first<…Int` with `first` declared, rule with guard | Quadratic and overflowing: 32 ms (400), 125 ms (800), overflow between 800 and 1600 |

Two findings are independent of this rule and are recorded for debt, not fixed here:
- `main` already aborts with stack overflow on a left-associative chain of about 800 terms in a debug build: `a < a < … b` and `1 + 1 + … 1`. Measured: 600 terms compile to normal diagnostics; 800 abort (SIGABRT). This is a pre-existing depth limit in the expression tree (analysis or lowering recursion), reproduced on the `main` binary.
- The `Parser` already pre-scans `struct` names (`known_struct_names`). The guard reuses that technique.

### Proposed D-G1 rule (for owner decision)

1. **Syntax.** `name<T1, T2>(args)` in expressions is an explicit generic call. Not turbofish: the owner rejected `::<` (see §8). Decision D-G1a.
2. **Guard.** Recognition is attempted only when `name` is declared as `fn name<` in the same source file. This mirrors `known_struct_names`. Cross-module generic calls need the loader to supply the set of generic function names from package interfaces before parsing. Decision D-G1b.
3. **Bounds.** Each attempt is capped: at most 16 nested type-argument levels and a 256-token window. A longer or deeper list is not a head and falls back to the comparison. The cap bounds per-position work, so total parse work stays linear in the number of candidate positions. The cap is an implementation constant, not public syntax.
4. **Failure.** A failed attempt restores the position and split closer and emits no diagnostic. Diagnostics of the comparison reading are unchanged.
5. **Residual ambiguity.** When a declared generic name is used as a comparison operand inside a call argument list, `f(first < a, b > (c))`, the rule reads a head. The documented fix is parentheses around the operand: `f((first) < a, b > (c))`. Decision D-G1c: accept this residue, or require a different spelling.
6. **Shifts and `>>`.** `<<` is a different token and is unaffected. `>>` closing uses the existing split mechanism (`expect_generic_close`), already exercised by nested type annotations.
7. **Recovery.** A head followed by a malformed argument list reports the argument error at its own span, not a comparison error. Verified: `first<Int>(values` reports the call error after the head is recognized.
8. **AST and query.** A head needs a `type_arguments` field on the call node. That is a public AST change and touches every match on `ExpressionKind::Call`. `ashe-query` would expose the arguments in `symbols`/`references`. Decision D-G1d.

Not yet checked: the rule's effect on `ashe-query` and AI-native outputs, which needs the AST change first. Not measured: release-build stack depth, and cross-module behavior.

## 3. D-G2: `Result`

- Keep `Result` builtin during CORE-3. Do not migrate it to an Ashe prelude yet.
- Target: inferred constructors `.success(value)` and `.failure(error)`, inferred from the expected type (for example `return .success(v)` in a function returning `Result<T, E>`). Without an expected type the constructor is an error, never guessed.
- The synthetic enum keeps one instance per `(T, E)`. Diagnostics must print `Result<T, E>`, not `__AsheResultN`.
- Later migration to a generic enum in an Ashe prelude waits for CORE-5 (prelude and standard protocols). This document does not authorize that migration.

## 4. D-G3: contextual inference

Approved direction: inference from arguments and from expected types, covering literals, `nil`, and constraints derived from an expected return type. Rules proposed:

- **Sources, in precedence order:** explicit type arguments (CORE-3e), then argument types, then the expected type of the expression (binding annotation, parameter type, or return type of the enclosing function).
- **Literals** take the first concrete candidate from the expected type; they never widen across established types. No implicit conversion between existing types is added (`Int8` to `Int` remains an error).
- **Ambiguity:** if two sources give different concrete types for one parameter, the error names both sources. If a parameter has no source, the error names the parameter and suggests an explicit argument.
- **Determinism:** unification is order-independent; the result must not depend on argument order.
- **Not inferred:** a type parameter appearing only in the return type with no expected type (`make<T>() -> T?` unannotated) is an error.

## 5. D-G4: recursion and expansion limits

Three different things share the word "recursion" and must be diagnosed separately:

1. **Layout recursion**: `struct Node { next: Node }`. Stays rejected. Recursive layout needs indirection, which belongs to the ownership design (`MEMORY_MODEL.md`), not CORE-3.
2. **Generic function recursion**: `fn f<T>(x: T) { f(...) }` with the same instance. Allowed, because the instance is found in the registry. Recursion that grows the type (`f<T>` calls `f<Array<T>>`) is expansion, see 3.
3. **Specialization expansion**: `f<T>` calling `f<Array<T>>` produces infinitely many instances. Bound: a maximum instance count per generic declaration (proposed 512) and a maximum type-nesting depth (proposed 16). Exceeding either is a diagnostic at the call site naming the instance chain.

The 16-level type-nesting cap is shared with the D-G1 speculative cap.

## 6. D-G5: conditional conformance

Approved as the CORE-3f goal. Proposed syntax, to be decided: `extension Box: Equatable where T: Equatable`, matching Swift's shape, which the owner has not yet reviewed in Ashe syntax.

Conformance kinds to distinguish:
- **Synthesized**: `Copyable` and `Equatable` derived structurally from fields (`copy` rules, `ARGUMENT_LABELS.md`).
- **Explicit**: user-written conformance `struct P: Equatable`, which exists for non-generic structs.
- **Conditional**: holds only when listed constraints hold for the instance. Checked per instantiation, not once per declaration.

`Copyable` is structural: an instance is `Copyable` when every substituted field is. `Equatable` synthesized for `Box<T>` requires `T: Equatable` at the instance. Lifecycle classes stay separate: `Copyable` does not mean "no cleanup" (`AGENTS.md` lifecycle rule).

## 7. Architecture

- **Monomorphization only.** No runtime type dictionaries, no second execution model. A future shared generic compilation is possible but is not designed here.
- **Canonical instance identity.** `(declaration id, canonical type arguments)`. Canonical form: resolved nominal names, normalized optionals and tuples. Two spellings of one type map to one identity.
- **Deduplication across modules.** The instance registry is per compilation. Cross-module reuse requires stable identity keys that do not depend on module order. Proposed: the key is the canonical type string plus the declaring module's package-qualified name.
- **Deterministic mangling.** `name$ashe$N` today uses an ordinal, which depends on discovery order. Proposal: derive the suffix from a stable hash of the identity key, with the ordinal kept only as a tie-breaker in debug output. Decision needed before generic structs, because layout names depend on it.
- **Specialized layout.** Each struct instance is one LLVM named type (`%ashe.struct.Box.Int`), computed from substituted fields. Existing layout probes (`float32_layout.rs` pattern) extend to instances.
- **Ownership and borrowing.** Generic parameters carry the ownership modes already in the language. `copy T` requires `T: Copyable` at the instance. Drop glue and the owned-storage predicates work per concrete type, so instances reuse them.
- **Async.** Generic instances crossing `await` follow the existing frame rules. The conservative async restriction (own or valid copy parameters) applies unchanged to generic parameters.
- **Expansion limits.** §5.
- **Compile-time and size impact.** Measure per instance on fixed fixtures with interleaved runs and p50/p95, following `docs/performance.md`. No budget is proposed as a gate.
- **Query and AI-native tools.** `symbols`, `types` and `references` print type parameters and instantiated names. Diagnostics name the type parameter and the instance chain. Requires the AST field from D-G1d.

## 8. Decisions requiring the owner

| ID | Decision | Options | Recommendation |
| --- | --- | --- | --- |
| D-G1a | Explicit type-argument syntax | `f<T>()` (owner preference), `f::<T>()` (Rust) | `f<T>()` with the speculative guard above. The owner rejected turbofish; this document does not override that |
| D-G1b | Recognition scope | same-file declarations only, or loader-supplied set for packages | Same-file now; loader set as a follow-up with its own design |
| D-G1c | Residual ambiguity | accept with documented parentheses fix, or stricter spelling | Accept and document |
| D-G1d | AST field for type arguments | add `type_arguments` to call nodes | Required for any D-G1 implementation |
| D-G2 | `Result` constructors | inferred `.success`/`.failure` now | Approved as target by the owner; design details in §3 |
| D-G4 | Expansion limits | 512 instances, 16 nesting levels | Confirm numbers |
| D-G5 | Conditional conformance syntax | `extension Box: Equatable where T: Equatable` | Confirm syntax; the owner asked for a definitive proposal before implementation |
| Mangling | Stable mangling scheme | ordinal (today) or stable hash | Stable hash before generic structs |

## 9. Staged plan

Each stage is a separate PR, with its own tests, and does not start until the previous one is merged and validated on `main`. Nothing here is authorized for implementation yet.

| Stage | Scope | Dependencies | Acceptance criteria | Tests |
| --- | --- | --- | --- | --- |
| CORE-3a | Parser: type parameters on `struct` and `enum`; `Name<Args>` in type positions; speculative explicit call heads (D-G1) behind the guard | D-G1a–d | Existing programs parse identically; corpus false positives remain 0; linear timing on the §2 probes | Parser unit tests; corpus probe; lexer and parser fuzzing |
| CORE-3b | Generic `struct` with inferred and annotated arguments; field access; per-instance layout and drop | 3a, D-G4 | Runs in Debug and Release; layout probes match `clang` for each instance | Language tests; ASan and UBSan on heap fields |
| CORE-3c | Generic `enum` with payload bindings in `switch`; `Optional` and `nil` expected-type inference | 3b, D-G3 | `switch` exhaustiveness per instance; `pick(nil)` infers from expected type | Tests per instance; negative tests for ambiguity |
| CORE-3d | `Result` constructors `.success`/`.failure` from expected type | 3c, D-G2 | Constructors infer; no expected type is an error; diagnostics print `Result<T, E>` | Tests for each `(T, E)` used; size measured |
| CORE-3e | Explicit type arguments on calls, using the 3a rule | 3a | `first<Int>(x)` runs; undeclared names keep the comparison behavior | Corpus probe; ambiguity suite |
| CORE-3f | Conditional conformance and synthesized `Equatable` for instances; query output for generic types | 3b, D-G5 | `Box<Int>: Equatable` holds, `Box<Own>` without `Equatable` fails with a located error | Conformance tests; `symbols` fixtures |
| CORE-3g | Compile-time and binary size evidence on fixed fixtures | 3b–3f | Recorded with samples, p50/p95, host and toolchain | `docs/performance.md` method |

Existing programs must keep compiling unchanged at every stage.

## 10. Comparison with Swift and Rust

Verification status is stated per claim.

| Topic | Rust | Swift | Ashe (proposed) | Verified |
| --- | --- | --- | --- | --- |
| Generic structs and enums | Yes (Rust Book chapter 10 covers them) | Yes (Generics chapter exists) | Yes, CORE-3b | Rust: page content, indirect. Swift: chapter title only, not read |
| Explicit arguments in expression position | `::<` required, "to avoid ambiguity with the less-than operator" (Rust Reference, paths) | Not confirmed in this session | `f<T>()` with a speculative guard | Rust: confirmed quote. Swift: not confirmed |
| Conditional conformance | Via `impl<T: Bound> Trait for S<T>` (not verified in this session) | `extension Array: TextRepresentable where Element: TextRepresentable` (Protocols chapter example, from search snippet) | `extension Box: Equatable where T: Equatable` (proposal) | Swift: example seen in search results, not from a full page read |
| Generic codegen | Monomorphization | Specialization and a generic fallback | Monomorphization only | Not verified against sources; Ashe decision per `CORE_LANGUAGE_II.md` §3.1 |
| Result-like type | Generic enum in std, `Ok`/`Err` | Generic enum in the standard library, `.success`/`.failure` | Builtin with inferred constructors | Not verified against Swift sources |

Distinctions that are Ashe decisions, not borrowed from either language: `f<T>()` syntax chosen over turbofish; one synthetic `Result` per `(T, E)`; `copy T` ownership modes; monomorphization without a second model; the file-level guard on explicit heads.

Limitations of this comparison: two of the three Swift claims could not be read from a full page in this session, and the Swift explicit-call syntax was not found. Those rows must be re-verified before the document is treated as final.

## 11. Open risks

- The 800-term stack overflow in `main` is pre-existing and affects any deep expression (§2). CORE-3 does not fix it, but generic chains can reach the same depth.
- Explicit heads add a speculative parse path. The cap bounds it, but cross-module behavior is unmeasured.
- Stable mangling changes names of instances already emitted. Nothing is shipped with generics yet, so the change is free now and costly later.
- The 16-level and 512-instance limits are proposals. They need a measured justification before becoming public.
