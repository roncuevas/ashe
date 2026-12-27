# AI-2 slice 2b-2: members and protocol requirements (design proposal)

**Status:** proposal, 2026-12-27. Nothing here is implemented or authorized. Section 11 lists the decisions needed. It refines [`AI_NATIVE_AI2_SLICE2B_DESIGN.md`](AI_NATIVE_AI2_SLICE2B_DESIGN.md) under the approved F1–F6.

## 1. Scope

Targets: struct fields, enum cases and protocol property requirements, declared in any loaded module. Uses: in the root package's own source, as for top-level declarations. `relatedTo`: the links that conformance checking establishes between fields and requirements.

Excluded: built-in members (`count`, `append`, `checkedAt`, the wrapping, saturating and checked operations), tuple indices, cases of synthetic enums (`Result`, `ArithmeticError`, `ConversionError`; they have no declaration), generic type parameters, argument labels, methods and closures (Ashe has none).

## 2. Where the analyzer decides

Read at `d10605c`, in `crates/ashe-semantics/src/analyzer`.

| Decision | Point | What is recorded |
|---|---|---|
| Field read, including each step of `a.b.c` | `expressions.rs`, `MemberAccess` arm, `Type::Struct` | use of struct field |
| Field assignment `p.x = v` | `statement_bindings.rs`, `check_assignment` types the target through the arm above | nothing extra |
| Label in a struct literal | `expressions.rs`, `StructLiteral` | use of struct field |
| Property through a generic bound | `protocols.rs`, `protocol_property_type` | use of **each** candidate requirement |
| Enum case as a value | `expressions.rs`, `MemberAccess` arm, enum branch | use of case |
| Enum constructor | `calls.rs`, `enum_case_constructor_type` | use of case |
| `switch` pattern | `statements.rs`, `Statement::Switch` | use of case |
| Conformance | `declarations.rs`, `collect_type_conformances`, at the accepting `protocol_conformances.insert` | one relation per requirement |

`protocol_property_type` currently keeps only the candidate types and drops which protocol offered each; it must keep the protocol while recording. `move_analysis`, constant evaluation and the return-inference probe are not sources of records (the probe's recorder is discarded with it).

**Owner identity without a new table.** The analyzer records an owner as the **declaration span** of the struct, enum or protocol it used, plus the member name. The query maps that span to a module and record exactly as 2b-1 maps a binding to its function. This replaces the resolver table proposed in section 2 of the 2b design: the resolver does not change, and no `__ashe.` string is parsed. A typealias needs nothing: the analyzer already computed the underlying type.

## 3. Current semantics that the records must follow

Measured with `ashe check` on `d10605c`:

| Case | Behaviour |
|---|---|
| `struct S: A, C` where both require `name`, one field | accepted: the field satisfies both |
| `T: A & C` with equal property types | accepted: the use belongs to both |
| `T: A & D` with different types | rejected |
| Unbounded `T`, field of some struct | rejected; a field is never reached through a type parameter |
| Assignment to a property through a bound | rejected |
| Public struct, field used from another module | accepted: fields and cases have no visibility of their own |
| Public function returning a private struct | rejected |
| Public struct conforming to a private protocol | accepted: a relation can cross visibility |
| Local named like a visible enum, then `Name.member` | accepted. The analyzer gives the enum precedence; the package resolver may already have decided otherwise (#111). Records follow the compiler; no test pins it |
| Enum conforming to a protocol | only a protocol with no requirements: no relations |

A struct with a matching field that does not declare the conformance has **no** relation. Names never create one.

## 4. Identity

| Target | Id | `kind` |
|---|---|---|
| Field | `{struct id}.{field}` | `field` |
| Case | `{enum id}.{case}` | `enum_case` |
| Requirement | `{protocol id}.{property}` | `requirement` |

The owner id is the one `symbols` prints, so a member id can be formed from it. The compiler rejects duplicate fields, cases and requirements, so the text is unambiguous; a discriminator stays reserved for overloads and absent. A member id is as stable as its owner's id and its name; unlike local ids it survives unrelated edits.

`--symbol` dispatch: an id with `/` is a binding; with a `.` after the `#kind:` part it is a member; otherwise a top-level declaration.

## 5. References and `relatedTo`

`references` holds direct uses only. `relatedTo` holds declarations linked by conformance, never uses:

```json
"relatedTo": [
  { "relation": "satisfies", "id": "P.M#protocol:A.name", "kind": "requirement", "name": "name",
    "file": "Sources/M.ashe", "range": {}, "location": {}, "origin": "source" }
]
```

A field lists `satisfies` entries; a requirement lists `satisfiedBy` entries. Only direct links: asking for `A.name` lists the fields that satisfy it, not the other requirements those fields satisfy. Entries are sorted by id, and their files appear in `files`.

Neither list, alone or together, is a safe rename set.

**A use with two targets.** A property reached through `T: A & C` belongs to both requirements. A query by id is unaffected: each requirement lists the use. A query by position on that use has two answers; see G2.

## 6. Generics

Generic bodies are analyzed once. A property through a bound is always a requirement, never a field of an instantiating type; specializations add no records. A test with two instantiations of one generic function fixes this.

## 7. Name ranges

As in 2b-1, the lexer only locates the name of a decided target: the last matching token of a member access, the label of a literal field, the token after `.` in a case pattern or constructor, the name before `:` of a field, and the declared name of a case or requirement. The future AST/CST debt recorded in the 2b design applies.

## 8. Schema compatibility

Schema version 1. `relatedTo` is added and is present only for `field` and `requirement` targets. No existing field changes; top-level, parameter and local answers are byte-identical to 2b-1. Tests compare them against documents produced by `main`'s expectations, and `CLI.md` keeps the rule that unknown fields are ignored.

## 9. Correctness tests

1. Hand-annotated fixtures for every row of section 2 and every row of section 3 that is accepted, across two modules, a dependency, `Std` and a generated module.
2. Fields, cases and requirements with identical names in unrelated owners: each query returns only its own uses.
3. Relations: one field, two requirements; one requirement, two structs; a matching field without declared conformance; a private protocol.
4. A text sweep over the repository programs: every token after `.`, every literal label and every case pattern is recorded or belongs to the excluded list of section 1.
5. Rename of a field with no relation, using exactly its uses, still checks. Rename of a related field alone fails conformance: that proves the relation is real.
6. Identical `Analysis` and errors with and without recording; determinism; no `__ashe` in output; fail closed.
7. Ubuntu on the pull request, Fedora manually, three fuzzers, independent review of the final HEAD.

## 10. Performance budgets (proposed; not gates until approved)

Against `main`, 60 interleaved rounds, exact output, with an A/A control.

| Measure | Budget |
|---|---|
| `check`, `build`, `symbols`, recording off, Release | paired median delta at most the larger of 0.2 ms and 1 % |
| Peak RSS, recording off, Release | at most +0.5 MiB over `main` |
| Debug latency | reported; below the A/A spread it is unresolvable, not a pass or a failure |
| `references` of a member against its owner, fixture with 1000 uses, Release | at most +2 ms and +2 MiB |

A miss is reported with its measurements and needs a decision; safety checks are never weakened to meet one.

## 11. Decisions needed

| # | Question | Recommendation |
|---|---|---|
| G1 | `relatedTo` direct or transitive | Direct only |
| G2 | Position query on a use with two requirements | Fail with `query.ambiguous_position` naming both ids; do not pick one or change the shape of `target` |
| G3 | Relations from non-root modules | Include them, marked by `origin`; uses stay root-only |
| G4 | The budgets of section 10 | Approve as gates for 2b-2 |
| G5 | Owner by declaration span instead of a resolver table | Yes |
