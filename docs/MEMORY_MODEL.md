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
- The read-only compiler slice implements retains at array-containing value-copy boundaries and drops at normal lexical exits, returns, loop control, `try` error routes, and reassignment of owned bindings or aggregate members. Typed IR carries each return's drops and records the active local drops on each `try`; LLVM evaluates a return value before releasing its locals and emits error cleanup before propagation or entering `catch`. Drop glue recursively handles arrays in tuples, structs, optionals, and enum payloads. The process-level registry remains a safety net for temporary values and ownership cases that are not yet explicit. Do not enable element mutation until those cases and uniqueness checks are covered together with ownership transfer and deterministic release.
- Provisional implementation policy: each array buffer has a reference count; copying a value retains every nested array buffer, mutation checks uniqueness and detaches shared storage, and scope exit releases owned buffers recursively. Returning a value transfers ownership; default parameters remain immutable borrows, so an escaping return must acquire ownership before the caller's scope ends. Apply the same retain/release rules to arrays nested in tuples, structs, optionals, and enum payloads.
- Reference counts are non-atomic while the runtime has no cross-thread array sharing. Revisit this before adding threads, actors, or any `Sendable` array guarantee. This is an internal implementation choice, not observable array identity.
- The first mutation slice is provisionally limited to replacing an existing element through a mutable `var` root. Array length does not change in that slice; growth operations can be added through the standard library later. Bounds failures use the existing `BoundsError` model and must follow `try`/`throws` handling on every exit path.
- This direction draws on Swift `Array`'s documented copy-on-write implementation, Rust `Vec`'s owned allocation and deep `Clone`, and Mojo's explicit copy/move lifecycle concepts. Ashe keeps the value behavior visible and leaves the optimization internal.

### Array lifecycle implementation boundary
- Keep ownership decisions in typed Ashe IR, independent of LLVM. The IR must make array-containing copies, ownership transfers, and drops explicit so the backend cannot infer different semantics from syntax.
- Retain array buffers at every value-copy boundary, including bindings, tuple destructuring, aggregate construction/member access, call results, and returns. A borrowed parameter stays borrowed unless its value escapes.
- Release owned locals at lexical scope exit, at each loop back-edge, while unwinding `try`/`throws` or `do/catch` paths, and when replacing owned bindings or aggregate members. Drop recursively through arrays, tuples, structs, optionals, and enum payloads. Extend this to temporary values before relying on deterministic reclamation for every expression.
- Before a subscript write, check uniqueness. If shared, allocate a detached buffer and update only the mutable root; then replace the element. Bounds errors must unwind the same owned values as other throwing operations.
- Keep element replacement as the first mutation slice. Do not enable it until lifetime tests cover copies, nested aggregates, returned arrays, branch exits, loop iterations, and handled/propagated errors.

## Not yet decided
- Exact lifetime annotation syntax.
- Atomic reference counting and cross-thread array sharing; revisit before enabling concurrent array access.
- How class/reference identity is managed.
- Cycle prevention/handling for shared references.
- Exact semantics of closure captures.
- Whether and how interior mutability is represented.
- Exact interaction between ownership and foreign-language boundaries.

## Implementation warning
Do not attempt a complete borrow checker as part of the first lexer/parser milestone. Preserve enough structure in the AST and semantic IR to add ownership analysis later.
