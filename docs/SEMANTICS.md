# Provisional semantic slice

The current checker supports `Int`, `Float`/`Float64`, `Bool`, `Char`, and `String` names. Integer literals infer `Int`, fractional literals infer `Float64`, and Boolean and string literals infer their matching types. Arithmetic accepts matching numeric operands only. Function parameters, calls, bindings, assignments, and return values are checked; names and types are resolved across the whole file before function bodies are checked. Parameters and `const` bindings are immutable, while `var` bindings can be reassigned without changing type. `print` is treated as a built-in accepting exactly one value of any supported type and returning no value.

This implementation supports `T?`, contextual `nil` for optional annotations, and `??` when the fallback matches the wrapped type. `if let` exposes an immutable unwrapped binding only in its true branch; `if` and `while` conditions require `Bool`. Each control-flow body is checked in an isolated block scope. Optional chaining and optional nesting syntax are deferred. Functions without an explicit return type are treated as returning no value; return completeness through conditional branches is not yet analyzed.

Run semantic and frontend tests with:

```sh
cargo test -p ashe-semantics
```
