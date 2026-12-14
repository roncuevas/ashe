# Initial lexer slice

The lexer recognizes `fn`, `const`, `var`, `return`, `if`, `let`, `else`, `while`, `for`, `in`, `true`, `false`, and `nil`; ASCII identifiers; decimal integer and fractional literals; quoted strings and single-quoted character literals; braces, parentheses, brackets, commas, colons, dots, assignment, `?`, `??`, integer range operators (`..<`, `...`), arithmetic operators, and comparison operators (`==`, `!=`, `<`, `<=`, `>`, `>=`); and the function arrow `->`. `//` begins a line comment. String contents remain in a single token while the lexer tracks quotes and balanced parentheses inside `\(...)` interpolations. Tokens carry half-open byte spans, and lexical errors include one-based line and column positions.

This inventory is an implementation slice, not a finalized language grammar. String and character escapes and interpolation structure are decoded by the parser after lexing. Triple-quoted strings may span lines; ordinary quoted strings may not. Identifiers are ASCII-only for now. Exponents and operators beyond this slice are not recognized yet.

Run the lexer tests with:

```sh
cargo test -p ashe-lexer
```
