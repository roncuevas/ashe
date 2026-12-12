# Initial lexer slice

The first lexer recognizes the tokens needed for the initial program shape: `fn`, `const`, `var`, `return`, `true`, `false`, and `nil`; ASCII identifiers; decimal integer and fractional literals; quoted strings; braces, parentheses, commas, colons, dots, assignment and basic arithmetic operators; and the function arrow `->`. `//` begins a line comment. Tokens carry half-open byte spans, and lexical errors include one-based line and column positions.

This inventory is an implementation slice, not a finalized language grammar. In particular, string tokens preserve their complete quoted source as opaque text. Backslash and the following character are treated as one lexical unit only to find the closing quote; escape and interpolation semantics remain open. Identifiers are ASCII-only for now. Exponents, multiline strings, and operators beyond this slice are not recognized yet.

Run the lexer tests with:

```sh
cargo test -p ashe-lexer
```
