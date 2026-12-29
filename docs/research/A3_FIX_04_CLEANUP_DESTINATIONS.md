# A3-FIX-04: cleanup destinations, research and design notes

Status: research only. No compiler change. Read against `aca87494` (without the A3-FIX-03
change of #168, which the fix for #166 builds on).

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

## 4. Principles for Ashe

| Principle | Today | Consequence |
| --- | --- | --- |
| P1. Cleanup belongs to the destination | Bindings and groups yes; temporaries yes for loops with #168, no for `catch` (#166) | Give `CatchTarget` a temporary boundary |
| P2. Nothing is destroyed while a valid operation needs it | Violated by #166 and #167 | Tasks finish before their frames and captures are released |
| P3. Cancel, finish, release, destroy are different steps | The cancel helper requests and drives to completion; the drop destroys | Keep the helper before any destroy, once per child |
| P4. One semantic authority | Binding drops in the IR; temporaries, groups and their order in the backend | `break` and `continue` should carry drops as data, like `return` |
| P5. Equivalent exits share cleanup | Only error tails are cached | A3-PROTOTYPE-02; not now |

## 5. Candidate fixes (not implemented)

**#166.** Store the temporary mark in `CatchTarget`; `route_error` releases only temporaries
created after it, and all of them when the error leaves the function. It reuses the helper added
for loops in #168. Catch bindings and taskgroup depth already follow the target.

**#167.** Carry the binding drops inside `Break` and `Continue`, as `Return` does, instead of
placing `Drop` statements before them. The backend then emits, as for `return`: taskgroup
teardown, pending temporaries, bindings. A child released by the teardown has its flag cleared,
so its later binding drop is skipped. This changes internal order only and resolves the order
difference recorded by A3-FIX-03. Rejected: guarding only the second cancel call, which leaves
the IR destroying a child outside its group's protocol; forbidding `break` across a group, which
changes the language.

## 6. Child task states in the current implementation

| State | Represented by | Allowed next |
| --- | --- | --- |
| Started | Frame allocated, queue slot started, owner flag set | Suspended, Completed |
| Suspended | Frame not done | Resumed, CancelRequested |
| CancelRequested | Promise cancel field set, I/O cancel requested | Completed |
| Completed | `llvm.coro.done` | Result consumed or retained; Destroyed |
| Destroyed | Owner flag cleared | Nothing |

Invariants: (I1) no load, cancel or resume after Destroyed; (I2) destroy at most once;
(I3) destroy only after Completed, or through the frame's own destroy path when the parent is
destroyed; (I4) every started child reaches Destroyed; (I5) a queue is destroyed after its
children. [`task_exit_model.py`](experiments/a3_fix_04/task_exit_model.py) checks I1 to I5 for one to
three children, each suspended or completed. Today's `break` order breaks I1 (#167), today's
`return` order and the candidate break nothing, and two negative controls break I3 and I4. It
models action order only, not the compiler, the runtime, sibling failures or parent destruction.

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

## 9. Not verified

Columns marked `-` or **H**. Zig, Nim, Goose, Blood and Mojo were not executed: their
toolchains are not installed. No performance was measured.
