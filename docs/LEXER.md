# Initial lexer slice

The lexer recognizes `fn`, `enum`, `struct`, `case`, `switch`, `const`, `var`, `return`, `if`, `else`, `otherwise`, `while`, `for`, `in`, `break`, `continue`, `true`, `false`, `nil`, and `or`; ASCII identifiers; decimal integer and fractional literals; quoted strings and single-quoted character literals; braces, parentheses, brackets, commas, colons, dots, assignment, `?`, `??`, integer range operators (`..<`, `...`), arithmetic operators, comparison operators (`==`, `!=`, `<`, `<=`, `>`, `>=`), bitwise operators (`&`, `|`, `^`, `~`), shift operators (`<<`, `>>`), and logical operators (`!`, `&&`, `||`); and the function arrow `->`. A `>>` token is split by the parser when a nested generic list closes on it. `let` is an ordinary identifier, not a reserved word; optional binding is spelled `if const name = value`. `otherwise` and `??` produce the same nil-coalescing token; `or` and `||` are logical OR. A `|` immediately followed by `|` is `||`, and a `&` immediately followed by `&` is `&&`; a lone `&` or `|` is the bitwise operator. A number immediately following a member dot is tokenized as an integer tuple index, so chained accesses such as `pair.0.1` remain distinct from a fractional literal such as `0.1`. `//` begins a line comment. String contents remain in a single token while the lexer tracks quotes and balanced parentheses inside `\(...)` interpolations. `default` remains an ordinary identifier token and is contextual only when parsed as a switch branch. Tokens carry half-open byte spans, and lexical errors include one-based line and column positions.

This inventory is an implementation slice, not a finalized language grammar. String and character escapes and interpolation structure are decoded by the parser after lexing. Triple-quoted strings may span lines; ordinary quoted strings may not. Identifiers are ASCII-only for now. Exponents and operators beyond this slice are not recognized yet.

Run the lexer tests with:

```sh
cargo test -p ashe-lexer
```
