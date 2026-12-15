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
- Dynamic `String` values use an internal reference-counted descriptor so aliases, returned values, optionals, strings nested in aggregates, and caught error messages can be released deterministically. The internal throwing-call ABI transfers a string descriptor on failure; dynamic descriptors transfer ownership through propagation, and a `catch` binding releases them at scope exit or on early control-flow exits. Static enum descriptions use the non-released sentinel descriptor. Built-in static error text is copied into a dynamic descriptor before it enters that ABI. Wrapping borrowed C text copies it; temporary `asprintf` buffers are freed after wrapping. String contents are immutable; literals use static storage and are never freed. This is an implementation detail, not a promise of shared identity or thread-safe sharing. Reference counts are currently non-atomic; revisit before concurrent string sharing is supported.
- `Array<T>` has value semantics: copying an array produces an independently mutable value.
- Copy-on-write is the provisional optimization: copies may share storage until a write requires unique storage. Storage sharing must not be observable.
- This direction applies only to `Array<T>`; `Set` and `Dictionary` copying remains open.
- The compiler implements retains at array-containing value-copy boundaries and drops at normal lexical exits, returns, loop control, `try` error routes, reassignment of owned bindings or aggregate members, discarded owned expression results and destructuring pattern entries, owned array temporaries after reading `.count` or formatting them for `print`/interpolation, owned array-containing call arguments after calls or along errors while evaluating later arguments, and owned struct/tuple/subscript bases after retaining any array-backed field or element. A subscript read from a borrowed base remains borrowed and does not retain the element; a retain occurs only when that value crosses into an owned context. While constructing arrays, tuples, structs, and enum cases, it records owned children and drops them if evaluating a later child throws; array elements are evaluated before allocating the final buffer. It releases owned optional values on both `??`/`otherwise` and `if let` branches, drops owned enum temporaries handled by wildcard switch branches, transfers payloads from owned enum temporaries into `case` bindings and drops those owners when a `try` in the case body throws; it also tracks subscript bases before evaluating an index that may throw. Typed IR carries each return's drops and records the active local drops on each throwing operation; LLVM evaluates a return value before releasing its locals and emits error cleanup before propagation or entering `catch`. Drop glue recursively handles arrays in tuples, structs, optionals, and enum payloads. The process-level registry remains a safety net for other temporaries used inside larger expressions and ownership cases that are not yet explicit.
- String interpolation used as a value evaluates embedded expressions from left to right before opening its formatting stream. Owned values remain in the active error-cleanup scope while later expressions run, so a thrown error cannot strand the stream or earlier values.
- Tuple destructuring extracts every field, transfers named children into their bindings, and recursively drops owned fields selected by `_`.
- Provisional implementation policy: each array buffer has a reference count; copying a value retains every nested array buffer, mutation checks uniqueness and detaches shared storage, and scope exit releases owned buffers recursively. Returning a value transfers ownership; default parameters remain immutable borrows, so an escaping return must acquire ownership before the caller's scope ends. Apply the same retain/release rules to arrays nested in tuples, structs, optionals, and enum payloads.
- Array iteration retains its source as a snapshot before entering the loop. Each immutable loop binding points to the corresponding element in that snapshot; mutating the original array uses copy-on-write and cannot invalidate the borrowed element. Return, propagation out of the loop, and `break` release the snapshot. An error caught inside the loop preserves it, and `continue` keeps it alive for the next element.
- String iteration retains its source descriptor for the loop snapshot and decodes each valid UTF-8 scalar into an immutable `Char` binding. Reassigning the source binding cannot change the snapshot; every normal or early exit releases the retained descriptor.
- Reference counts are non-atomic while the runtime has no cross-thread array sharing. Revisit this before adding threads, actors, or any `Sendable` array guarantee. This is an internal implementation choice, not observable array identity.
- The initial replacement slice uses `try values[index] = replacement` on a mutable `var` root and preserves array length. A later provisional slice adds `values.append(value)` on the same local root. Storage keeps a hidden capacity in its allocation header, begins with capacity for up to four elements, and doubles when full. Unique buffers with room append in place; shared buffers detach and retain nested values, while growth of a unique buffer transfers existing elements without retaining them. `append` has no recoverable error; unrepresentable payload/header sizes and allocation failure use the existing abort policy. Array literal allocation, append growth, and copy-on-write detachment check size multiplication and header addition before calling `malloc`. The backend computes the ABI layout for the supported 64-bit targets and rejects an array element type larger than `i64::MAX` before emitting allocation code; runtime checks still protect count multiplication and header addition. Subscript bounds failures use `BoundsError` and must follow `try`/`throws` handling on every exit path.
- This direction draws on Swift `Array`'s documented copy-on-write implementation, Rust `Vec`'s owned allocation and deep `Clone`, and Mojo's explicit copy/move lifecycle concepts. Ashe keeps the value behavior visible and leaves the optimization internal.

### Array lifecycle implementation boundary
- Keep ownership decisions in typed Ashe IR, independent of LLVM. The IR must make array-containing copies, ownership transfers, and drops explicit so the backend cannot infer different semantics from syntax.
- Retain array buffers at every value-copy boundary, including bindings, tuple destructuring, aggregate construction/member access, call results, and returns. A borrowed parameter stays borrowed unless its value escapes.
- Release owned locals at lexical scope exit, at each loop back-edge, while unwinding `try`/`throws` or `do/catch` paths, and when replacing owned bindings or aggregate members. Discarded owned expression results and `_` pattern entries are released; owned arrays are released after extracting `.count` or formatting them, call arguments are released after calls and on errors during later argument evaluation, owned aggregate children are released if a later child throws, and owned aggregates/bases are released after retaining any array-backed field or element. Optional and wildcard branches release unused owned aggregates, and subscript bases are covered while evaluating a potentially throwing index. Drop recursively through arrays, tuples, structs, optionals, and enum payloads. Extend cleanup to other temporaries used inside larger expressions before relying on deterministic reclamation for every expression.
- Before a subscript write, check uniqueness. If shared, allocate a detached buffer, retain nested values, release the old root's ownership, and update only the mutable root; then release the replaced element and transfer the new value into the slot. Bounds errors unwind active locals and owned replacement temporaries through the existing `try`/`throws` routes.
- Element replacement and append are provisional mutation slices. Runtime tests cover copied arrays, nested arrays and structs, unique repeated writes, returned arrays, branch and loop writes, append growth, borrowed and owned nested elements, and handled or propagated bounds errors. Broader temporary-expression lifecycle work and cross-thread safety remain required before deterministic release or copy-on-write are stable language guarantees.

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
