# AI-5.1: compact query responses

**Status:** implemented, under review; results in section 8. Design and budgets (sections 1 to 7) were written before implementation. Authorized by the user on 2026-12-31 (decisions D2 and D4 of [`AI_NATIVE_AI5_DESIGN.md`](AI_NATIVE_AI5_DESIGN.md)).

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

## 8. Results

macOS ARM64, release builds; base `ef12b34`. `generated-4x` is the 82-file package. Raw samples: [`ai5-1-responses-20261231.json`](../benchmarks/ai-native/results/ai5-1-responses-20261231.json), and the [first run](../benchmarks/ai-native/results/ai5-1-responses-first-20261231.json). Script: `benchmarks/ai-native/measure_responses.py`.

### Budgets

| | Result | Worst value |
|---|---|---|
| P1 default output unchanged | Met | No difference in any command or workload |
| P2 same data | Met | Tests decode `text` and parse `json-min` |
| P3 response limit | Met | Tests over small limits, a stride and the last bytes |
| S1 `json-min` tokens, at least -25 % | Met | -26 % (`context`, 82 files, Qwen) |
| S2 `text` tokens, at least -40 % | Met | -46 % (the same) |
| T1 default time, at most 1.05 | Met | 1.01 |
| T2 new formats' time, at most 1.05 | **Inconclusive, accepted as an exception** (and four more cases, below) | `symbols --format json-min` at 16x: 1.025 in the first run, 1.053 in the second. See the intervals below |
| T3 with a response budget, at most 1.5 | Met | 1.23 |
| T4 16x against 1x, at most 20 | Met | 7.9 |
| M1 peak RSS, at most 1.05 | Met in the second run | 1.04; inconclusive in the first, accepted |
| M2 default allocations, at most 1.02 | Met | 1.000 |

The first run missed T2 on `symbols --format text` at 16x (1.15): it printed the JSON, parsed it back and then wrote the text. `symbols` text is now written from the records, with byte-identical output; it takes 0.85 of the JSON time. That was the one change between the two runs.

**T2 exception.** The user accepted this inconclusive result on 2026-12-31. The limit of 1.05 is unchanged, both measurements are kept, and no further campaign is run to obtain a favourable one.

### Intervals (added after review)

The table above reports paired median ratios, the statistic the budgets name. Review then required p50, p95 and a 95 % bootstrap interval. They are computed from the recorded samples, with no new timing, in [`ai5-1-responses-analysis-20261231.json`](../benchmarks/ai-native/results/ai5-1-responses-analysis-20261231.json) and [the first run's](../benchmarks/ai-native/results/ai5-1-responses-first-analysis-20261231.json). Read this way, a budget is met only when every interval is within the limit:

- T2, second run: inconclusive in five cases, not one. The median is over 1.05 only in the accepted case.

  | Case | Median ratio | 95 % interval |
  |---|---|---|
  | `symbols` `json-min`, 16x (accepted above) | 1.053 | 1.021 to 1.083 |
  | `symbols` `json-min`, 4x | 1.031 | 1.012 to 1.064 |
  | `context` `json-min`, 4x | 1.026 | 0.993 to 1.058 |
  | `context` `text`, 4x | 1.035 | 1.010 to 1.052 |
  | `context` `text`, 4 modules | 0.971 | 0.872 to 1.067 |

- T2, first run: missed for `symbols` `text` at 4x and 16x (fixed, see above).
- M1: within the limit in the second run; in the first, the interval of one case reaches the limit (median 1.046).
- T1, T3 and T4: every interval is within the limit in both runs.

**Exceptions accepted.** On 2026-12-31 the user accepted the five T2 cases of the table and the M1 case of the first run (`symbols` `json`, 4 modules, 1.046, met in the second) as **inconclusive exceptions, not as budgets met**. The limits are unchanged, every measurement is kept and no campaign is repeated.

The same step reproduces the 88 measured outputs of each run and compares them byte for byte with `response_oracle.py`, an independent implementation of the formats and the response limit that reads only the base binary's JSON. Fixture tree hashes and tool versions in the two analysis files were recorded after the runs, on the same host.

### Tokens saved against the current output

`cl100k_base` and `o200k_base` / Qwen. Proxies, not the counters of commercial models.

| Response | `json-min` | `text` |
|---|---|---|
| `symbols`, 82 files (148,965 `o200k` tokens today) | 37 % / 33 % | **81 % / 77 %** (28,033) |
| `symbols`, 4 modules | 41 % / 40 % | 82 % / 80 % |
| `context`, 82 files, median of 12 | 30 % / 26 % | 52 % / 46 % |
| `context`, 4 modules | 33 % / 31 % | 57 % / 52 % |
| `references` | 33-39 % / 29-35 % | 55-66 % / 48-60 % |
| `types` | 49-51 % / 46 % | 74-78 % / 68-70 % |

### Allocations of the new formats (M3, against the default of the same binary)

| | Allocations | Bytes requested |
|---|---|---|
| `json-min` | 1.00 | up to 1.03 |
| `text` | 0.87 to 1.11 | 0.82 to 1.08 |
| With `--max-response` | 0.89 to 1.64 | 0.86 to 1.61 |

### Limits of the evidence

- No agent was run: fewer tokens do not show better results on tasks.
- One host. The A/A control on it is known to be unstable (#133).
- Generated packages repeat one module shape.
- The `text` format has a reader only in the tests. Nothing measures how well a model reads it.
- The disk of the measuring host filled twice while other work ran on it. One run of the script stopped for that and was discarded; the two recorded runs completed.
