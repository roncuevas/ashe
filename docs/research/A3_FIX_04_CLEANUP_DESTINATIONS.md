# A3-FIX-04: cleanup destinations, research and design notes

The research was read against `aca87494`. The fixes in section 5 build on #168 (`1958ed44`).

## 1. Summary

- #166 and #167 reproduce under ASan on `aca87494`.
- Every compiler read here that has scoped destruction attaches a **scope boundary to the
  destination** of an exit and releases only what is inside it. Ashe does that for bindings and
  taskgroups, not for temporaries at a `catch`.
- #167 has a second cause: child frames have two owners of their teardown, the IR's `Drop`
  statements and the backend's group cleanup, and they run in the wrong order.
- Rust and Swift cannot express the shape of #167: a task group body is a closure, so `break`
  cannot cross it. In Ashe `taskgroup` is a statement block.

## 2. Reproductions

On `aca87494`, Homebrew clang 22.1.8, macOS ARM64. Both: `heap-use-after-free`.

`#166`: an error caught inside the second argument of a call frees the first argument.
`#167`: `break` out of a `taskgroup` with one child.

For #167 the emitted IR of `run` shows the order: the child is cancelled and its frame destroyed
by the `Drop` statement placed before `break`; the group teardown then enters the child's queue
slot and calls the cancel helper on the same frame. The second call is not guarded by the owner
flag (`emit_taskgroup_exit_cleanup` loads the frame and cancels unconditionally).

### Equivalents in languages installed here

Executed on this host: rustc 1.99.1, Swift 6.4.4, Ruby 2.6.10.

| Case | Rust | Swift | Ruby |
| --- | --- | --- | --- |
| Recovery inside a second argument | Inner dropped, outer used, then dropped | Same | `ensure` runs, outer argument still usable (no destructors to observe) |
| Exit across a task group | `break` inside the scope closure is a compile error; `return` leaves the closure and the scope joins | `return` leaves the closure; the child is **not** cancelled and is awaited before the owner is released | Not equivalent: no structured groups |

Swift's behavior on early return differs from Ashe's contract, where early exit cancels
remaining children and joins (`docs/V0.4_RUNTIME_DESIGN.md`). The contract stays.

## 3. Comparison

Evidence: **E** executed here, **S** read in source, **D** project documentation, **P**
proposal, **H** hypothesis, **N** not applicable, **-** not read. Commits are those of the
[previous study](A3_OWNERSHIP_CLEANUP_STUDY.md) section 2, except Clang, read here at
`d7cb7b5d`. Coroutine frames, ownership forms and costs are compared there and not repeated.

| Language | Exit destination and boundary | Caught errors | Temporaries | Tasks leaving a scope | Invariant checking |
| --- | --- | --- | --- | --- | --- |
| Rust | `BreakableScope` per target; `break_scope` adds the drops of scopes above the target's stack index to a `DropTree` (S, `builder/scope.rs`) | `?` is ordinary control flow to an outer scope (H for `try` blocks); recovery keeps outer values (E) | Drop scopes of the expression tree (D) | Closure boundary; scope joins (E) | Borrow and move checking on MIR (D) |
| Swift | OSSA: each owned value has one lifetime end on every path (D) | Outer values survive (E) | Same rule as other values (D) | Group waits for all children, then is destroyed: `awaitAllRemainingTasks`, `destroyTaskGroup` (S, `TaskGroup.swift`) | `LinearLifetimeChecker` (S) |
| C/Clang | `JumpDest` = block plus cleanup depth; `EmitBranchThroughCleanup` runs only cleanups inside it (S) | C++ handlers have their own destinations (-) | Cleanups on `EHScopeStack` (S) | N | None at this level (H) |
| Zig | `genDefers(outer_scope, inner_scope)` walks from the exit to the target (S, `AstGen.zig`) | `errdefer` chosen by exit kind (S) | N: no destructors | - | - |
| Nim | `break` and `return` mark the scope as needing `try`; destructors sit in its `finally` (S, `injectdestructors.nim`) | Same mechanism (H) | Injected before any backend (S) | - | - |
| Goose | Linear values are consumed on every path to the end of scope, `break` and `continue` (D, spec) | No exceptions (H) | An exit inside a right-hand side abandons the partly built value (D) | - | Compile-time rule (D) |
| Mojo | ASAP after last use (D) | - | Destroyed within the expression (D) | - | - |
| Blood | `defer`/`errdefer` (D) | - | - | `scope` joins; `fork` gives a linear `Task`; cancellation is cooperative with documented waits it does not wake (D) | Linear types (D) |
| Rattle | N | N | N | N | Proof obligations on MIR, checked by a kernel (D) |
| Ruby | `ensure` on every exit, including block `break` (D) | `rescue` inside expressions keeps outer values (E) | N: garbage collected | N | N |

### Order, cancellation, frames and cost

| Language | Destruction order | Cancel and finish | Suspended frames | Layer | Applies to Ashe |
| --- | --- | --- | --- | --- | --- |
| Rust | Reverse declaration within a scope (D) | Dropping a future cancels it; no awaited join (D) | Coroutine drop path built from MIR (S) | MIR, before LLVM | Destination-indexed drops; explicit temporaries |
| Swift | Lifetime classes; reverse for strict `deinit` (D) | Cooperative cancel; the group waits (D, E) | - | SIL, before LLVM | Join before destroying what children use |
| C/Clang | Reverse, from the innermost cleanup (S) | N | C++ coroutine cleanups (-) | Frontend codegen | Destination depth |
| Zig | Reverse (D) | - | - | ZIR, re-analyzed per exit | Walk to the target |
| Nim | Reverse, through `finally` (H) | - | - | AST pass before backends | One pass owns cleanup |
| Goose | No destructors; stacks rewound (D) | - | N | Frontend | Little: Ashe keeps the heap |
| Mojo | Last use (D) | - | - | MLIR (H) | Not adopted |
| Blood | - | Cooperative; scope joins (D) | N: OS threads or VM fibers (D) | - | Explicit non-wakeable waits |
| Rattle | N | N | N | Verification of MIR | Invariants for A4 |
| Ruby | `ensure` nesting (D) | N | N | Interpreter | Ergonomics of recovery |

No cost or performance figure of another compiler was measured. In Ashe the fixes add one mark
per `catch` target and move the existing binding drops; no coroutine frame grew on the fixtures
compared, and one shrank.

## 4. Principles for Ashe

| Principle | State | Note |
| --- | --- | --- |
| P1. Cleanup belongs to the destination | Loops, `catch`, groups | Returns and propagation abandon everything |
| P2. Nothing is destroyed while a valid operation needs it | #166 and #167 fixed; #174 open | Tasks finish before their captures are released |
| P3. Cancel, finish, release, destroy are different steps | The guarded child drop requests, drives to completion, then destroys | Once per child |
| P4. One semantic authority | `break` and `continue` now carry drops like `return` | Temporaries and groups are still known only to the backend |
| P5. Equivalent exits share cleanup | Only error tails are cached | A3-PROTOTYPE-02; not now |

## 5. Fixes

**#166.** `CatchTarget` stores a `TemporaryMark`; `route_error` releases only temporaries created
after it, and all of them when the error leaves the function.

**#167.** Two causes. The IR placed child `Drop` statements before `break` and `continue`, so a
frame was destroyed before its group was torn down: the exits now carry their drops and the
backend emits teardown, temporaries, bindings. The teardown also called the cancel helper without
checking the owner flag, then dropped the child, which cancels under that flag: the unguarded
call is gone. Rejected: guarding only that call, which leaves the IR destroying a child outside
its group; forbidding `break` across a group, which changes the language.

## 6. Child task states in the current implementation

| State | Represented by | Allowed next |
| --- | --- | --- |
| Started | Frame allocated, queue slot started, owner flag set | Suspended, Completed |
| Suspended | Frame not done | Resumed, CancelRequested |
| CancelRequested | Promise cancel field set, I/O cancel requested | Completed |
| Completed | `llvm.coro.done` | Result consumed or retained; Destroyed |
| Destroyed | Owner flag cleared, frame destroyed | Nothing |

Invariants: (I1) no load, cancel or resume after Destroyed; (I2) destroy at most once;
(I3) destroy only after Completed, or through the frame's own destroy path when the parent is
destroyed; (I4) every started child reaches Destroyed; (I5) a queue is destroyed after its
children.

[`task_exit_model.py`](experiments/a3_fix_04/task_exit_model.py) checks I1 to I5 for one to
three children, each suspended, completed or already released. Its transitions follow
`emit_drop_binding` (clear flag, cancel, destroy) and `emit_taskgroup_exit_cleanup`. Both orders
before the fix break I1, the current one breaks nothing, and two negative controls break I3 and
I4. It models action order only: not the compiler, the runtime, sibling failures or parent
destruction, and it is not evidence that the runtime is safe. #174 is outside it: ownership of a
child moving to another binding is not modelled.

## 7. Representation to prototype later

Not selected. What a verifier (A4) needs in the IR to reject #166 and #167 before LLVM:

| Datum | Purpose |
| --- | --- |
| `ScopeId` with parent, for blocks and expressions | What an exit leaves |
| `OwnerId` for bindings, temporaries and child tasks, with its scope | Temporaries are invisible to the IR today |
| Exit with `ExitReason` and destination `ScopeId` | The boundary is data, not backend state |
| Ordered actions per exit: cancel, finish, destroy, drop | P3 |
| Dependencies: task uses owner, group owns task | P2 |
| Initialization guard per owner | Partial initialization and moves |

Checks: an exit releases exactly the owners of the scopes between its source and destination
(#166 fails: it releases an owner of an enclosing scope); no action names an owner after its
destroy, and only the group destroys its children (#167 fails both).

| Alternative | For | Against |
| --- | --- | --- |
| Drop tree (Rust) | Shares suffixes by construction | Needs explicit temporaries first |
| Scope stack with destination depth (Clang, the current backend) | Smallest change | Sharing and verification are indirect |
| OSSA-like lifetime ends | Verifiable | Largest change to the typed IR |
| Injected AST or IR cleanup (Nim) | One authority before the backend | Coroutine teardown still needs backend actions |

## 8. Classification

| Technique | Class |
| --- | --- |
| Boundary carried by the exit destination | ADOPT NOW |
| Exit drops carried as data by `break` and `continue` | ADOPT NOW |
| Drop tree shared between exits | PROTOTYPE |
| Lifetime-end verifier in the IR | INVESTIGATE (A4) |
| Bounded model of task states | ADOPT NOW, as test evidence |
| Proof obligations (Rattle) | DEFER |
| ASAP destruction, mandatory GC, banning exits across groups | DISCARD |

## 9. Recommendations for A4 and A5

- A4: first represent temporaries and child ownership in the IR; then check that each exit
  releases exactly what lies between its source and destination.
- A5: keep the finite matrix of exit kinds against owner kinds, with a release trace and a leak
  check. The defects found so far were all at a combination of two of them.

## 10. Not verified

Columns marked `-` or **H**. Zig, Nim, Goose, Blood and Mojo were not executed: their
toolchains are not installed. No performance was measured.
