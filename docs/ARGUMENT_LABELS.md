# Function argument labels

Argument labels are part of Ashe's confirmed function-call design. They make call sites descriptive while keeping existing positional calls source-compatible.

## Declaration rules

The existing `name: Type` form keeps its current meaning: `name` is the local parameter name and the external label is omitted. A declaration can provide an external label separately, or explicitly omit it with `_`:

```ashe
fn move(from source: Int, to destination: Int) { }
fn log(_ message: String, at level: Int) { }
fn add(left: Int, right: Int) -> Int { return left + right }
```

At a call site, every parameter must follow its declared label. Omitted-label parameters are positional; labeled parameters use `label: value`:

```ashe
move(from: 2, to: 5)
log("started", at: 2)
add(2, 3) // Existing syntax remains valid.
```

Labels and internal names are independent and may be mixed in any parameter list. The parser and type checker support labels on ordinary and generic function calls, including generic functions constrained by `Equatable` and user protocols. Labels do not change a parameter's type, ownership, or borrowing rules. In v0.3, `own` supports whole-local transfer to calls and returns, moved/maybe-moved diagnostics, reassignment of moved `var` bindings, conditional drop flags, and callee cleanup for the tested subset. `borrow mutable` supports exclusive whole-`var` binding borrows, caller-visible mutation and reborrowing; overlapping call arguments and immutable/non-place arguments are diagnosed. `copy` is implemented for structurally `Copyable` current types, including generic `T: Copyable`, with caller-preserving call retains and callee cleanup; tested arrays and nested struct arrays retain independent copy-on-write behavior. Mutable field/index places and partial field/index moves remain rejected. Full v0.3 status and coverage limits are recorded in [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md). A missing, unexpected, or out-of-order label is a source-located compile-time diagnostic.

```ashe
fn same<T: Equatable>(lhs left: borrow T, rhs right: borrow T) -> Bool {
    return left == right
}

fn store(_ destination: own Buffer, with source: borrow Buffer) { }
```

## Defaults and source compatibility

To preserve the current language, a parameter without an explicit external name defaults to `_` (no call-site label), even when its internal name is present. This differs from Swift's same-name default. Write the external label explicitly when callers should use one. `_ internalName: Type` is an explicit spelling of the same unlabeled rule.

## Overloads

Overload identity uses the function's base name, parameter count, ordered external-label sequence, and parameter types. Internal names, return types, ownership modes, generic constraints, and inferred return types do not distinguish overloads. Overloads may differ by label sequence or parameter types. Calls first match the base name, arity, and labels, then resolve by argument types and generic inference; no unique viable candidate is an ambiguity diagnostic. Duplicate signatures are rejected. The overload policy is confirmed, but function overloading is not implemented yet. Until overload resolution exists, Ashe rejects any repeated function base name. Named struct initialization keeps its existing `Type(field: value)` form; when a declared struct and function share a name, that form denotes the struct initializer.

## Runtime and language bindings

Labels are erased by typed-IR lowering after semantic checking. They do not add runtime values, alter parameter order, or change the native calling convention. Swift bindings can preserve labels directly. Kotlin source wrappers can expose parameter names and map calls to Ashe's positional ABI; JVM/Java callers still use positional calls because Java interop does not provide Kotlin's named-argument syntax. Ashe requires declaration order even though Kotlin named calls may reorder arguments. Future overloads that collide after JVM type erasure need distinct generated bridge names or a binding diagnostic. These are source-level call conventions, not ABI symbols.
