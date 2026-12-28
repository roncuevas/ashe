# CORE-3: generics design

Status: **design proposal for owner review. No CORE-3 functionality is implemented or authorized.** Public syntax and limit decisions (D-G1 to D-G5 and mangling, §9) are open. Base: `main` at `6e2816c` (PR #148 merged; CORE-2 closure is tracked in `CORE_2_NUMERICS.md` §16.6).

Related: `CORE_LANGUAGE_II.md` §3.1 (monomorphization), `CORE_2_NUMERICS.md`, `ARGUMENT_LABELS.md`, `MEMORY_MODEL.md`, and `docs/research/core-3/` (reproducible scripts and results).

## 0. Executive summary

- **Central finding.** No purely syntactic rule can make `name<T>(args)` a generic call and keep every existing comparison unchanged. The program `g(a < b, c > (d))` is valid and runs today as two comparisons (`Ashe` code at `4a13d90`, output `false`). A rule that reads `ident<list>(` as a generic call changes its meaning. Blood 0.0.26 reads the same text as a generic call and fails later, in name resolution. Swift's parser test suite treats this input as a generic parse. Go's design documents the same example and rejects angle brackets for this reason.
- **Consequence for D-G1.** The owner's preference, `f<T>()` without `::<`, cannot be implemented without either breaking that program or consulting names. The options are in §2. This document recommends deferring explicit call arguments (option D) until contextual inference (D-G3) exists.
- **Limits (D-G4).** The 512-instance and 16-level values are withdrawn as public constraints. Ashe already rejects type-growing recursion with a finite-growth diagnostic that does not depend on any count. Measured costs show 1,000 specializations build in about 0.6 s. Any resource guard should be internal and calibrated from measurement.
- **Code generation.** Keep monomorphization. Swift (runtime metadata and witness tables) and Rattle (run-time tables, selective copying) show shared-code models. They need runtime metadata or tables, which are not justified for Ashe now. Keep identity keys and specialization data separate from IR so a shared model remains possible later.
- **Guard.** The same-file declaration guard from the earlier prototype is withdrawn. It would make parsing depend on where a declaration lives, which the owner rejected.
- **Pre-existing debt.** Long left-associative operator chains overflow the stack in the release CLI between 5,000 and 10,000 terms. Registered as #152. It is separate from #139 (parenthesized nesting).

## 1. What exists today

Measured on `main` `6e2816c` (the code of `4a13d90`), release CLI, macOS ARM64.

| Area | State | Evidence |
| --- | --- | --- |
| Generic functions `fn f<T>(...)` | Implemented, monomorphized | `identity<T>` builds and runs with a user struct argument, §6 |
| Instance registry | Implemented | `register_generic_instance` in `crates/ashe-semantics/src/analyzer/generics.rs`: key `(name, type arguments)`, names `name$ashe$N`, hash index above `GENERIC_INSTANCE_INDEX_THRESHOLD = 64` (a lookup index, not a semantic limit) |
| Type-growing recursion | Rejected, finitely | `fn wrap<T>(value: T, depth: Int)` calling `wrap([value], depth - 1)` → `recursive generic instantiation of 'wrap' changes type arguments and cannot be monomorphized finitely` at depths 4, 16 and 64. Source: `crates/ashe-semantics/src/diagnostics.rs:444` |
| Inference from arguments | Implemented | `generic_inference.rs`, `generic_calls.rs` |
| Constraints `T: Copyable`, `T: Equatable` on functions | Implemented | runs |
| Generic functions across `await` | Implemented | `async fn echo<T>(value: own T)` awaited in a `taskgroup` |
| Generic `struct` / `enum` | Not implemented | `struct Box<T> { value: T }` → `expected '{' after struct name, found Less` |
| Explicit type arguments `f<Int>(x)` | Not implemented | parsed as a comparison → `unknown name 'first'` |
| Result | Builtin, one synthetic enum per `(T, E)` (`__AsheResultN`) | `result_enum_type` |
| `Optional` parameters `T?` | Partial | `pick(4)` works; `pick(nil)` cannot infer `T` |
| `main` signature | No return type | `fn main() -> Int` → `main must not declare a return type` |

Marginal cost of an instance is in §6, measured with a fixed generator.

## 2. The ambiguity and the decision it forces (D-G1)

### 2.1 Evidence

Real ambiguous inputs, checked against the real tools:

| Input | Ashe `4a13d90` (release) | Blood 0.0.26 (`blood check`) | Swift (`test/Parse/generic_disambiguation.swift`) |
| --- | --- | --- | --- |
| `first<i64>(7)` / `first<Int>(x)` | Unknown name (read as comparison) | accepted | Parsed as generic. Swift 6 rejects explicit specialization of a global function (`generic<Int>(0)`) |
| `first::<i64>(7)` | — | **syntax error** ("type arguments follow the name directly") | — |
| `g(a < b, c > (d))` | **valid, comparisons, runs** | **`type_argument: local binding 'a' takes no type arguments`** (resolved later) | Parsed as generic (the test's comment: "Parses as generic because of lparen after '>'") |
| `g((a) < b, c > (d))` | — | accepted | — |
| `g(a < b, c > d)` | valid, comparisons | accepted | comparison |
| `a << 2`, `c >> 1`, `(a < b) == (c > d)` | valid | accepted | comparison |

Blood's parser decides from tokens with a lookahead: `expr_type_args_follow` in `compiler/syntax/parse/expr/type_args.blood` (read at `38d4a92c`) uses a 32-level delimiter stack and no symbol lookup. The same text is still ambiguous for it, and the load phase rejects the result, so Blood also depends on later checking for that input. Blood's own tests keep `a < b || c > (d)` as a comparison, but they do not cover the comma form.

### 2.2 Rules and simulation

`docs/research/core-3/rule_simulation.py` runs six candidate rules on token streams. It is a model of the decision, not Ashe's parser. It only considers `ident <`, as a real rule must. Results are in `rule_simulation.results.txt`.

| Rule | `g(a < b, c > (d))` | `f<Int>(x)` | Cost on `a < a < …` (N=4000) | Semantic dependence |
| --- | --- | --- | --- | --- |
| R1 syntactic: type list closes, `(` follows | generic (changes valid program) | generic | 16,004,000 steps unbounded | none |
| R2 C#-style follow-token set (simplified, no identifier context flags) | generic (changes valid program) | generic | same as R1 | none |
| R3 R1 with a nesting bound of 64 | generic (changes valid program) | generic | 258,976 steps, linear in N | none, but the bound is part of the rule |
| R4 `f[T](x)` (Go, Mojo, Nim style) | not a generic reading | not a generic reading | constant | a `[` suffix cannot be told from `table[i](x)` without names (`table[i](x)` is valid today) |
| R5 `f::<T>(x)` (Rust) | comparison | comparison; generic only with `::<` | constant | none (Blood 0.0.26 rejects `::<` in expressions) |
| R6 no explicit arguments (Swift-style) | comparison | comparison; inference only | constant | none |

Reading the table: R1–R3 are the only rules that let `f<T>(x)` work with bare `<`, and they all change `g(a < b, c > (d))`. R4 changes `table[i](x)` unless names are consulted. R5 and R6 are the only syntactic options that keep every current program's meaning. The simulation confirms that bounded lookahead (R3) removes the quadratic cost, but it does not remove the change in meaning.

### 2.3 Options for the owner

| Option | What it means | Breaks valid code | Uses names | Notes |
| --- | --- | --- | --- | --- |
| **A** `f<T>(x)` with R1 or R3 | Generic call whenever `ident<list>(` closes | Yes: `g(a < b, c > (d))` | No | Needs a pre-1.0 migration note. Blood takes this route. Swift's expression parser uses lookahead for generic *types* (`A<B>.c()`) but rejects explicit *function* specialization. Rust does not take this route |
| **B** `f::<T>(x)` (Rust) | Turbofish | No | No | Zero ambiguity. The owner rejected it earlier; reopening needs a decision |
| **C** `f[T](x)` | Index-shaped generic | Yes, for `table[i](x)`, unless names are consulted | Yes, to keep `table[i](x)` | Go and Mojo resolve this with types or names. A name-based guard is not acceptable under the owner's rule |
| **D** Defer explicit call arguments; implement contextual inference first (D-G3) | `f(x)` with inference from arguments and expected type. Return-only parameters use an annotated expected type | No | No | Matches Swift's stated scope: explicit function arguments were deferred, not added. Cheapest to reverse |

**Recommendation: D.** It keeps every program's meaning, creates no name-based parse, and lets CORE-3 proceed through structs, enums, and inference. If explicit calls are needed later, B is the only option with no breakage and needs a reopened decision. A keeps the owner's preferred spelling but needs an explicit migration of `g(a < b, c > (d))`-shaped code.

Parentheses (`(a) < b`) remain the user-facing escape hatch for comparisons in every option.

## 3. D-G2: `Result`

- Keep `Result` builtin during CORE-3. Do not migrate it to an Ashe prelude yet.
- Target (owner-approved): inferred constructors `.success(value)` and `.failure(error)`, inferred from the expected type. Without an expected type the constructor is an error, never guessed.
- The synthetic enum keeps one instance per `(T, E)`. Diagnostics must print `Result<T, E>`, not `__AsheResultN`.
- Not verified against Swift's standard library in this investigation. No `Result` source was read.
- Migration to a generic enum in a prelude waits for CORE-5. This document does not authorize it.

## 4. D-G3: contextual inference

Sources, in precedence order:

1. Explicit type arguments, only if D-G1 chooses A, B or C.
2. Argument types.
3. Expected type of the expression: binding annotation, parameter type, or enclosing return type.

Rules:

- **Literals** take the first concrete candidate from the expected type. They never widen across established types. No implicit conversion is added (`Int8` to `Int` stays an error).
- **Ambiguity:** two sources giving different concrete types for one parameter produce an error naming both sources.
- **Missing source:** a parameter with no source is an error naming the parameter and suggesting an annotated expected type.
- **Determinism:** unification is order-independent.
- **Return-only parameters** with no expected type are an error, for example `fn make<T>() -> T?` used unannotated.

Evidence: Swift's Generics Manifesto (`docs/GenericsManifesto.md`, commit `6228f6664b`) states that the type arguments of a generic function "are always determined via type inference", and defers `let x = f<Int>` as not in scope. The probe in §6 confirms Ashe's current inference from arguments works.

## 5. D-G4: recursion and expansion

Three things share the word "recursion". They are diagnosed separately.

1. **Layout recursion** (`struct Node { next: Node }`): stays rejected. Recursive layout needs indirection, which belongs to `MEMORY_MODEL.md`.
2. **Same-instance generic recursion** (`fn f<T>(x: T)` calling `f(x)`): allowed. The instance is found in the registry.
3. **Type-growing recursion** (`wrap<T>` calling `wrap([value])`): already rejected finitely by a semantic rule, at depths 4 to 64 (§1). The rule does not depend on a count, so it needs no public number.

Resource limits are a separate question:

- Instance count and nesting depth can still be large in practice, for example through many distinct non-recursive types. Measured: 1,000 instances build in 0.6 s, 165 KB, 96 MB peak RSS (§6). A guard is needed only if these costs become a problem.
- **Proposal:** no public constant. An internal resource guard, if added, reports a diagnostic at the call site with the instance chain. Its threshold is set from measurement on representative programs, and is not part of the language.
- The earlier proposals (512 instances, 16 levels) are withdrawn. They were not derived from measurement.

Separately: deep expressions overflow the stack (#139 for parentheses, #152 for operator chains). Generic chains would reach the same limit, so the parser depth issue should be handled before CORE-3 expression work.

## 6. Scaling measurements

Generator: `docs/research/core-3/scale_generator.py`. Two programs:

- **independent**: N distinct structs `S0..S(N-1)`, each passed to `identity<T>`. N unique specializations.
- **repeated**: one struct, N call sites. One specialization.

Results (`docs/research/core-3/scale_results.tsv`, release CLI at `4a13d90`, single sample unless stated):

| Mode | N | Build (s) | Peak RSS (MB) | Executable (bytes) | Unique specializations (`nm`) |
| --- | --- | --- | --- | --- | --- |
| independent | 1 | 0.66 | 47.4 | 34,080 | 1 |
| independent | 10 | 0.39 | 46.8 | 35,088 | 10 |
| independent | 100 | 0.47 | 51.7 | 45,328 | 100 |
| independent | 512 | 1.65 | 72.7 | 92,672 | 512 |
| independent | 1000 | 1.20 | 96.5 | 165,240 | 1000 |
| repeated | 1 | 0.40 | 47.3 | 34,064 | 1 |
| repeated | 1000 | 0.67 | 62.7 | 50,592 | 1 |

Five samples at 1,000 (wall time): independent p50 0.62 s, p95 0.69 s; repeated p50 0.31 s, p95 0.44 s. The independent 1,000 binary prints exactly 0 to 999.

Notes:
- Single-sample rows are indicative. The 1,000 rows have five samples.
- Peak RSS and build time include a fixed cost of about 47 MB, which dominates small N.
- The earlier "3 KB per instance" figure did not reproduce with this generator. Marginal size here is about 130 bytes per trivial instance, for this program only.
- **Not measured:** cross-module specializations, recursive expansion within the limits of §5, and IR size. Cross-module needs package fixtures, and IR size needs an emit option. Both belong to CORE-3g.

## 7. Architecture

Model comparison (sources in §10):

| Model | Used by | Mechanism | Fit for Ashe now |
| --- | --- | --- | --- |
| A. Full monomorphization | Rust, Zig, Nim (Nim verified only at parser level) | One copy per distinct type-argument set | **Chosen.** Matches the current registry, native layout and ownership glue |
| B. Shared generic code with runtime metadata | Swift (metadata records and witness tables per argument), Rattle (compiled once; size and method tables built at run time) | One copy plus tables passed or built at run time | Requires runtime metadata and table management. Not justified now |
| C. Hybrid | Rattle (fuel-based copying, shared otherwise), Go (shape-based sharing with compile-time dictionaries) | Share by shape or budget, copy selectively | Future option. Do not design it in now |

Notes on GC-dependent parts. Go names its sharing groups "gcshapes" and its dictionaries carry type information used by the runtime. Ashe has no GC, so only the sharing idea transfers, keyed on layout and ownership operations, not on GC shape. Swift's metadata serves runtime casts and reflection, which Ashe's static model does not need.

Architecture items:

- **Canonical identity:** `(declaration id, canonical type arguments)`. Two spellings of one type map to one identity.
- **Cross-module dedup:** keys must not depend on module order. Key = canonical type string plus package-qualified declaring module.
- **Deterministic mangling:** today `name$ashe$N` uses discovery order. Propose a stable hash of the identity key, with the ordinal only in debug output. Decide before generic structs, because layout names depend on it.
- **Specialized layout:** one LLVM named type per struct instance (for example `%ashe.struct.Box.Int`), from substituted fields.
- **Ownership:** generic parameters carry the existing modes. `copy T` requires `T: Copyable` at the instance. Drop glue and owned-storage predicates work per concrete type. `Copyable` does not mean "no cleanup" (`AGENTS.md`).
- **Async:** the conservative rule (own or valid copy parameters) applies unchanged to generic parameters.
- **AI-native:** explicit arguments live in the AST, inferred arguments in the semantic model, and instances in the specialization table. `ashe-query` prints declarations and lists instances on demand, without duplicating generic declarations in its output.

## 8. Conditional conformance (D-G5)

Goal (owner-approved for CORE-3f). Proposed syntax: `extension Box: Equatable where T: Equatable`.

Evidence:
- **Mojo** (verified at `modular/modular@30aec8972`, `Mojo/docs/site/code/manual/parameters/index/conditional_conformance.mojo`): `def __str__[StrElementType: Writable & Copyable & Deinitable, //](self: Container[StrElementType])`. The `//` marks a parameter that is inferred only. Conditional behavior is written on the method's self type, not with a `where` clause.
- **Swift** (search snippet, not a full page read): `extension Array: TextRepresentable where Element: TextRepresentable`. The Swift type-metadata ABI document was read, but not the conformance chapter.
- **Rust, Blood:** not verified for conditional conformances in this investigation.

Conformance kinds:
- **Synthesized:** `Copyable` and `Equatable` derived from fields.
- **Explicit:** user-written, for non-generic structs.
- **Conditional:** holds when the listed constraints hold for the instance. Checked per instantiation.

Open: whether an `extension ... where` form or a Mojo-style self-type form is preferred. The owner should choose before CORE-3f.

## 9. Decisions requiring the owner

| ID | Decision | Options | Recommendation |
| --- | --- | --- | --- |
| D-G1 | Explicit call arguments | A (`f<T>`, breaks `g(a < b, c > (d))`), B (`f::<T>`, reopens turbofish), C (`f[T]`, needs names), D (defer; contextual inference first) | **D**, with B as the only breakage-free fallback |
| D-G2 | `Result` constructors | inferred `.success`/`.failure` | Approved as target. Details in §3 |
| D-G3 | Inference sources | arguments, expected type, literals | Approved direction, §4 |
| D-G4 | Limits | public 512/16 (withdrawn), internal guard, no guard | **No public number.** Internal guard only if measurement demands it |
| D-G5 | Conditional conformance syntax | `extension ... where` (Swift-like) or self-type (Mojo-like) | Decide before CORE-3f. The owner asked for `where`; Mojo's form is evidence for the alternative |
| Mangling | Suffix scheme | ordinal or stable hash of the identity key | Stable hash before generic structs |

## 10. Verified sources

Each source was read in this session. Commit SHAs are the default-branch heads at the time of reading (2026-12-28).

| Language | Source | Commit | What was verified |
| --- | --- | --- | --- |
| Rust | `compiler/rustc_parse/src/parser/path.rs` (`rust-lang/rust`) | `be2bf37fd7` | `PathStyle::Expr` doc: in expressions `x<y>` is a comparison by default "for practical reasons", and `x::<y>` is "unambiguously a path" |
| C# | `src/Compilers/CSharp/Portable/Parser/LanguageParser.cs` (`dotnet/roslyn`) | `3d56c95bad` | `ScanTypeArgumentList`: after the closing `>`, the tokens `( ) ] } : ; , . ? == != \| ^` make the list definite; `&& \|\| & [ < <= >= is as` and `{` do too. An identifier counts only in pattern, `is`, `out` and tuple contexts. The scan is token-based, with no symbol lookup |
| Go | `src/go/parser/parser.go` (`golang/go`) | `54e67ef56b` | `parseIndexOrSliceOrInstance`: a single index is always parsed as an index; an instance is recognized only with a comma list; the type checker decides the rest |
| Go | `design/43651-type-parameters.md` (`golang/proposal`) | `83ee2aaf9f` | "Why not `F<T>`": `w < x, y > (z)` cannot be decided without type information, so the design needs parseability without types |
| Go | `design/generics-implementation-dictionaries-go1.18.md` | `83ee2aaf9f` | Shapes ("gcshapes") group types with the same underlying type, or pointer types. Dictionaries are created at compile time; a hash table caches shape instantiations per package; unbounded type creation through recursion is unsupported |
| Swift | `test/Parse/generic_disambiguation.swift` (`swiftlang/swift`) | `6228f6664b` | `(a < b, c > (d))` is tested as a generic-parse case; `generic<Int>(0)` gives a warning in Swift 5 and an error in Swift 6 |
| Swift | `lib/Parse/ParseType.cpp` | `6228f6664b` | `canParseAsGenericArgumentList` and `isGenericTypeDisambiguatingToken`: `( ) ] } . , ; :` and `&` accept a generic reading; other tokens use statement-start checks |
| Swift | `docs/ABI/TypeMetadata.rst` | `6228f6664b` | Generic metadata stores per-argument metadata and witness tables, laid out as a parameter vector |
| Swift | `docs/GenericsManifesto.md` | `6228f6664b` | Type arguments of generic functions are determined by inference; explicit `f<Int>` is "not in scope" |
| Swift | `lib/Parse/ParseExpr.cpp` | `6228f6664b` | Expression parser calls `canParseAsGenericArgumentList` for postfix generic references |
| Nim | `compiler/parser.nim` (`nim-lang/Nim`) | `ec37ba09b7` | `primarySuffix`: `[` directly after a primary is an `nkBracketExpr` suffix; with leading space it begins a command argument. Instantiation versus indexing is not verified past parsing |
| Zig | `doc/langref.html.in` (`ziglang/zig`) | `18ce961fca` | Generics are `comptime` parameters and functions returning `type`, for example `List(i32)`. No angle brackets exist, so no ambiguity arises. The sentence that each distinct argument set is a separate instance was not located; treat as inference |
| Mojo | `Mojo/docs/site/code/manual/parameters/index/*.mojo` and `Mojo/docs/compiler/manual/ParameterSugar.md` (`modular/modular`) | `30aec89727` | Parameters in `[ ]` on declarations and calls (`Fudge[5, 5, 7]()`), `_` for partial binding, `//` for inferred-only parameters, conditional conformance on a method's self type. How `Name[...]` is separated from subscripting was not verified |
| Blood | `compiler/syntax/parse/expr/type_args.blood` (`anomalyco/blood`) | read at `38d4a92c`; current `dev` is `06ab12b334` | Token-based `expr_type_args_follow` with a 32-level stack and no symbol lookup. Binary `blood` v0.0.26, macOS arm64, SHA256 verified; `check` results in §2.1 |
| Rattle | `docs/REFERENCE.md`, `docs/GUIDE.md`, `rattle/compiler/backend/passes/quick-specialize/README.md`, `compiler/backend/abi/tables/README.md` (`anthropics/rattle`) | `3237c1496b` (single "Initial release" commit, 2026-12-17, Apache-2.0) | "Generic code is compiled once" and passes size and method tables at run time; a fuel-based specializer copies instances selectively; runtime tables are never freed. The compiler and backend are written in Rattle's own languages (`.rt`, `.antt`). LLVM appears only in notices and a comparison paragraph. Rattle is a research release |

Not verified and therefore not used as evidence: Rust's conditional conformances, Blood's generic conformance rules, Nim's instantiation step, Zig's per-instance rule, and any Swift claim beyond the files above.

### 10.1 Adopt or avoid, per language

| Language | Adopt | Avoid |
| --- | --- | --- |
| Rust | Turbofish reasoning (option B) and monomorphization | Angle-bracket calls without `::` in expressions |
| Swift | Inference-first scope; explicit function arguments deferred | Shared generic code with runtime metadata for now |
| Go | The documented reasoning about parseability; compile-time dictionaries as a later model | `F[T]` for values that look like indexing, without names |
| C# | Token-follow lookahead as a model, with its identifier context flags | Treating an identifier after `>` as a generic cue |
| Zig | Parenthesized comptime parameters as an option for future value parameters | Inferring instances without a documented rule |
| Nim | Suffix-based parsing with `[` after a primary | Relying on later semantics to split indexing from instantiation without a verified rule |
| Mojo | `[ ]` parameter syntax, `_` partial binding, `//` inferred parameters, self-type conditional conformance | Syntax identical to indexing without verification |
| Blood | Token lookahead without symbol lookup | Reading `g(a<b,c>(d))` as generic and deferring the error |
| Rattle | Separation of compile-time and run-time generic costs; per-instance copy budget | Runtime tables that are never freed, given Ashe's memory model |

## 11. CORE-3 plan (revised)

Each stage is a separate PR, validated on `main` before the next starts. Nothing here is authorized for implementation yet.

Gate before any stage: **CORE-3-0 decision.** The owner approves D-G1 (A, B, C or D), D-G4, D-G5 and mangling.

| Stage | Scope | Dependencies | Acceptance criteria | Tests |
| --- | --- | --- | --- | --- |
| CORE-3a | Parser: type parameters on `struct` and `enum`, and `Name<Args>` in type positions. No explicit call syntax yet | CORE-3-0 | Existing programs parse identically; no expression parse change | Parser unit tests; lexer and parser fuzzing |
| CORE-3b | Generic `struct` with inferred and annotated arguments; field access; per-instance layout and drop | 3a, mangling | Runs in Debug and Release; layout probe matches Clang per instance | Language tests; ASan and UBSan on heap fields |
| CORE-3c | Generic `enum` with payload bindings in `switch`; `nil` and `Optional` inference from expected type | 3b, D-G3 | Exhaustiveness per instance; `pick(nil)` infers from expected type | Per-instance tests; negative ambiguity tests |
| CORE-3d | `Result` constructors `.success`/`.failure` from expected type | 3c, D-G2 | Inference works; no expected type is an error; diagnostics print `Result<T, E>` | Tests per `(T, E)` used |
| CORE-3e | Explicit call arguments, **only if D-G1 chooses A, B or C** | CORE-3-0 (D-G1), 3a | The chosen form runs. Under B, `g(a < b, c > (d))` keeps its meaning. Under A, its migration is documented | Corpus probe over all `.ashe` files; ambiguity suite |
| CORE-3f | Conditional conformance and synthesized `Equatable` for instances | 3b, D-G5 | `Box<Int>: Equatable` holds; `Box<Own>` without `Equatable` fails with a located error | Conformance tests; `symbols` fixtures |
| CORE-3g | Compile-time, binary size, and IR size on fixed fixtures, including cross-module and recursive cases | 3b–3f | Recorded with all samples, p50/p95, host and toolchain | `docs/performance.md` method; exact-output checks |

If D-G1 is D, CORE-3e is removed and explicit arguments wait for a separate decision.

## 12. Risks

- **Silent meaning change.** Any `<` rule that reads a call as generic changes valid programs. Mitigation: D-G1 decided first; corpus probe in every parser stage.
- **Stack depth.** Operator chains overflow between 5,000 and 10,000 terms (#152). Parentheses overflow at about 10,000 (#139). Generic type nesting adds depth.
- **Instance growth.** Measured costs are modest for 1,000 trivial instances. Real generic bodies are larger and unmeasured.
- **Mangling churn.** Names change once the scheme changes. Cheap now, costly after generic structs ship.
- **Cross-module behavior.** Unmeasured. Needs package fixtures.
- **Unverified comparisons.** Swift's standard-library claims (`Result`, conformance chapter) and Rust's conditional conformances are not verified.

## 13. Discarded alternatives

- **Same-file declaration guard** (the earlier prototype). Rejected by the owner: moving a declaration between files would change parsing.
- **Turbofish as default**, without owner approval. The owner rejected it earlier; it remains option B.
- **`F(T)` call-shaped generics.** Go rejected it for ambiguity with conversions and function types (`golang/proposal` 43651).
- **`f[T]` without names.** Indistinguishable from indexing (`table[i](x)`).
- **Runtime dictionaries or metadata now.** Adds a second execution model. Not justified by measurements.
- **Public instance and depth limits** (512 and 16). Withdrawn: not derived from measurement, and not a language rule.

## 14. Prototype record

The earlier isolated worktree (`proto/core-3-d-g1`, local, unpushed) contains a same-file speculative parser. It is superseded by this document and must not be merged. Its earlier results are not part of the current evidence. The current evidence is the simulation and scaling data in `docs/research/core-3/`.

Pre-existing parser overflow is tracked separately: #152 (operator chains) and #139 (parentheses).
