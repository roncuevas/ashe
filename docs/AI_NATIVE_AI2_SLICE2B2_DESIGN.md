# AI-2 slice 2b-2: members and protocol requirements (design proposal)

**Status:** G1–G5 approved on 2026-12-27 with the conditions recorded below (sections 10 and 11). Implementation of 2b-2 is authorized in its own pull request, after the post-merge CI of this design; that pull request is not to be merged without authorization. 2c, partial analysis and AI-3 are not authorized. It refines [`AI_NATIVE_AI2_SLICE2B_DESIGN.md`](AI_NATIVE_AI2_SLICE2B_DESIGN.md) under the approved F1–F6.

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

The public id derives only from the owner's canonical id and the member name; the declaration span of section 2 is internal and appears in no id or output. The owner id is the one `symbols` prints, so a member id can be formed from it. The compiler rejects duplicate fields, cases and requirements, so the text is unambiguous; a discriminator stays reserved for overloads and absent. A member id is as stable as its owner's id and its name; unlike local ids it survives unrelated edits.

`--symbol` dispatch: an id with `/` is a binding; with a `.` after the `#kind:` part it is a member; otherwise a top-level declaration.

## 5. References and `relatedTo`

`references` holds direct uses only. `relatedTo` holds declarations linked by conformance, never uses:

```json
"relatedTo": [
  { "relation": "satisfies", "id": "P.M#protocol:A.name", "kind": "requirement", "name": "name",
    "file": "Sources/M.ashe", "range": {}, "location": {}, "origin": "source" }
]
```

A field lists `satisfies` entries; a requirement lists `satisfiedBy` entries. Only direct conformance links, never a transitive closure: asking for `A.name` lists the fields that satisfy it, not the other requirements those fields satisfy. Entries are sorted by id, and their files appear in `files`.

Neither list, alone or together, is a safe rename set.

**A use with two targets.** A property reached through `T: A & C` belongs to both requirements. A query by id is unaffected: each requirement lists the use. A query by position with more than one semantic target fails with `query.ambiguous_position`, exit status non-zero. The diagnostic names every candidate in its message and in an added `candidates` array of ids, sorted bytewise ascending; each id can then be queried on its own. Nothing picks one of them.

```json
{ "code": "query.ambiguous_position", "candidates": ["P.M#protocol:A.name", "P.M#protocol:C.name"] }
```

**Provenance.** Relations established in dependencies and `Std` are included, each entry marked by `origin`, under the virtual paths the queries already print. They come only from modules the query has already loaded: no additional file is read. `references` keeps its present scope, uses in the root package's own source.

## 6. Generics

Generic bodies are analyzed once. A property through a bound is always a requirement, never a field of an instantiating type; specializations add no records. A test with two instantiations of one generic function fixes this.

## 7. Name ranges

As in 2b-1, the lexer only locates the name of a decided target: the last matching token of a member access, the label of a literal field, the token after `.` in a case pattern or constructor, the name before `:` of a field, and the declared name of a case or requirement. The future AST/CST debt recorded in the 2b design applies.

## 8. Schema compatibility

Schema version 1. `relatedTo` is added and is present only for `field` and `requirement` targets. No existing field changes; top-level, parameter and local answers are byte-identical to 2b-1. Tests compare them against documents produced by `main`'s expectations, and `CLI.md` keeps the rule that unknown fields are ignored.

## 9. Correctness tests

1. Hand-annotated fixtures for concrete fields, cases and requirements: every row of section 2 and every accepted row of section 3, across two modules, a dependency, `Std` and a generated module.
2. Protocol requirements: multiple conformances (one field, two requirements; one requirement, several structs), generic constraints, a private protocol, and relations from a dependency and `Std` with their `origin`.
3. No false relations: a matching field without declared conformance, equal names in unrelated owners, and requirements of the same name in unrelated protocols.
4. Ambiguity: the position query returns `query.ambiguous_position` with the sorted candidates, and each candidate answers by id.
5. Visibility: the accepted and rejected rows of section 3 agree with `check`.
6. A text sweep over the repository programs: every token after `.`, every literal label and every case pattern is recorded or belongs to the excluded list of section 1.
7. Rename of a field with no relation, using exactly its uses, still checks. Rename of a related field alone fails conformance.
8. Recording changes nothing: identical `Analysis` and errors, and identical lowered IR and LLVM text for the repository programs with and without it.
9. Determinism, no writes, no `__ashe` or declaration offsets in ids, fail closed. Schema: every 2b-1 answer is unchanged.
10. Ubuntu on the pull request, Fedora manually, three fuzzers, independent review of the final HEAD.

## 10. Performance budgets (G4, approved)

### Limits

Delta is the median of paired differences, candidate minus baseline.

| Measure (recording off unless stated) | Release limit | Debug limit |
|---|---|---|
| `check`, `symbols` latency, small and medium | +0.25 ms | reported, not gated |
| `check`, `symbols` latency, large | +0.50 ms | reported, not gated |
| `build` latency, small and medium | +3 ms | reported, not gated |
| `build` latency, large | +5 ms | reported, not gated |
| Peak RSS, `check`, `build`, `symbols`, every size | +0.50 MiB | +1.0 MiB |
| Field query against its struct, 1000-use fixture: latency | +2.0 ms | +15 ms |
| Field query against its struct, 1000-use fixture: peak RSS | +2.0 MiB | +2.0 MiB |
| Requirement query against its protocol, 100 conforming structs: latency | +2.0 ms | +15 ms |
| Requirement query against its protocol, 100 conforming structs: peak RSS | +2.0 MiB | +2.0 MiB |

"Against" compares `references` of the member (recording on) with `references` of its owner (recording off) on the same package and binary. The difference includes recording, identity, relations and rendering together.

### Why these numbers

From the raw data of 2a and 2b-1 (`benchmarks/ai-native/results/ai2-slice2*`):

| Quantity | Observed | Limit |
|---|---|---|
| Release `check`/`symbols`, small and medium (p50 4–6 ms), absolute delta | at most 0.15 ms | 0.25 ms, about 5 % |
| Release `check`/`symbols`, large (p50 16–20 ms), absolute delta | at most 0.11 ms; one loaded run had an interval of ±1 ms | 0.50 ms, about 3 % |
| Release `build` (p50 170–280 ms), absolute delta | at most 1.1 ms; intervals up to ±4.6 ms | 3 and 5 ms, about 2 % |
| Release peak RSS delta | at most +0.42 MiB (accepted in 2b-1) | 0.50 MiB |
| Debug peak RSS delta | at most +0.69 MiB | 1.0 MiB |
| Local query against its function, 1000 bindings | +1.0 ms and +0.9 MiB; Debug +7 ms | 2.0 ms, 2.0 MiB, 15 ms |

Debug latency is not gated because two copies of one binary differed by 0.5 to 0.7 ms (`check`, about 5 ms), more than any effect a limit would try to catch. The limits are per phase: they do not bound drift accumulated over phases, so results are also reported against `d012895`, before this line of work touched the analyzer.

### Conditions of measurement

- Host: MacBookPro18,3, 8 cores, 16 GiB, macOS 27.3.1; Rust/Cargo 1.100.1; Clang 22.1.8. Linux runs prove correctness, not these limits.
- Baseline: the `main` commit the branch starts from. Both binaries from clean worktrees with `cargo +1.100.1 build --locked [--release] -p ashe-cli` and `CARGO_INCREMENTAL=0`.
- 5 warm-up and 60 measured rounds, variants interleaved and order alternated; every sample must print the exact expected output with empty stderr. Expected documents do not come from the binary under test.
- 95 % bootstrap interval of each median delta, all samples kept.
- A/A control, a copy of the baseline against itself, for `check` in Release and Debug, in the same session.
- Load average recorded before and after. A run is **inconclusive**, and repeated, if the one-minute load at its start exceeds 8, or if a Release A/A delta exceeds half the limit it would judge.

### Verdict

A limit is met when the measured delta is at most the limit in a conclusive run. A delta above it is measured once more; above it twice is a miss and needs a decision. If two valid runs disagree, a third is made, all three are reported with the discrepancy, and the verdict follows two of the three. No safety check is weakened to meet a limit.

### Reporting and further measurements

- Report p50 and p95 of each variant and the confidence interval of the paired differences. Keep every sample and every valid run.
- A run is discarded only for the invalidity criteria stated above, or for a wrong or failed output, never for its result. If the environment does not allow a valid run, the result is reported as inconclusive.
- Report accumulated drift against `d012895` and against `8117365`, the reference before slice 2a.
- Exploratory scalability with 100, 1 000 and 10 000 uses of a member, looking in particular for quadratic behaviour.
- The requirement-query budget is approved as an experimental acceptance criterion, not as a lasting performance guarantee.

## 11. Decisions

| # | Decision | State |
|---|---|---|
| G1 | `relatedTo` holds direct conformance links only, apart from `references`; no transitive closure; none inferred from names | approved |
| G2 | A position with several semantic targets fails with `query.ambiguous_position`, all candidate ids in deterministic order, each queryable by id | approved |
| G3 | Relations with dependencies and `Std` included and marked; current query scope; no wider filesystem access | approved |
| G4 | The budgets and measurement conditions of section 10 | approved |
| G5 | Owners identified internally by declaration span; public ids from canonical owner and member names | approved |

One analyzer authority, recording off by default, no second resolver and a compatible version 1 schema are conditions of all of them.
