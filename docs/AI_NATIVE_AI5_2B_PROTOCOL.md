# AI-5.2b: node handles and edit operations (pre-implementation specification)

**Status:** experimental, implemented in `benchmarks/ai-native/representations/`. Scope approved on 2027-01-01, after AI-5.2a (#229). Measured results are in section 15. **Closed:** integrated through PR #243 at `b0bb09b9b2dd1f53808cebd9268573d104f283f6`, with the exceptions of section 15.

**In:** `replace`, `insert`, `delete` over one file; a localized view of one declaration with its node ids; structural and semantic validation; comment preservation; exact preservation of unaffected bytes; result returned, nothing written. **Out:** AI-5.2c, updated-id replies, `rename` and other intent operations, semantic expectations, multi-file requests, any compact form or second representation, changes under `crates/`.

It records decisions D16 and D17. It is an edit protocol, not the second representation ADR-005 requires.

## 1. Units and handles

- **Unit:** a node of `NodeIndex` for which `starts_a_line` of 5.2a is true (declaration, member, statement, switch case, import). Reused, not restated.
- **Identity:** the same three parts as AI-4C's `ashe_query::NodeHandle`: the file, the SHA-256 of its text (`references` uses the same digest) and the `NodeId` of the index. No new numbering.
- **Wire form:** `{"id": <NodeId>, "kind": "<node kind>"}`. `kind` must match the node; it catches a mistaken id that happens to exist.
- **Validity:** one file, one text. Any change to the text, even elsewhere, makes every handle stale. Handles are never stored or carried over: the response of a successful request does not give new ones; the agent asks for a view of the new text.
- **File:** `file` must equal, byte for byte, the name under which the caller passed the file. It is an identity check and is never used to open anything.

**View** (`view`): a header with `file` and `digest`, then each line as a margin, a tab and the original line. The margin of a unit's first line holds `#id:kind`, so that a handle can be written from the view; several units on one line are separated by spaces. The margin is not source.

**Localized view** (`view --declaration <name>` or `--node <id> --digest <digest>`): the same header and the lines of one declaration or member, with its leading comments and the ids of the units inside it.

- Ids are the ones of the whole file's `NodeIndex`; nothing is renumbered. The whole-file index is never a prerequisite.
- `<name>` is a top-level declaration, or `Type.member`. No match, or more than one, rejects and lists only the candidates with their id, kind and line.
- `--node` needs the digest it came from and rejects a stale one, as `apply` does.
- The digest is the SHA-256 that `context` and `references` answers carry, so the caller can confirm that both describe the same text.
- **Nothing else is added:** no incoming references, no dependencies, direct or transitive. The agent asks `context`, `references` or `types` when the change needs them. No new analysis: `NodeIndex` only.

## 2. Request

JSON, version 1, experimental. Unknown keys, duplicate keys, wrong types and an unknown version reject.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "type": "object",
  "additionalProperties": false,
  "required": ["version", "file", "digest", "operations"],
  "properties": {
    "version": {"const": 1},
    "file": {"type": "string", "minLength": 1},
    "digest": {"type": "string", "pattern": "^sha256:[0-9a-f]{64}$"},
    "operations": {"type": "array", "minItems": 1, "maxItems": 64, "items": {"oneOf": [
      {"type": "object", "additionalProperties": false, "required": ["op", "node", "code"],
       "properties": {"op": {"const": "replace"}, "node": {"$ref": "#/$defs/node"},
                      "code": {"$ref": "#/$defs/code"}, "removeComments": {"$ref": "#/$defs/comments"}}},
      {"type": "object", "additionalProperties": false, "required": ["op", "anchor", "position", "code"],
       "properties": {"op": {"const": "insert"}, "anchor": {"$ref": "#/$defs/node"},
                      "position": {"enum": ["before", "after"]}, "code": {"$ref": "#/$defs/code"}}},
      {"type": "object", "additionalProperties": false, "required": ["op", "node"],
       "properties": {"op": {"const": "delete"}, "node": {"$ref": "#/$defs/node"},
                      "removeComments": {"$ref": "#/$defs/comments"}}}
    ]}}
  },
  "$defs": {
    "node": {"type": "object", "additionalProperties": false, "required": ["id", "kind"],
             "properties": {"id": {"type": "integer", "minimum": 0}, "kind": {"type": "string"}}},
    "code": {"type": "string", "minLength": 1, "maxLength": 65536},
    "comments": {"type": "array", "uniqueItems": true, "items": {"type": "integer", "minimum": 0}}
  }
}
```

Limits outside the schema: request ≤ 1 MiB; bracket nesting of the file and of every candidate ≤ `MAX_NESTING` (64). They do not make untrusted input safe (#139).

### Examples

File `report.ashe`:

```ashe
fn report(value: Int) {
    // Show it first.
    print(value)
    if value < 1 {
        return
    }
    print(value - 1)
}
```

Node ids below are illustrative.

```json
{"version": 1, "file": "report.ashe", "digest": "sha256:…",
 "operations": [
   {"op": "replace", "node": {"id": 14, "kind": "expression_statement"}, "code": "print(value - 2)"},
   {"op": "insert", "anchor": {"id": 6, "kind": "expression_statement"}, "position": "after",
    "code": "print(value + 1)"}
 ]}
```

Success:

```json
{"version": 1, "status": "applied",
 "digestBefore": "sha256:…", "digestAfter": "sha256:…",
 "source": "fn report(value: Int) {\n    // Show it first.\n    print(value)\n    print(value + 1)\n    …",
 "changed": [{"operation": 0, "firstLine": 8, "lastLine": 8}, {"operation": 1, "firstLine": 4, "lastLine": 4}],
 "removedComments": [], "adjustments": []}
```

Deleting the first statement without authorization:

```json
{"version": 1, "status": "rejected",
 "errors": [{"code": "edit.comment_loss", "operation": 0,
             "message": "delete would remove 1 comment",
             "comments": [{"id": 0, "class": "node", "line": 2, "text": "// Show it first."}]}]}
```

The retry adds `"removeComments": [0]` to that operation, and the success response lists it under `removedComments`.

## 3. Semantics

| Operation | Bytes replaced in the original | `code` |
|---|---|---|
| `replace` | The node's range | Exactly one unit of the category of the node |
| `insert` `before` | Nothing; new lines above the anchor and above its leading comments | One or more units of the category of the anchor |
| `insert` `after` | Nothing; new lines after the anchor's last line, trailing comment included | The same |
| `delete` | The node's lines; only its range when other code shares a line | none |

**Categories:** import; declaration (function, struct, enum, protocol, type alias, foreign block); struct field; enum case; protocol requirement; foreign function; statement; switch case.

- **Between declarations:** an inserted top-level declaration is separated from its anchor by one empty line, as 5.2a writes declarations.
- **Empty block:** version 1 cannot insert into it; replace the enclosing unit.
- **Struct fields:** comma-separated. `delete` removes the field's own comma. `code` carries the commas of the fields it writes, including the one after the last of them when another field follows; a missing one rejects (`edit.unparsable`).

### The one auxiliary adjustment

When fields are inserted **after the last field of a struct** and that field has no comma, one `,` is inserted at the end of the anchor's range, before any space or trailing comment.

- It is an auxiliary, local and strictly necessary syntax adjustment, not formatting. No other operation, node kind or position has one.
- It is the empty range `[anchor end, anchor end)` of the original, replaced by `,`.
- The response reports it in `adjustments`: `{"operation": 1, "kind": "field_comma", "offset": <byte of the original>, "line": <line of the original>, "added": ","}`. `adjustments` is always present, empty otherwise.
- The anchor's comments stay where they are, the result passes the structural frame of section 5, and every other unaffected byte is preserved.
- **Line endings and indentation:** inserted lines use the file's line ending and the anchor's indentation. Lines that begin inside a multi-line string are never re-indented.

## 4. Several operations

All handles refer to the original text. The request is rejected, before anything is applied, when:

- two ranges overlap or nest (deleting a function and editing a statement in it);
- an `insert` is anchored on a unit that another operation deletes or that lies inside a replaced or deleted range;
- two `insert`s target the same gap (their order would be the only thing deciding the program);
- the same node is named twice.

Accepted operations are applied from the highest offset to the lowest, so no offset moves under a later one. The result does not depend on array order.

## 5. Atomicity and rejection

Either every operation applies and every check below passes, or the response is `rejected` and carries **no source**.

1. Request: schema, version, limits.
2. Identity: `file`, then `digest`, then each node (exists, is a unit, kind matches).
3. Operation set: section 4.
4. Comments: section 6.
5. Candidate parses.
6. **Structural frame:** the unit tree of the candidate equals the original's with exactly the requested changes. Every other unit keeps its kind and its token sequence (kind and text); each inserted or replaced `code` appears as the expected number of units, in the expected place, with its own tokens.
7. **Byte frame:** every byte outside the edited ranges is identical (the declared `adjustments` excepted).
8. **Check:** the candidate passes what `ashe check` runs: analyze, lower, emit.

Step 6 is needed because Ashe has no statement separator: an inserted line that starts with `(`, `[` or `-` is absorbed by the statement above, and a line after a bare `return` is read as its value. Both can parse and even type-check.

| Code | Step | Cause |
|---|---|---|
| `edit.invalid_request` | 1 | Schema, duplicate or unknown key, limit |
| `edit.unsupported_version` | 1 | `version` is not 1 |
| `edit.wrong_file`, `edit.stale_digest` | 2 | Identity |
| `edit.unsupported_source` | 2 | The file does not lex or parse, nests past the bound or has a comment inside an interpolation |
| `edit.unknown_node`, `edit.kind_mismatch` | 2 | Handle |
| `edit.overlap`, `edit.ambiguous_position` | 3 | Section 4 |
| `edit.comment_loss`, `edit.unknown_comment` | 4 | Section 6 |
| `edit.unparsable`, `edit.absorbed` | 5, 6 | `code` does not stand as units |
| `edit.check_failed` | 8 | Carries `stage` (`analyze`, `lower` or `emit`), `message`, `line` and `column` of the candidate |
| `edit.imports_unsupported` | 2 | Version 1 reads one file without `import` |

**Limitation, stated:** the candidate must check as a whole. A file with several errors can only be repaired by one request that repairs all of them.

**Diagnostics limitation:** `check_failed` has no `semantic.*` code. Those codes are private to `ashe-cli`, which has no library, and version 1 changes nothing under `crates/`. Message and position are the ones the compiler gives.

**Byte preservation:** the struct-field comma of section 3 is the one byte added outside what the request names. Relaxing this ("no new diagnostics") needs stable diagnostic identity and is not proposed now.

## 6. Comments (D17)

Classes, from `NodeIndex::comments()`:

| Class | Rule | Removed by |
|---|---|---|
| documentation | `Leading` of a declaration or member | `delete` of it |
| node | `Leading` or `Trailing` of a statement, `Trailing` of a declaration or member | `delete` of it, or of a unit around it |
| free | `Free` | `delete` or `replace` of a range that holds it |

Ashe has no documentation-comment syntax (the lexer knows only `//`, and no file of the corpus uses `///`). "Leading comment of a declaration or member" is therefore a protocol convention, open for confirmation.

- A comment is **removed** when it belongs to a removed range (its own lines for a deleted unit, including the leading comments above it) and `code` does not contain a comment with the same text.
- Default: any removal rejects with `edit.comment_loss`, listing every comment.
- Authorization is per operation and **by comment id**, bound to the digest. No "remove all" flag. Naming a comment the operation does not remove rejects (`edit.unknown_comment`).
- `replace` keeps leading comments (above the range) and the trailing comment (after it). Comments inside the range must be repeated in `code` or authorized.
- No comment is ever reassigned: `delete` never leaves a leading comment to fall onto the next unit, and `insert` never separates a comment from its unit.
- This allows removing a free comment with explicit authorization. The index documents that an edit losing one "is to be refused": confirm that authorization satisfies it.
- To be decided again before AI-6 writes files.

## 7. Localized formatting

1. Splice `code`, as sent, into a candidate.
2. Run the 5.2a layout **in memory only** on the top-level declaration that holds the code, or on the code alone when it is a declaration. It gives what laying out the whole candidate gives; should a declaration not read alone, the whole candidate is laid out.
3. Take from it the lines of the new units alone, shift them to the anchor's indentation, and splice those into the original bytes.

Nothing else is reformatted and `ashe fmt` is not run. Consequences:

- replacing a unit with its own text is byte-identical only if the unit was already in the canonical layout;
- `print()` refuses comments inside interpolations (#218), so such a file rejects version 1 edits. The alternative, keeping the sender's layout, would put minified lines in human files.

`print()` formats a whole file today; extracting the lines of one unit is new code in the representations package.

## 8. Integration and dependencies

```text
request ─ parse JSON ─ NodeIndex::parse(original) ─ identity, operations, comments
        ─ splice ─ print() for the new lines ─ NodeIndex::parse(candidate) ─ frames
        ─ analyze | analyze_library ─ ashe_ir::lower ─ ashe_codegen_llvm::emit ─ response
```

It lives in `benchmarks/ai-native/representations/` as `view` and `apply` subcommands. No change under `crates/`.

| New dependency | Why | Already used by |
|---|---|---|
| `serde_json` `=1.0.157`, no default features | Read and write JSON | `ashe-cli` |
| `serde` | A visitor that rejects duplicate keys, which `serde_json::Value` accepts silently | transitively |
| `sha2` `=0.11.3` | Digest | `ashe-query`, `ashe-cli` |
| `ashe-semantics`, `ashe-ir`, `ashe-codegen-llvm` (path) | The same three steps as `ashe check`; the emitter is textual Rust, with no LLVM binding | `ashe-cli` |

- **One semantic route.** The applier decides nothing about names, types or ownership. It uses library mode when the **original** file has no `fn main`, so an edit that removes `main` is rejected instead of turning the file into a library.
- **Risk of drift:** the order of calls lives privately in `ashe-cli` (`emit_source`). Version 1 composes the public calls and tests **verdict parity with `ashe check`** on every fixture. Moving the sequence into a library both use would be better and is a change under `crates/`, to authorize separately.
- The string-adapter step of `ashe check` depends on a package on disk and does not apply to one file without imports.

## 9. Acceptance criteria

| | Criterion |
|---|---|
| A1 | Over every unit of every corpus file, synthetic `replace`, `insert` and `delete` each either apply with frames 6 and 7 holding, or reject with a named code. No third outcome. The only byte changed outside the requested ranges is a field comma listed in `adjustments` with its exact position |
| A2 | For units already in canonical layout, replace with the unit's own text is byte-identical |
| A3 | Verdict parity on every applied candidate and every negative fixture: with `ashe check` when the original has `main`, with `ashe build --library` when it has not (`ashe check` has no library mode) |
| A4 | No request removes a comment without naming it |
| A5 | Same input, same bytes out; operation order irrelevant |
| A6 | No file write, no process, no network (by construction, reviewed) |
| A7 | Budgets of section 10 |
| A8 | No diff under `crates/`; compiler behaviour and build unchanged |
| A9 | Every edit of the local simulation goes through `apply` and gives the expected text. Until then its handle results stay "simulated" |
| A10 | Negative tests for comment loss, absorbed lines and stale digests, as part of A3 and A4. The field comma has positive tests (with and without a trailing comment, CRLF) and negative ones (anchor already with a comma, not the last field, `before`, `replace`, `delete`, other kinds: no adjustment) |
| A11 | For every declaration and member of every corpus file, the localized view's lines and ids equal those lines of the whole-file view |
| A12 | An edit can be built from the localized view alone, and `apply` accepts its ids |

## 10. Performance budgets (fixed by the approval of 2027-01-01)

Process-level, release, same host and toolchain, 30 interleaved rounds, p50, p95 and 95 % bootstrap intervals, as for 5.2a. Baselines are measured in the same rounds.

| Measure | Budget |
|---|---|
| `apply`, one operation, p50 | ≤ `ashe check` p50 + `ashe fmt --check` p50 + 5 ms, same file |
| `apply`, peak RSS | ≤ 1.5 × `ashe check` |
| `view`, whole file or one declaration, p50 | ≤ `ashe fmt --check` p50 + 2 ms |
| Growth, file 16 × larger | time ≤ 20 × |
| 64 operations against 1 | ≤ 1.3 × |

## 11. Tests

**Positive:** each operation on each category; several operations; struct-field commas and the reported adjustment; CRLF and tabs; multi-line strings; a file without `main`; authorized comment removal, reported.

**Negative:** each code of section 5, and at least: stale digest after a one-byte change elsewhere; same text under another name; id of a non-unit; wrong kind; nested and overlapping ranges; two inserts in one gap; duplicate key; inserted `(…)`, `[…]`, `-x` absorbed; statement inserted after bare `return`; `code` with an extra `}`; two units where one is allowed; type error; use after move introduced by an insert; **comment loss** by deleting a documented function, a statement with a trailing comment, a block holding a free comment, and by replacing a function without repeating an inner comment; an insert between a comment and its unit (must not be possible to express).

**Fuzz:** mutated requests and mutated `code` against the applier before any agent output reaches it: no panic, frames hold whenever `applied`.

## 12. Comparison with textual editing

**Measured** on 3,467 synthetic edits of every statement in the 95 parsed `.ashe` files: append a character to one name (`replace`), duplicate the statement (`insert`), remove it (`delete`). These measure what each form costs to **write**. No model wrote anything, so they say nothing about success rates. The probe numbered units from 1; `NodeId`s are larger numbers of about the same token cost. Two files only have 100 lines or more, so figures for large files are mostly those of one. The probe scripts are not part of the repository.

Median output tokens per request with one operation, `cl100k` / Qwen:

| Form | `replace` | `insert` | `delete` |
|---|---|---|---|
| **Handle request (this protocol)** | 94 / 121 | 97 / 124 | 79 / 105 |
| Same, 12-hex digest | 67 / 76 | 70 / 79 | 53 / 60 |
| Search and replace block, shortest unique anchor | **43 / 47** | **53 / 58** | **32 / 33** |
| Unified diff, 3 context lines | 122 / 137 | 111 / 125 | 110 / 124 |
| Rewrite the enclosing function | 1,111 / 1,222 | 1,122 / 1,232 | 912 / 994 |
| Rewrite the file | 1,147 / 1,258 | 1,158 / 1,268 | 1,136 / 1,245 |

Parts of the handle request: the envelope (`version`, `file`, `digest`) is **62 / 86** tokens, one operation is 31, 34, 18 / 35, 38, 19, and the new code itself about 10.

- **For a single small edit, the handle request costs about twice a search and replace block.** The operation alone is cheaper than the block; the envelope, mostly the digest, is not.
- The envelope is paid once per request. With `cl100k`, the handle request becomes the cheaper of the two from about **5 or 6 operations** in one request (median figures). A local simulation shows the point depends on the code: 2 to 4 where equal lines force long anchors, above 16 in total where each edited line is unique.
- It is far cheaper than rewriting, and the gap grows with the file.
- The baseline is flattered: the probe builds the shortest anchor that is unique, which a model does not know how to do exactly, and no failed match is counted. What handles may win is reliability, not size. That is **[H]**.

Cheaper envelopes, not adopted: a 12-hex reference or a short snapshot token. Both need a caller that keeps the original snapshot and resolves them to the full digest; version 1 is stateless.

**Context needed to write the edit**, all files together:

| What the agent reads | `cl100k` | Qwen |
|---|---|---|
| Plain file | 15,233 | 18,396 |
| View with an id on every unit | +20.5 % | +24.0 % |
| One function with ids plus the first line of the other declarations | 0.80 of its file | 0.86 of its file |

The ids cost a fifth more on every full read. The per-declaration view saves little here because the corpus is small: 93 files have under 100 lines, and the largest (519 lines) is practically one function. Alternatives to measure with real tasks: ids only in the declaration being edited; or no ids in the text and handles given as line numbers, bound to the same digest.

**What the applier produces** is separate from what the model reads. The full new source goes to the caller. Only `status` and `changed` need to reach the model (tens of tokens); returning `source` into the conversation costs the whole file again (median 1,147). The harness decides; the protocol does not require it.

**Not a per-task saving.** A task also pays for teaching the format, reading, reasoning and retries, none of which is measured.

## 13. Points closed by the approval

The approved scope recommendation settled them; each can be reopened before implementation.

1. A documentation comment is the leading comment of a declaration or member (protocol convention).
2. A free comment may be removed with authorization by id; to be revisited before AI-6.
3. Files with comments inside interpolations are rejected (#218).
4. The whole candidate must check.
5. The full 64-hex digest is the identity. Version 1 keeps no state between calls, so every request carries all of it. A 12-hex prefix is only a compact reference, usable by a future caller that keeps the original snapshot and can resolve and validate it there without ambiguity.

## 14. Pending for the next slice (not 5.2b)

Updated-id replies, as ranges. Before they are specified, test: comments, interpolations, ambiguous nodes, CRLF, and structural changes that alter how a neighbour parses. No id stability between snapshots is promised.

## 15. Results (2027-01-01)

macOS ARM64, `rustc` 1.100.1, release builds, Apple Silicon host shared with other work (load average above 10 during every run).

| Criterion | Result |
|---|---|
| A1, A4, A5 | Met: every unit of every corpus file applies or is rejected by name |
| A2 | Met: in every corpus file written by `print`, each unit replaced with itself leaves every byte |
| A3 | Met: 2,908 candidates, 1,812 accepted and 1,096 rejected by both `apply` and `ashe` |
| A6, A8 | Met: no file write, process or network in `view` and `apply`; no change under `crates/` |
| A9 | **Not fully met.** 37 of 38 edits of the local simulation give the expected text. The other one is outside what the protocol admits: a rename over the largest generated project, 193 operations against a limit of 64. It is rejected with `edit.invalid_request`, the response carries no source and the file is unchanged. Accepted as a scope exception (2027-01-01); the limit stays and `rename` is not implemented |
| A10 to A12 | Met by the tests |
| A7 | **Not met** on the large file; see below |

**View cost, measured** over 98 `.ashe` files: margins with ids alone would add 25 % (`cl100k`) / 31 % (Qwen) of tokens to the plain text; with the kind, as implemented, **50 % / 51 %**. The localized view limits this to one declaration. `#id:kind` is accepted for now; section 16 records what to measure before changing it.

**A7, budgets of section 10.** Two campaigns of 30 interleaved rounds over generated files of 801 and 12,801 lines: [first](../benchmarks/ai-native/results/ai5-2b-edits-first-20270101.json) and [second](../benchmarks/ai-native/results/ai5-2b-edits-20270101.json). Their binaries differ only in the version of `libc` in the lockfile. Estimate, 95 % interval and verdict:

| Measure | Limit | First | Second |
|---|---|---|---|
| 64 operations / 1 | 1.3 | 1.27 [1.16, 1.47] inconclusive | 1.23 [1.16, 1.36] inconclusive |
| `apply`, 16x / 1x | 20.0 | 8.27 [7.10, 9.58] met | 6.39 [5.00, 7.53] met |
| `apply` minus (`check` + `fmt --check`), ms, 16x | 5.0 | 2.51 [-7.44, 10.34] inconclusive | 4.65 [-4.28, 10.48] inconclusive |
| `apply` minus (`check` + `fmt --check`), ms, 1x | 5.0 | -4.41 [-4.91, -3.75] met | -10.52 [-14.36, -6.15] met |
| peak RSS, `apply` / `check`, 16x | 1.5 | 1.54 [1.51, 1.57] exceeded | 1.51 [1.48, 1.55] inconclusive |
| peak RSS, `apply` / `check`, 1x | 1.5 | 1.18 [1.17, 1.19] met | 1.17 [1.16, 1.18] met |
| declaration view minus `fmt --check`, ms, 16x | 2.0 | 1.50 [-1.53, 3.99] inconclusive | -2.47 [-8.61, 2.51] inconclusive |
| declaration view minus `fmt --check`, ms, 1x | 2.0 | -0.43 [-0.72, -0.05] met | -1.40 [-3.92, 1.47] met |
| `view`, 16x / 1x | 20.0 | 4.64 [3.98, 5.19] met | 2.65 [2.36, 3.26] met |
| `view` minus `fmt --check`, ms, 16x | 2.0 | 0.07 [-3.14, 3.10] inconclusive | -0.79 [-5.92, 3.04] inconclusive |
| `view` minus `fmt --check`, ms, 1x | 2.0 | -0.54 [-0.76, -0.03] met | -0.32 [-2.65, 2.38] inconclusive |

Review found that the harness of both campaigns took the first response of `apply` as its oracle and only looked for `"status":"applied"`. It now works out the expected source and digests itself and checks the views. Run once for the outputs alone on the same fixtures, the tool passes; the campaigns were not repeated. The binary checked is not the measured one: besides a source comment, it links the compiler crates merged from `main` after the campaigns.

The harness still has one limit: for the localized view it accepts any contiguous run of the file's lines, so it does not establish that the declaration shown is the one requested. A separate check on the same fixtures, outside any timing, required exactly the requested function with its margins.

**Not met on the 12,801-line file:**

- Peak memory, first campaign: 1.54x, **budget exceeded**.
- Peak memory, second campaign: 1.51x, **inconclusive**.
- Time of `apply`: **inconclusive** in both.

These exceptions were accepted on 2027-01-01. The limit stays at 1.5x, and neither budget is reported as met. The excess is about 1 MiB. The peak is reached in `analyze`, `lower` and `emit`, over what the two indexes of the frames leave behind. Every other measure is met or, on a loaded host, inconclusive. The limits are unchanged.

The first implementation was 57 ms and 2.59x over on that file. What brought it down: laying out one declaration, not the file; finding comment owners once; dropping the indexes before `check`.

**Textual preservation**, checked apart from the syntax tree: `bytes_outside_the_operation_are_preserved_in_any_layout` works out each operation's allowed range from the node alone, over every source of at most 200 lines as written, with loose spacing, and with tabs and CRLF. Over 6,384 applied operations:

- `replace` leaves every byte before and after the node.
- `insert` leaves the whole original, cut at one point.
- `delete` takes one stretch inside the node's lines and those of the comments above it, holding nothing else but space, comments and, for a field, its comma.
- The only other byte ever added is the field comma, each time listed in `adjustments` at the end of the anchor.

A unit inside a replaced one is part of the replaced range: it is laid out with it.

## 16. Restrictions and recorded future work

**Current restrictions**, not to be widened in AI-5.2b:

- One file, without `import`.
- Untrusted input is not supported (#139).
- A file with a comment inside a string interpolation is refused (#218).
- Diagnostics are not the CLI's: `edit.check_failed` carries stage, message and position, without `semantic.*` codes.

**Handles, future optimization, not implemented:**

- Resolve the kind from the snapshot instead of receiving it.
- Evaluate the kind as an optional precondition.
- Compare ids alone, abbreviated kinds and full kinds.
- Measure the total cost per task, not only the size of the view.
