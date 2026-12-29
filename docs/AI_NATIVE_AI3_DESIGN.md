# AI-3: Ashe Context (design)

**Status:** approved by the user on 2026-12-28 with decisions I1-I6 (section 9). **AI-3 is closed:** 3a (snapshot) through PR #150 (`b69abf5`, section 10) and 3b (`ashe context`) through PR #155 (`a0c2494`, sections 11 and 12). Usage, examples and limits are in [CLI.md](CLI.md#declaration-context). It follows the [AI-2 review](AI_NATIVE_AI2_REVIEW.md) and section 12 of the [slice 2 design](AI_NATIVE_AI2_SLICE2_DESIGN.md). MCP, LSP and agent campaigns are not part of it.

## 1. Purpose

Given one declaration or position, return the source a reader needs to understand it, within a size budget, with what was left out. The reader may be a person, a script or a model. It is a deterministic function of the sources: no model, ranking service or network.

## 2. Principles

- Ashe works fully without AI. Context is an optional command.
- The compiler crates do not depend on it, on MCP, on LSP or on any provider.
- One direction: `ashe-cli` → `ashe-context` → `ashe-query` → frontend, with no cycle and no edge back. `scripts/check_architecture.py` enforces it.
- `ashe-context` is an independent, optional component: no compiler crate depends on it, and it has no AI, MCP or LSP dependency.
- `ashe-query` is the only source of semantic facts. `ashe-context` selects and measures; it parses, resolves and types nothing.

## 3. Command

```text
ashe context --format json <package-root> (--symbol <id> | --file <path> --offset <byte>) --budget <bytes>
```

Read-only and fail closed, as the queries: a program that does not compile gets diagnostics and no context.

Only a top-level declaration can be the target. A position selects the declaration that holds it, and is an error outside all of them. `--symbol` takes a top-level id; a member, parameter or local id is refused. The target is carried as an id, so those kinds can be added later without changing the shape of the response.

## 4. Selection

Whole declarations only, in this order; inside a tier by `(package, module, file, start)`:

| Tier | What | Form |
|---|---|---|
| 0 | The target | Source |
| 1 | Types and protocols the target names, including those its generic constraints require | Source |
| 2 | Functions the target calls or names | Signature |
| 3 | Root-package declarations that use the target | Functions: signature; others, which have no signature: source. With the places of use |

Only direct edges: nothing is followed transitively. Edges come from the resolver's records, never from text, so they share its limits: a type written on a local binding is not recorded, and packages reject imported types there (#116). This stays an open accuracy debt of the context. A declaration appears once, at its lowest tier, and carries its places of use whatever the tier; the target never repeats. Generated functions are signatures only, as their bodies are placeholders. Dependency and `Std` declarations appear in tiers 1 and 2.

A **source** text is exactly the declaration's range in the analyzed file, so comments inside it stay and comments before it are not included (I5). The range starts at the declaring keyword (`fn`, `async`, `struct`, …): `public`, `package` and `@export` come before it, so each item carries `visibility` and the export annotation is not reported. A fragment therefore does not necessarily contain the declaration's original modifiers, and it is **not guaranteed to compile on its own**: it is reading material, not a program. Reliable association of documentation with declarations is AI-4; adding it later is not excluded. A **signature** text is the one `ashe symbols` renders from the syntax tree, not a slice of the file.

## 5. Budget

Three sizes are different things:

| Size | Meaning | In AI-3 |
|---|---|---|
| Code budget | UTF-8 bytes of the `text` of the included items | What `--budget` limits |
| Serialized size | Bytes of the whole response: ids, ranges, omitted list, digests, JSON escaping | Not limited; see "Before MCP" |
| Tokens | Depend on a model's tokenizer | Not computed; no tokenizer or provider dependency |

The order of section 4 is total, and the answer is a prefix of it: items are taken until the first that does not fit, and it and all after it are listed as omitted, so a larger budget only adds items. Code is never cut in the middle. A target that does not fit is the diagnostic `context.budget_too_small`, which states the minimum budget needed.

## 6. Response

```text
{ "schemaVersion": 1, "command": "context", "success": true,
  "budget": {"unit": "utf8CodeBytes", "limit", "used"},
  "target": id,
  "truncated": bool,
  "items": [ {"id", "tier", "form": "source"|"signature", "text",
              "file", "range", "origin", "visibility", "uses": [range…]} ],
  "omitted": [ {"id", "tier", "bytes"} ],
  "files": [ {"file", "sha256"} ] }
```

`truncated` is true exactly when `omitted` is not empty. If `omitted` proves large, a count per tier replaces it in a later schema version. It reports only direct candidates left out by the budget; what lies beyond direct edges is not listed.

## 7. Snapshot (delivery 3a)

`ashe-query` gains a **snapshot** (debt A3): one load and one semantic analysis, reused for every question of one operation.

- Same semantic authority: the loader, resolver and analyzer the queries use now. No second analyzer and no change to public semantics.
- Sources, digests, symbols, references and types all come from that one load. Fragments are cut from the text that was analyzed; no file is read again.
- It records only what its caller asks for, so a symbol listing does not pay for references or types.
- It lives for one operation: no persistent cache and no incremental invalidation.
- No external process, network or write.
- `check`, `build` and `run` do not use it and must not pay for it.
- It is **not a sandbox**: it reads what the queries read today (#102) and fails as they do (#139).

The existing commands move onto it with byte-for-byte identical output.

As delivered in 3a (`ashe_query::Snapshot`):

- `Snapshot::load(root, generated, Facts)`; `Facts` says whether to record types, references and bindings (parameters, locals, members).
- It answers `symbols`, `references`, `types`, `text(file, range)` and `digest(file)`. Asking for something not recorded is `QueryError::NotRecorded`, never an incomplete answer.
- `package_references` and `package_types` are one load and one question. `package_symbols` shares the load and the semantic gate but builds no snapshot, as a listing retains nothing; going through one raised its peak memory.
- The uses *inside* a declaration, which only `ashe-context` needs, are left to 3b with their consumer.
- Each `references` call rebuilds its index, so its cost grows with the package: see section 10.

`ashe-context` holds the tiers and the budget. JSON stays in `ashe-cli` until a second adapter exists (debt A2, AI-8).

## 8. Delivery and evidence

Two pull requests; the second is not opened before the first is integrated:

1. **3a:** the snapshot, behaviour preserved. Evidence: identical outputs of `symbols`, `references` and `types`; tests that one snapshot answers several questions consistently and does not see later edits of the files; memory and latency against `main` for `check`, `build`, `run` and the queries, with growing inputs. Peak RSS at most +0.5 MiB over `main`; the latency gate stays suspended while #133 is open, and samples are reported.
2. **3b:** `ashe-context` and the command.

Acceptance for 3b:

- Expected documents written by hand from fixtures, one per tier and per omission.
- `used` equals the UTF-8 length of the returned texts and never exceeds `limit`; every source text is exactly its range of the hashed file, and every signature equals the one `symbols` prints.
- Identical bytes across runs, and the items under a budget are a prefix of those under any larger one.
- No item from outside the files the queries read; no writes, processes or network.
- Cost against `references` of the same target on the same package: at most +2 ms and +2 MiB (Release).

**What this does not show:** that the context is sufficient, or that it saves tokens or improves an agent's work. No such claim is made without the experiment of the AI-0 report, section 7, which is not authorized.

## Before MCP (not part of AI-3)

#102 (allowed roots, set by the client) and #139 (crash on deep nesting) block exposing any query to an agent that is not trusted. MCP also needs A1, A2, a rule that response strings are untrusted data, and these limits. Values are not chosen here: the MCP design sets them from measurements.

| Limit | Today | Required before MCP |
|---|---|---|
| Input: files, bytes per file and in total, dependency graph size | None | Refused with a diagnostic before analysis |
| Output: serialized response bytes | None; 1.3 MB of source gave 40 MB from `types` | A ceiling with explicit truncation or refusal |
| Depth: nesting of source constructs | None; 10,000 parentheses abort the process (#139) | A diagnostic, not a crash |
| Memory per request | None | A ceiling enforced by the process boundary |
| Time per request | None | A deadline after which the request's process is stopped |

## 9. Decisions

Approved by the user on 2026-12-28.

| # | Decision | Rejected for now, and why |
|---|---|---|
| I1 | Deterministic budget in UTF-8 bytes of included code, kept apart from serialized size and tokens | Tokens: would add a model's tokenizer to the toolchain |
| I2 | Direct edges only: target, types and requirements, used signatures, incoming references; deduplicated, in a fixed order | Transitive expansion: grows without a clear bound and needs a ranking |
| I3 | Only top-level declarations are targets; members, parameters and locals stay possible later | More rules before the basic selection is measured |
| I4 | A prefix of a stable order; the minimum is stated when the target does not fit; omissions are reported; code is never cut | Skipping what does not fit: a larger budget could drop an item |
| I5 | Comments before a declaration are excluded by default; comments inside the fragment stay | Adjacent comment lines: a textual heuristic until AI-4 gives trivia |
| I6 | A new optional crate `ashe-context`, consumer of `ashe-query` | A module of `ashe-query`: selection policy would sit in the semantic engine |

## 10. Delivery 3a: results

Base `6e2816c` (`main` when delivered) against the delivered binary, macOS ARM64, Release, shared host. Files are `benchmarks/ai-native/results/ai3a-*`.

**Behaviour.** 2,020 comparisons of `check`, `symbols`, `references` and `types`, standard output, standard error and exit status: no difference. The only CLI change lists the new `NotRecorded` error among the unreachable ones.

**Memory**, paired median of peak RSS over base, standard fixtures: no command or size above +0.04 MiB (budget +0.5).

**Latency.** Inconclusive; the gate is suspended (#133). The host carried heavy load from other work, and no paired difference on the standard fixtures is clearly above zero.

**Scale** (large fixture, ten times the modules). No delta is clearly above zero; the largest median is +0.7 MiB of 114 (`check`, whose code path did not change).

**Consumer mistakes are errors, not panics.** Asking a snapshot for what it did not record returns `QueryError::NotRecorded`. A test passes arbitrary offsets, ids and ranges; it found an arithmetic overflow on a huge position, present on `main` in Debug builds, now fixed. What still panics is a broken invariant of the resolver or analyzer, which no argument of the caller controls.

**Peak memory depends on the order of allocation and release.** Three layouts with the same outputs broke the budget and were discarded (`ai3a-rejected-*`): records built after the analysis, records always built beforehand, and one release order for every query. The code states the order each query needs. The margin is small, and any change there should be measured again.

**Many questions on one load** (`examples/repeated_questions.rs`, three runs):

| Declarations | `references` on a snapshot | Separate `references` | `types` on a snapshot |
|---|---|---|---|
| 961 | 2 ms | 10-11 ms | 0.03 ms |
| 9,601 | 22 ms | 110-118 ms | 0.14 ms |

`references` on a snapshot still grows with the package, because each call rebuilds its index. 3b should ask few questions, or add a reusable index with its measurement.

#150 merged as `b69abf5`; CI on `main` then passed at the first attempt (Ubuntu, Fedora 44 and the three fuzzers), which closes 3a.

## 11. Delivery 3b: performance budgets

Fixed before implementation. They are not changed after seeing results; a result outside them is fixed or reported as failed.

Release builds, the same host for both sides, interleaved runs, paired median with its 95 % interval (`benchmarks/ai-native/ab_check_latency.py`). "`references`" means `ashe references --symbol` for the same declaration on the same package.

| # | Workload | Budget |
|---|---|---|
| B1 | `context` against `references`; small, medium and large fixtures | latency ≤ +2 ms; peak RSS ≤ +2 MiB (the figures of section 8) |
| B2 | `check`, `build`, `run`, `symbols`, `references`, `types` against `main`; standard fixtures | peak RSS ≤ +0.5 MiB |
| B3 | `context` against `references`; large fixture with ten times the modules | latency ≤ 1.25 times; peak RSS ≤ 1.10 times |
| B4 | `context` growth from the large fixture to the one ten times larger | latency ≤ 12 times |
| B5 | A declaration used by 1,000 others, with a budget that includes them all, against `references` of it | latency ≤ +5 ms; peak RSS ≤ +4 MiB (the figures approved for `types` over 1,000 expressions) |

- Latency is judged only when the A/A control on the same host, at the same time, shows an interval narrower than the budget. Otherwise it is **inconclusive**: reported with its samples, and not counted as passing. The 0.25 ms gate of existing commands stays suspended (#133).
- A reusable reference index is added only if B1, B3 or B4 fails and the index rebuild is shown to be the cause.

## 12. Delivery 3b: results

macOS ARM64, Release, a shared host under heavy load from other work. Base `b69abf5`. Raw data of every run, failed, passing and inconclusive: `benchmarks/ai-native/results/ai3b-run*.json`.

**Behaviour.** `symbols`, `references`, `types` and `check` against base over the repository's inputs, 2,020 comparisons including stderr and exit status: no difference. Hand-written expectations cover each tier, every budget step, the omissions, targets and refusals, a dependency, `Std` and generated code (`crates/ashe-cli/tests/symbols/context.rs`).

Three runs, all kept. Run 1 measured a first version; runs 2 and 3 measured the same binary (identical SHA-256), before and after merging documentation from `main`.

| Budget | Run 1 (first version) | Run 2 | Run 3 (merged HEAD) |
|---|---|---|---|
| B1 latency, large | not judged here | **inconclusive** (+0.29 ms, A/A interval 3.8 ms) | within (-0.03 ms, A/A 0.6 ms) |
| B1 memory | | +0.16 MiB at most | +0.17 MiB at most |
| B2 memory | **over**: `symbols` +0.59 MiB | +0.25 MiB at most | +0.33 MiB at most |
| B3 latency, memory | | 0.99, 1.01 times | 1.00, 1.00 times |
| B4 | | 5.9 times | 5.3 times |
| B5 | **over**: +9.8 ms, +5.2 MiB | +3.1 ms, +1.05 MiB | +4.1 ms, +0.77 MiB |

B1 latency on small and medium fixtures was within budget in runs 2 and 3. On 2026-12-28 the owner accepted a performance exception for experimental noise: an inconclusive result is neither a budget met nor evidence that there is no regression, and a result within budget on this host does not show that either.

No reference index was added: B1, B3 and B4 do not call for it.

**A first version failed two budgets** (run 1). It built the whole response as one JSON tree: B5 was +9.8 ms and +5.2 MiB. Printing one element at a time, with identical output, brought it within budget. The same run had `symbols` on the large fixture at +0.59 MiB, over B2.

**B2 is narrower than the noise of the macOS allocator.** Copies of one build that differ only in `LC_UUID` differ by up to 0.7 MiB in peak memory on the large fixture, more than the 0.5 MiB budget; the difference is in freed heap pages. A single pair of binaries therefore passes or fails partly by chance, and a B2 result within budget is not by itself evidence that the fix removed the earlier excess. Measuring eight copies of each build (`uuid_memory.py`), `check`, `symbols`, `references` and `types` differ from base by -0.02 to +0.05 MiB pooled in run 2 and -0.09 to +0.09 MiB in run 3. The method is proposed for later gates in #133. The samples of runs 2 and 3 were taken without checking each process's output, which the benchmark policy requires; with the output verified (run 4, same binaries) the pooled difference is -0.13 to +0.05 MiB.

**Run 5, the definitive HEAD.** `main` then added the request access-policy module (#156, the first slice of #102), which changed the binary, so the whole matrix ran again against that `main`. All within budget: B1 +0.06 ms and +0.13 MiB at most; B2 +0.08 MiB at most; B3 1.01 and 1.00 times; B4 7.3 times; B5 +4.3 ms and +0.98 MiB; over UUIDs -0.05 to +0.12 MiB. The same reading applies as for the runs above. This control was added after seeing the failure; the budget itself was not changed. Later memory budgets on macOS should be stated over several identities.

**Not covered.** A type written on a local binding is not an edge (section 4). Linux memory and latency were not measured. Whether the context is sufficient for a task, or saves tokens, was not measured and is not claimed.

#155 merged as `a0c2494`; CI on `main` then passed at the first attempt (Ubuntu, Fedora 44 and the three fuzzers), which closes 3b and AI-3.
