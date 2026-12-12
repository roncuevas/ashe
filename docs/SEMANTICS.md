# Provisional semantic slice

The current checker supports `Int`, `Float`/`Float64`, `Bool`, `Char`, and `String` names. Integer literals infer `Int`, fractional literals infer `Float64`, and Boolean and string literals infer their matching types. Arithmetic accepts matching numeric operands only. Function parameters, calls, bindings, assignments, and return values are checked; names and types are resolved across the whole file before function bodies are checked. Parameters and `const` bindings are immutable, while `var` bindings can be reassigned without changing type. `print` is treated as a built-in accepting exactly one value of any supported type and returning no value.

These rules implement a small v0.1 slice and are not a complete type-system decision. In particular, integer widths/overflow, numeric conversions, optional and `nil` typing, inferred function returns, and the exact standard-library signature of `print` remain open. Functions without an explicit return type are treated as returning no value; a value-returning function must end with a value `return` in this control-flow-free slice.

Run semantic and frontend tests with:

```sh
cargo test -p ashe-semantics
```
