# AI-3: Ashe Context (design)

**Status:** proposed, awaiting approval of section 9. **Nothing is implemented.** It follows the [AI-2 review](AI_NATIVE_AI2_REVIEW.md) and section 12 of the [slice 2 design](AI_NATIVE_AI2_SLICE2_DESIGN.md). MCP, LSP and agent campaigns are not part of it.

## 1. Purpose

Given one declaration or position, return the source a reader needs to understand it, within a size budget, with what was left out. The reader may be a person, a script or a model. It is a deterministic function of the sources: no model, ranking service or network.

## 2. Principles

- Ashe works fully without AI. Context is an optional command.
- The compiler crates do not depend on it, on MCP, on LSP or on any provider.
- One direction: `ashe-cli` → `ashe-context` → `ashe-query` → frontend. `scripts/check_architecture.py` enforces it.
- `ashe-query` is the only source of semantic facts. `ashe-context` selects and measures; it parses, resolves and types nothing.

## 3. Command

```text
ashe context --format json <package-root> (--symbol <id> | --file <path> --offset <byte>) --budget <bytes>
```

Read-only and fail closed, as the queries: a program that does not compile gets diagnostics and no context.

A position selects the top-level declaration holding it. `--symbol` takes a top-level id; members, parameters and locals select their owner in a later version, not this one.

## 4. Selection

Whole declarations only, in this order; inside a tier by `(file, start)`:

| Tier | What | Form |
|---|---|---|
| 0 | The target | Source |
| 1 | Types and protocols the target names | Source |
| 2 | Functions the target calls or names | Signature |
| 3 | Root-package functions that use the target | Signature and the places of use |

Only direct edges: nothing is followed transitively. Edges come from the resolver's records, never from text. Generated declarations are signatures only, as their bodies are placeholders. Dependency and `Std` declarations appear in tiers 1 and 2.

## 5. Budget

The unit is **bytes of source text returned**, not tokens: it is exact, the same for every reader and needs no tokenizer in the toolchain. The envelope is not counted. Token figures, if wanted, are measured outside with the AI-1 harness.

Items are taken in order until the first that does not fit; it and all after it are listed as omitted (decision I4), so a larger budget only adds items. Nothing is cut in the middle. A target that does not fit is the error `context.budget_too_small`, which states the bytes needed.

## 6. Response

```text
{ "schemaVersion": 1, "command": "context", "success": true,
  "budget": {"limit", "used"},
  "target": id,
  "items": [ {"id", "tier", "form": "source"|"signature", "text",
              "file", "range", "origin", "uses": [range…]} ],
  "omitted": [ {"id", "tier", "bytes"} ],
  "files": [ {"file", "sha256"} ] }
```

`omitted` makes an incomplete answer visible. It is not bounded by the budget; if that proves large, a count per tier replaces it in a later schema version.

## 7. What `ashe-query` must add

A **snapshot**: load and analyze once, then answer from it (debt A3): declarations, the uses inside a declaration, the uses of a declaration, and source slices, with the file digests of that load. The existing commands move onto it with byte-for-byte identical output.

`ashe-context` holds the tiers and the budget. JSON stays in `ashe-cli` until a second adapter exists (debt A2, AI-8).

## 8. Delivery and evidence

Two pull requests, each closed before the next:

1. **3a:** the snapshot, behaviour preserved. Evidence: identical outputs of `symbols`, `references` and `types`; the cost budgets of 2c against `main`.
2. **3b:** `ashe-context` and the command.

Acceptance for 3b:

- Expected documents written by hand from fixtures, one per tier and per omission.
- `used` equals the sum of the returned texts and never exceeds `limit`; every text is exactly its range of the hashed file.
- Identical bytes across runs, and the items under a budget are a prefix of those under any larger one.
- No item from outside the files the queries read; no writes, processes or network.
- Cost against `references` of the same target on the same package: at most +2 ms and +2 MiB (Release).

**What this does not show:** that the context is sufficient, or that it saves tokens or improves an agent's work. That needs the campaign of the AI-0 report, section 7, which is not authorized.

## Before MCP (not part of AI-3)

#102 (allowed roots, set by the client), resource limits, a process boundary for crashes (#139), A1 and A2, and a rule that response strings are untrusted data.

## 9. Decisions

| # | Proposal | Alternative and its cost |
|---|---|---|
| I1 | Budget in bytes of returned source | Tokens: depends on a model's tokenizer and adds it to the toolchain |
| I2 | Tiers of section 4, direct edges only | Transitive closure: grows without a clear bound and needs a ranking |
| I3 | Members, parameters and locals are not targets yet | Include them: more rules before the basic selection is measured |
| I4 | Stop at the first item that does not fit: a larger budget only adds items, at the price of room left unused | Skip it and go on: fills more of the budget, but a larger one can drop an item a smaller one had |
| I5 | Leading comments are not included: the declaration range excludes them | Include adjacent comment lines: a textual heuristic until AI-4 gives trivia |
| I6 | A new crate `ashe-context` | A module of `ashe-query`: fewer crates, but selection policy would sit in the semantic engine |
