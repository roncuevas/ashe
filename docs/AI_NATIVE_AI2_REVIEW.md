# AI-2: review of `ashe-query`

Reviewed at `6f880d1` (2026-12-28), after slice 2c. It reports; it changes no code. Probes ran on macOS ARM64, Release, on a shared host. A probe that found nothing is not a proof that nothing is there.

## Architecture

`ashe-query` (about 1,900 lines) answers `symbols`, `references` and `types` from the loader, the resolver and the analyzer. It decides no meaning of its own, and `scripts/check_architecture.py` keeps it away from IR and code generation. No compiler crate depends on it.

What a second consumer (AI-3, later MCP or LSP) would meet:

| # | Debt | Effect | Needed by |
|---|---|---|---|
| A1 | Discovery of generated modules lives in `ashe-cli`; queries receive it as a callback | A consumer outside the CLI cannot answer as the CLI does for packages with bridges or bindings | AI-8 |
| A2 | JSON schemas and the mapping of errors to diagnostics live in `ashe-cli` | A second adapter would duplicate them | AI-8 |
| A3 | Every call loads, resolves and analyzes from scratch; there is no snapshot to ask twice | A consumer needing several facts pays the analysis each time, and could mix two versions of a file | AI-3 |
| A4 | One `QueryError` for all queries; each command has `unreachable!` arms for the others' variants | A new variant touches every command | - |

## Determinism

Ordered output comes from `BTreeMap`/`BTreeSet` or from sorting on unique keys; the one `HashMap` iteration that reaches output (`types`) is sorted by range. Sixty runs of one failing program gave identical bytes for `symbols` and `types`. Analyzer diagnostics were probed with that program only.

## Performance

- The cost of a query is dominated by loading and analysis, which it shares with `check`.
- Output is unbounded: 100,000 statements (1.3 MB of source) give 40 MB from `types`. Peak RSS was 173 MiB against 166 MiB for `symbols`; `--limit` shortens the output, not the analysis.
- 800 nested struct literals took 0.19 s in each of the three queries, growing faster than linearly from 100; `symbols` does the same, so it is not the queries' own work. The cause was not profiled.
- `check` on the large fixture uses about 0.45 MiB more since 2c, about 0.3 of it from recording repeated typing for a debug assertion (section 9 of the [2c design](AI_NATIVE_AI2_SLICE2C_DESIGN.md)).
- Name ranges are found by lexing reference spans again; name spans belong to a future syntax tree (AI-4).

## Security

Holds, by reading the code:

- Queries write nothing and ignore `Package.lock`. Discovery of generated modules reads recipes and files and starts no process; Cargo runs only in the build commands.
- `Sources/` must resolve strictly inside its package (#135), and linked files and directories inside it are skipped.

Does not hold, and blocks exposure beyond a local user who chose the package:

- **No allowed roots.** A relative dependency path leads outside the package: a probe answered from a file two levels above it and returned its SHA-256. Tracked in #102.
- **No resource limits** on files, sizes, dependency graph, time, memory or output.
- **Crash on deep nesting**, a stack overflow that no handler can catch (#139).
- Queries rest on `expect` and indexing over resolver and analyzer invariants. A broken invariant ends the process, so a server needs a process boundary.
- Names, signatures and file names come from the queried repository. An agent must treat every string of a response as untrusted data, not instructions.
- Diagnostics can print internal names (`__ashe…`); query results do not.

## Dependencies

Eight workspace crates counting itself, and `sha2` with its own dependencies (nine external crates in all), used only for file digests. No async runtime, network, model or provider.

## Order proposed

1. A3 with AI-3, which needs it.
2. #139 before any server, being also a defect of the compiler.
3. #102, resource limits, A1 and A2 as the gate of AI-8. The limits are listed in the [AI-3 design](AI_NATIVE_AI3_DESIGN.md#before-mcp-not-part-of-ai-3).
