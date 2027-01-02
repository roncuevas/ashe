# Representations (experimental, AI-5.2)

The bridge between Ashe tokens and human source of [`docs/AI_NATIVE_AI5_2_DESIGN.md`](../../../docs/AI_NATIVE_AI5_2_DESIGN.md) (AI-5.2a), and edits by node handle of [`docs/AI_NATIVE_AI5_2B_PROTOCOL.md`](../../../docs/AI_NATIVE_AI5_2B_PROTOCOL.md) (AI-5.2b). It is outside the compiler's workspace: `ashe` never links it, and no syntax, command or format of the product changes. And experimental agent representations of [`docs/AI_NATIVE_AI5_2C_DESIGN.md`](../../../docs/AI_NATIVE_AI5_2C_DESIGN.md): G1-complete (AI-5.2c-1) and the terminators and closing names of G1.1-E (AI-5.2c-2); no representation is selected.

```text
cargo run --manifest-path benchmarks/ai-native/representations/Cargo.toml -- print FILE.ashe
cargo run ... -- compact FILE.ashe
cargo run ... -- check ORIGINAL.ashe CONVERTED.ashe
```

- `print` writes Ashe tokens, in any layout, as human source.
- `compact` writes the same tokens and comments in the fewest bytes.
- `check` says whether two files have the same tokens, comments and comment owners, node kinds and syntax tree. `print` and `compact` run it on their own output and write nothing if it fails.

## `view` and `apply`

```text
cargo run ... -- view FILE.ashe [--declaration NAME | --node ID --digest DIGEST]
cargo run ... -- apply FILE.ashe REQUEST.json|-
```

- `view` writes `file:` and `digest:`, then each line as its handles (`#id:kind`), a tab and the original line. `NAME` is a top-level declaration or `Type.member`.
- `apply` reads a version 1 request with `replace`, `insert` and `delete`, and writes the JSON response. It never writes `FILE`: the new text is in the response, and only when every check passes. A rejection exits 1.

Limits: one file without `import`; 1 to 64 operations; a file with a comment inside a string interpolation is refused (#218); untrusted input is not safe (#139); diagnostics carry no `semantic.*` code, unlike the CLI's; inserted lines are indented with the anchor's indentation and, inside a new block, with four spaces even in a file that uses tabs.

## Agent forms

```text
cargo run ... -- encode FILE.ashe [--ends] [--closers]
cargo run ... -- decode FILE.g1c [--ends] [--closers]
cargo run ... -- check-agent FILE.g1c [--ends] [--closers]
cargo run ... -- check-source FILE.ashe
```

Without flags the form is G1-complete. `--ends` ends every statement that does not end with a block with `;`; `--closers` closes each top-level declaration that has a body with its name (`}parse`); both together are G1.1-E. A text is read with the flags it was written with.

- `encode` writes the canonical agent text, only if decoding it gives the same tokens, comments, nodes and syntax tree.
- `decode` turns agent text into Ashe tokens for the existing parser and prints human source. Text that is accepted but not canonical is reported on stderr.
- `check-agent` runs the steps of `ashe check`, each error at its line and column of the agent text. `check-source` is the same for Ashe source, without the decoder. With `--no-emit`, both stop before code generation, which is what C10 measures.

The grammar is sections 3.2 and 3.3 of the design with the departures of its sections 10 and 11. The shared state is `src/g1c.rs`, the reading (`decode` with the place of each token, `check_agent`) `src/codec.rs` and the canonical text `src/encode.rs`. `instructions.py` holds the instructions whose tokens are counted. Agent text is not trusted input (#139).

## Layout policy of `print`

- One line for each statement, member and declaration; the braces of a body on their own lines. Short blocks are always broken. An empty body stays `{}`, and a protocol requirement keeps `{ get }` on its line.
- The declaration after `@export(...)` starts a new line.
- One empty line between top-level declarations, none between imports. Empty lines beside comments are kept, since they decide whose a comment is; all others are lost.
- A comment stays between the same two tokens, on its own line or at the end of one.
- Indentation, spaces and trailing commas are those of `ashe fmt`, whose policy is unchanged. Long lines are left alone.

Token equivalence is what a conversion guarantees. It is **not** textual reversibility: the author's layout is not recovered. An optional trailing comma may appear or go.

## Refused

A source that does not lex or parse; a comment inside a string interpolation ([#218](https://github.com/roncuevas/ashe/issues/218)); brackets nested more than 64 deep; anything `ashe fmt` refuses. The nesting bound does not make this safe for untrusted input: [#139](https://github.com/roncuevas/ashe/issues/139) still applies.

## Upkeep with the language

The line rule is an exhaustive match over `NodeKind`, and the coverage test lists every `NodeKind` and `TokenKind` the same way: a new kind does not compile until it has a rule, and the test fails until `tests/cases.ashe` uses it.

## Checks

```text
cargo test --manifest-path benchmarks/ai-native/representations/Cargo.toml --locked
ASHE=$PWD/target/release/ashe cargo test --manifest-path benchmarks/ai-native/representations/Cargo.toml --locked --lib -- --ignored parity
cargo run --release --manifest-path benchmarks/ai-native/representations/Cargo.toml --example mutations
cargo build --release --manifest-path benchmarks/ai-native/representations/Cargo.toml --bins --examples
python3 benchmarks/ai-native/representations/measure_codec.py --tool benchmarks/ai-native/representations/target/release/ashe-representations --output OUT.json
python3 benchmarks/ai-native/representations/measure_edit.py --ashe target/release/ashe --tool benchmarks/ai-native/representations/target/release/ashe-representations --output OUT.json
python3 benchmarks/ai-native/representations/measure.py --ashe target/release/ashe --tool benchmarks/ai-native/representations/target/release/ashe-representations --output OUT.json
```
