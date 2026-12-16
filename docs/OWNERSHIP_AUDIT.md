# v0.1 Ownership and Temporary Audit

This is a finite release-scope audit of the current typed-IR and LLVM emitter. It is not a proof of the future borrow checker. Close a row with its named regression plus the required workspace and sanitizer gates; do not add speculative cases after all rows pass unless a defect or changed feature introduces a new route.

## Architecture and responsibility

Frontend lowering emits explicit retain, drop, and transfer decisions in typed IR. `ashe-codegen-llvm` emits those instructions and recursively generated drop glue for strings, arrays, optionals, tuples, structs, enums, and `Result`. `FunctionEmitter` centralizes expression-temporary bookkeeping in `TemporaryCleanupScope`: each tracked owned temporary must be dropped or transferred once before the scope closes. A pending entry on scope close is a source-located `codegen.ownership_invariant` error. Error edges emit drops for pending temporaries and active local drop obligations. The checker is an emitter invariant checker, not a general move/borrow checker.

The process-wide allocation registry is now instrumentation for ASan/UBSan ownership tests only. Ordinary code generation does not emit allocation registration or a process-exit sweep. Thus it can no longer hide missed drops or add bookkeeping to normal programs. The sanitizer registry remains an independent leak oracle for executed test paths.

Reference review informed the boundary: Rust MIR drop elaboration uses move/init data and drop flags to make conditional destruction explicit; Swift SIL uses ownership-qualified SSA values and an ownership verifier for consume/borrow lifetimes. Ashe currently has neither general moves nor borrowing lifetimes, so importing either system wholesale would add machinery without a v0.1 semantic need. No upstream implementation was copied. See [`reuse-decisions.md`](reuse-decisions.md) and upstream references there.

## Finite coverage matrix

| Dimension | v0.1 paths in scope | Required evidence / status |
| --- | --- | --- |
| Types | v0.1: `String`, `Array<T>`, optional, `Result`; preview: tuple, struct, enum and nested fields | Core drop paths are in the v0.1 sanitizer fixture. Preview aggregate drop glue also has codegen/runtime coverage but does not widen v0.1 scope. |
| Temporaries | discarded owners, array reads/writes, interpolation/print, call arguments, coalescing/conditional branches; preview member extraction from structs/tuples | Temporary-scope verifier plus sanitizer fixture; covered. Preview paths are useful regression evidence, not extra v0.1 features. |
| Transfer | v0.1 binding, function return/call cleanup, array replacement and `Result` construction; preview aggregate payload and append transfers | typed-IR drop/transfer instructions plus integration tests; core routes covered, preview routes tested separately. |
| Internal borrows | v0.1 array reads and borrowed function parameters; preview aggregate pattern bindings and mutation during collection iteration | Retain at owned-copy boundaries and preserve borrowed source; core routes covered. Preview routes do not block v0.1. |
| Aggregates | v0.1 arrays and `Result`; preview tuple, struct, enum and partially initialized compound values | Reverse-order error cleanup and recursive drop glue have focused tests; preview composition is outside the frozen v0.1 language scope. |
| Recoverable errors | `try` during supported operands, calls, array indices, interpolation, and catch bodies; preview aggregate child failures | Sanitizer probes verify prior owners are released; named v0.1 routes covered. |
| Returns | v0.1 function return and early return from supported loops/catches; preview aggregate-valued return | typed-IR transfer/drop plus sanitizer probes cover the v0.1 forms; preview results do not expand the release promise. |
| Iteration | v0.1 integer ranges have scalar loop values; preview `String`/`Array<T>` snapshots cover normal exit, `break`, `continue`, early return, and caught/propagated errors | Integer ranges require no heap-owner cleanup. Collection iteration is provisional v0.2 work; its sanitizer cases are recorded as preview coverage, not v0.1 blockers. |
| Early exits | v0.1 return, `try` propagation, `break`/`continue`, and bounds trap; preview exits from collection loops | Recoverable edges clean up owners; traps terminate the process and do not promise unwinding. Supported paths are covered. |

## Findings and closure criteria

- **Demonstrated defect addressed:** normal generated programs registered heap allocations globally and swept them at process exit. This could conceal missed deterministic drops and imposed global bookkeeping. Registration and sweep are now emitted only by the sanitizer instrumentation mode.
- **Invariant gap addressed:** an owned temporary could leave a codegen cleanup scope without an explicit disposition. Scope closure now rejects pending entries and reports the originating expression span. Transfer/dropping updates are centralized.
- **Not a demonstrated defect:** the earlier sanitizer fixtures found no leak in the exercised routes. Do not claim a specific user program leaked unless a reproducer demonstrates it.
- **Finite routes still to validate:** the complete Fedora script on this exact worktree and a fresh macOS workspace suite after the ownership changes. A native Fedora 45 performance run is a separate performance gate, not an ownership reason to extend this matrix.
- **Outside v0.1:** general move analysis, borrow checking, lifetimes, partial-initialization flags, shared atomic references, cycle collection, and FFI ownership. These belong to v0.3 or later and cannot block the v0.1 subset unless a current supported operation exposes a concrete safety defect.

v0.1 ownership closes when the workspace suite passes, the finite sanitizer fixture is empty before its test-only process cleanup at `-O0` and `-O2`, the temporary invariant checker accepts the supported programs and rejects an intentionally undisposed temporary, and Fedora and macOS validations pass for the same source tree. New audit rows require a reproduced defect, a changed v0.1 feature, or a previously untested control-flow class in this matrix.
