# A3: cleanup representation options

Status: **design comparison only. No representation is selected, no prototype exists, and no
compiler code changed.** The recommendation in section 11 is provisional and needs approval.
Inventory read from `origin/main` at `713b99c382531c08771d6b37a10476d2ce4e6b73` (2026-12-28).
Measurements quoted from [A2](A2_CLEANUP_LINUX_BASELINE.md) are from Fedora 44 aarch64 only;
native x86_64 is pending.

## 1. Summary

- Quadratic growth has **three separate sources**, in two layers:
  1. Typed IR: every exit stores its own flat drop list (synchronous and async).
  2. LLVM backend: every distinct cleanup state emits its own copy of the drops.
  3. LLVM backend, async only: the temporary that owns each awaited `Future` stays registered
     after it is consumed, so cancellation tails grow even when every value is `Int`.
- Source 3 is a liveness defect, not a sharing problem. Fixing it needs no new representation.
- **Correctness defect found while doing this study:** an owned temporary that is pending
  across a suspending `await` is **leaked on cancellation** (section 3, reproduced).
- Provisional recommendation: a hash-consed **cleanup node graph** (a persistent cleanup stack)
  owned by the typed IR, materialized mechanically by the backend. It is the same idea as
  rustc's `DropTree`. It does not address [A13](../ROADMAP.md).

## 2. Current representation

### 2.1 Typed IR (`ashe-ir`)

`ownership.rs` keeps a vector `active` of live owners, clones it per branch, and copies a
suffix of it into every exit:

| Exit | IR form |
|---|---|
| Scope end, `break`, `continue` | inline `Statement::Drop` entries |
| `return` | `Return { drops }` |
| `throw`, fallible assignment | `error_drops` |
| `try` expression | `Try { error_drops }` |
| `unsafe` block | `UnsafeBlock { cleanup }` |
| Replacing a value | `Assignment { drops }` |

With `e` exits and `n` live owners the IR holds O(n·e) entries. For `n` sequential `try`
calls that each add an owner this is n(n-1)/2, the 19 900 sites A2 measured at n=200.

The IR does **not** describe temporaries, `await` cancellation, taskgroup teardown or drop
flags. Those are decided in the backend.

### 2.2 LLVM backend (`ashe-codegen-llvm`)

| Mechanism | Where | What it does |
|---|---|---|
| Drop flags | `owned_flags`, `register_owned_binding` | An `i1` per managed binding in async functions, and per moved name in synchronous ones |
| Temporaries | `function_temporaries.rs` | Static scopes with `Pending`, `Dropped`, `Transferred` |
| Error routes | `route_error` | Taskgroup cleanup, pending temporaries, `error_drops`, destination. Reuses only the **last** tail, when its key is identical |
| Cancel edges | `emit_await` | Cancel the awaited frame, then branch to a cached `await.cleanup` tail |
| Async teardown | `emit_async_owned_cleanup` | All registered owners, newest first, each behind its flag |
| Taskgroups | `emit_taskgroup_exit_cleanup` | Per exit: cancel and drop each child, newest first, then finish and destroy the queue |

The `await.cleanup` cache is cleared whenever an owner is registered. Every `await` on an
owned `Future` registers `__ashe_await_temporary_N` and never removes it. Three sequential
`await` calls returning `Int` produce tails with 1, 2 and 3 guarded drops (checked in the
emitted IR); only the last one is live at any time.

### 2.3 Order that must be preserved (C7)

| Exit | Order today |
|---|---|
| Error | taskgroups beyond the catch depth (inner first; children newest first) → pending temporaries → bindings newest first |
| `return` | value evaluated → all taskgroups → bindings newest first |
| `break`, `continue` | bindings of the loop body → taskgroups inside the loop |
| Cancellation | awaited frame → all taskgroups → registered owners newest first |

Two consequences for any design:

- The order is **phased** (groups, temporaries, bindings), not one LIFO stack. A plain stack
  would interleave locals declared inside a group with its children.
- `break` orders groups **after** bindings, `return` and errors **before**. `break` out of a
  loop from inside a `taskgroup` is accepted by `ashe check`. Whether the difference is
  observable today was not tested. A representation must either keep it or change it with
  approval.

## 3. Defect: pending temporaries leak on cancellation

**Status: fixed by A3-FIX-01 ([#147](https://github.com/roncuevas/ashe/issues/147)).** The text
below records the defect as investigated. The fix keeps the current representation: before a
coroutine suspends, each pending temporary is stored in a flagged frame owner, so the
cancellation tail and the destroy path release it newest first with the other registered owners,
and the flag is cleared when execution continues. It also registers the hidden `for-in` snapshot,
which leaked the same way. Regression tests:
`crates/ashe-cli/tests/async_temporary_cleanup.rs`.

Destruction order, as the current implementation behaves and not as a language guarantee: held
temporaries are released newest first together with the other registered owners, after the
awaited frame and the taskgroups. A temporary that is pending while an `unsafe` block in the
same expression declares a binding and suspends is released before that binding, although the
binding is newer; this matches the error path (temporaries, then bindings). Characterizing the
destruction order between temporaries, bindings and taskgroups on every exit is pending work
for A5.

```ashe
fn take(_ values: own Array<Int>, _ extra: Int) -> Int { return values[0] + extra }
async fn external(mode: copy Int) -> Int {
    const started = unsafe { fixture_safe_begin(mode) }
    return take([1, 2, 3], await ready())
}
```

The array is allocated before the suspension. The cancellation tail and the destroy path walk
registered bindings only, never `temporary_cleanup_scopes`.

Reproduction, on macOS ARM64 with Homebrew Clang 22.1.8, Debug (`-O0`) with AddressSanitizer:
the program of `real_rust_wake_sink_acknowledges_cancel_before_group_cleanup` in
`crates/ashe-cli/tests/async_external_wakeup.rs`, with the body above, and a call to the
allocation-registry check before `main` returns.

| Variant | Cancel edge ran | Result |
|---|---|---|
| Array as a pending temporary | yes | `live allocations: 1`, abort |
| Control: array bound to a `const` before the `await` | yes | clean |

Not covered: Release (the harness stops at the Debug failure), Linux, and other temporary
types. The existing FFI sanitizer helper does not call the allocation check by itself, and
ASan does not detect leaks by default on macOS, so passing cancellation tests do not rule out
leaks of this kind.

This is independent of the representation choice and **should be fixed before any A3
prototype**: C7 compares against current behavior, and current behavior is wrong here. It is
not fixed by this change.

## 4. External references

Read at pinned commits; none was built or measured.

| System | Mechanism | Fit for Ashe |
|---|---|---|
| Rust MIR ([`scope.rs`](https://github.com/rust-lang/rust/blob/80657933166edced1ec1cd5c24cb2a2cf63f595a/compiler/rustc_mir_build/src/builder/scope.rs)) | `DropTree`: each node is a drop plus a link to the next, deduplicated by `(next, local)`. Separate trees for unwind, coroutine-drop and early exits. Drop elaboration adds flags ([`elaborate_drop.rs`](https://github.com/rust-lang/rust/blob/80657933166edced1ec1cd5c24cb2a2cf63f595a/compiler/rustc_mir_transform/src/elaborate_drop.rs)); the coroutine transform computes locals live across suspension and builds a drop shim ([`coroutine/mod.rs`](https://github.com/rust-lang/rust/blob/80657933166edced1ec1cd5c24cb2a2cf63f595a/compiler/rustc_mir_transform/src/coroutine/mod.rs)) | The sharing idea transfers directly. MIR is a CFG and Ashe IR is a statement tree, so the lowering does not |
| Swift SIL ([`Ownership.md`](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/SIL/Ownership.md)) | OSSA: each owned value is consumed exactly once on every path, explicit `destroy_value`, checked by the verifier | The invariant is the right A4 contract. It is per path and does not by itself reduce size. Swift cancellation is cooperative ([book](https://github.com/swiftlang/swift-book/blob/16a2a4caa408c86fc85bde1e1dfff4745b6e454c/TSPL.docc/LanguageGuide/Concurrency.md)), so it has no implicit cancel edge like Ashe's |
| Clang on LLVM IR ([`CGCleanup.cpp`](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.8/clang/lib/CodeGen/CGCleanup.cpp)) | One copy of each cleanup; exits store a destination index and a `switch` at the end branches to it | A way to share across different continuations |
| LLVM IR ([coroutines](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.8/llvm/docs/Coroutines.rst)) | No cleanup scopes: the frontend writes the blocks, and each suspension has resume, destroy and default edges | Sharing must be expressed by Ashe. LLVM cannot recover it at `-O0` |

## 5. Alternatives

`C` below is a continuation: where control goes after cleanup (return, a given `catch`, a
given loop's `break` or `continue`, cancellation).

### A. Scope tree with structured destruction

The IR declares lexical scopes and their resources; an exit says `exit_to(scope, C)` plus a
watermark for mid-scope declarations.

```mermaid
graph TD
  F[scope fn: a, b, c] --> L[scope loop: d]
  F -. "exit_to(root, error) @ a" .-> R((root))
  L -. "exit_to(fn, break) @ d" .-> F
```

IR becomes O(n + e). The backend still expands each exit unless it shares, so **alone it does
not meet C1 or C2**. With sharing it is B under another name.

### B. Persistent cleanup graph (hash-consed suffixes)

Each node is `(action, guard, next)`. Declaring a resource pushes a node. An exit stores one
node id and its continuation.

```mermaid
graph RL
  c["drop c"] --> b["drop b"] --> a["drop a"] --> T((continuation))
  e3["try #4 fails"] --> c
  e2["try #3 fails"] --> b
  e1["try #2 fails"] --> a
```

IR O(n + e). Actions: drop a binding or path, drop a temporary, cancel-and-drop a child, close
a group. Guards: none, or a drop flag for maybe-moved values.

### C. Shared cleanup blocks in an explicit CFG

Lower the statement tree to a new CFG-level IR where cleanup is ordinary blocks.

```mermaid
graph TD
  t1[try #2] -->|ok| t2[try #3]
  t1 -->|err| ca["cleanup_a: drop a"]
  t2 -->|err| cb["cleanup_b: drop b"]
  cb --> ca --> X((error exit))
```

Same growth as B and the most uniform to verify by dataflow. It adds an IR level and moves
all control-flow lowering out of the emitter: by far the largest change.

### D. Hybrid: scopes for lowering, graph in the IR (B as built from A)

The lowering walks lexical scopes (as `ownership.rs` does now) and interns nodes. The graph is
the IR contract; scopes are only how it is built. The backend emits one block per
`(node, continuation)`, or one block per node plus a destination selector.

```mermaid
graph TD
  subgraph IR["Ashe typed IR: semantics"]
    S[scope walk] --> G[cleanup graph + one node id per exit]
  end
  subgraph BE["LLVM backend: mechanics"]
    G --> M[blocks, flags, selector, coroutine edges]
  end
```

### E. One flagged tail per function (backend only, comparison baseline)

Every exit of a kind jumps to a single tail that walks all owners behind flags. This is what
A2's counterfactual did for cancellation. It needs no IR change and fixes only the async
cancel path without extra flags; synchronous functions would need flags they do not have now.

## 6. Equivalent examples

Synchronous (`ashe check` accepts both examples):

```ashe
fn work() throws Failure -> Int {
    const a = try make()
    const b = try make()
    const c = try make()
    return a[0] + b[0] + c[0]
}
```

| Point | Today (IR and LLVM) | B/D |
|---|---|---|
| `try` #2 fails | `[a]` | enter `n1` |
| `try` #3 fails | `[b, a]` | enter `n2` |
| `return` | `[c, b, a]` | enter `n3`, continue to return |
| Stored drop entries | 0+1+2+3 = 6 | 3 nodes, 3 references |

`n1 = (drop a, end)`, `n2 = (drop b, n1)`, `n3 = (drop c, n2)`.

Asynchronous:

```ashe
async fn work() -> Int {
    const a = await make()
    const b = await make()
    return a[0] + b[0]
}
```

| Cancellation at | Today | B/D |
|---|---|---|
| `await` #1 | frame 1; `[t1]` | frame 1; `n1 = (drop t1, end)` |
| `await` #2 | frame 2; `[t2, a, t1]` | frame 2; `n3 = (drop t2, na)` where `na = (drop a, end)` |

`t1` and `t2` are the future temporaries. `t1` is consumed after the first `await` and leaves
the stack; today it stays.

## 7. Expected growth

`n` owners, `e` exits (proportional to `n` in the fixtures), `k` distinct continuations.
These are design expectations, **not measurements**.

| Form | IR entries | LLVM sites |
|---|---|---|
| Today | O(n·e) | O(n·e) |
| Liveness fix only (source 3) | O(n·e) | async `Int`: O(n). Owned: still O(n²) |
| A, inline lowering | O(n + e) | O(n·e) |
| B / D / C, one chain per continuation | O(n + e) | O(k·n + e) |
| B / D / C, destination selector | O(n + e) | O(n + e + k) |
| E | unchanged | async cancel O(n + e); other paths unchanged |

`k` grows with nested loops and `catch` blocks, so per-continuation chains have a bad case of
their own. Taskgroups have another: group actions precede binding actions (section 2.3), so
a group node whose `next` differs per exit is not shared. It needs a selector or an outlined
group teardown.

## 8. Requirements

`yes` = follows from the design; `design` = possible but must be built and tested; `no`;
`?` = only measurement can tell.

### 8.1 C1–C8

| Criterion | A inline | B / D | C | E |
|---|---|---|---|---|
| C1 async cancel/destroy exponent ≤ 1.1 | no | yes | yes | yes |
| C2 sync error/return exponent ≤ 1.1 | no | yes | yes | no |
| C3 IR bytes exponent ≤ 1.2 | no | design (groups, `k`) | design | no |
| C4 per-value cost independent of n | no | yes | yes | async only |
| C5 Debug RSS limits | ? | ? | ? | partly, async only |
| C6 build time within 10 % | ? | ? | ? | ? (A2: Release `Int` about 20 % slower) |
| C7 exact destruction semantics | design | design | design | design |
| C8 runtime and RSS within 10 % | ? | ? | ? | ? |

### 8.2 Other requirements

| Requirement | A inline | B / D | C | E |
|---|---|---|---|---|
| Order and count | watermark per exit | one walk per exit; phases explicit | block order | flags and one fixed order |
| Move and transfer | flags as now | guard on node | dataflow plus flags | flags everywhere |
| Early returns, errors | per exit | entry node + continuation | edges | single tail |
| Async cancellation | per await | edge cancels frame, then shared node | edges | works for cancel |
| Pending temporaries | must enter the IR | stack resources; defect closed by construction | stack resources | needs flags per temporary |
| Taskgroups | as now | phase or group node, see §7 | blocks | per group-set tail |
| Noncopyable resources (A8) | natural | order is data; move paths as actions | natural | weak |
| A4 verifiability | structural + watermark | chain equals the live set; `next` is older; no repeats | standard dataflow | little to check |
| A5 conformance | event tests | event tests; lists can be derived for differential tests | event tests | event tests |
| Backend independence | IR says scopes | IR says actions and order | IR says CFG | none: backend trick |
| Complexity | low in IR | medium | high | low |

### 8.3 Who owns what

| Typed IR (semantics) | Backend (mechanics) |
|---|---|
| Which resources exist, including temporaries, future owners and children | Allocas, spills, flag storage |
| Liveness at each exit and suspension; moves and transfers | Blocks per node, selector |
| Destruction order, including phases | Coroutine suspend, destroy and final edges |
| Which values need a guard | Drop glue per type |
| Which exits join or cancel which groups | Runtime queue calls |

Today temporaries, async owners and group teardown are decided in the backend. Moving them up
is required by B, C and D. No option should push an ownership decision down.

## 9. Risks

- **Semantic:** order changes through naive LIFO; guards missing on maybe-moved values;
  group teardown reordered; a shared block referencing an SSA temporary that does not
  dominate it (temporaries must be spilled to slots).
- **Debug info:** shared blocks lose the per-exit location. The current implicit-location
  rule matches the label prefixes `await.cleanup.` and `error.cleanup.`.
- **Release time:** fewer IR bytes did not mean faster builds in A2. Shared tails made
  `async_call_int` Release about 20 % slower because of passes on the coroutine resume
  function (A13).
- **Runtime:** selectors and merges add branches and lengthen live ranges; drops that inline
  today may not. Normal fall-through drops should stay inline until measured.
- **Frame size:** not measured; more spilled temporaries can enlarge coroutine frames.

### Relation to A13

`async_call_int` Release still goes from 2.9 s to 23 s between n=100 and n=200 with linear
IR (A2). No option here is expected to fix that, and none should be chosen for IR size
alone. A13 stays an independent candidate (provisional P1), not started.

## 10. Prototype plan, discard criteria, migration

Nothing below is authorized. Each step is throwaway until approved.

| Step | Content | Exit condition |
|---|---|---|
| P0 | Fix the section 3 leak (separate unit). Add a test-only **destruction event trace**: the allocation counter checks count at exit, not order | Trace matches on success, error, early exit, cancellation |
| P1 | Remove consumed await temporaries from the registered owners | Async `Int` exponent ≤ 1.1; identical traces |
| P2 | Backend-only shared chain for sync error and return, from [the earlier patch](experiments/cleanup-chain-prototype.patch) | C2 and C8 on sync fixtures; shows the real Release effect cheaply |
| P3 | Cleanup graph in the IR for sync code, **next to** the current lists | Lists derived from the graph equal the current lists on every test program |
| P4 | Temporaries, then async, then taskgroups; compare selector with per-continuation chains | C1–C8 on A2 fixtures plus the missing runtime workloads |

P1 and P2 are cheap and test the main assumptions before any IR change. C stays on paper
unless B/D fails.

**Discard a candidate if** any trace differs from the approved order (C7, no tolerance); a
structural exponent stays above its threshold; Release build, run time or RSS is worse by
more than 10 % beyond noise; the backend must infer ownership; or the invariants cannot be
stated for A4.

**Reversibility:** one revertible commit per step; the graph lives beside the lists until the
derived lists match, and only then are the lists removed. Before that point, reverting is
deleting the new code.

## 11. Recommendation (provisional)

1. Fix the cancellation leak first, as its own unit.
2. Prototype **D** (a persistent cleanup graph in the typed IR), after P1 and P2.
3. Treat removal of consumed await temporaries as worthwhile on its own.
4. Keep the continuation strategy (selector or per-continuation chains) open until measured.

Why D: it is the only form that removes both the IR and the LLVM quadratic terms, makes
temporaries and order explicit where A4 can check them, and can be checked against today's
lists during migration. C gives the same growth for a much larger change. A alone does not
meet C1 or C2. E is a useful measurement control, not a design.

What would change this: per-continuation chains growing badly with no acceptable selector;
taskgroup phases defeating sharing; Release or runtime regressions from P2.

## 12. Limits

- Code was read, not exhaustively audited; other temporaries and exits may hide more cases.
- No prototype, benchmark or C1–C8 measurement was run for this study.
- The leak was reproduced on macOS ARM64 Debug only.
- External systems were read, not built.
