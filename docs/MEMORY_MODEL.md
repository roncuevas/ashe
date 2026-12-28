# Memory model: ownership, borrowing, copying

**v0.1 closure boundary (2026-12-16):** the currently supported temporary/drop paths are audited in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md). Ordinary executables do not emit the process-wide allocation registry or an exit sweep; both exist only in sanitizer instrumentation. V0.1 claims correctness only for its documented finite feature subset. General move/borrow/lifetime checking is v0.3 work.

## Design objective
Ashe intends to provide deterministic memory management and statically checked memory safety without a tracing garbage collector. The intended model is inspired by Rust, with more descriptive syntax.

### Owner-approved resource direction (design only)

The owner approved designing noncopyable resource values with deterministic destruction, conceptually separate from reference types. This does not finalize `Copyable` conformance, destructor spelling, initialization/drop semantics, or runtime behavior. Before implementation, specify moves and reassignment, destruction exactly once, partial initialization/destruction, `throw` and early exits, cancellation/suspension/taskgroups, FFI ownership, and interaction with a future `defer`. The current supported ownership snapshot below remains the implementation evidence; the proposed direction adds no current guarantee.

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

## v0.3 parameter and move contract

These are the target rules for the incremental v0.3 implementation. Code support is recorded in [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md); a rule here is not evidence that its implementation is complete.

| Parameter form | Call behavior | Access in the callee | Lifetime / cleanup |
|---|---|---|---|
| `value: T` or `value: borrow T` | Immutable borrow; the caller keeps ownership. | Read-only. | Ends when the call returns or propagates an error. It cannot escape as a stored reference. |
| `value: borrow mutable T` | Exclusive mutable borrow for the duration of the call. | Read and mutate through the parameter. | Ends when the call returns or propagates an error. It cannot escape as a stored reference. |
| `value: own T` | Transfers an owned value; a whole local binding becomes moved, while a fresh owned temporary transfers directly. | The callee owns the parameter and may transfer it onward. | The callee drops it on every exit unless it transfers it onward or returns it. A throwing call consumes the argument whether it succeeds or fails. |
| `value: copy T` | Makes an independent logical value; the caller retains its original. | The callee owns and may mutate its copy where the type permits. | The callee drops the copy on every exit. `T` must satisfy `Copyable`. |

An omitted mode means immutable borrow. Modes follow the colon and precede the type, as in `fn store(value: own User)`. Call sites do not repeat the mode; the declaration determines whether the call borrows, transfers, or copies. The existing argument label is independent of the mode.

V0.3 infers borrow regions and does not introduce explicit lifetime-name syntax. A borrow is valid only for its call or compiler-created lexical region; this stage has no first-class reference values that can be stored or returned. Returning a value read through a borrow creates an owned value using the type's normal copy/retain behavior. Immutable borrows may overlap. A mutable borrow is exclusive; a nested reborrow is allowed only while access through its parent is suspended. Potentially overlapping dynamic array indices are treated as aliases. Partial moves from fields and indexed elements are rejected in the initial v0.3 move slice.

For a call, argument expressions are evaluated left to right. A borrow established for an earlier argument remains active while later argument expressions are evaluated, through the callee's use of that argument, and until the call returns or propagates an error. A later argument cannot move or mutate an overlapping root during that interval. The current checker uses supported identifier/member/subscript roots conservatively; it does not prove disjoint fields or dynamic indices. `copy` creates a separate value and does not extend a borrow of the original.

The compiler tracks owned places through `available`, `moved`, and `maybe moved` states. Reads, borrows, or copies from `moved`/`maybe moved` places are rejected; assigning a complete value to a mutable moved place reinitializes it. Control-flow joins combine these states conservatively. Runtime drop flags are emitted only for owned places whose state can vary along control flow, and drops clear the flag before invoking recursive drop glue.

**Implementation snapshot (2026-12-16):** the initial v0.3 slice implements `own` parameters, whole-binding transfer to owned calls and returns, source-located use-after-move/maybe-moved diagnostics, rejection of borrowed-source and partial moves, reinitialization of moved `var` bindings, and conditional cleanup for the tested managed-value paths. `borrow mutable` supports whole `var` bindings, caller-visible struct/array mutation, reborrowing, and rejection of overlapping call arguments. Mutable field/index places are rejected rather than assumed disjoint. The initial `copy` slice implements structural `Copyable` checks for current scalar and aggregate types, generic `T: Copyable` constraints, owned/mutable callee parameters, caller-preserving retains at call boundaries, forwarding into `own`, reassignment and return of copied parameters, and cleanup on normal and tested throwing paths. Runtime coverage includes `Array<String>` and a struct containing an array, exercising copy-on-write independence under ASan/UBSan. This does not establish every matrix cell or a v0.3 release decision; see [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md) for evidence and limits.

`Copyable` is structural for the current value types: scalar values and immutable `String` are copyable; `Array<T>` is copyable when `T` is copyable and keeps independent value semantics through copy-on-write; optionals, tuples, structs, and enums are copyable when all stored payloads are. This does not define future class identity, interior mutability, or shared-reference copy behavior. Atomic reference counts and cross-thread sharing remain outside v0.3 unless the concurrency scope is explicitly added.

## Provisional collection direction
- Dynamic `String` values use an internal reference-counted descriptor so aliases, returned values, optionals, strings nested in aggregates, and caught error messages can be released deterministically. The internal throwing-call ABI transfers a string descriptor on failure; dynamic descriptors transfer ownership through propagation, and a `catch` binding releases them at scope exit or on early control-flow exits. Static enum descriptions use the non-released sentinel descriptor. Built-in static error text is copied into a dynamic descriptor before it enters that ABI. Wrapping borrowed C text copies it; temporary `asprintf` buffers are freed after wrapping. String contents are immutable; literals use static storage and are never freed. This is an implementation detail, not a promise of shared identity or thread-safe sharing. Reference counts are currently non-atomic; revisit before concurrent string sharing is supported.
- `Array<T>` has value semantics: copying an array produces an independently mutable value.
- Copy-on-write is the provisional optimization: copies may share storage until a write requires unique storage. Storage sharing must not be observable.
- This direction applies only to `Array<T>`; `Set` and `Dictionary` copying remains open.
- The compiler implements retains at array-containing value-copy boundaries and drops at normal lexical exits, returns, loop control, `try` error routes, reassignment of owned bindings or aggregate members, discarded owned expression results and destructuring pattern entries, owned array temporaries after reading `.count` or formatting them for `print`/interpolation, owned array-containing call arguments after calls or along errors while evaluating later arguments, and owned struct/tuple/subscript bases after retaining any array-backed field or element. A subscript read from a borrowed base remains borrowed and does not retain the element; a retain occurs only when that value crosses into an owned context. While constructing arrays, tuples, structs, and enum cases, it records owned children and drops them if evaluating a later child throws; array elements are evaluated before allocating the final buffer. It releases owned optional values on both `??`/`otherwise` and `if const` branches, drops owned enum temporaries handled by wildcard switch branches, transfers payloads from owned enum temporaries into `case` bindings and drops those owners when a `try` in the case body throws; it also tracks ordinary and `checkedAt` subscript bases before evaluating an index that may throw. Typed IR carries each return's drops and records the active local drops on each throwing operation; LLVM evaluates a return value before releasing its locals and emits error cleanup before propagation or entering `catch`. Drop glue recursively handles arrays in tuples, structs, optionals, and enum payloads. The finite v0.1 responsibility matrix is tracked in `OWNERSHIP_AUDIT.md`; the process-level registry is test-only instrumentation and is not a runtime safety net.
- String interpolation used as a value evaluates embedded expressions from left to right before opening its formatting stream. Owned values remain in the active error-cleanup scope while later expressions run, so a thrown error cannot strand the stream or earlier values. ASan/UBSan coverage confirms an owned `Array<String>` from an earlier interpolation is released when a later interpolation expression throws, temporary struct-field and nested-array bases are released after `.count` access (`makeBag().values.count` and `makeNestedTexts()[0].count`), and a user-defined enum error carrying a dynamic `String` is rendered and caught without live allocations, on macOS ARM64 and Fedora 44 aarch64/x86_64 Docker (x86_64 under emulation). The probe also builds both `success(String)` and `failure(BoundsError)` results with `checkedAt` as a call argument, then propagates an error from the next argument; both owned payload variants are released on the same three targets. These are selected temporary paths, not proof of complete cleanup.
- ASan/UBSan and runtime integration coverage also exercise `Array<String?>` receiving owned dynamic strings through optional lifting in `append`, copy-on-write detachment, and element replacement. The runtime assertions show the mutated array and its copy retain independent payloads; the allocation probe reports no live allocations after both arrays drop on macOS ARM64 and Fedora 44 aarch64/x86_64 Docker (x86_64 under emulation).
- The sanitizer fixture also returns both `success(String)` and `failure(BoundsError)` from a helper and passes each result with an owned `String` to a normally returning function. Clang builds and runs the sanitizer executable with both `-O0` and `-O2`. The allocation registry is empty on macOS ARM64 and Fedora 44 aarch64/x86_64 Docker (x86_64 under emulation); this covers this result-return/call-release path only.
- Tuple destructuring extracts every field, transfers named children from owned sources, and recursively drops owned fields selected by `_`. When the source is borrowed, typed IR retains it before destructuring; enum switches use the same rule so payload bindings can be dropped without consuming the original value.
- Provisional implementation policy: each array buffer has a reference count; copying a value retains every nested array buffer, mutation checks uniqueness and detaches shared storage, and scope exit releases owned buffers recursively. Returning a value transfers ownership; default parameters remain immutable borrows, so an escaping return must acquire ownership before the caller's scope ends. Apply the same retain/release rules to arrays nested in tuples, structs, optionals, and enum payloads.
- Array iteration retains its source as a snapshot before entering the loop. Each immutable loop binding points to the corresponding element in that snapshot; mutating the original array uses copy-on-write and cannot invalidate the borrowed element. Return, propagation out of the loop, and `break` release the snapshot. An error caught inside the loop preserves it, and `continue` keeps it alive for the next element.
- The ASan/UBSan fixture also iterates an owned `Array<String>` returned from `makeTexts()` and propagates an error from the loop body to an outer `catch`; the snapshot and its string elements are released before process cleanup on macOS ARM64 and Fedora 44 aarch64 Docker. This covers one owned-source error exit and does not establish exhaustive temporary cleanup.
- A companion probe catches an error inside that loop, reads the borrowed element after the catch, then exits with `break`. ASan/UBSan and the empty-allocation assertion pass on macOS ARM64 and Fedora 44 aarch64 Docker, verifying that the snapshot stays alive through a locally handled error and is released at loop exit.
- String iteration retains its source descriptor for the loop snapshot and decodes each valid UTF-8 scalar into an immutable `Char` binding. Reassigning the source binding cannot change the snapshot; every normal or early exit releases the retained descriptor.
- Reference counts are non-atomic while the runtime has no cross-thread array sharing. Revisit this before adding threads, actors, or any `Sendable` array guarantee. This is an internal implementation choice, not observable array identity.
- Array replacement uses `values[index] = replacement` on a mutable `var` root and preserves length. Ordinary reads and writes trap on invalid bounds in every profile. `checkedAt(index) -> Result<Element, BoundsError>` is the recoverable read API; checked mutation is deferred until borrow semantics support it. `values.append(value)` is also available on a mutable local root. Storage keeps hidden capacity, grows geometrically, and detaches shared buffers while retaining nested values. Allocation-size arithmetic is checked before `malloc`; allocation failure aborts.
- This direction draws on Swift `Array`'s documented copy-on-write implementation, Rust `Vec`'s owned allocation and deep `Clone`, and Mojo's explicit copy/move lifecycle concepts. Ashe keeps the value behavior visible and leaves the optimization internal.

### Array lifecycle implementation boundary
- Keep ownership decisions in typed Ashe IR, independent of LLVM. The IR must make array-containing copies, ownership transfers, and drops explicit so the backend cannot infer different semantics from syntax.
- Retain array buffers at every value-copy boundary, including bindings, tuple destructuring, aggregate construction/member access, call results, and returns. A borrowed parameter stays borrowed unless its value escapes.
- Release owned locals at lexical scope exit, at each loop back-edge, while unwinding `try`/`throws` or `do/catch` paths, and when replacing owned bindings or aggregate members. Discarded owned expression results and `_` pattern entries are released; owned arrays are released after extracting `.count` or formatting them, call arguments are released after calls and on errors during later argument evaluation, owned aggregate children are released if a later child throws, and owned aggregates/bases are released after retaining any array-backed field or element. Optional and wildcard branches release unused owned aggregates, and subscript bases are covered while evaluating a potentially throwing index. Drop recursively through arrays, tuples, structs, optionals, and enum payloads. V0.1 acceptance is bounded by the finite ownership matrix; full expression-lifetime analysis is future work and must be scoped to its roadmap stage.
- Before a subscript write, check uniqueness. If shared, allocate a detached buffer, retain nested values, release the old root's ownership, and update only the mutable root; then release the replaced element and transfer the new value into the slot. Ordinary invalid bounds must trap; recoverable read bounds errors use `checkedAt` and `Result` cleanup.
- Element replacement and append are provisional mutation slices. Runtime tests cover copied arrays, nested arrays and structs, unique repeated writes, returned arrays, branch and loop writes, append growth, borrowed and owned nested elements, and handled or propagated bounds errors. ASan/UBSan also covers an owned array temporary passed to `checkedAt` whose index throws; the generated `Result<String, BoundsError>` drop glue uses unique case/payload names and the allocation probe is empty on macOS ARM64 and Fedora 44 aarch64 Docker. Broader temporary-expression lifecycle work and cross-thread safety remain required before deterministic release or copy-on-write are stable language guarantees.
- `Array<String?>.checkedAt` now has native execution coverage for a present element, a successful `nil` element, and an out-of-bounds `failure` result. ASan/UBSan exercises all three returned `Result` variants in the allocation probe. The macOS ARM64 suite and full Fedora 44 aarch64 and x86_64 Docker scripts pass 257 workspace tests; x86_64 is emulated on an ARM64 host. This is one optional-payload combination, not a complete cleanup proof.
- The sanitizer fixture calls a generic coalescing function with a borrowed `String` fallback through both the `nil` and present-optional branches, then uses the original fallback and both returned strings. ASan/UBSan confirms the retain/drop paths leave no tracked allocations on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker; this covers that specialization only.
- `checkedAt` also returns `Result<Array<String>, BoundsError>` from a temporary nested array on both the success and bounds-failure paths. Discarding each result leaves no tracked allocations under ASan/UBSan on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker; this adds evidence for recursive payload cleanup, not every element type or expression context.
- A checked result from a borrowed `Array<Array<String>>` remains usable after replacing its source element: the selected inner array keeps its original string while the source contains the replacement. The execution regression and allocation probe pass on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker; workspace checks pass with 258 tests. This verifies one nested payload mutation path.
- If evaluating the index throws during `makeNestedTexts().checkedAt(try failIndex())`, the owned outer array and nested string are released before the error is caught. ASan/UBSan and the empty-allocation assertion pass on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker; this verifies one checked-access error route.
- `Result<Array<String>, BoundsError>` returned by a helper around `checkedAt` keeps its nested payload alive after the borrowed source array's element is replaced. The output and ASan/UBSan tests pass on macOS ARM64 and both Fedora 44 Docker architectures; the validated workspace suite has 259 tests. This is one function-return and mutation path.
- Successful and failed `Result<Array<String>, BoundsError>` temporaries from `checkedAt` can be the first tuple element before a later element propagates a throwing error. ASan/UBSan and the empty-allocation assertion pass on macOS ARM64 and Fedora 44 aarch64 Docker with Clang `-O0` and `-O2`; Fedora's full script passes all 259 workspace tests. This covers two result variants in one aggregate-construction error path, not all temporary-expression ownership.
- Both result variants also pass through optional lifting as `Result<Array<String>, BoundsError>?` before tuple construction reaches a later throwing expression. The focused sanitizer test and full workspace suite pass on macOS ARM64; Fedora 44 aarch64 Docker passes the complete script with 260 tests, including Clang `-O0`/`-O2` ASan/UBSan and the empty-allocation assertion. Fedora x86_64 was not rerun for this case; temporary cleanup coverage remains incomplete.
- An owned `checkedAt` temporary also passes through each `switch` case before a later `try` exits to `catch`: the `success` branch carries a nested array, and the `failure` branch carries a bounds error. ASan/UBSan and the empty-allocation assertion pass on macOS ARM64 and Fedora 44 aarch64 Docker at `-O0` and `-O2`; the full Fedora script passes all 260 workspace tests. Fedora x86_64 was not rerun for this case.
- Nested error-scope cleanup has a regression where an inner `catch` owns a dynamic error descriptor, then its body propagates a second error to an outer `catch`. The first descriptor is released while the second reaches the outer handler. The allocation probe passes on macOS ARM64 and Fedora 44 aarch64 Docker and x86_64 Docker under emulation; the full macOS suite and both Fedora scripts pass. This covers that nested propagation path only.
- A `catch` that formats its captured conversion error into a recovery `String` and returns that value also releases the caught error descriptor. The expected output is preserved and the ASan/UBSan allocation registry is empty on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker (x86_64 under emulation). This covers one catch-return path only.
- An array produced by `??` is transferred into an outer array literal, then a later element propagates an error. ASan/UBSan confirms the earlier nested array and its strings are released before process cleanup on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker (x86_64 under emulation). This covers one coalescing/aggregate error route only.
- Historical macOS validation at commit `d917a5f` passed the sanitizer fixture and 262 workspace tests. Current-tree validation is recorded in [`releases/v0.1.0-report.md`](releases/v0.1.0-report.md).
- Historical Fedora 44 aarch64 validation at commit `4ee789c` passed the full script. Current-tree Fedora evidence and the separate user-reported Fedora 45 result are recorded in the v0.1 report; neither container tests nor an unidentified native run count as native performance measurements.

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
