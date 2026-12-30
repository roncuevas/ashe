# CORE-3c: generic `struct` instantiation design

Status: CORE-3c-1 and CORE-3c-2 are integrated (PR #177, merge `97fc48f`). CORE-3c-3 is authorized in a separate PR after that integration. CORE-3c-4, CORE-3c-5 and CORE-3d to CORE-3g are not authorized. The temporary rejection of generic `struct` declarations stays in place until CORE-3c-4 and its gates pass.

Evidence: [`docs/research/core-3/CORE_3C_INVESTIGATION.md`](research/core-3/CORE_3C_INVESTIGATION.md). Parent plan: [`CORE_3_GENERICS_DESIGN.md`](CORE_3_GENERICS_DESIGN.md) §11.

## 1. Approved decisions

**D1. Representation.** `Type::GenericStruct(Box<GenericStructApplication>)`, where `GenericStructApplication { declaration, arguments }` holds the canonical name of the generic declaration and the ordered list of type arguments. The payload is boxed so that `Type` keeps its size: an unboxed payload grew `Type` from 32 to 56 bytes, which failed the size pin of `LocalBinding` (`tests::recording::a_binding_did_not_grow`) and overflowed the analyzer stack in the corpus test. The boxing changes the physical layout only; the identity is the one described here. Nominal identity is the canonical name, so homonymous declarations from different modules or packages are different types, independent of their layouts. The canonical key of CORE-3a encodes the declaration and every argument.

Semantic identity is not the physical representation of `Type`. The representation may change later without changing which types are equal.

No general interning is introduced. A session-local interner (owned by one compilation, without global mutable state) is a documented future alternative, to be adopted only if measurements justify it.

**D2. Validation.** Each generic declaration is validated once with opaque parameters (`Type::TypeParameter`) and their constraints. An invalid declaration is rejected even if it is never instantiated. Validation separates:

1. declaration validation (names, arity, constraints of the opaque form);
2. validation of concrete arguments (constraints checked per application);
3. substitution (budgeted, see D4);
4. instance-dependent properties (deferred: Copyable and drop per instance, CORE-3c-4);
5. layout and lowering (CORE-3c-4).

Opaque validation does not replace the checks that each concrete instance needs.

**D3. Ownership.** Copyable and drop are derived per instance from the substituted fields, with the existing ownership rules. No parallel ownership model is introduced for generics. Until CORE-3c-4 a generic instance is conservatively not Copyable (`is_copyable_type` returns `false`), so no program can be accepted on a wrong copyability answer.

**D4. Instantiation budget.** Diagnostic `semantic.instantiation_limit_exceeded` (public, approved). The budget is internal and deterministic. It limits:

- argument nesting depth;
- unique instances per declaration;
- substitution work, counted in type nodes.

The limits are checked before the work they bound: substitution charges each node and each cloned argument before allocating it. Inline self-instantiation (`struct A<T> { x: A<T> }`) is a recursive struct, reported with `semantic.recursive_struct`. Unbounded expansion (`struct B<T> { x: B<Wrap<T>> }`) is reported with `semantic.instantiation_limit_exceeded`. Recursion through `Array` is indirect and does not expand the element (see §3). Recursion through `Optional` is inline, as in the existing value-type rule (`inline_value_types`). The rule follows the current representation, not the name of the wrapper.

No run-time abort is used for an instantiation error.

**D5. Progressive enablement.** The temporary boundary for generic `struct` is removed only at CORE-3c-4, with its gates. Generic enums, `Result`, and conditional conformances stay outside the scope. No program is enabled whose semantics, ownership or lowering is incomplete.

**D6. Inference (CORE-3c-3, not in this PR).** Inference from construction arguments only. Target examples:

```ashe
struct Box<T> {
    value: T
}

struct Pair<A, B> {
    first: A
    second: B
}

const box = Box(value: 42)
const pair = Pair(first: 42, second: true)
const nested = Box(value: pair)
const explicit: Box<Int> = Box(value: 42)
```

Before implementation, the literal typing rules and the expected-type rules are verified. Literal inference, parameters appearing in several fields, incompatible constraints, non-inferable parameters, interaction with annotations and ambiguity diagnostics are defined in CORE-3c-3. No implicit conversion and no new grammar. Explicit specialization in calls stays deferred.

**D7. AI-Native output (CORE-3c-5, not in this PR).** `ashe-query` uses readable source names. Identity stays the canonical name. Consumers must be able to tell apart homonymous types from different modules or packages, so qualified names are used when a name is ambiguous. Internal digests are not human-facing names. Any change to the public schema is coordinated with AI-Native (`docs/AI_NATIVE_AI2_CONTRACT.md`) and is not part of this PR.

## 2. Architecture and future options

Full monomorphization is the initial strategy. These are not discarded permanently: local interning, polymorphization, selective specialization, sharing code between instances with compatible properties, type metadata, witness tables, and incremental compilation. Lack of GC or mandatory boxing does not make metadata incompatible with Ashe. Any hybrid strategy requires performance evidence, preservation of ownership, and independent approval.

## 3. Implementation in CORE-3c-1 and CORE-3c-2 (this PR)

- **Representation and identity (3c-1):** `Type::GenericStruct`, canonical key (tag 20), equality, display with source names. Its lowering is unreachable because analysis stops first.
- **Opaque validation and registry (3c-2):**
  - generic declarations are collected with their arity and constraints; a name shared with a struct, an enum or an alias is `semantic.duplicate_struct`;
  - each field is resolved with its own parameters as opaque types; undeclared names are `semantic.unknown_type`;
  - applications `Name<Args>` must match the declared arity (`semantic.argument_count`);
  - conformance names must exist (`semantic.unsupported_protocol`);
  - each declaration is then instantiated once with its own parameters as opaque arguments. The instance registry is per declaration, so cached states never mix constraints of different owners;
  - an instance has the states in progress, complete and failed. Re-entering an instance in progress is an inline cycle;
  - substitution uses the budget of D4;
  - applications in array or future positions check arity and constraints but do not expand fields;
  - expansion is iterative (see *Expansion* below): instances, fields and tuples are walked with an explicit stack, not by recursion.
- **Pipeline:** the concrete collections (names, aliases, fields, enum payloads, conformances) run first, so constraint checks see the conformances and fields of concrete types. Then generic declarations are validated, then the temporary boundary returns the same `semantic.generic_declaration_unsupported` diagnostic. Generic enums have no payloads collected until CORE-3d, and generic declarations are skipped by the concrete conformance check.
- **Known consequence:** a concrete declaration whose conformance depends on a generic instance (for example `struct P: Copyable { b: Box<Int> }`) can receive a `semantic.type_does_not_conform` diagnostic, because generic instances are conservatively not Copyable (D3). Such a program is already rejected at the boundary. The diagnostic disappears with per-instance Copyable in CORE-3c-4.

### Expansion (iterative, CORE-3c-2 correction)

The first implementation expanded instances recursively. Long chains of declarations overflowed the native stack: 300 declarations in a debug build, and between 600 and 800 in release. Expansion now uses an explicit stack (`analyzer/generic_expansion.rs`):

- Work items are checks of a type, constraints after arguments, instantiation, field substitution, and instance completion. They are popped in the order of the recursive walk, so diagnostics keep their order.
- Every item that can start an instance or substitute a field is charged to the substitution budget when it is pushed. The stack therefore cannot grow past the work already accounted for. Its measured peak equals the number of declarations in the chain (801 items for 800 declarations), with about 107 000 nodes charged.
- The nesting and the nodes of an application's arguments are charged before they are cloned, keyed or walked. Before this change, the canonical key was built first, so its recursion depended on the argument depth.
- A failure is counted, not propagated. An instance is complete when no failure and no error occurred in its window. This is the conjunction the recursive walk computed.
- Exhausted budgets stop the walk for the rest of the declaration context, and each limit is reported once per context.

Remaining recursion, all bounded: type operations (key, charge, clone, drop, substitution, nesting) follow one type, which is at most 64 argument levels below an application plus the source nesting. The source nesting is bounded by the parser, which is outside CORE-3c (recorded in `docs/research/core-3/CORE_3C_MEASUREMENTS.md`).

### Budgets (provisional, not public guarantees)

| Limit | Value | What it protects |
|---|---|---|
| Argument nesting depth | 64 levels below an application | Recursion of type operations over arguments. The expansion stack no longer depends on it. The observed boundary is 65 applications allowed, 66 rejected, because the count starts below the outermost application. |
| Unique instances per declaration context | 1024 | Registry size and pending contexts. Its replacement by a cost that measures key bytes is open (not implemented). |
| Substitution work | 250 000 nodes | Every node created by substitution, every pending item, and the stack memory they occupy. Reached by `shared_16` and `dbl_5` in the measurements. |

These values are not gates and are not public. They change only with measured evidence (see the measurement record).

Limitations of this PR:

- Generic `struct` declarations stay rejected; no program reaches instances, layout, IR or backend.
- Conformances of generic declarations are checked for existence only.
- Generic applications are checked in concrete struct fields and enum payloads (resolved before the boundary). Function signatures and bodies are resolved after the boundary, so their applications are checked only from CORE-3c-3, which moves the boundary for construction.
- Copyability of generic instances is conservatively `false` (D3).
- `ashe-query` output does not change (D7, CORE-3c-5).

## 4. Stages not authorized here

| Stage | Content | Status |
|---|---|---|
| CORE-3c-3 | Construction, inference, field access (D6) | Not authorized |
| CORE-3c-4 | Layout per instance, instance cycles, drop, remove the boundary for `struct` (D3, D4, D5) | Not authorized |
| CORE-3c-5 | `ashe-query` source names and disambiguation (D7), documentation | Not authorized |

## 5. Measurement protocol (§10.1 of the investigation)

Approved as the protocol. The budgets are initial references, not gates, until a reproducible baseline exists.

Measure, with controls of equivalent non-generic programs and the same toolchain (Clang 22.1.8 on macOS and Ubuntu 24.04):

- time per phase, peak RSS, unique instances;
- IR, object and binary size;
- execution time;
- scaling with nested types;
- regressions in non-generic programs.

Repetitions are interleaved by round, with exact output checks and recorded hardware, OS, toolchain, flags and SHA. The measurements are not run in this PR, which only fixes the limits above and tests their behavior.

## 6. Coordination

- AI-Native: no change to `ashe-query` or to the AI-2 contract in this PR.
- MAIN, IO and the #102 security line: no shared contract is changed in this PR. Branches and PRs of other sessions are not modified.
- Open PRs touching the parser or the codegen (#175, #176) are independent of this change.
