# CORE-3c-3 design: construction, inference, field access and validation of generic structs

Status: **design for review. No compiler code is changed by this document.** It was written on `main` at `87e100e`, after PR #177 (CORE-3c-1 and CORE-3c-2, merge `97fc48f`) was integrated. Implementation waits for approval, as requested. Nothing here authorizes CORE-3c-4, CORE-3c-5 or CORE-3d.

Decisions D-G1 to D-G5 of [`CORE_3_GENERICS_DESIGN.md`](CORE_3_GENERICS_DESIGN.md) and the CORE-3c decisions of [`CORE_3C_GENERICS_DESIGN.md`](CORE_3C_GENERICS_DESIGN.md) are inputs, not reopened. The comparative sources of §5 are the verified ones of `CORE_3_GENERICS_DESIGN.md` §14 and [`research/core-3/CORE_3C_INVESTIGATION.md`](research/core-3/CORE_3C_INVESTIGATION.md); only the questions that were not answered there are researched again.

---

## 1. Current state of the compiler

Measured on `main` `87e100e` with the release CLI (macOS ARM64). Each row is a probe, not an inference.

| Area | Observed behaviour | Where it lives |
| --- | --- | --- |
| Generic `struct` declaration | Parsed, collected, validated for arity, constraints and field resolution, then stopped by one `semantic.generic_declaration_unsupported`. Bodies are not reported. | `analyzer/declarations.rs` (`reject_generic_declarations`), `analyzer/generic_structs.rs` |
| `Box(value: 42)`, `Box<Int8>` annotation, `Pair(first:, second:)`, nested `Box(value: Box(value: 42))` | All five forms of the request produce the same single boundary diagnostic. Bodies are not analyzed. | probe `ex_a.ash`, `ex_fn.ash` |
| Labeled constructor of a **non-generic** struct, same file | Accepted and runs (`Point(x: 42)` prints `42`). | `ashe-parser/src/expressions.rs` (`call`, struct branch) |
| Labeled constructor of a **non-generic** struct, imported | Accepted and runs (cross-module probe prints `42`). The parser does not know the name; the resolver rewrites it. | `ashe-modules/src/resolver/rewrite.rs:344` |
| Literal contextualization, non-generic | `const v: Int8 = 42` and `struct P { x: Int8 }` with `P(x: 42)` both run. | `analyzer/expressions.rs`, `expression_type_expected` |
| Literal contextualization, **generic function** | `fn identity<T>(v: T) -> T` with `const v: Int8 = identity(1)` is **rejected** (`semantic.type_mismatch`, `expected type Int8, found Int`). This contradicts the approved D-G3 rule of CORE-3 §4.1. | `analyzer/generic_calls.rs`, `generic_inference.rs` (`requires_generic_type_context` handles only `nil` and `[]`) |
| Argument inference | First binding wins, compared with `==` (`previous == actual`). No expected-type source. | `generic_inference.rs` (`infer_type_arguments`) |
| Nested generic calls | `identity(identity(...))` at depths 8 to 400 checks in at most 0.01 s. No re-typing blow-up was measured for functions. | probe `nest_*.ash` |
| Generic function bodies | Analyzed once with opaque `TypeParameter`s. Each call site is recorded as a template (`generic_call_templates`) and substituted when an instance is expanded (`expand_generic_instances`). | `analyzer/generics.rs` |
| IR type of a struct | `ashe-ir::Type::Struct(String)` holds only a name. `substitute_ir_type` substitutes `TypeParameter`, `Array`, `Optional`, `Future` and `Tuple` and returns every other type unchanged. | `ashe-ir/src/lib.rs`, `ashe-ir/src/lower.rs:680` |
| Lowering of a generic struct | `SemanticType::GenericStruct(_)` is `unreachable!("generic struct instances are not lowered before CORE-3c-4")`. | `ashe-ir/src/lower.rs:674` |
| Member access | `expressions.rs` resolves `.field` for `Type::Struct`, `Tuple` and `TypeParameter`. `Type::GenericStruct` has no arm and takes the error path. | `analyzer/expressions.rs` (member access) |
| Copyability | `GenericStruct` is not `Copyable` (D3 of CORE-3c). | `analyzer/protocols.rs` |
| Builtin `Result` | Synthetic enum `__AsheResultN`, chosen by searching payload types in `ashe-ir/src/lower/declarations.rs`. This is name matching, not a parameterized type. | `analyzer/types.rs` (`result_enum_type`), `lower/declarations.rs:118` |

Two consequences shape the whole design:

1. **Construction syntax already exists.** `Name(label: value, ...)` is the struct initializer; there is no new grammar to add for CORE-3c-3. The parser recognizes it only when the name is declared in the same file (`lib.rs:25` builds the list from that file's tokens). Imported names are reinterpreted by the module resolver. Both paths must keep working for generic structs.
2. **The IR cannot yet express an instance.** A `Box<T>` inside a generic body has no IR form that substitution can rewrite. This is the reason the design keeps code generation out of CORE-3c-3 (§8).

---

## 2. Proposed architecture

### 2.1 Principle

A constructor is a **named-field initializer whose declaration has type parameters**. It is not a generic function and it is not an enum case. It reuses three existing mechanisms:

- the **nominal instance registry** of CORE-3c-2 (`GenericStructs.instances`, keyed by the canonical bytes of §7.2 of CORE-3);
- the **argument unification** of generic calls (`infer_type_arguments`, `substitute_type`);
- the **template and expansion** path of generic bodies (`generic_call_templates`, `expand_generic_instances`).

No global constraint solver is introduced (§9).

### 2.2 Components

| Component | Responsibility | Status after 3c-3 |
| --- | --- | --- |
| Constructor resolution | A `StructLiteral` whose name is a generic declaration becomes an inference problem over that declaration's type parameters. | new, in `analyzer/expressions.rs` StructLiteral arm |
| Inference context | Collects evidence for each parameter from: the field values, the expected type, and the literal defaults, in that order (§4). | extends `generic_calls.rs` logic |
| Instance registration | Turns a complete substitution into a canonical instance; returns the existing one if its key is known. | reuses `generic_structs.rs` (`instances`, `InstanceState`) |
| Field typing | Gives the type of `instance.field` as the declared field type with the instance arguments substituted. | new, §6 |
| Template recording | Records a construction inside a generic body with `TypeParameter` arguments, to be substituted on expansion. | extends `generics.rs` |
| Boundary | Decides which valid programs still end with `semantic.generic_declaration_unsupported` (§8). | narrowed |

### 2.3 Identity

- A struct instance is identified by **declaring package and module, declaration name, and the canonical key of its argument list** (CORE-3a, §7.2). Two declarations named `Box` in different modules produce different keys. The current key function already encodes tag 20 for `GenericStruct`.
- Instances are **deduplicated** by that key. Constructing `Box(value: 1)` twice creates one instance. The instance registry of CORE-3c-2 already guarantees this; 3c-3 must not create a second registry.
- The mangled name of a future instance (CORE-3a digest) is computed only when lowering needs it (CORE-3c-4). Semantics uses the key.

### 2.4 Resolution order of a constructor call

1. Resolve the callee name through the module resolver (for imported names, the rewrite of `rewrite.rs:344` already produces a `StructLiteral`; no parser change). Unknown name: `semantic.unknown_struct`.
2. Check that every field is given exactly once: existing diagnostics `semantic.duplicate_struct_initializer_field`, `semantic.missing_struct_fields`, `semantic.unknown_struct_field`.
3. Build the **evidence** for each type parameter (§4).
4. Substitute. If a parameter has no evidence: `semantic.cannot_infer_type_parameter` (§3.4).
5. Check constraints (`T: Equatable`, `T: Copyable`) on the complete substitution (already implemented for declarations in 3c-2; reuse `check_generic_arguments`).
6. Register or reuse the instance (§2.3). The expression type is `Type::GenericStruct { declaration, arguments }`.

---

## 3. Construction of generic structs

### 3.1 Examples in Ashe

These examples are **validated semantically only**. In CORE-3c-3 they stop at the temporary boundary (§8) and are not executable; no example in this section is a claim of runtime support.

```ash
struct Box<T> {
    value: T
}

struct Pair<T, U> {
    first: T,
    second: U
}

const a = Box(value: 42)                  // Box<Int>
const b: Box<Int8> = Box(value: 42)       // Box<Int8>: the literal takes Int8 from the expected type
const c: Box<String> = Box(value: "Ashe") // Box<String>
const pair = Pair(first: 42, second: "Ashe")       // Pair<Int, String>
const nested = Box(value: Box(value: 42))          // Box<Box<Int>>
```

Keep the `value:` labels: they are the only spelling of a struct initializer. Field order may differ from declaration order, as the current `SYNTAX.md` allows.

Negative examples (expected diagnostics in §3.4 and §4.4):

```ash
const d: Box<Int8> = Box(value: x)     // x: Int -> conflict between the annotation and the argument
const e = Box(value: nil)              // nil needs an Optional type; T cannot be inferred
const f = Box(value: [])               // empty array has no element type; T cannot be inferred
const g: Box<Int> = Box(value: "Ashe") // argument String conflicts with annotation Int
const h: Box<Int8> = Box(value: 300)  // literal 300 is out of range for Int8 (the annotation supplies the context; without it, 300 is a valid Int)
```

### 3.2 Constructor identification

- **Spelling:** `Name(label: value, ...)`, the same spelling as today. No type arguments appear in the call. Explicit `Box<Int8>(value: 42)` is **not** added: D-G1 defers explicit generic arguments in calls, and D-G1d forbids a `type_arguments` field.
- **Name lookup:** a `StructLiteral` names a struct declaration by the same rule as non-generic structs (same file through the parser, imports through the resolver). Generic and non-generic declarations share one namespace rule; a name cannot be both a struct and a function (existing `semantic.duplicate_name`).
- **Struct vs enum:** struct construction is `StructLiteral`. Enum case construction (`Maybe.some(42)`) is a different node and is **not** part of 3c-3 (CORE-3d; the result-type precedent is in §8.5).

### 3.3 Binding arguments to parameters

- Each `label` must name one declared field, exactly once. A label is not a function parameter label; it is the field name (`semantic.unknown_struct_field`).
- The parameter type of a field is the declared field type with the declaration's type parameters as the parameters of the inference problem. Field types are already available as `Rc<Vec<(String, Type)>>` in `generic_structs.rs` (CORE-3c-2).
- A parameter that appears in several fields (for example `struct Same<T> { a: T, b: T }`) produces **several pieces of evidence**. They must agree (§4.2).

### 3.4 Parameters that cannot be inferred

A type parameter with no evidence is an error, never a default. Examples:

| Program | Result |
| --- | --- |
| `struct Phantom<T> { n: Int }` and `Phantom(n: 1)` | `semantic.cannot_infer_type_parameter` names `T`; the annotation `const p: Phantom<Int> = Phantom(n: 1)` is accepted |
| `Box(value: nil)` | **Implemented result:** `semantic.cannot_infer_nil`, the same diagnostic as a non-generic `Plain(value: nil)`. The first proposal named `cannot_infer_type_parameter`; the implementation keeps the literal diagnostic and the compiler was not changed to match the table. `const b: Box<Int?> = Box(value: nil)` and `Box<Int?>?` are accepted, so the optional parameter is inferred from context. `Box<Int>` with `nil` is `cannot_infer_nil`, as `Plain(value: nil)` is. Tests: `generic_struct_identity.rs`. |
| `Box(value: [])` | same as above, with the array rule |

Ashe does not invent a default for an uninferred parameter, because a default would make `Phantom(n: 1)` silently pick a type.

### 3.5 Reuse of instances

- Equal keys give one instance: `Box(value: 1)` and `const b: Box<Int> = Box(value: 2)` share the instance `Box<Int>`.
- Two different modules declaring `Box` never share an instance (§2.3).
- Reuse is an internal property; no instance name is exposed by diagnostics, which print the source spelling `Box<Int>` (CORE-3c-1 display rule).

### 3.6 Module and package constructors

| Case | Rule | Evidence |
| --- | --- | --- |
| Local struct, same file | Parser recognizes the constructor (`lib.rs:25`) | probe: non-generic `Point(x: 42)` runs |
| Imported struct, same package | Resolver rewrite (`rewrite.rs:344`) reinterprets `LabeledCall` to `StructLiteral` | probe: cross-module `Point(x: 42)` runs |
| Imported struct from another package | Same rewrite, through the dependency's visible symbols | **Verified** in CORE-3c-3.2 (`crates/ashe-cli/tests/generic_struct_packages.rs`): a generic constructor resolves through a dependency package |
| Inaccessible struct | `scope.inaccessible` also matches the rewrite, so a clear visibility diagnostic is expected rather than a silent call | **assumption:** verify the diagnostic text |
| Alias of an instance (`typealias IntBox = Box<Int>`) | Usable in **type** positions. Constructing through the alias is rejected, because aliases carry no constructor (`SYNTAX.md`: "use the original type name to construct"). | **Decided in 3c-3.2:** no dedicated code. The rejection is the existing `semantic.unknown_function` at the alias name, with `semantic.argument_label`, the same as for a non-generic alias. A new public code was not added (§15.3). Test: `construction_through_an_alias_is_rejected_at_the_alias`. |

### 3.7 Reference rules

The reference model is unchanged: a struct instance is a **value** with nominal identity. Nothing in 3c-3 changes ownership: an instance is not `Copyable` (D3 of CORE-3c), so passing or returning one follows the existing rules for non-`Copyable` values, which 3c-3 may only check, not lower (§8).

---

### 3.8 Status of CORE-3c-3.2 (constructors, analysis only): integrated

**Demonstrated by tests:**

- Identity and deduplication, observed through the unique-instance limit hook, which counts the registry (`generic_struct_identity.rs`): repeated constructions of one instance register once; different arguments register different instances; the order of written fields registers no second instance; swapped arguments are distinct; a transparent alias adds no registration; nested instances are distinct from their arguments; each distinct body instance adds exactly one registration.
- Modules and packages (`generic_struct_packages.rs`, `nominal_identity.rs`): import from a module of the same package; import from a dependency package; a private declaration is `module.inaccessible_symbol`; two same-spelled generic structs of two packages are distinct types (`semantic.type_mismatch` across them) and get distinct canonical names; two imports of the same name are ambiguous; moving a declaration to another module keeps the constructor's diagnostics.
- Aliases: accepted in signatures and as an expected return type; construction through an alias is rejected at the alias name (§3.6).

**Not demonstrated:**

- Order independence in general. Only the listed permutations are checked (two-field `Pair` in both orders; swapped arguments).
- "Same module, different files": not representable. Since v0.5 each `.ashe` file is one module, so the closest case is a declaration and a use in different modules of one package.
- Constructors of generic structs are analyzed, never lowered: the boundary still reports every generic declaration.

**Limits found, reported and not changed in 3c-3.2:**

1. **Imported names in body type annotations.** `const p: Point = Point(x: 1)` with `Point` imported gives `semantic.unknown_type`, even for a non-generic struct. Cause: `crates/ashe-modules/src/resolver/rewrite.rs`, `Statement::Binding`, rewrites the initializer but not the annotation. The 3c-3.2 diff does not touch that path, so the gap predates this stage. Reproducer: the ignored test `imported_type_annotations_in_bodies_are_resolved` in `generic_struct_packages.rs`. Consequence for the tests: identity across packages is checked through signatures.
2. **Instance budget of body constructions (resolved in #216, regression found in review).** Before this fix, the registry was shared by all bodies and was cleared only during declaration validation, so the 1024 limit became a program-wide count for constructions in bodies. This was introduced by the body constructors of #216, because `main` never registered instances in bodies. The fix adds `begin_function_context()`, called before each function body.

**Scope now implemented:**

- Each function body is its own budget context: the substitution budget (250 000), the `exhausted` flag and the unique-instance count (1024) restart for it. The counted instances are only those the function registers (`context_instances`), not the size of the shared registry.
- The registry is shared across the analysis. A `Complete` instance is reused by later functions (deduplication holds across functions). A `Failed` instance stays failed and is not revalidated.
- A declaration context still restarts everything and clears the registry, as before. Structs and enums keep their behavior.
- Depth (64) and the substitution and instance limits keep applying within each context.

**Protections, stated precisely:** these limits are per context. They are not a global guarantee against resource exhaustion. A program with N function bodies or N declarations can perform up to N times the per-context work, as already happened with declarations. No global budget was added, and the constants 1024, 64 and 250 000 are unchanged.

**Technical debt (not measured):** the cumulative memory and CPU of programs with many contexts has not been evaluated. It is deferred to a later stage and must be measured before any claim about cost.

**Not demonstrated:** a failed instance caused by a real expansion error, which must not become valid after a reset. I did not find a constructible program for it in this stage. A budget-refused instance is not failed (it is never registered), and the test `a_budget_refused_instance_is_checked_fresh_in_the_next_function` covers that case. This limitation is accepted for CORE-3c-3.2 and is not blocking; it is documented here and must not be read as a proof.

**Provisional protections.** The values 1024 (instances), 64 (depth) and 250 000 (substitution work) are provisional compiler protections. They are not permanent language restrictions. Replacing them is future work, and no change to them is proposed here.

**Future research (not implemented):**

- Budgets based on effective work, instead of counting instances.
- Detection of pathological expansions.
- Scalability with thousands of valid instances.
- Cumulative memory and CPU consumption across contexts.
- Comparison with the strategies of Rust, Swift, Zig, Goose, Blood, Rattle, C, Ruby, Nim and Mojo.
- A possible future replacement of the hard instance limit by mechanisms that represent the real cost more faithfully.

None of these blocks #216.

**Closure (integrated).** PR #216 merged into `main` as merge commit `2ca2783`, from head `a55d7a8`. Evidence at the merged head: fmt and clippy (`-D warnings`) clean; Debug 1518 passed, 0 failed; Release 1518 passed, 0 failed; no `.rs` file above 1000 lines. CI on the head: Ubuntu 24.04, the four fuzzers (`format`, `lexer`, `parser`, `package_manifest`), GitGuardian and Fedora 44 (manual dispatch) green; Codex reported no findings on `a55d7a8`, zero open threads, mergeable state `CLEAN`. Post-merge: `main` contains the head, and its CI on `2ca2783` (Ubuntu 24.04, Fedora 44, Frontend fuzzing) passed.

**Semantic decisions taken in the closure:**

- **Aggregate context (Codex P2 on #216).** A non-empty array or tuple literal whose declared parameter or field type has no type parameter takes that type as context in the first inference phase (§4, phase 1). The same rule applies to generic functions and generic struct constructors. Misfits keep their own type. Optional parameters are not unwrapped: `Array<Int8>?` does not contextualize `[1]`, as the binding `const o: Array<Int8>? = [1]` also does not (see the optional-aggregate limit below).
- **Diagnostic code for an out-of-range literal inside a contextualized aggregate.** `pack(1, [300])` with `Array<Int8>` reports `semantic.integer_literal_out_of_range`, the same code as `const b: Array<Int8> = [300]`. Before the closure, `main` reported `semantic.type_mismatch` there. The change is accepted; it is a consequence of one rule for bindings, arguments and constructors.
- **Parity.** Generic functions and generic struct constructors share the same inference core, so a fitting or misfitting aggregate gives the same outcome in both (tests in `generic_aggregate_context.rs`).

**Limits carried forward from the closure:**

1. **Contextual inference debt: a literal aggregate whose parameter mentions a type parameter bound by a sibling.** `pack(x, [1])` with `x: Int8` and `bytes: Array<T>` is rejected with `semantic.type_mismatch`, as on `main`. `T` is established from `x` before `[1]` is considered, and the aggregate is not deferred. This is debt, not a language decision. A future investigation must distinguish two orders: the **semantic resolution order** (in which the inference phases bind type parameters) and the **evaluation order at run time** (the order in which the program evaluates its arguments). Resolving the parameters of `T` in another semantic order does not by itself require changing the order in which the arguments are evaluated at run time. Any proposal must state which of the two it changes and keep the run-time order unless a specific decision says otherwise.
2. **Optional aggregate context.** `Array<Int8>?` does not contextualize a literal aggregate, in arguments or bindings. This is shared with the optional-context work tracked under #209; it is not implemented here and is not duplicated in this stage.
3. **Inherited limits, unchanged:** the imported-name gap in body type annotations (#225), the failed-instance case not demonstrated (§3.8), and `same module, different files` not representable in v0.5.

## 4. Contextual inference

### 4.1 Evidence sources and precedence

For each type parameter `P` of a constructor, evidence comes from three sources. The order below is the order in which they are **consulted**, and it is fixed; it never depends on argument order.

1. **Non-literal argument types.** An argument whose type does not depend on context (a variable, a call with a concrete result, an arithmetic expression with concrete operands) gives exact evidence. Its type is computed once.
2. **Expected type.** The binding annotation, the parameter type of an enclosing call, or the declared return type. For generic **function** calls (3c-3.1, implemented in PR #202) it is a **hint** for pending arguments only: it never overrides an established argument type and an incompatible result is reported by the assignment check. For constructors (3c-3.2) the same rule is planned and must be re-validated when that stage starts. It is not a new semantic rule of the language.
3. **Literal defaults.** An integer or float literal with no other evidence takes its default (`Int`, `Float64`), exactly as today.

Literal arguments are **not** evidence in step 1. They are contextualized in step 2 once the expected type has fixed the parameter they feed (§4.2).

### 4.2 Rules

- **R1 — determinism.** The result is a function of the program, not of incidental ordering. For functions, arguments are positional, so there is no permutation at a call site; the claim is verified only for permutations of the callee's parameter declaration (tests in `generic_call_context.rs`). For constructors, labels may reorder fields; the stall rank of §4.3 uses **field declaration order**, not source order. This is planned, not yet demonstrated, and is a 3c-3.2 gate.
- **R2 — agreement.** All evidence for one parameter must be identical under the existing `==` on `Type`. Disagreement is an error that names both sources (§4.4).
- **R3 — literal contextualization** (approved in D-G3, currently unimplemented for generic calls): a literal takes the concrete type of the parameter it feeds, if that type is established by step 1 or 2. The literal is then checked against that type's range. It never widens across a concrete type.
- **R4 — no implicit conversion.** `Int8` evidence with an `Int` value is an error, never a conversion. A literal is not a value of an established type, so R3 is the only mechanism that adapts it.
- **R5 — propagation into arguments.** When the expected type fixes a parameter `P = X`, the argument for that field is checked with expected type `X`. This is the only way `Box(value: Box(value: 42))` with `const n: Box<Box<Int8>> = ...` can give the inner literal an `Int8`. Propagation is top-down and happens once per argument.
- **R6 — no arbitrary defaults.** A parameter with no evidence is an error (§3.4).

### 4.3 Algorithm (no global solver)

**Status.** This algorithm is **Integrated for generic function calls** (CORE-3c-3.1, PR #202, merge `f6fc387fa2e49887323f71bbe30e055771260831` on `main`). The code is `crates/ashe-semantics/src/analyzer/generic_calls.rs`, and its tests are in `crates/ashe-semantics/src/tests/generic_call_context.rs`. The constructor version (3c-3.2) is still a proposal. Limitations of the integrated stage are listed in §10. The constructor version (3c-3.2) is a **proposal**: it reuses the algorithm with field declaration order and is neither implemented nor measured.

Phases, per call, in a single analysis:

1. **Non-contextual arguments.** Each argument whose type does not depend on context (not a literal-like expression, `nil`, an empty array, a generic function call, or, in 3c-3.2, a generic struct constructor) is typed **once**, in source order. Its result is exact evidence, unified with the parameter (`infer_type_arguments`). A failed argument is recorded; no further evidence is taken from it. A **concrete aggregate**, a non-empty array literal or a tuple literal of the same arity, whose declared parameter or field type mentions no type parameter, is typed in this phase with that declared type as its context, so its literals take the element types (`[1]` into `Array<Int8>`, `(1, 2)` into `(Int8, Int8)`; Codex P2 on #216, `aggregate_context` in `generic_calls.rs`). Nothing else receives context in this phase, so binary and other expressions keep their own types. An optional parameter is not unwrapped, and a misfit keeps its own type, so its report is unchanged.
2. **Hints.** The call's expected type is matched structurally against the declared return type (`bind_expected_shape`: plain parameter, optional, array, tuple; and, for constructors in 3c-3.2, a generic struct: the declaration identity must be the same, then each argument is matched recursively, so `Box<Int8>` against `Box<T>` yields `T = Int8`). This produces **hints**, which are used only for pending arguments. Hints never replace evidence. The generic-struct case is a **proposal** for 3c-3.2 and is not implemented on #202.
3. **Pending rounds.** A pending argument (literal-like, `nil`, empty array, generic call, or generic constructor) waits without being typed while its parameter's expected type still contains an unresolved parameter. In each round every ready argument is typed once with that expected type and unified. Rounds repeat while at least one argument progresses.
4. **Stall.** If a round makes no progress, exactly one pending argument is typed without context, chosen by the minimum of `(default_rank, index)`:
   - rank 0: its type comes from its own values (for example `identity(xs)` with `xs` established);
   - rank 1: it contains a literal, whose type would be a default;
   - rank 2: a generic call whose arguments need context. It is typed **without** the declared context, because its own siblings can resolve its parameters, and its result is evidence (for example `first([], 1)` gives `Int`);
   - rank 3: a bare `nil` or empty array, which has no type of its own and keeps the declared context.
   Rank 0 goes first so that a literal default cannot fix a parameter that an established value would fix (`pair(1, identity(xs))` with `xs: Int8` infers `Int8`; the same program is rejected when the literal is chosen first, which was checked with the CLI). A bare `nil` ranks after a nested call, so `keep(nil, first([], 1))` lets the call supply `T` first (Codex P2 on #202).
   The same rule must apply to a generic struct constructor in 3c-3.2: it is a candidate for rank 2, and its parameters are resolved from its own fields first, so an annotated `Box<Box<Int8>>` nest can supply its inner type before the default. This is a **proposal**, to be demonstrated by its own tests.
5. **Completion.** A parameter that no argument determines takes its value from the expected-type hint, if one exists. This is the approved use of the expected type: it resolves a parameter the annotation determines, without overriding any evidence. Example: `struct Phantom<T> { n: Int }` with `const p: Phantom<Int> = Phantom(n: 1)` completes `T = Int` from the annotation, and the phantom case of §3.4 is valid only with this step. Parameters still without evidence are `semantic.cannot_infer_type_parameter`, unless a pending argument has already failed (its own diagnostic is the report). The lifting of an optional expected type is applied only to the outer binding: `const values: Array<Int8>? = wrap([])` infers `T = Int8`, because the array element is not an optional wrapper. Each argument is checked for assignability against the substituted parameter (`semantic.type_mismatch`). Only a complete, successful substitution reaches instance registration or template recording.

**Guarantees, as implemented and tested:**

- Each argument is typed at most once per call analysis. A waiting argument is not typed; a stalled round types exactly one argument. The number of rounds is bounded by the number of pending arguments, so the work is polynomial and there is no backtracking.
- An established argument type is never overridden by a hint or by the expected type (tested).
- No implicit conversion is introduced: a value of an established type is only compared (tested for `Int` against `Int8`, `Float64` against `Int`, and the converse).
- Moves and borrow diagnostics are not duplicated, because an argument is not re-analyzed (the move test in `generic_call_context.rs`, on #202).

**Order independence, stated precisely.** Independence of the result from ordering is **not** demonstrated in general. What is demonstrated:

- For functions, a parameter declaration in either order yields the same accepted result for `[]` with a literal, and for `nil` with `[]` (tests `a_contextual_empty_array_and_a_literal_do_not_depend_on_declaration_order` and `an_empty_array_with_no_other_evidence_is_uninferable_in_any_declaration_order`).
- The rank rule resolves the literal-before-generic-call case in both orders (`an_argument_with_its_own_type_is_typed_before_a_literal_default`, `reversed_literal_and_own_type_arguments_infer_the_same_type`).

**Limitations of the ranking:**

- The rank is a local, one-step rule, not a dependency graph. It resolves the dependencies found by the tests, but a case that needs two independent stalls to unlock each other has not been analyzed; none was found in the tested families.
- Among several rank-1 arguments, index order decides which literal default is applied first. This can change which of two conflicting defaults is named in the single `type_mismatch`, but not whether the program is accepted.
- For constructors, the rank must use field declaration order (labels can reorder source). This requires the 3c-3.2 permutation tests before the claim can be made.
- A literal aggregate whose parameter still mentions an unresolved type parameter takes its own type. `pack(x, [1])` with `x: Int8` and `bytes: Array<T>` is rejected with `semantic.type_mismatch`, as on `main`: `T` is fixed by `x` before `[1]` is considered, and the aggregate is not deferred. Deferring it would change the evaluation order of CORE-3c-3.1 and is not part of the Codex P2 correction.
- An optional parameter, `Array<Int8>?`, does not contextualize a literal aggregate. `const o: Array<Int8>? = [1]` is rejected on `main` too, and the argument must agree with the binding. Changing it is a language decision, not part of this correction.

**Span-keyed caches.** No cache is added for inference contexts. The existing per-span expression type table is written once per argument under the single-typing rule above, so a span is never typed under two expected types in one analysis. The tests cover: distinct specializations of one template (`specializations_of_one_template_do_not_share_literal_contexts`), identical calls at different spans (`identical_calls_at_different_spans_get_their_own_contexts`), and a failed call not changing a later identical call (`a_failed_call_does_not_change_a_later_call_with_the_same_shape`). Any future re-analysis of the same span must respect the single-typing rule, or a context-keyed cache becomes necessary.

**Measurements.** Nested generic calls were checked with the release CLI at depths 50, 100 and 200, one sample each (0.51, 0.04 and 0.03 s; the first includes warm-up). This is a spot check, not a benchmark, and it does not demonstrate absence of exponential behaviour by itself; the single-typing rule is the argument for it.

### 4.4 Incompatible sources

| Situation | Outcome |
| --- | --- |
| Expected `Box<Int8>`, argument `x: Int` | error naming the expected `Int8` (source: annotation) and the argument `Int` (source: argument). No partial result. |
| Expected `Box<Int8>`, literal `300` | error: the literal is out of range for `Int8` (existing `integer_literal_out_of_range`) |
| `Same<T>` with `a: T, b: T` and `Same(a: 1, b: x)` where `x: Int8` | Step 1 gives `T = Int8` from `x`; step 3 contextualizes `1` to `Int8`. Accepted. |
| `Same(a: x, b: y)` with `x: Int`, `y: Int8` | error: two argument sources disagree; names both and the parameter `T`. |
| Expected `Box<Int>`, value `Box(value: x)` where `x: Int8` | error on the inner argument; the outer expected type does not override an established argument type. |

Rule for all rows: **an established type is never overridden by a weaker source.** The precedence is argument (exact) > expected > literal default. Contradictions are errors. Ashe does not adopt the implicit numeric widening that C allows.

### 4.5 Literals versus implicit conversion

- **Contextualization (adopted):** an integer or float literal is a value whose type is not yet fixed. Choosing its type from an expected type is part of typing the literal, not a conversion between two established types.
- **Conversion (not adopted):** a value of established type `Int8` used where `Int` is expected. Always an error (R4).

The current compiler implements the first for bindings and fields and rejects it for generic calls (§1). Fixing that gap restores D-G3; it does not add a conversion.

### 4.6 Generic constraints

Constraints are checked **after** the substitution is complete (step 4), against the complete argument list:

- `T: Equatable` on a declaration: conformance of the argument type. Diagnostic `semantic.type_does_not_conform` (existing).
- `T: Copyable`: `GenericStruct` instances are not `Copyable` until 3c-4 (D3 of CORE-3c). A constructor used with `T: Copyable` and an instance argument is rejected with `semantic.type_does_not_conform`, which is correct until 3c-4.

### 4.7 Return context and function parameters

- `return Box(value: 42)` in a function declared `-> Box<Int8>`: the declared return type is the expected type (source 2). The literal becomes `Int8`.
- A constructor as an argument of a **generic function** call: `identity(Box(value: 42))`. The argument is typed without expected type (its parameter is still a type parameter), so `T = Box<Int>`. The function's own parameter becomes evidence only in the function's inference, as today.
- A constructor as argument of a **non-generic** function with an instance parameter: the parameter type is the expected type (step 2). This is the case that requires §8's signature rules.

---

## 5. Comparative study (focused)

Sources and their verification status are inherited from CORE-3 §14. Only questions this design needs are added; no language is adopted on the basis of existence alone.

| Question | Rust | Swift | Zig | Blood | Rattle | Nim | Mojo | Goose | Ruby | Go | C |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Constructor type inference from fields | Yes, local (`Box::new(42)` infers `T`) | Yes, from arguments and context | Via `comptime` parameters | Token lookahead for generic syntax; inference not verified here | Compile-time specialization; inference not verified | Not verified | Parameters inferred from arguments | Not verified | Dynamic, no type inference | Yes, for functions and literals | No generics |
| Literal takes type from context | Yes (`let x: u8 = 42`), not through generic `T` in all cases | Yes (`let x: Int8 = 42`), through generic arguments in most cases | Comptime-typed literals | not verified | not verified | Yes | Yes | not verified | No | Untyped constants | Context-typed |
| Implicit numeric conversion | No | No | No | No | not verified | No | No | not verified | n/a | No | Yes |
| Explicit type arguments required in ambiguous cases | Sometimes (`Vec::<i32>::new()`) | Sometimes; `generic<Int>(0)` is a warning in Swift 5 and an error in Swift 6 (verified, CORE-3 §14) | Always (value parameters) | not verified | not verified | Sometimes | Sometimes (`[ ]` on calls) | not verified | n/a | Sometimes | n/a |
| Diagnostic for uninferable parameter | "type annotations needed" with a suggestion | "generic parameter could not be inferred" | comptime error | not verified | not verified | not verified | not verified | not verified | n/a | "cannot infer T" | n/a |
| Cost model of inference | Unification with trait solving | Constraint solver with solver-time limits | Evaluation at compile time | not verified | fuel-bounded specialization | not verified | not verified | not verified | n/a | Dictionary per shape (gcshapes), instance cache | n/a |

The table is built from the verified sources of CORE-3 §14 and from the reference documentation named there. Cells marked "not verified" were not checked in this stage and must not be cited as evidence. The remaining "Yes", "No" and cost-model cells for Rust, Swift, Zig, Nim, Mojo, Ruby and C are background knowledge from prior study, not re-verified here; they are used only as orientation, never as evidence for a Ashe decision. Cost-model statements about Swift's solver are background knowledge, not measurements.

Findings relevant to CORE-3c-3:

- **Local inference over a global solver.** Swift uses a constraint solver for expression type inference; that is a global mechanism with solver-time limits (background knowledge, not verified here). Rust's inference is unification-based with trait solving (background knowledge). Ashe's §4.3 uses only local unification with the phases stated there, and no global solver.
- **Literals are contextualized in both Rust and Swift**, which supports R3. The difference is that Ashe forbids the widening that C allows; R4 keeps that.
- **Ambiguity needs explicit annotations, and the diagnostic should say so.** §3.4 follows that. Ashe has no explicit argument syntax in calls (D-G1), so the remedy is always a typed binding (CORE-3 §2.3).
- **Go's inference is not its code-generation strategy.** Go's type checker infers function type arguments and untyped constants. Its gcshapes and per-shape dictionaries are a code-generation strategy for instances, not an inference mechanism, and they are not part of §4 (background knowledge, not verified here).
- **Go's parseability argument** (`w < x, y > (z)`, verified in CORE-3 §14) supports keeping the call spelling `Name(label: value)` without any type-argument syntax at constructor sites.
- **Swift's generic metadata cost** (verified in CORE-3 §14, as recorded there) is the reason Ashe keeps no runtime metadata; instances are monomorphized and their layout is per instance (CORE-3c-4).
- **Rattle's "compile once" model** informs the template approach of §8.2, but Rattle's runtime tables are rejected for Ashe's memory model (CORE-3 §14.1).

Adopt, adapt, avoid, defer:

| Item | Decision |
| --- | --- |
| Local unification with source precedence (§4.3) | **Adopt** |
| Literal contextualization from a concrete expected type (R3) | **Adopt** (already approved in D-G3) |
| Implicit numeric conversion | **Avoid** (approved rule) |
| Explicit type arguments at constructor sites (`Box<Int8>(value: 42)`) | **Defer**, reopening criteria of CORE-3 §2.2 |
| Global constraint solver | **Avoid** for CORE-3c-3 (§9) |
| Default type for uninferable parameters | **Avoid** (R6) |
| Dictionary-passing or shared generic code | **Defer** to CORE-3c-4 or later; not needed for construction |

---

## 6. Field access

### 6.1 Field type after substitution

For `e.f` with `e: Box<X>`:

1. The instance `Box<X>` is found in the registry (or registered, if it came from a template).
2. The field list is the declaration's field list with its parameters substituted by `X` (the same substitution used for CORE-3c-2 expansion, `substitute_type_within`, budgeted).
3. The result type is the substituted type of `f`. If `f` is not a field of `Box`: `semantic.unknown_struct_field`, the same diagnostic as concrete structs.

### 6.2 Cases

| Case | Rule in 3c-3 |
| --- | --- |
| Read of a scalar field (`Int`, `Int8`, `Float64`, `Bool`, `Char`) of a concrete instance | **Enabled.** The read is a copy of a `Copyable` scalar; no ownership work. |
| Read of a managed field (`String`, `Array`, `Optional` of a managed type, `Future`, an instance) | **Blocked.** A by-value read retains or moves managed storage, and the instance's drop and retain are CORE-3c-4 work. Diagnostic: `semantic.generic_field_unsupported` (new), naming the field and the type. |
| Nested instance field (`outer.inner.value`) | **Blocked** for the same reason as managed reads, because `inner` is an instance. The read of `outer.inner` alone is blocked; the design of §8 keeps the whole path in the boundary. |
| Field whose type is a type parameter in a generic body (`b.value` with `b: Box<T>`) | **Blocked** until 3c-4. The opaque `T` has no layout and no ownership, and `T: Copyable` does not decide copy semantics for a field. |
| Move of a field (`const x = b.value` with a managed field, or `own` of a field) | **Blocked.** Partial moves are already unsupported (`semantic.partial_move_unsupported`), and the same diagnostic applies to instances. |
| Mutation of a field (`var b = Box(value: 1); b.value = 2`) | **Blocked** in 3c-3. Mutation needs the physical place and its drop semantics. It is enabled in 3c-4 with the layout. |
| Borrow of a field as an argument (`borrow` of `b.value`) | **Blocked.** AGENTS: field borrow places remain rejected. |
| Field read through an alias (`IntBox` for `Box<Int>`) | **Allowed** when the alias denotes the same instance (the alias is normalized, §6.4). |
| Field of a non-instance type (`Point` concrete) | Unchanged. |

### 6.3 Visibility across modules

- A field is visible when its struct declaration is visible, following the rule that already governs concrete structs in the resolver. The design does not add a field-level visibility modifier.
- **Assumption, to verify before 3c-3.3:** field access on an imported concrete struct is permitted today under the same rule. A fixture with an imported `public struct` and field read will confirm it; the instance case then follows.

### 6.4 Aliases and nominal identity

- Identity of `e`'s type is the canonical key (§2.3). An alias normalizes to the same key (CORE-3a alias normalization). Two spellings of one instance therefore give the same field types.
- Aliases cannot carry type parameters (`SYNTAX.md`). `typealias IntBox = Box<Int>` is legal; `typealias Alias<T> = Box<T>` is out of scope and remains a diagnostic.

### 6.6 Status and decisions of CORE-3c-3.3

**CORE-3c-3.3 status: Integrated (analysis only), PR #238, merge `c8ae1c1` on `main`.** Scalar field reads of concrete instances are typed at the substituted field type. Every other read reports `semantic.generic_field_unsupported`. The generic declaration boundary is unchanged (§8.2).

- **Enabled:** integers of every width and signedness, `Float32`, `Float64`, `Bool` and `Char`. Eligibility is decided by the resolved type (`Type::Integer`, `Type::Float32`, …), so transparent aliases are enabled through the type they denote. No new protocol or type hierarchy represents the restriction.
- **Blocked with `semantic.generic_field_unsupported`:** optional (scalar or managed), tuple, `String`, `Array`, `Future`, nominal composite and enum fields, nested instances, and any read from a template whose arguments contain a type parameter (`b.value` with `b: Box<T>`, even for a scalar field).
- **Registry and budget:** a read of an instance that is already resolved registers nothing and consumes no instantiation budget. The substitution of the field is charged to a private budget of the same size as one expansion, so it cannot depend on the context. An instance that is not yet registered (for example one that arrives as a parameter type) is validated and registered once by its first read, by the same path as any other application.
- **Failed instances:** a read of an instance whose error was already reported is silent, so no secondary diagnostic follows.
- **Moves and roots:** a scalar read does not move the root. A read after the root was moved still reports the move, as for concrete structs.
- **Diagnostics:** one `semantic.generic_field_unsupported` per blocked read, at the read. Blocked reads return no type, so their uses do not cascade. The declaration boundary is reported once per declaration, as before.

**Decisions recorded for this stage (approved by the maintainer, D1–D4):**

- **D1.** `semantic.generic_field_unsupported` is a new public code. It is temporary and is removed with the instance layout and ownership (CORE-3c-4).
- **D2.** Managed fields are accepted on concrete structs and blocked on instances. This asymmetry is temporary and is not a language rule: it exists because instances have no retain, release or drop glue until CORE-3c-4. It must not be treated as permanent semantics.
- **D3.** `Optional` fields stay deferred. `Copyable` does not imply a trivial representation or the absence of memory operations, so it does not decide eligibility by itself.
- **D4.** The declaration boundary stays until CORE-3c-3.5. A field diagnostic may coexist with it because they are independent problems. A blocked read never produces a secondary or derived error.

**Limits and not demonstrated here:**

- Mutation, borrow of a field, move of a field and field reads in generic bodies are not enabled; they are blocked or unchanged from the existing rules (§6.2).
- Reads that cross a task boundary follow the existing capture rules. The parity with concrete structs is tested for one scalar read in a `taskgroup` body; the other capture classes are not tested here.
- Visibility follows the declaration rule of concrete structs. The field read of an imported concrete `public struct` was verified by probe before this stage; a regression test for it is not part of this stage.
- Enum fields are blocked although they are not managed. Enabling them is a separate decision, not part of the D3 list.
- Nothing reaches IR, layout or code generation. `lower.rs` keeps its `unreachable!` (§8.3).

**Closure record (CORE-3c-3.3):**

- **Integrated head:** PR #238 was merged with `--merge` and `--match-head-commit 6c4d9752cdca91df57248790dbaa9ee6c0255575` as the reviewed head. Merge commit on `main`: `c8ae1c1`. The head contained the latest `main` at that time (`b0bb09b`).
- **Tests:** 21 semantic tests in `crates/ashe-semantics/src/tests/generic_field_reads.rs`, 3 CLI tests in `crates/ashe-cli/tests/generic_field_reads.rs`, and 3 package tests in `crates/ashe-cli/tests/generic_struct_packages.rs`. Post-merge `main`: Debug 1569 passed, 0 failed; Release 1569 passed, 0 failed; `fmt` and `clippy -D warnings` clean; no `.rs` file above 1000 lines.
- **Mutation checks (both reverted, both caught):** (1) accepting every field type made 5 blocking tests fail; (2) re-validating a `Complete` instance on every read made the repeated-read budget test fail.
- **Review:** an independent Codex CLI review (read-only sandbox, as the approved exception to the automated review) found one `nit` on `21497ee`: generic instance reads did not record the member reference. It was fixed in `62b775a`, and the independent review on `6c4d975` reported no findings. The automated Codex review on `27ab831` was clean, and it does not cover later heads.
- **Accepted decisions:** D1 (`semantic.generic_field_unsupported`, temporary), D2 (managed fields accepted on concrete structs and blocked on instances, temporary), D3 (Optional deferred; all integer widths, `Float32`, `Float64`, `Bool` and `Char` enabled), D4 (declaration boundary kept until CORE-3c-3.5). The first read of an instance not yet registered validates and registers it, consuming its budget. Later reads reuse it without budget use.
- **Temporary restrictions:** the restrictions in §6.2 and the list above. Nothing in this stage is permanent language policy.
- **Pending cost (not measured):** each read computes the instance key and clones the arguments, in time proportional to the receiver's type size. It is not budgeted. It stays as scalability debt for the measurement phase (§9), with no interning, caches or new representations before measurement.
- **Real coverage of capture rules:** one scalar read inside a `taskgroup` body is tested for parity with a concrete struct. Other capture classes are not validated by this stage; the existing rules apply to them unchanged.
- **Extra decisions taken in review (not in the original matrix):** enums without managed fields stay blocked; a read that triggers the first registration of an instance is charged to the current function context.

### 6.5 Layout, offset and lowering

- The **semantic** field resolution of this section is independent of the **physical** offset, which belongs to the layout of CORE-3c-4. Semantics never computes an offset and never names a struct type in LLVM.
- The IR for a field read on an instance does not exist until CORE-3c-4 (§8.2). In 3c-3, the read is type-checked only.

---

## 7. Functions, signatures and bodies

### 7.1 Matrix of positions

| Position | Example | 3c-3 | Reason |
| --- | --- | --- | --- |
| Constructor in a concrete function body | `const a = Box(value: 42)` | **Semantic only** | construction is type-checked; no layout |
| Annotation in a concrete binding | `const b: Box<Int8> = ...` | **Semantic only** | same as above |
| Parameter of a concrete function | `fn show(b: Box<Int>)` | **Semantic only**, parameter ownership `own` or `borrow`. The call site must pass an instance. | parameter passing requires a frame layout to lower (3c-4) |
| Return type | `fn make() -> Box<Int>` | **Semantic only** | the return value needs an ABI (3c-4) |
| Local variable | `var b = Box(value: 1)` | **Semantic only**, no mutation (§6.2) | mutation blocked |
| Expression statement / discarded value | `Box(value: 1)` alone | **Blocked**: a `Box<Int>` value would be dropped with no drop glue | drop glue for instances is 3c-4 |
| Field of a struct declared concretely | `struct Holder { b: Box<Int> }` | **Already validated** in 3c-2 (concrete fields). Reads blocked (§6.2). | layout needed for `Holder` |
| Generic body construction | `fn wrap<T>(v: T) -> Box<T> { return Box(value: v) }` | **Semantic only**, recorded as a template | §8.2 |
| Generic body field read | `fn get<T>(b: Box<T>) -> T { return b.value }` | **Blocked** (§6.2) | T-typed field needs 3c-4 |
| Imported generic function using a struct instance | `import Geometry.Point`, calling `identity(Box(value: 1))` | **Semantic only** | same as the concrete case |
| `async fn` with an instance parameter, local or return | `async fn f(b: own Box<Int>)` | **Blocked** | async frames have no instance layout; AGENTS forbids specialized async frames in 3c-3 |
| `taskgroup`/`task` body constructing an instance | `task { Box(value: 1) }` | **Blocked** | captured instances need frame layout (3c-4) |
| Function declared `extern`/FFI | `foreign fn` with instance parameter | **Blocked** | ABI (no ABI change, CORE-3 §3) |

### 7.2 Template behaviour in generic bodies

- The body is checked once with opaque `TypeParameter`s, as today.
- A construction in that body yields `GenericStruct(Box, [TypeParameter T])`. Its validation (arity, constraints on `T`, field types) runs once, with `T` opaque. Constraints on `T` are checked against the declaration of the **callee**, using the caller's bounds (`T: Equatable` in the caller allows `Box<T>` if `Box` requires `Equatable`).
- On expansion of `wrap<Int>`, the recorded construction is substituted with `T = Int` and registered as `Box<Int>` through the same registry (§2.3), with the same budgets as CORE-3c-2.
- The expansion in 3c-3 **only validates** the substituted instance (constraints and arity are already checked; this repeats them with concrete arguments). It produces no IR.

### 7.3 Imported functions

Generic functions from other modules are expanded in the importing package through the existing mechanism (specialization identity, CORE-3a). Instances created by their bodies carry the **declaring** module's identity. Test: an imported `fn wrap<T>` whose body builds `Box<T>`, used with `Int` in `main`.

### 7.4 Diagnostics for positions

Each blocked position reports `semantic.generic_declaration_unsupported` (§8.3) at the position's span, once per use. A blocked use does not cascade: after the first diagnostic for a binding, later uses of that binding are not reported (existing rule for failed types, CORE-3c-2 `types.rs`).

---

## 8. Safety of the temporary boundary

This section is mandatory. It defines what the compiler may accept, and where `semantic.generic_declaration_unsupported` stays.

### 8.1 Capability matrix

Each row uses one of four states, and they are not interchangeable:

- **Accepted by the analyzer:** the form type-checks today. The declaration boundary may still refuse the program.
- **Semantically supported:** the analysis is the final answer for the form under its declared rules.
- **Temporarily blocked:** a use rejected by a diagnostic. It is unblocked when the operation is supported, not when a later stage starts.
- **Not executable:** no layout, IR or code generation exists. The boundary and `lower.rs:674` cover it until the stage that adds them.

Legend: **Yes** (implemented and tested), **Planned** (3c-3), **No** (3c-4 or later), **n/a**. Rows marked **gap** are accepted by the analyzer but must be blocked by 3c-3.4 (§16).

| Feature | Syntactically accepted | Semantically valid | Layout available | Ownership available | Lowering available | Executable |
| --- | --- | --- | --- | --- | --- | --- |
| Declaration of a generic `struct` | Yes | Yes (3c-2: arity, constraints, field resolution) | No | No | No | No |
| Application in concrete struct fields and enum payloads | Yes | Yes (3c-2) | No | No | No | No |
| Application in array or future positions | Yes | Yes (3c-2: arity and constraints only) | No | No | No | No |
| Constructor with concrete arguments (`Box(value: 42)`) | Yes | **Accepted** (3c-3.2, §3.8) | No | No | No | No |
| Literal contextualization in generic calls (`const v: Int8 = identity(1)`) | Yes | **Integrated** (3c-3.1, PR #202, restores D-G3) | n/a | n/a | n/a | Yes (for functions) once fixed |
| Constructor in a generic body (template) | Yes | **Accepted** as a template (3c-3.2, §7.2); expansion only validates | No | No | No | No |
| Scalar field read on a concrete instance | Yes | **Integrated** (3c-3.3, PR #238 merged as `c8ae1c1`, analysis only, §6.6) | No | n/a (scalar) | No | No |
| Managed field read, nested field, field move, field mutation, field borrow | Yes | **Temporarily blocked** with diagnostic (§6.2) | No | No | No | No |
| Instance parameter, return, local in concrete function | Yes | **Accepted**, and validated in the function's budget context before its body (3c-3.4, §16.8) | No | Partial: non-`Copyable` rules only | No | No |
| Expression statement with an instance value | Yes | **Temporarily blocked** by 3c-3.4 (P2, §16.8) | No | No | No | No |
| `async` function, task body with instances | Yes | **Temporarily blocked** by 3c-3.4 (P3, §16.8); the existing borrow rule is unchanged | No | No | No | No |
| FFI function with an instance parameter | Yes | **Blocked** by the existing scalar-only FFI rules (ABI) | No | No | No | No |
| Instance-typed value in IR or backend | n/a | n/a | No | No | **Unreachable** (`lower.rs:674`) | No |

### 8.2 Where the boundary stays

Four distinct states must not be confused:

- **Valid declaration:** a generic `struct` accepted by declaration checks (3c-2).
- **Semantically valid instance:** an instance whose arguments and constraints check (3c-3.2 onward).
- **Semantically valid operation:** a field read, construction or call that type-checks (3c-3.3 onward for scalar reads).
- **Executable feature:** code that lowers, links and runs. None of the instance features is executable in 3c-3.

Analyzer tests may inspect inferred types directly, including for programs that the CLI rejects at the boundary. The boundary does not hide real semantic diagnostics: a genuine error in a generic program is reported as itself, and only a valid use that cannot execute is reported as the boundary.

Three possible places exist for `semantic.generic_declaration_unsupported`. The design uses them as follows:

1. **Analysis (current location).** It remains the **only** place that blocks programs, and it blocks only programs that contain a **valid instance use that is not yet executable**. Programs whose generic code has errors report those errors. Programs whose generic code is valid but uses a blocked feature report the boundary at the blocked use. Programs with no generic use are unaffected.
2. **Lowering (defense in depth).** `lower.rs:674` keeps its `unreachable!` until the analysis boundary provably covers every instance. Only then is it converted into a `LoweringError` with the same code. It is never removed without that conversion (§8.3, step 4).
3. **Backend.** No instance type reaches LLVM emission in 3c-3. The backend is not changed.

Why not move the boundary to lowering in 3c-3 (so that `ashe check` accepts valid programs and `build` refuses them): `check` would then report success for programs that cannot produce an executable. That is a public claim (AGENTS: "Do not claim a feature works until a test demonstrates it"). This is recorded as a decision for approval (§14, C3-2).

### 8.3 Removal sequence

The boundary is removed only when each condition holds for the feature being enabled:

1. Layout: the instance has a per-instance struct declaration whose LLVM layout matches Clang's measurement (CORE-3c-4 gate).
2. Ownership: drop glue, retain and cleanup for managed fields exist, and the semantic ownership checks cover instance values.
3. Lowering: the IR form of instance types (§8.4) exists and substitution descends into it.
4. Tests: negative and positive tests for the feature exist in Debug and Release, and sanitizers have run on managed fields.

Only after 1–4 is a feature moved from "blocked" to "executable". The boundary's **code** is removed when no blocked feature remains; that is in CORE-3c-4 or later, not in 3c-3.

### 8.4 IR representation (decision required, not in 3c-3)

- Today `ashe-ir::Type::Struct(String)` names a struct. A generic body cannot express `Box<T>` in IR, so substitution cannot produce `Box<Int>`.
- Option A: a new IR variant `Type::GenericStruct { declaration, arguments: Vec<Type> }`, descended by `substitute_ir_type`, plus per-instance struct emission at the end of lowering.
- Option B: keep `Type::Struct(String)` and make the semantic template produce a concrete instance name for each expansion, rewriting the IR after expansion.
- Option A is recommended, because it keeps one substitution path and does not depend on names. It changes IR, not semantic `Type`. Approval is required because it touches the IR contract (CORE-3c-4 scope).
- **3c-3 does not need either option**, because nothing in 3c-3 reaches IR (§8.2).

### 8.5 Result precedent

The builtin `Result` identifies its instance by payload search (`lower/declarations.rs:118`). This works for `Result` only because its payloads are concrete at the point of lookup. The design does not reuse this mechanism for struct instances, and it records the hazard: a generic body that builds `Result<T, E>` would hit the same search with `TypeParameter` payloads. That is outside 3c-3 and is noted for CORE-3d.

---

## 9. Scalability

Guarantees of PR #177 that 3c-3 must preserve:

| Guarantee | How 3c-3 keeps it |
| --- | --- |
| Iterative expansion (no recursion on instances) | Template expansion keeps the explicit stack of `generic_expansion.rs`. Constructor inference adds one phase per argument list, not a recursive walk over instances. |
| Canonical identity and deduplication | One registry (`GenericStructs.instances`). Constructors and templates call the same `register` path. |
| Early accounting of work | Every substitution in §4.3 and §6.1 is charged to the existing substitution budget before it runs. Field typing charges per field. |
| Sticky exhaustion | Unchanged. After exhaustion, later constructions in the declaration context report nothing new. |
| Deterministic diagnostics | Evidence merges in declaration order; errors are emitted in source order; the once-per-context rule of CORE-3c-2 applies to new diagnostics. |
| Adversarial inputs | Nested constructors are bounded by the argument-depth budget (64 levels, provisional). |

### 9.1 Cost of reusing existing inference versus a new mechanism

| Option | Cost | Assessment |
| --- | --- | --- |
| Reuse `generic_call_type`'s unification, extended to constructors (recommended) | One function per phase; reuses `infer_type_arguments` and `substitute_type` | Small change; the scaling of nested generic calls is already measured (≤ 0.01 s at depth 400) |
| New constraint solver over all expressions | A graph of type variables and a solving loop; new failure modes (cycles, order) | Not justified. R1 needs order independence, which a solver must enforce with extra machinery. Rejected. |
| Re-typing arguments per phase | Exponential risk for nested constructors: a depth-`d` nest typed twice per level costs `2^d` | **Forbidden** by §4.3 (each argument typed once). Must be guarded by a regression test (§10, nested depth 30 with a time bound). |

### 9.2 Budgets

- The provisional budgets (depth 64, 1024 instances per declaration context, 250 000 substitution nodes) are **not modified** by this design. No evidence in 3c-3 justifies a change. The CORE-3c measurement record stays the basis.
- Constructors add one charge per field evaluation and one per instance registration. Their cost is measured in 3c-3.2 before any budget is proposed for change, as §9 of the approval requires.

---

## 10. Implementation stages (proposal)

Each stage is a separate PR, validated on `main` before the next starts, with the same gate set as #177.

| Stage | Scope | Files (to modify later) | Exit criteria |
| --- | --- | --- | --- |
| **3c-3.1** | Restore D-G3 literal contextualization for generic **function** calls (`const v: Int8 = identity(1)`). Prerequisite. | `analyzer/generic_calls.rs`, `generic_inference.rs` | `identity(1)` into `Int8` accepted; `identity(300)` into `Int8` reports range error; existing generic tests unchanged |
| **3c-3.2** | Constructor inference and instance registration for `StructLiteral` with generic declarations (§4.3, §2.4). Analysis only. Boundary still reports at the end. | `analyzer/expressions.rs` (StructLiteral arm), `generic_structs.rs`, `diagnostics.rs` (new evidence-conflict diagnostic), `analyzer/types.rs` | Positive and negative tests of §3.1 and §3.4; no IR change |
| **3c-3.3** | Scalar field reads on concrete instances; blocked diagnostics of §6.2 | `analyzer/expressions.rs` (member access), `analyzer/generic_fields.rs`, `diagnostics.rs` (`semantic.generic_field_unsupported`) | Tests of §6.2 rows; Copyable and move rules unchanged. **Status: integrated (PR #238, `c8ae1c1`), see §6.6.** |
| **3c-3.4** | **Status: implemented (analysis only), see §16.8.** Signature validation inside the function budget context (P4, §16.4); temporary blocking with `semantic.generic_position_unsupported` of async and task bodies, and of expression statements, that contain instances (P1–P3, §16). Templates are already accepted (3.2) and are not changed. | `analyzer/statement_bindings.rs` (`check_function`), `analyzer/statements.rs` (expression statements), the task and async body paths (exact location to confirm when implementing), `diagnostics.rs`, `ashe-cli/src/diagnostics.rs` | Tests of §16.5; every blocked position reports in analysis, independent of the boundary (§16.6); no IR change, `lower.rs` unchanged |
| **3c-3.5** | Narrow the boundary to blocked uses only (§8.2); filter generic declaration templates out of concrete struct lowering (`lower.rs` struct loop and `lower/declarations.rs::type_name`, which today reports `UnsupportedType` for an unsubstituted `T`), so an unused generic declaration is accepted by `check` and `build` with a regression test; harden `lower.rs:674` into a `LoweringError`. Programs with no instance use report no boundary; a valid but blocked instance use reports the boundary at that use (this corrects an earlier wording that said valid programs without blocked uses still report it) | `analyzer/declarations.rs`, `ashe-ir/src/lower.rs`, `ashe-ir/src/lower/declarations.rs`, `ashe-cli/src/diagnostics.rs` (if a new code) | Valid programs with no blocked use still report the boundary; lowering error reachable only by test injection |

**CORE-3c-3.1 status: Integrated.** PR #202 merged into `main` as `f6fc387fa2e49887323f71bbe30e055771260831`, from head `d6bcf40f0c5b069e5e01ca3abe56aed48128efb4`. The merge tree is identical to that head.

**CORE-3c-3.2 status: Integrated (analysis only).** PR #216 merged into `main` as `2ca2783`, from head `a55d7a8`. Constructors of generic structs are analyzed and registered; the boundary still reports every generic declaration, and nothing reaches IR or the backend. The evidence, decisions and limits are in §3.8. CORE-3c-3.3 is not started.

- *Evidence at the integrated head:* Debug 1404 passed, 0 failed; Release 1404 passed, 0 failed; clippy `-D warnings` clean; `cargo fmt --check` clean; no `.rs` file above 1000 lines. CI on the head: Ubuntu, Fedora 44 (manual dispatch), the four fuzzers (`format`, `lexer`, `parser`, `package_manifest`) and GitGuardian green; Codex without findings on the head, zero open threads. Post-merge CI on `f6fc387`: Ubuntu, Fedora 44 and the four fuzzers green. GitGuardian runs on pull requests, not on pushes to `main`.
- *Demonstrated:* literal contextualization for generic function calls over all integer widths at their limits, `Float32` and `Float64`, negative literals, out-of-range diagnostics, established-type conflicts, nested calls, return and parameter context, optional contexts, dependencies between pending arguments (a sibling or a nested call supplies the type), an empty array and `nil` with sufficient context, repeated parameters, completion of a return-only parameter from the annotation, and no implicit conversion. Tests are named in `generic_call_context.rs`. Direct rounding of a contextualized `Float32` literal is checked by a debug and release run test in `float_ieee.rs`.
- *Known limitations (not demonstrated):*
  - **Order independence in general is not demonstrated.** Only the permutations named in the tests are checked. For functions the arguments are positional, so the check covers callee declaration order and the rank of pending arguments. Constructors will need their own permutation tests in 3c-3.2.
  - **Scalability is preliminary.** Nested calls at depths 50, 100 and 200 were checked once each with the release CLI (0.51, 0.04 and 0.03 s, the first including warm-up). This is a spot check, not an asymptotic result, and no complexity claim is made.
  - **Indirect coverage of the specialization registry after errors.** The analysis returns `Err` without exposing instances when there are errors, so the absence of registered instances after a failure is not observed directly. It is covered only by tests that a failing nested call produces a single diagnostic.
  - **Non-generic array literals under an optional binding** (`const v: Array<Int8>? = []`) are still rejected. This is a separate language decision tracked as issue #209 and is not changed by 3c-3.1.
  - **ThreadSanitizer races** in the async runtime (`nested_group_await_completion_is_thread_sanitizer_clean`) are pre-existing and reproduce on `main` without the 3c-3.1 changes (issues #129 and #214). They are not caused by this stage, and they are not resolved by it.
- *Not in 3c-3.1:* constructors of generic structs (CORE-3c-3.2), field access, layout, ownership, lowering, and any change to budgets or to the IR representation. **C3-7 remains deferred** until CORE-3c-4.

CORE-3c-4 (layout, ownership, lowering, IR representation of §8.4) and CORE-3c-5 (query output) are **not** part of 3c-3.

---

## 11. Test matrix

| Area | Positive | Negative | Scale / adversarial | Platform |
| --- | --- | --- | --- | --- |
| Literal contextualization in generic calls (3c-3.1) | `const v: Int8 = identity(1)`; `Int16` and `Float32` cases | range error; `Int` argument into `Int8` (no conversion) | `identity` nested 100 deep with an `Int8` binding | Debug, Release |
| Constructor basics (3c-3.2) | `Box(value: 42)`, `Pair(first: 42, second: "Ashe")`, labels in any order | unknown field; missing field; duplicate field; wrong arity | 1100 distinct `Box<S_i>` in one declaration context: one limit report | Debug, Release |
| Annotated construction | `const b: Box<Int8> = Box(value: 42)`, `const c: Box<String> = Box(value: "Ashe")` | `Box<Int8> = Box(value: x)` with `x: Int` (conflict); `Box<Int> = Box(value: "Ashe")` | literal out of range for an annotation | Debug, Release |
| Uninferable | `Phantom<Int>` annotated | `Box(value: nil)`, `Box(value: [])`, `Phantom(n: 1)` unannotated | — | Debug, Release |
| Nested | `Box(value: Box(value: 42))`; `const n: Box<Box<Int8>> = Box(value: Box(value: 42))` | `Box<Box<Int8>> = Box(value: Box(value: x))` with `x: Int` | depth 30 with a time bound (no `2^d` growth, §9.1) and depth 64 (budget boundary) | Debug, Release |
| Repeated instances | `Box(value: 1)` in 2000 statements: one instance | — | 2000 constructions, measured instance count | Debug, Release |
| Determinism | same program with fields permuted: same instance and same diagnostics | — | 100 runs of a conflicting program, byte-identical diagnostics | Debug, Release |
| Modules | imported struct constructor from a dependency package; generic function importing a struct | inaccessible struct; same name in two modules gives two instances | — | Linux, macOS |
| Field reads (3c-3.3) | `b.value` with `Int` field | managed field read, nested read, move, mutation, borrow of field: each reports the blocked diagnostic | — | Debug, Release |
| Positions (3c-3.4) | instance parameter and return in concrete functions | `async` with instance parameter; task body; `foreign fn`; expression statement | — | Debug, Release |
| Boundary (3c-3.5) | program with no generic use: no boundary | valid instance use: boundary at the use; invalid generic code: its own errors | — | Debug, Release |
| Reduced thread stack | nested constructor at depth 64 on a 256 KiB thread | — | — | Thread control |
| Safety of the boundary | `ashe build` of any program with an instance use: refused with the boundary and no output file | — | — | Debug, Release |

Sanitizers are not part of 3c-3, because no generated code exists for instances.

---

## 12. Risks and costs

| Risk | Likelihood | Impact | Mitigation |
| --- | --- | --- | --- |
| A new accepted form reaches IR before layout | Medium | High (unreachable abort or miscompile) | §8.2: boundary at analysis; `lower.rs:674` unchanged until 3c-3.5 |
| Literal contextualization changes existing diagnostics | Low | Medium | 3c-3.1 updates only the cases that currently fail; existing tests are the oracle |
| Re-typing of nested arguments | Medium | High (exponential time) | §4.3 rule; regression test at depth 30 |
| Inference order dependence | Low | High (non-deterministic diagnostics) | Declaration-order merge; determinism tests |
| Visibility of fields across packages is wrong | Medium | Medium | §6.3 assumption, verified before 3c-3.3 |
| `check` behaviour changes for generic programs | High (by design) | Medium | Only programs with errors change; valid uses keep the boundary (§8.2) |
| Instance IR representation chosen badly | Medium | High (rework) | §8.4 decision before CORE-3c-4 |
| Budget changes are proposed without evidence | Low | Medium | §9.2: budgets fixed in 3c-3 |

Costs: 3c-3 adds one inference path and a field-typing path. **No performance claim is made.** The effect on compile time and on compiled output of non-generic programs is expected to be none, but it is not measured yet; each stage must measure its own non-generic control before any such statement is made.

---

## 13. Files and layers to modify (not modified now)

| Layer | Files | Change in 3c-3 |
| --- | --- | --- |
| Syntax | `crates/ashe-parser/src/expressions.rs`, `crates/ashe-parser/src/lib.rs` | none (verified: generic struct names already reach `struct_names`) |
| Modules | `crates/ashe-modules/src/resolver/rewrite.rs` | none expected; verify the imported generic path in a fixture |
| Semantics | `crates/ashe-semantics/src/analyzer/expressions.rs`, `generic_calls.rs`, `generic_inference.rs`, `generic_structs.rs`, `generics.rs`, `types.rs`, `signatures.rs`, `statement_bindings.rs`, `statements.rs`, `declarations.rs`, `move_analysis.rs`, `diagnostics.rs` | constructor inference, field typing, templates, boundary narrowing |
| Semantics, 3c-3.4 | `analyzer/statement_bindings.rs`, `analyzer/statements.rs`, async/task body path, `diagnostics.rs` (`semantic.generic_position_unsupported`) | signature validation in the function context; temporary blocks (§16) |
| CLI, 3c-3.4 | `crates/ashe-cli/src/diagnostics.rs` | map `semantic.generic_position_unsupported` |
| IR | `crates/ashe-ir/src/lower.rs` (line 674), `crates/ashe-ir/src/lower/declarations.rs` | 3c-3.5 only: `unreachable!` becomes `LoweringError` |
| CLI | `crates/ashe-cli/src/diagnostics.rs` | map new codes |
| Query | `crates/ashe-query/src/type_text.rs` | none (D7: query output is CORE-3c-5) |
| Codegen | `crates/ashe-codegen-llvm` | none |
| Docs | `docs/DIAGNOSTICS.md`, `docs/SEMANTICS.md`, `docs/CORE_3C_GENERICS_DESIGN.md`, `docs/CORE_3_GENERICS_DESIGN.md` §11 | update per stage |

---

## 14. Decisions that require your approval

| ID | Decision | Recommendation |
| --- | --- | --- |
| C3-1 | Fix the D-G3 literal gap for generic calls (`const v: Int8 = identity(1)`) as stage 3c-3.1, before constructors | **Approve.** It is a defect in an approved rule, not a new rule. |
| C3-2 | Boundary location: keep `ashe check` rejecting programs that use blocked features (§8.2), **or** let `check` accept them and refuse only `build`/`run` | **Keep it at analysis.** A `check` that succeeds on a program that cannot run is a claim the compiler cannot back yet. |
| C3-3 | New diagnostics: `semantic.generic_field_unsupported` and an evidence-conflict diagnostic naming both sources | **Approve.** Both are needed for §4.4 and §6.2. |
| C3-4 | Explicit constructor type arguments (`Box<Int8>(value: 42)`) | **Defer** (D-G1 reopening criteria). Not in 3c-3. |
| C3-5 | Field reads of scalar fields in 3c-3, blocking managed reads, moves, mutation and borrows | **Approve**, as in §6.2. |
| C3-6 | Constructors in generic bodies validated as templates in 3c-3.4, with no IR | **Approve.** |
| C3-7 | IR representation of instances (§8.4, Option A recommended) | **Decide before CORE-3c-4**, not now. |
| C3-8 | Budgets unchanged in 3c-3 (§9.2) | **Approve** (no evidence for change). |
| C3-9 | Rebuild order: 3c-3.1 through 3c-3.5 as separate PRs, each gated like #177 | **Approve**, with separate merge authorization per PR. |

---

## 15. Open assumptions (to verify before the stage that depends on them)

1. **Verified in 3c-3.2.** Imported constructor across **packages**: `generic_struct_packages.rs` (dependency package, homonyms, private).
2. Field visibility of imported concrete structs under the same rule as §6.3. **Verified by probe on `main` before 3c-3.3** (`Geo.Point` with `Int` and `String` fields); not yet a regression test.
3. **Decided in 3c-3.2.** Alias construction is rejected with the located `semantic.unknown_function` (existing code); see §3.6.
4. **Verified against `docs/CONCURRENCY.md` in the 3c-3.4 design review.** The rules there are narrower than §7.1 states: async functions accept `own` and valid `copy` parameters and reject `borrow` and `borrow mutable` (`AsyncFunctionRequiresOwnedParameters`). Nothing there mentions generic instances. The blocking of instances in async and task bodies in §7.1 is therefore a **temporary CORE-3c-3 restriction**, not a concurrency rule, and it lasts until the frame layout of instances exists (CORE-3c-4). It does not change the concurrency rules (§16.7, P3).
5. Nested-constructor scaling (§9.1) is measured for functions only. It must be measured for constructors in 3c-3.2 before the regression threshold is fixed.
6. **Verified by probe (analysis only, `main` at `8cb91af`).** Instances that appear only in a signature are neither validated nor charged to any budget. `fn show(b: own Box<Plain>)` with a non-conforming `Plain` reports nothing, and three signature instances under a unique-instance limit of 2 report nothing (the same three constructions in a body report `InstantiationLimitExceeded`). Closed by 3c-3.4 (§16.4).
7. **Verified by probe.** A local annotation that is never used is not validated: `const b: Box<Plain>? = nil` reports nothing. Expected to be closed with the annotation path in 3c-3.4; the exact location is to confirm when implementing.

---

## 16. Design of CORE-3c-3.4 (approved conditions; implementation not authorized)

Status: **design only.** The maintainer approved P1–P5 under the conditions below and authorized updating this proposal and preparing tests and the P4 alternatives. No compiler code for 3.4 exists. This section is based on `main` at `8cb91af`. CORE-3c-3.3 is in PR #238 and is not integrated yet, so §6.6 and the 3.3 rows describe a pending state.

### 16.1 Blocked positions and their diagnostic (P1, P2)

| Position | Today (analysis) | Rule in 3c-3.4 |
| --- | --- | --- |
| `async fn` with an instance parameter, return or local | Accepted (**gap**) | Temporarily blocked, `semantic.generic_position_unsupported` |
| Body of `task` that constructs an instance (scalar field reads inside tasks follow the existing capture rules, §6.6) | Accepted (**gap**) | Temporarily blocked, same code |
| Expression statement whose value is an instance (`Box(value: 1)`) | Accepted (**gap**) | Temporarily blocked (P2), same code. Justified by the absence of drop glue, not a language rule |
| Instance parameter, return or local in a concrete non-async function | Accepted | Unchanged (semantic only) |
| Generic body construction (template) | Accepted | Unchanged (semantic only, validated once) |
| FFI with an instance | Rejected by scalar-only FFI rules | Unchanged |

**Retirement of `semantic.generic_position_unsupported` (P1):** it is retired when the blocked operation is supported by analysis and lowering. It is not retired merely because CORE-3c-4 starts.

### 16.2 Resolution order (verified in code)

1. `begin_declaration` runs per generic declaration in `validate_generic_struct_declarations` and `check_concrete_applications`. It clears the registry and resets the budget.
2. `collect_signatures` resolves parameter and return types with `resolve_type`. A generic application goes through `resolve_generic_application`, which does **not** call `check_applications`. It does no constraint check, no registration and no budget charge.
3. `infer_expression_body_returns` may clone the analyzer (`probe = self.clone()`). Registrations and budget use inside a probe are discarded.
4. The function loop in `run_recording` calls `begin_function_context` (budget reset, registry kept) and then `check_function`. `check_function` sets the generic constraint state from the signature, and then checks the body.
5. Move analysis.

Consequence: a signature instance is not validated, not registered and not charged until a body touches it (a constructor, a read or a return). P4 depends on this order.

### 16.3 Budget context (P4)

The approved direction is one budget context per function declaration, covering its signature and its body. The invariants are preserved under any alternative:

- Canonical identity: the registry key does not change.
- Deduplication between functions: an instance is registered once, and a later `Complete` reuse is free.
- Single counting: each distinct instance is charged once, to the first context that registers it.
- Limits 1024 (unique instances), 64 (argument depth) and 250 000 (substitution work) are unchanged.
- Isolation: exhaustion in one function does not refuse another function. A `Failed` instance stays failed.

### 16.4 P4 alternatives

| Alternative | Description | Assessment |
| --- | --- | --- |
| **A (recommended)** | Validate the signature's applications inside `check_function`, after it sets the constraint state and after `begin_function_context`, and before the body statements. | One budget per function. No saved state, no global budget, no change of phase order. Effects: a function's signature diagnostics appear in its own phase, after the diagnostics of earlier functions (existing signature errors keep their phase). An instance shared by several functions is charged to the first one that mentions it. An invalid instance is reported once, by that first function. |
| B | Validate in `collect_signatures`, saving each function's budget state (`context_instances`, `substitution_budget`, `exhausted`) and restoring it before the body. | Needs a saved state per function and a second reset path. Duplicates the context logic. Not recommended. |
| C | A separate signature context and a separate body context. | Two budgets for one declaration, which contradicts the approved P4. Rejected. |
| D | A global pre-pass over all signatures before any body. | A new global budget. Rejected by P4. |

Alternative A is the one to implement after the maintainer confirms it. No implementation is started here.

### 16.5 Discriminating tests (prepared; expected results)

Limits use `analyze_with_unique_instance_limit`. Expected results today and under A:

| Test | Source | Today | Under A |
| --- | --- | --- | --- |
| Signature constraint | `protocol Marker {} struct Box<T: Marker> {...}` with non-conforming `Plain`; `fn show(b: own Box<Plain>) {}` | none | `TypeDoesNotConform`, once |
| Signature budget (**discriminates A from "no change"**) | limit 2; `fn f(a: own Box<A>, b: own Box<B>, c: own Box<C>) {}` | none | one `InstantiationLimitExceeded(UniqueInstances(2))` |
| Body budget (**discriminates A from C**) | limit 2; `fn f(a: own Box<A>, b: own Box<B>) { const c = Box(value: C(v: 1)) }` | one limit error | one limit error. Under C this would pass, because the signature would use its own budget |
| Isolation | limit 2; `fn f(a: own Box<A>, b: own Box<B>) {}` and `fn g(a: own Box<C>, b: own Box<D>, c: own Box<A>) {}` | OK | OK: `A` is reused without a charge, and `C`, `D` fit in `g`'s budget |
| Sticky exhaustion per function | limit 2; three instances in one signature | none | one limit error, later uses silent |
| Body deduplication | limit 1; `fn f(a: own Box<A>) { const b = Box(value: A(v: 1)) }` | OK | OK |
| Unused annotation | `fn main() { const b: Box<Plain>? = nil }` with the constraint | none | `TypeDoesNotConform` |
| Blocked forms without the boundary | programs with `async`, task, and expression statement uses, with the boundary diagnostic filtered out | accepted | one `generic_position_unsupported` per use |
| Parity | the same positions with a concrete non-generic struct | OK | OK (no new diagnostic) |

Mutation checks to run when implementing: (1) remove the blocks, and the last row fails; (2) validate signatures in `collect_signatures` without the per-function context, and the budget test fails; (3) alternative C, and the body-budget row fails.

### 16.6 Safety of the boundary (security condition)

- Each blocked position produces `semantic.generic_position_unsupported` during analysis, before the boundary is considered. When the boundary is reduced (CORE-3c-3.5), these programs must still fail `check`, `build` and `run`.
- The 3c-3.4 acceptance test runs analysis and filters out only the boundary code, and each blocked position must still report its own diagnostic.
- `lower.rs` is not modified in 3c-3.4. Its `unreachable!` stays until 3c-3.5 converts it only when analysis covers every instance form.
- No layout, ABI, IR or code generation is added.

### 16.7 Decisions and their limits (P1–P5)

- **P1.** `semantic.generic_position_unsupported` is temporary. It is retired when the blocked operations are supported (§16.1).
- **P2.** Expression statements whose value is an instance are blocked temporarily, because there is no drop glue. This is not a permanent rule of the language.
- **P3.** Async and task blocks are blocked temporarily, as described above. No permanent restriction is added on concurrency, ownership, parameters or returns. The real rules in `docs/CONCURRENCY.md` are unchanged (§15 item 4).
- **P4.** One budget context per function declaration. Alternatives in §16.4. A is recommended. Implementation waits for confirmation.
- **P5.** §8.1, §10, §13 and §15 are corrected, and §8.1 separates the four states.

Not covered by this section: mutation, borrow and move of fields (CORE-3c-4); the removal of the boundary (CORE-3c-3.5); the cost of computing keys and cloning arguments (measured later, no interning or caches; see the scalability item of §9).

### 16.8 Implementation record (CORE-3c-3.4)

Status: **implemented, analysis only**, in PR for `impl/core-3c-3-4`. No IR, layout, ABI, lowering or code generation changed, and `lower.rs` is unchanged.

- **Signatures (P4, alternative A):** `check_function` validates each parameter and return type after it fixes the constraints and the function's budget context, and before its body. One context covers signature and body.
- **Blocked positions (P1, P2, P3):** `semantic.generic_position_unsupported` for an async parameter or return type (`AsyncSignature`), a local or construction inside an async function or task body (`AsyncOrTaskBody`; a task body shares the async flag), and an expression statement whose value is an instance (`ExpressionStatement`). Each use is reported once: a span that already holds a report is not reported again.
- **Annotations:** a `const` annotation is validated like any other use, so an unused annotated local reports an unmet bound.
- **Soundness fix found by the tests:** a template instance such as `Box<T>` has the same key for every function that names its parameter `T`. Its bounds belong to the function that declares them. The first implementation cached it across functions, so `fn a<T: Marker>` followed by `fn c<T>` let the unbounded `c` pass. Template instances now check their bounds on every use, and a violation is remembered per function only.
- **Result payloads of generic fields:** a synthetic `Result` is named, so substituting a generic field left its payload's template parameters in place. `struct Outer<T: Copyable> { value: Result<Holder<T>, BoundsError> }` checked `Outer<Int>` and reported `T` as unbounded. Budgeted substitution now rebuilds the `Result` from its substituted components; generic call signatures keep their previous behavior. Found by the automated review of the PR head `1c86cb7`.
- **Shared `Result` walks:** a synthetic `Result` is shared by name, so a chain of aliases in which each level uses the previous one twice is a DAG of linear size. The signature walk visited it once per path (2^n), and the predicates that look through components did the same. Each validation now visits a `Result` once per mode, and whether a `Result` contains a generic instance or a type parameter is recorded when it is created. A generic field whose `Result` has no type parameters is not substituted, so a large shared chain does not exhaust the substitution budget of a valid program. Found by the automated review of the PR head `d62a44d`.
- **Depth of rebuilt `Result`s:** a synthetic `Result` is a nesting level, but the argument depth check treated it as a leaf. Once generic fields rebuild their `Result` payloads, `struct Grow<T> { value: T, next: Grow<Result<T, BoundsError>> }` nested without limit, and the canonical key then overflowed a 256 KiB stack. The depth of each `Result` is now recorded when it is created and counted by the check, so the case reports the argument depth limit. Found by the automated review of the PR head `7c99080`.
- **Applications inside arrays and other unexpanded positions:** the bounds of an application that is checked without being expanded, such as the element of an `Array`, were not recorded. `Array<Box<Plain>>` in two parameters reported the bound twice, while a direct `Box<Plain>` reported it once. Those checks now follow the same once-per-instance rule as an expanded application (§16.4). Found by the automated review of the PR head `c041e97`.
- **Failed concrete instances:** a concrete instance that violates a bound is registered as `Failed`, so later uses stay silent. This also applies to constructors, which previously repeated the same error at each construction.

**Tests:** 39 semantic tests in `crates/ashe-semantics/src/tests/generic_positions.rs` cover every row of §16.5, including the discriminant case (two signature instances and one body instance under a limit of two, reported once), the cross-function bound isolation, and the synthetic `Result` components. 3 CLI tests in `crates/ashe-cli/tests/generic_positions.rs` check that the blocked positions report beside the boundary, that nothing executes, and that the non-generic control checks. On the branch synchronized with `origin/main` at `5482b84`, after the Result fixes below: Debug 1633 passed, 0 failed; Release 1633 passed, 0 failed; `cargo fmt --check` and clippy (`-D warnings`) clean; no `.rs` file above 1000 lines.

**Mutation checks (all detected):** no signature validation (10 tests fail); concrete failures not registered (3 fail); template failures reported per use (1 fails); expression-statement block removed (2 fail); template bounds taken from the cache (3 fail, including the cross-function soundness test); synthetic `Result` components not traversed (1 fails); template hidden inside `Result` not detected (1 fails); a generic field's synthetic `Result` not rebuilt with the instance's substitutions (1 fails); shared `Result` walks not deduplicated per validation (the 30-level chain does not finish within 150 s); a `Result` without type parameters walked by a generic field (1 fails); a synthetic `Result` treated as a leaf by the argument depth limit (the reduced-stack test overflows its stack). Each mutant was restored byte-identical to the committed file.

**Limits, stated honestly:**

- A template bound violation is reported once per function that names the instance, not once per program. Two functions with the same bound therefore report the same template violation twice. This is deliberate: the bounds are a property of each function.
- A parameter that is both `borrow` in an async function and an instance reports both the existing borrow rule and the instance block. They are independent restrictions.
- Enums, tuples and arrays that contain instances are validated, but only the blocked positions above are blocked. No composite operation is enabled: validating a type does not enable its operations.
- The boundary is not removed here (CORE-3c-3.5). The blocked positions are reported by the analysis itself, so they will still fail `check`, `build` and `run` once the boundary narrows.

