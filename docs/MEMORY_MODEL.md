# Memory model: ownership, borrowing, copying

## Design objective
Ashe intends to provide deterministic memory management and statically checked memory safety without a tracing garbage collector. The intended model is inspired by Rust, with more descriptive syntax.

## Confirmed parameter modes

| Syntax | Meaning | Ownership transfer | Mutation |
|---|---|---:|---|
| `value: T` | Immutable borrow by default | No | No |
| `value: borrow T` | Explicit immutable borrow | No | No |
| `value: borrow mutable T` | Exclusive mutable borrow | No | Yes, through this borrow |
| `value: own T` | Takes ownership | Yes | If type permits |
| `value: copy T` | Receives an independent copy | No transfer of original | Independent value |

Examples:

```ashe
fn inspect(user: User) {
    // Immutable borrow by default.
}

fn inspectExplicitly(user: borrow User) {
    // Same borrowing intent, written explicitly.
}

fn update(user: borrow mutable User) {
    // Exclusive mutable access.
}

fn store(user: own User) {
    // Ownership moves into this function.
}

fn duplicate(user: copy User) {
    // Requires a type that supports copying.
}
```

## Rules
- Every owned value has one owner.
- Moving ownership does not copy the value.
- The previous owner may not use a moved value.
- Immutable borrows may coexist.
- Mutable borrowing is exclusive with incompatible borrows.
- Borrow lifetimes are checked by the compiler.
- Lifetimes should be inferred when possible.
- Destruction is deterministic when the owning lifetime ends.
- `copy` is only legal for types that support copying.
- Do not assume that `copy` means deep copy.
- The user explicitly does not want `&` / `&mut` borrowing syntax.

## Provisional collection direction
- `Array<T>` has value semantics: copying an array produces an independently mutable value.
- Copy-on-write is the provisional optimization: copies may share storage until a write requires unique storage. Storage sharing must not be observable.
- This direction applies only to `Array<T>`; `Set` and `Dictionary` copying remains open.
- The current compiler does not implement this behavior: arrays use heap-backed read-only storage and may be returned; a process-level registry frees their buffers after `main` returns. This does not yet implement value-copy semantics, and loop allocations remain live until exit. Do not enable mutation until uniqueness checks, ownership transfer, and deterministic release at value-lifetime boundaries are implemented together.
- This direction draws on Swift `Array`'s documented copy-on-write implementation, Rust `Vec`'s owned allocation and deep `Clone`, and Mojo's explicit copy/move lifecycle concepts. Ashe keeps the value behavior visible and leaves the optimization internal. The design does not yet select atomic reference counting or promise concurrent mutation.

## Not yet decided
- Exact lifetime annotation syntax.
- Copy-on-write and reference-counting policy beyond `Array<T>`, including atomicity for future concurrency.
- How class/reference identity is managed.
- Cycle prevention/handling for shared references.
- Exact semantics of closure captures.
- Whether and how interior mutability is represented.
- Exact interaction between ownership and foreign-language boundaries.

## Implementation warning
Do not attempt a complete borrow checker as part of the first lexer/parser milestone. Preserve enough structure in the AST and semantic IR to add ownership analysis later.
