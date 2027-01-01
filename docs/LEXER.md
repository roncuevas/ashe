# Initial lexer slice

The lexer recognizes `fn`, `enum`, `struct`, `case`, `switch`, `const`, `var`, `return`, `if`, `else`, `otherwise`, `while`, `for`, `in`, `break`, `continue`, `true`, `false`, `nil`, and `or`; ASCII identifiers; decimal integer and fractional literals; quoted strings and single-quoted character literals; braces, parentheses, brackets, commas, colons, dots, assignment, `?`, `??`, integer range operators (`..<`, `...`), arithmetic operators, comparison operators (`==`, `!=`, `<`, `<=`, `>`, `>=`), bitwise operators (`&`, `|`, `^`, `~`), shift operators (`<<`, `>>`), and logical operators (`!`, `&&`, `||`); and the function arrow `->`. A `>>` token is split by the parser when a nested generic list closes on it. `let` is an ordinary identifier, not a reserved word; optional binding is spelled `if const name = value`. `otherwise` and `??` produce the same nil-coalescing token; `or` and `||` are logical OR. A `|` immediately followed by `|` is `||`, and a `&` immediately followed by `&` is `&&`; a lone `&` or `|` is the bitwise operator. A number immediately following a member dot is tokenized as an integer tuple index, so chained accesses such as `pair.0.1` remain distinct from a fractional literal such as `0.1`. `//` begins a line comment. String contents remain in a single token while the lexer tracks quotes and balanced parentheses inside `\(...)` interpolations. `default` remains an ordinary identifier token and is contextual only when parsed as a switch branch. Tokens carry half-open byte spans, and lexical errors include one-based line and column positions.

This inventory is an implementation slice, not a finalized language grammar. String and character escapes and interpolation structure are decoded by the parser after lexing. Triple-quoted strings may span lines; ordinary quoted strings may not. Identifiers are ASCII-only for now. Exponents and operators beyond this slice are not recognized yet.

Run the lexer tests with:

```sh
cargo test -p ashe-lexer
```

## Lossless view

`lex_lossless(source)` accounts for every byte (AI-4A, [design](AI_NATIVE_AI4_DESIGN.md)). It returns consecutive, non-empty pieces that start at 0 and end at the source's length, so their texts in order are the source. A piece is a token of `lex`, whitespace, one line break (`\n` or `\r\n`), a `//` comment, or the bytes of a lexical error. It works on valid and invalid input; `errors()` returns what `lex` would.

- Pieces hold spans, not text: the view borrows the source.
- A literal is one piece, with delimiters, escapes and interpolations as written. A comment inside an interpolation is part of that literal.
- A `\r` before a line break belongs to the line break. A lone `\r` is whitespace, and part of a comment it does not end, as in `lex`.
- `lex` does no work for the view: it is built from the tokens and errors afterwards, and there is one lexer.

This is textual reversibility only, not a statement about meaning. It is not a syntax tree: it does not attach comments to declarations or say which bytes belong to a node.

```rust
let view = ashe_lexer::lex_lossless(source);
let rebuilt: String = view.pieces().iter().filter_map(|p| view.text(p.span)).collect();
assert_eq!(rebuilt, source);
```

## Approved, not implemented: line breaks and `$n`

Decided on 2027-01-01 (#241): tokens will record a preceding line break, and `$n` will be a
token ([`CORE_EXPRESSIONS_DESIGN.md`](CORE_EXPRESSIONS_DESIGN.md)). Today `$` is a lexical
error.
