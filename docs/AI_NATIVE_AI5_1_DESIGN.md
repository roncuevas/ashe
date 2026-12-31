# AI-5.1: compact query responses

**Status:** design and budgets, written before implementation. Authorized by the user on 2026-12-31 (decisions D2 and D4 of [`AI_NATIVE_AI5_DESIGN.md`](AI_NATIVE_AI5_DESIGN.md)).

## 1. Scope

Opt-in output formats and an opt-in budget over the whole response for the query commands. No grammar, language, query or selection change; nothing runs during `check`, `build` or `run`; no MCP, LSP, persistent state or new dependency.

## 2. Command line

| Option | Commands | Effect |
|---|---|---|
| `--format json` | all four | Unchanged, byte for byte |
| `--format json-min` | all four | The same JSON value without layout |
| `--format text` | all four | The versioned text format of section 3 |
| `--max-response <bytes>` | `symbols`, `context` | Upper bound on the whole of stdout, in any format |

`references` and `types` share the renderer, so they get the formats; they get no new budget (`types` has `--limit`). `--budget` of `context` keeps its meaning and stays required: the response budget applies after it.

Errors keep the current JSON diagnostic envelope on stderr, whatever the format.

## 3. Text format, version 1

Lossless: it carries every value of the JSON document, and a test decodes it back to the same value.

- First line: `ashe-text 1 <command> <schemaVersion>`. Only successful responses are printed, so `success` is true.
- With a response budget, a second line: `response <unit> <limit> <truncated> <omittedCount>`.
- Lines by command (`F` is a file number, `s e` a byte range, `l c` a line and column):
  - `symbols`: `@ <package> <module> <file>`, then `<kind> <name> <visibility> [<abi> <library>] s e l c <signature>`; `abi` and `library` only for `foreign_function`.
  - `context`: `target <id>`, `budget <unit> <limit> <used> <truncated>`, `F<n> <sha256> <path>`, `item <tier> <form> F s e <origin> <visibility> <uses> <bytes> <id>` followed by the source, `omitted <tier> <bytes> <id>`. `uses` is `s-e,s-e` or `-`.
  - `references`: `F<n> <sha256 or -> <path>`, `target <kind> <name> <place> <id>`, `relatedTo <count>` with that many `<relation> <kind> <name> <place> <id>`, `use <place>`, where `<place>` is `<origin> F s e l c`.
  - `types`: `total <total> <truncated>`, `F<n> <sha256> <path>`, `s e l c <symbol count> <symbols…> <type>`.
- The last field of a line runs to its end and may hold spaces; it is a JSON string only if it starts with `"`, is empty, is `-` or has control characters.
- One record per line. Fields are separated by one space.
- A string is written bare when it is not empty, holds no space, quote, backslash or control character and is not `-`; otherwise it is a JSON string literal. `null` is `-`.
- Source text of a `context` item is not escaped: its record ends with its length in UTF-8 bytes, and exactly that many bytes follow, then one line break. Nothing inside it can be read as a delimiter.
- File paths are listed once and referred to as `F0`, `F1`, …, **local to the response**. Digests are complete.
- `symbols` states package, module and file once for a run of declarations that share them. `id`, `package`, `module` and `namespace` are derived from those and `kind` and `name`, which is how the JSON defines them.
- Order is the order of the JSON document.

A version number changes when the meaning of a line changes.

Reuse: [TOON](https://github.com/toon-format/spec) (MIT, with a Rust implementation) is a general compact encoding of JSON values. It is not adopted: it needs a new dependency and encodes multi-line source as escaped strings. A small per-command writer is used instead; no parser ships.

## 4. Response budget

**Unit: UTF-8 bytes of the complete stdout**, final line break included: headers, metadata, identifiers, digests, paths, delimiters and content. It is not a token limit.

- Records are whole: the output is always a valid document of its format.
- Items and declarations are a prefix of the deterministic order, so a larger budget never removes one. The list of omitted ids may get shorter when an item takes its room; `omittedCount` stays exact.
- With the option the response also states `responseBudget` (unit and limit), `truncated` and `omittedCount`.
- `context`: items first, then as many `omitted` entries as still fit; `omittedCount` counts all left out, listed or not. `budget.used` counts the source bytes of the items returned.
- `symbols`: as many records as fit.
- If the smallest useful response does not fit (the target of `context`; one declaration of `symbols`, or the empty listing), the command fails with `context.response_budget_too_small` or `query.response_budget_too_small`, which names the bytes needed.

## 5. Budgets (fixed before implementation)

Base: the binary of the commit this branch starts from. Workloads: `modules_basic`, the generated 82-file package, and generated packages at 1x, 4x and 16x of one module shape.

The JSON renderers stay as they are: `json-min` and `text` are transformations of the same document, so they cannot carry other data.

| | Budget | Judged on |
|---|---|---|
| P1 | Default output of the four commands identical to base | Byte comparison |
| P2 | `json-min` parses to the same value as `json`; `text` decodes to it | Tests |
| P3 | `--max-response N` never prints more than N bytes, and one more byte of budget never removes an item or a declaration | Tests over every N of a fixture |
| S1 | `json-min`: at least 25 % fewer tokens than `json` | Each tokenizer, `symbols` and median `context`, both packages |
| S2 | `text`: at least 40 % fewer tokens than `json` | The same |
| T1 | Wall time of the default format: paired median ratio to base at most 1.05 | 30 interleaved rounds |
| T2 | Wall time of `json-min` and `text`: at most 1.05 of the default format of the same binary | The same |
| T3 | With `--max-response`: at most 1.5 times the same format without it | The same |
| T4 | 16x package against 1x: time grows at most 20 times | Scaling run |
| M1 | Peak RSS at most 1.05 of base for the default format, and of the default format for the others | `getrusage` of each child |
| M2 | Allocations and bytes requested of the default format at most 1.02 of base | Interposed `malloc` counter, external to the binary |
| M3 | Allocations of the new formats reported against the default | The same |

A budget missed is reported as missed. A noisy result is reported as inconclusive after one repetition; no campaign is repeated in search of a better one. The A/A control is known to be unstable on the measuring host (#133).

## 6. Cases that must be tested

Unicode in names, text and paths; paths with spaces; comments inside items; multi-line strings; lines inside source that look like records; empty responses; truncation; every limit of the budget; generated declarations; foreign functions (no visibility; ABI and library set).

## 7. Out of scope

Deduplication across requests (needs the caller to state what it holds; a later proposal), field selection, and any agent representation (AI-5.2).
