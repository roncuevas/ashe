# Provisional parser slice

The parser currently accepts a deliberately small grammar: top-level function declarations with simple typed parameters and optional simple return types; blocks; `const`/`var` bindings with required initializers; direct-name assignment statements; `return`; expression statements; literals, identifiers, grouping, function calls, unary `+`/`-`, and arithmetic `*`/`/` before `+`/`-`.

This is an implementation slice, not a final grammar. Type syntax is limited to one identifier. Bindings require an initializer. Assignments currently target only a simple identifier. `return` without a value is accepted only immediately before a binding, another `return`, or the end of its block. The parser reports the first syntax error; recovery, comparisons, and interpolation parsing remain future work. The parser also accepts `if`/`else`, `if let`, `while`, optional type suffixes (`T?`), and nil coalescing (`??`).

The AST crate does not depend on the lexer or LLVM. The parser depends on the AST and lexer crates; it preserves source spans and returns lexical or source-located syntax errors.
