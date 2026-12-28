# AI-2 slice 2b-2: members and protocol requirements (design and closure)

**Status:** G1–G5 approved on 2026-12-27 with the conditions recorded below (sections 10 and 11). Implementation of 2b-2 is **authorized**, **completed** (section 12) and **integrated**: **2b-2 is closed** (PR #126, merge commit `e118411`; section 13). Partial analysis is not authorized; 2c closed later (PR #136) and [AI-3](AI_NATIVE_AI3_DESIGN.md) was decided later. It refines [`AI_NATIVE_AI2_SLICE2B_DESIGN.md`](AI_NATIVE_AI2_SLICE2B_DESIGN.md) under the approved F1–F6.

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

## 12. Implementation

### Cost of placing and printing uses

The exploratory scale runs found the field query growing quadratically. Two costs were fixed in this pull request, each in commits of its own; neither changes an output byte, and both only run inside `references`. `check` and `build` never reach them.

With `n` names to report and a file of `L` bytes:

| Step | Before: time, space | After: time, space |
|---|---|---|
| Line and column of the names | O(n·L), no table: every name rescanned the file from its start. Present since 2a | O(L) once per file that names something, then O(log(L/128) + 128) per name. A 24-byte checkpoint per 128 bytes or more, at most about 0.19·L |
| Printing `references` | O(n), with every use held as three JSON maps beside the text | O(n), holding only the text; one use is formatted at a time |

Positions are checked against the direct computation at every character boundary of sources that are empty, LF only, CRLF, a lone CR, multi-byte, with and without a final newline, and with lines and characters across checkpoints; the CLI tests compare the lines and columns of every member result with the text, and a CRLF package with an empty module. The printed array is checked byte for byte against printing the whole document with `serde_json`.

`symbols` still computes each declaration's position by the direct scan. That is older than this slice, was not touched, and is follow-up work (issue #124).

### Limits of what is validated

- `Std` declares no struct, enum or protocol, so there are no `Std` members or relations to test. G3 is validated through dependencies; `Std` was not changed for this.
- Every number is from the one macOS host of section 10.

### Measurements

Code at `54115fd` against `main` `ae24c80`, macOS ARM64, toolchain and method of section 10. Raw data: `benchmarks/ai-native/results/ai2-slice2b2-54115fd-*`. Every run started with a one-minute load of at most 8 and the three Release A/A controls stayed under half of each limit, so all are conclusive. The load rose during some runs; their spread shows it (`references-cost-debug`, `drift-pre2a-build-*`).

| G4 limit (worst size) | Release measured / limit | Debug measured / limit |
|---|---|---|
| `check` latency | +0.06 ms / 0.25 (large −0.02 / 0.50) | reported: at most +0.29 ms |
| `symbols` latency | +0.07 ms / 0.25 | reported: at most +0.08 ms |
| `build` latency | +0.47 ms / 3 (large +0.15 / 5) | reported: at most +1.80 ms |
| Peak RSS, `check`, `build`, `symbols` | +0.16 MiB / 0.50 | +0.61 MiB / 1.0 |
| Field query against its struct | +0.82 ms / 2.0; +0.47 MiB / 2.0 | +5.75 ms / 15; +0.47 MiB / 2.0 |
| Requirement query against its protocol | +0.18 ms / 2.0; +0.44 MiB / 2.0 | +1.91 ms / 15; +0.48 MiB / 2.0 |

**First candidate (`3d9c5eb`) missed the field budget**, twice in each profile: +2.17 and +2.21 ms and +4.46 MiB in Release, +17.4 and +17.6 ms and +4.5 MiB in Debug. The cause was printing through JSON values, fixed as above; the limits were not changed. Its runs are kept with the `3d9c5eb` prefix.

**The feature and the fixes, separately** (`references` on the same query; "fixes alone" is `main` plus the three `perf` commits, without the feature):

| Query, Release (Debug) | Fixes alone − `main` and candidate − `main` | Candidate − fixes alone |
|---|---|---|
| 1 000 calls of a function (`dense`) | candidate − `main`: −16.5 ms (−86.6) | −0.04 ms (+6.2, noisy run) |
| 100 to 20 000 calls | fixes alone − `main`: −0.1 to −1411 ms (−1.1 to −6769) | n/a |
| locals in a large file | candidate − `main`: +0.19 ms (+0.89) | −0.03 ms (+0.04) |
| `medium`, `large` | candidate − `main`: at most +0.06 ms (+0.05) | at most +0.01 ms (−0.10) |

The candidate − `main` cost on locals is the pass that builds the checkpoints, paid even when few names are placed in a long file.

**Scale** (field query, candidate; in brackets, the same feature without the fixes):

| Uses | Release p50 | Debug p50 |
|---|---|---|
| 100 | 4.5 ms (4.6) | 6.8 ms (7.6) |
| 1 000 | 7.1 ms (11.0) | 21 ms (48) |
| 10 000 | 32 ms (360) | 177 ms (1 876) |
| 20 000 | 61 ms (1 338) | 355 ms (6 948) |

Doubling the uses from 10 000 to 20 000 now about doubles the time.

**Accumulated drift** (not gated). `check` Release: +0.16 to +0.27 ms against `d012895` and +0.22 to +0.25 ms against `8117365`. An earlier session, with the same `check` code, gave −0.28 to +0.10 ms, so this drift is not reproducible across sessions and is not attributed. `build` is within noise. `symbols` peak RSS reaches +0.66 MiB against `d012895` (Debug, large).

**The limits of 2b-1, rechecked** (local query against its function, 1 000 bindings): +1.01 ms and +0.89 MiB in Release and +6.8 ms in Debug, against +1.0 ms, +0.9 MiB and +7 ms. Both sides of that difference build the checkpoints, so it does not include their cost, and the feature adds nothing to it (candidate − fixes alone: −0.03 ms). What this pull request adds to a local query in absolute terms is the candidate − `main` row above.

### After merging `main`

`main` then advanced with native backend changes (CORE-2B-0). After the merge (`b897792`) the gated measurements were repeated against that `main` (`37ba813`), up to three times. Raw data: `ai2-slice2b2-b897792-*`. All runs started with a load of at most 8.

The Release A/A control (a copy of `main`'s binary against it) exceeded half of the +0.25 ms limit in all three sessions: up to −0.31, −0.28 and −0.18 ms. By section 10, **`check` and `symbols` latency at small and medium sizes is inconclusive on the merged code**. It is not declared met. For reference, not as a verdict:

| Candidate − `main`, Release, small / medium | run 1 | run 2 | run 3 |
|---|---|---|---|
| `check` | +0.08 / +0.13 ms | −0.26 / −0.27 ms | +0.00 / −0.00 ms |
| `symbols` | −0.05 / +0.03 ms | −0.04 / +0.04 ms | +0.02 / −0.04 ms |

The other limits tolerate that control error and are met on the merged code (worst of the runs): `build` +0.65 ms; `check`, `build` and `symbols` peak RSS +0.32 MiB in Release and +0.29 MiB in Debug; field query +0.95 ms and +0.50 MiB in Release, +5.96 ms and +0.52 MiB in Debug; requirement query +0.31 ms and +0.50 MiB, +1.85 ms and +0.53 MiB. Large `check` and `symbols` are within +0.50 ms with a conclusive control in run 3 (+0.02 and +0.01 ms).

The local query against its function read +1.02 and +1.06 ms in Release and +7.0 ms in Debug in these sessions, at or just above the 2b-1 figures of +1.0 and +7 ms.

### Definitive code (`96e98c0`)

Codex's review found that a requirement use was recorded over the whole access, so a receiver spelled like the requirement (`name.name`) was reported as the use. `96e98c0` records the name after the receiver, with a regression test. The gated measurements were repeated against `main` `d39aefe`; raw data: `ai2-slice2b2-*-run{1,2}-*` without a commit prefix.

The first Release session was again inconclusive for `check` and `symbols` at small and medium sizes (A/A −0.21 ms). Its repetition is valid: the A/A controls before and after stay within ±0.04 ms, at a load of 2.5. **Every G4 limit is met.**

| G4 limit (worst size) | Release measured / limit | Debug measured / limit |
|---|---|---|
| `check` latency, run 2 (run 1) | −0.20 ms (+0.03) / 0.25 | reported: at most −0.01 ms |
| `symbols` latency, run 2 (run 1) | −0.01 ms (+0.05) / 0.25 | reported: at most +0.02 ms |
| `build` latency | +0.45 ms / 3 and 5 | reported: at most +0.17 ms |
| Peak RSS, `check`, `build`, `symbols` | +0.28 MiB / 0.50 | +0.54 MiB / 1.0 |
| Field query against its struct | +0.77 ms / 2.0; +0.45 MiB / 2.0 | +5.64 ms / 15; +0.50 MiB / 2.0 |
| Requirement query against its protocol | +0.21 ms / 2.0; +0.47 MiB / 2.0 | +1.88 ms / 15; +0.53 MiB / 2.0 |

The local query against its function reads +0.96 ms and +0.88 MiB in Release and +6.8 ms in Debug, within the 2b-1 figures.

The A/A control failed in several sessions with the second control negative (the copy of `main`'s binary faster than the binary itself) and held in others. The cause was not established.

## 13. Closure

PR #126 was authorized for merge at `d1afd73` on 2026-12-28, accepting the documented limits and the G4 results. `main` had advanced with the integer remainder operator (#125), so it was merged into the branch (`9aed9ed`); the PR's own diff stayed identical line for line. All gates passed again on `9aed9ed` (Ubuntu, Fedora 44, three fuzz targets, GitGuardian, Codex with no findings, no open thread), and 976 tests passed with 5 ignored. G4 was not measured again after that merge: the figures of section 12 are against `d39aefe`.

#126 was merged as `e118411`, with a tree identical to `9aed9ed`. The first run of the push CI failed on Ubuntu in `nested_group_await_completion_is_thread_sanitizer_clean`: ThreadSanitizer reported a data race in the async runtime, which 2b-2 does not change. A second attempt passed. The race is recorded in #129; it is not explained by this slice and is not fixed by it.

Follow-ups:

- #124: cost quadratic in the number of declarations per file, pre-existing. Fixed by #131 (`8e645af`).
- #129: the async runtime race above. Open: a later green run does not resolve it.
- G3 is validated through dependencies only, because `Std` declares no struct, enum or protocol.
- #133: the cause of the unstable A/A control is not established (section 12).
