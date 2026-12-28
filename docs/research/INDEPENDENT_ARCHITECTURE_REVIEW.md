# Independent architecture review

**Date:** 2026-12-27. **Code reviewed:** `1b88ca44c62417b3aee0ef969d46e9658fd84526`. Rechecked at `origin/main` `1bd8b21`: the lexer, parser, AST, semantics, IR, and LLVM crates were unchanged, so the code findings apply to that snapshot.

**Integration note:** current `origin/main` is `5b7fc731c05c6b54200b0e13ae63e1bb93a99eb5`; those compiler crates remain unchanged. #110 and #113 are integrated. PR-state comparisons below are historical; current open PR status is in [`README.md`](README.md).

This is a second investigation, done separately from the one recorded in the other eight documents here. Conclusions were written down before those documents were read, then compared with them. It is research: it does not change the language, the official roadmap, or any release gate.

## Conclusions

1. **The overall direction is right.** One semantic authority, a typed IR, LLVM kept behind that IR, and second-class (call-scoped) borrows are sound choices. No rewrite is justified.
2. **The most urgent problem is a reproducible scaling defect.** A function with many early exits and live owned values generates quadratic cleanup code. With 400 fallible calls a release build takes 17 s; the equivalent Rust takes 0.7 s. The growth starts in the IR, and a small prototype cut the build to 0.46 s (section 15.1).
3. **Backend work, not analysis, dominates build time.** Ashe's own stages take about 45 ms for 1,500 functions; Clang takes 532 ms (debug) to 985 ms (release). An incremental query engine would not help the workloads measured.
4. **Numeric and array code already matches Rust; string building does not.** Five workloads are within 3% of Rust on median time. A string-building workload is 4 times slower, mainly because each interpolation opens a C memory stream (section 15.3).
5. **Ownership prevents reuse but not duplication.** `own` consumes a value, yet a struct holding a file descriptor can still be copied, or never closed. A non-copyable type with a destructor closes both gaps; the roadmap leaves it in "Later" (section 16.3).
6. **The hardest part to change later is the language surface:** error composition, unary minus, enum layout exposure, and place mutation. These deserve decisions before more syntax is added.

Sections 1–14 are the first pass. Sections 15–18 add causes, prototypes, proposals, and corrections. The final decision lists are in [`STRATEGIC_RECOMMENDATIONS.md`](STRATEGIC_RECOMMENDATIONS.md), "Phase 4".

## 1. Method and limits

| Item | Value |
|---|---|
| Host | macOS, arm64. No Linux run was made. |
| Tools | rustc 1.99.1, Homebrew Clang 22.1.8, Ashe release build of the commit above |
| Runtime samples | 11 interleaved runs per program; output compared between languages |
| Load | Load average 2.5–3.7 for the runtime and cleanup tables. Phase timings and enum memory were taken earlier at about 17, so read those as approximate. |

- These are small synthetic programs. They show mechanisms, not application performance.
- The CLI test suite passed on the unmodified compiler. Section 15 describes throwaway prototypes; none is in this branch.
- Blood and Rattle were read at pinned commits but not built or run.
- Rattle is published by Anthropic, which also makes the model that wrote this review. Weigh the Rattle judgments with that in mind.

Labels: **measured** (run here), **code** (read in source), **source** (external primary source), **judgment** (reviewer's opinion).

## 2. Measured findings

### 2.1 Error cleanup is quadratic in synchronous code

Each fallible call leaves one owned array live. Times are whole `build` commands, one sample per cell:

| Fallible calls | Ashe debug | Ashe release | Rust debug | Rust `-O` | Ashe release, `Int` locals |
|---:|---:|---:|---:|---:|---:|
| 100 | 0.22 s | 0.58 s | 0.13 s | 0.21 s | 0.18 s |
| 200 | 0.42 s | 2.38 s | 0.15 s | 0.34 s | 0.18 s |
| 400 | 1.55 s | 17.04 s | 0.18 s | 0.62 s | 0.20 s |

An earlier run at 800 calls took 98 s in release and produced a 4.0 MB debug executable. LLVM text grew from 7,483 lines at 100 calls to 336,833 at 800.

**Cause (code).** `route_error` in `crates/ashe-codegen-llvm/src/function_errors.rs` (lines 182–263) reuses a cleanup block only when its key equals the *single most recent* key. Every new owned local changes the key, so every call emits a full copy of all drops. The lists come from the IR, where the growth begins (section 15.1). The `Int` control stays flat, which confirms that managed drops are the cause.

**Status in the project.** The asynchronous form was found and fixed (#71, #74, #81, #86). No project document found in this review records the synchronous form.

**Fix direction.** Emit cleanup as a chain: the block that drops local *n* jumps to the block that drops *n−1*. Rust does this with a deduplicated `DropTree` in `rustc_mir_build` (`builder/scope.rs`). Drop order and drop flags must be preserved.

**Accept when:** emitted lines grow linearly over 100/200/400/800; drop-once tests pass for error, return, and nested-catch exits; debug locations still verify.

### 2.2 Build time by stage

| Program | All Ashe stages | Clang, debug | Clang, release |
|---|---:|---:|---:|
| Small | about 1 ms | 180–290 ms including link | not separated |
| 1,500 functions | about 45 ms (about 25 ms is IR text emission) | 532 ms total | 985 ms total |

- A debug build starts at least three processes on macOS: `clang -c`, a `clang` link, and `dsymutil` (`commands/native.rs`, lines 102–170). Linking took 100–145 ms and `dsymutil` about 30 ms.
- Programs using async also recompile the C runtime on every build (line 118). Shipping a prebuilt object is a cheap candidate.
- `check` scales linearly from 250 to 4,000 functions (8.5 to 87 ms). Chained additions are quadratic: 400/1,000/3,000 terms take 6/21/154 ms, because `const_integer_value` walks the subtree again at each node.

### 2.3 Run time against Rust

Rust was built with `-C opt-level=2 -C overflow-checks=on`, so both languages keep overflow checks.

| Workload | Ashe p50 | Rust p50 | Ratio |
|---|---:|---:|---:|
| Recursive calls, `fib(42)` | 1050.5 ms | 1049.7 ms | 1.00 |
| Sieve | 20.4 ms | 20.9 ms | 0.98 |
| Indexed array sum | 334.9 ms | 336.1 ms | 1.00 |
| `for`-`in` array sum | 337.4 ms | 333.4 ms | 1.01 |
| Array of 16-field structs | 67.9 ms | 68.6 ms | 0.99 |
| 1M structs with interpolated strings | 339.7 ms | 85.1 ms | **3.99** |

This supports a narrow claim: checked integer and array loops compile to code as fast as Rust's here. It does not support "near Rust performance" in general.

**String cost.** Interpolation opens a C memory stream per string (`function_string_output.rs`, line 282). A sampling profile of a longer run was dominated by allocation, free, `vfprintf`, stream setup, and stream locking. The single largest entry, `mach_absolute_time`, was not explained.

**Print cost.** String output calls `putchar` per byte (`runtime.rs`, line 168). Writing one million 61-byte lines to a file took 1,116 ms, against 84 ms for C `puts`. Rust's line-flushed `println!` took 1,872 ms, so this is a missed opportunity rather than a disadvantage against Rust.

### 2.4 Enum values use the sum of their payloads

Enum layout is `{ i32, { one slot per case } }` (`codegen-llvm/src/lib.rs`, line 241). One million elements used:

| Cases, each holding one `Int` | Peak memory |
|---:|---:|
| 1 | 34 MB |
| 4 | 84 MB |
| 16 | 280 MB |
| 64 | 935 MB |

A tagged union would stay near the one-case figure. `OPEN_QUESTIONS.md` already lists "compact target-aware tagged storage" as open; this adds the cost. Change it before any enum crosses an exported interface. It also affects `Result`, syntax trees, and message types, which are the programs enums exist for.

### 2.5 Behavior that affects daily use

| Finding | Evidence | Already known? |
|---|---|---|
| A trap prints no reason or location and loses earlier buffered output. `ashe run` exits 1 silently. | measured | Yes, in `CORE_2_NUMERICS.md`. This review argues for a much higher priority. |
| `-a * 2` traps for `a = 2^62` although the result is representable; `(-a) * 2` works. `-9223372036854775808 / 2` is rejected at compile time. | measured | The precedence is documented in `SYNTAX.md`; this consequence is not. |
| The parser stops at its first syntax error. Semantic analysis reports several. | measured | `COMPILER_ARCHITECTURE.md` lists recoverable parse errors as a duty |
| 20,000 nested parentheses or 10,000 chained additions abort the compiler with a stack overflow. | measured | Not found |
| A function that throws `B` cannot `try` one that throws `A`. There is no conversion, and `throws` without a type is not accepted. | measured | Typed catch is planned (CORE-6). Error conversion was not found. |
| `s.items.append(x)`, `s.items[0] = x`, `m[0][1] = x`, `+` on strings, `%`, and string length are rejected. | measured | Partly planned: CORE-10a and CORE-2B |

### 2.6 Hypotheses that failed or found nothing

- **Refuted:** that move analysis grows exponentially with loop nesting. It stayed near 4 ms at 12 levels.
- **No defect found:** 14 awkward ownership programs. Eleven ran without leaks or AddressSanitizer reports; three aliasing programs were correctly rejected. This is a small sample, not a proof.
- **No collision found:** 25,682 expressions had no duplicate span. Using `Span` as a key works today.

## 3. Comparison with the first investigation

| Subject | Verdict | Reason |
|---|---|---|
| Crate direction and one semantic authority are sound | CONFIRMED | Read independently in manifests and code |
| `Span` is both provenance and identity | CONFIRMED | Same tables found. No present bug, so there is no emergency |
| No second backend or provider proves substitution | CONFIRMED | Provider entry points are even named `ashe_io_tokio_*` |
| No interning, arenas, MLIR, or general optimizer now | CONFIRMED | Phase timings now supply evidence |
| Blood and Rattle are sources of ideas, not dependencies | CONFIRMED | Same safety caveats found in their own documents |
| Developer needs: feedback speed, diagnostics, debugging, tools | CONFIRMED | Rust survey figures checked again at the source |
| Measure phases before optimizing | COMPLEMENTED | A first set of measurements now exists |
| Runtime performance unknown | COMPLEMENTED | Section 2.3 |
| Async cleanup growth is the known IR risk | COMPLEMENTED | The synchronous path has the same defect |
| Ownership cleanup is centralized | DISAGREED in part | Language rules are centralized. Lowering is split between the IR and the LLVM backend (section 15.4) |
| Incremental analysis is the first-ranked optimization | DISAGREED | Analysis is a small part of measured builds |
| A Cranelift backend has potentially large benefit | DISAGREED | Rust's own figures show an average of 10–15% for a single crate (section 6) |
| No public semantic change should happen now | DISAGREED | Some decisions get more expensive with every program written (section 7) |
| `ashe-ir` depends on `ashe-parser` | DISAGREED | It is a development dependency, used only by tests |
| MLIR: "REJECT" in one table, "DEFER, not rejected" in another | OUTDATED | The later "DEFER" is the consistent position |
| PR #104 and `main` state | OUTDATED at this review snapshot | #104, #106, #107, and #108 had merged; #110 was then an open draft. #110 later integrated at `8117365`; #114 later integrated top-level references at `d012895`. The row records the earlier review state, not current main. |
| Ruby-like ease of use | INSUFFICIENT EVIDENCE | Neither investigation has a user study |
| Agents work better with an alternate syntax | INSUFFICIENT EVIDENCE | No task-level data for Ashe |
| Quadratic `try`, enum memory, string cost, stack overflow, error composition | NEW FINDING | Section 2 |

## 4. Architecture audit

### 4.1 Current architecture

```mermaid
flowchart TD
    SRC[Source and packages] --> LOAD[loader, modules, package]
    LOAD --> LEX[lexer: drops comments]
    LEX --> PARSE[parser: stops at first error]
    PARSE --> AST[AST: Span on every node]
    AST --> SEM[semantics: types, moves, borrows]
    SEM --> FACTS[(Analysis: tables keyed by Span)]
    AST --> LOWER[IR lowering: inserts drops]
    FACTS --> LOWER
    LOWER --> IR[Typed tree IR: string names]
    IR --> CG[LLVM text: drop flags, temporaries, error cleanup]
    CG --> CLANG[clang process]
    CRT[C executor source] --> CLANG
    CLANG --> LINK[clang link, then dsymutil]
    TOK[Tokio provider archive] --> LINK
```

Two details matter. The AST goes to lowering *beside* `Analysis`, so both must agree on spans. Ownership is *decided* in semantics but *lowered* in two places: the IR and codegen (section 15.4).

### 4.2 Components

"Substitutable" asks whether another implementation could be used without changing its neighbors.

| Component (source lines) | Contract | Hidden coupling | Isolated test | Substitutable |
|---|---|---|---|---|
| Lexer (959) | Text to tokens with spans | Discards comments, which a formatter needs | Yes, fuzzed | Partly |
| Parser (3,278) | Tokens to AST | Human token set; no recovery or depth limit | Yes, fuzzed | Partly |
| AST (800) | Syntax tree | Handwritten `shift_spans` must visit every node kind | Yes | No |
| Loader, modules, package (2,960) | Files to one program | Joins sources by shifting spans; no file ID | Yes | Partly |
| Semantics (10,046) | AST to `Analysis` | Public maps keyed by `Span`; types named by `String` | Yes | No |
| IR (3,281) | Typed tree with drops | Mirrors semantic types; no separate verifier | Through the AST | No |
| LLVM codegen (13,599) | IR to text | Holds part of the ownership logic and async state machines | Yes | Structurally only |
| Toolchain step (in CLI) | Text to executable | Command-line flags of the installed Clang | End to end | Partly |
| Executor (57 KB of C) | Tasks, frames, queues | Called by about 20 generated entry points; thread-local state | Partly | No |
| I/O bridge and provider (in CLI) | Start, wake, cancel | ABI version check exists; Tokio-specific names | Yes, with fakes | Closest to ready |
| Query (565) | Package symbols | Bridge modules supported since #104, after this count | Yes | Not relevant yet |

The CLI crate has 14,635 source lines and holds the provider, bridge generator, and toolchain driver. If one crate is split, this is the best candidate. The motive is ownership of responsibilities, not file size.

### 4.3 Three possible directions

**A. Keep the shape and repair the seams (recommended).**

```mermaid
flowchart TD
    F[Frontend with recovery] --> AST[AST with snapshot-local node IDs]
    AST --> SEM[One semantic analysis]
    SEM --> IR[Typed IR: every drop explicit, cleanup shared]
    IR --> V{IR verifier in tests and debug}
    V --> L[LLVM text: translation only]
    L --> T[Toolchain module]
    SM[(Source map: ID to file and range)] -.-> AST
    SM -.-> IR
```

**B. Add an explicit control-flow IR for ownership.** Moves, borrows, drop flags, and drops become operations on a graph, as in Rust's MIR and Swift's ownership SIL. This is the superior design once closures, `defer`, partial moves, and resource types exist, because each adds exits that a tree handles one case at a time. It costs a new IR and a migration.

**C. Demand-driven queries from the start,** as in rust-analyzer or Blood. Best for editors on large code bases. Current timings do not justify it.

**Judgment.** Take A now. Decide on B *before* CORE-9 (closures) and CORE-12 (`defer`), not after. Reconsider C only when analysis exceeds a stated budget.

**Evidence that would decide A against B:** implement the cleanup tree (section 15.1, option B) in the current tree IR. If it needs new special cases in codegen for return, error, loop, and task exits separately, choose B.

### 4.4 Node identity

Span keys work today, so migration is not urgent. They fail when two nodes share a range, or a node has no source text. Expected triggers are a second frontend, compiler-generated code (derived conformances, desugared closures), and generic types instantiated several times. `specialized_generic_call_targets` already needs a `(String, Span)` key, an early sign of the third.

| Option | Cost now | Best use |
|---|---|---|
| Keep `Span` | None | Until the first trigger |
| **Snapshot-local node ID** | Moderate; AST, `Analysis`, and lowering change together | The first trigger |
| Item-relative position plus item path | Higher | Incremental checking |
| Persistent IDs across edits | Highest | Only with a proven consumer |

Kotlin is the closest precedent. Its older compiler stored semantic facts in a map keyed by syntax nodes; the K2 compiler moved them onto its own tree with defined phases. Ashe can make the smaller change while it has about 10,000 lines of semantics.

## 5. Lessons from other compilers

| Project | What happened | Lesson for Ashe |
|---|---|---|
| Rust | Borrow checking moved from the syntax tree to MIR, a control-flow graph | Flow-sensitive ownership fits a graph better than a tree |
| Swift | Ownership was added to an existing IR; verifier failures involving non-copyable or lifetime-dependent values are still open in late 2026 ([#94189](https://github.com/swiftlang/swift/issues/94189), [#94982](https://github.com/swiftlang/swift/issues/94982)) | Retrofitting non-copyable types is slow. Design them early |
| Kotlin | K2 replaced the frontend's fact storage ([FIR basics](https://github.com/JetBrains/kotlin/blob/master/docs/fir/fir-basics.md)) | Keep phase rules explicit |
| Zig | Its own x86-64 debug backend cut a small build from 918 to 275 ms ([2025 devlog](https://ziglang.org/devlog/2025/)) | Large gains came from replacing LLVM *and* linking, at high cost |
| Rust with Cranelift | See section 6 | Replacing only code generation yields less |

## 6. Execution strategies

| Strategy | Position | Basis |
|---|---|---|
| Ahead-of-time compilation through LLVM | Keep | Run-time parity in section 2.3 |
| Cranelift for debug builds | Do not implement. No preparation beyond the IR boundary | Rust reports speedups from negligible to about 30%, averaging 10–15% for single-crate builds ([2026 project goal](https://goals.rust-lang.org/2026/improve-cg_clif-performance.html)). Ashe's link and `dsymutil` steps would remain. |
| Less work for Clang | Do first | Shared cleanup, smaller IR, a prebuilt runtime, and skipping `dsymutil` when not needed |
| JIT or REPL | Defer | No workload. `ashe run` on a small program took about 0.5 s |
| MLIR | Defer | One source language and one lowering path |
| Link-time and profile-guided optimization | Defer | Whole programs already compile as one LLVM module |

## 7. Language design

### 7.1 Ownership and borrowing

Which restrictions are necessary?

| Restriction | Kind | Can it be relaxed? |
|---|---|---|
| No use after move | Fundamental | No |
| No overlapping mutable access | Fundamental without run-time checks | Narrow it by field and element, not remove it |
| Borrows exist only during a call | Design choice | Keep. It avoids lifetime annotations |
| Borrow only whole local variables | Implementation limit | Yes, through a model of places (CORE-10a and 10b) |
| No borrow across `await` | Conservative | Later, when the task cannot outlive the owner |
| `own` consumes copyable values too | Design choice | Keep. It already prevents reuse; copies still need a non-copyable type |

**Recommendation: keep second-class borrows.** They match mutable value semantics, described for Swift and Hylo-style languages ([arXiv 2106.12678](https://arxiv.org/abs/2106.12678)). The cost is real: a program cannot store a reference in a struct or return a view. Indexes, handles, or callback access must cover those cases. This is the clearest way to be simpler than Rust without a garbage collector.

**Add a resource type earlier.** Files, sockets, and locks must not be copied and must be closed once. The current plan makes `deinit` wait for a decision on reference types. The two are separable: a non-copyable *struct* with a destructor needs no shared references. The I/O roadmap will need this before a public streaming API.

```text
// HYPOTHETICAL syntax, for discussion only. Not approved.
struct File: ~Copyable {
    const descriptor: Int32
    deinit { closeDescriptor(descriptor) }
}
```

### 7.2 Errors

Ashe requires one exact error type in each signature. Swift's own proposal for typed errors recommends the opposite default: untyped `throws` "is better for most scenarios", because a fixed type constrains later changes ([SE-0413](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0413-typed-throws.md)).

```ashe
// IMPLEMENTED syntax. Rejected today: "error `A` must be caught or declared with `throws`".
enum A { case x }
enum B { case y }
fn a() throws A -> Int { return 1 }
fn b() throws B -> Int { return try a() }
```

```rust
// Rust: `?` converts through From
fn b() -> Result<i64, B> { Ok(a()?) }   // needs impl From<A> for B
```

```swift
// Swift: untyped throws composes without declarations
func b() throws -> Int { try a() }
```

Every layered program will meet this. Options are: declared conversion used by `try` (Rust), an untyped error form (Swift), or inferred error sets (Zig). **Adapt** the first: it stays static and explicit and needs no new run-time representation. This is an owner decision.

### 7.3 Ease of use

The same task in each language: build a list of labels.

```ruby
labels = users.map { |u| "#{u.name}: #{u.score}" }
```

```swift
let labels = users.map { "\($0.name): \($0.score)" }
```

```rust
let labels: Vec<String> = users.iter().map(|u| format!("{}: {}", u.name, u.score)).collect();
```

```ashe
// IMPLEMENTED constructs
var labels = [""]
for u in users { labels.append("\(u.name): \(u.score)") }
```

The loop is readable. The larger gap is ordinary operations: string concatenation and length, `%`, nested mutation, and maps. **Judgment:** these matter more to "easy like Ruby" than new control-flow syntax. Nothing here shows user preference; that needs a task study.

### 7.4 What to adopt, adapt, investigate, or avoid

| Idea | From | Position |
|---|---|---|
| Shared cleanup tree with drop flags | Rust | Adopt |
| Call-scoped borrows as the full borrowing model | Hylo, Swift parameter modes | Adopt as a stated rule |
| Error conversion in `try` | Rust | Adapt |
| Non-copyable structs with destructors | Rust, Swift | Adapt, before streaming I/O |
| Unary minus tighter than `*` | Rust, Swift, C | Adopt, subject to owner approval |
| Replayable property tests and deterministic task schedules | Blood | Adapt as test tools |
| Run-time contracts (`requires`, `ensures`) | Blood | Investigate later |
| Effects such as `needs` and `provide` in signatures | Blood | Avoid now. Passing a service as a parameter covers testing |
| Dependent types and required proofs | Rattle | Avoid |
| Implicit actor isolation rules | Swift | Avoid. Swift is still reducing the annotation burden |
| Dynamic typing | Ruby | Avoid |

## 8. Concurrency and runtime

The separation between language rules, executor, bridge, and provider is real: the executor owns tasks and frames, and Tokio only delivers readiness. That principle should stay.

| Layer | Owns | State |
|---|---|---|
| Language | Structure, cancellation, error priority | Implemented for the bounded slice |
| Codegen | Coroutine frames | Tied to LLVM coroutines |
| Executor (C) | Ready queue, joins, frame index | One implementation; single-threaded reference counts |
| Bridge | Wake handles, ABI version | Implemented |
| Provider | Timers, HTTP | Tokio and reqwest only |

- **Prepare now:** give the bridge operation names that do not mention a provider. It is a mechanical change while there are few consumers.
- **Do not prepare:** an executor plug-in interface. Codegen and executor evolve together.
- **Before CPU parallelism:** decide how values cross threads. Reference counts are not atomic. Transferring uniquely owned buffers avoids making every count atomic.

## 9. Interoperability

| Target | Needs a decision now | Can wait |
|---|---|---|
| C | Do not export Ashe enums or structs by layout | Broader type mapping |
| Rust | Who frees each buffer, on every generated binding | Importing arbitrary crates |
| Swift, iOS | Error and async mapping; opaque handles for owned objects | A stable Swift ABI |
| Kotlin, Android | Explicit close for handles | JNI generation, packaging |

UniFFI shows why ownership comes first. Its Kotlin objects need an explicit `close()` because finalizers are unreliable, while Rust holds the object in an `Arc` ([Kotlin lifetimes](https://mozilla.github.io/uniffi-rs/latest/kotlin/lifetimes.html)). An Ashe resource type (section 7.1) maps directly to that handle pattern. Swift 6.3 shipped the first official Swift SDK for Android, so a shared Swift layer is a possible route to both platforms. That route was not tested.

## 10. Tooling

| Tool | State | Next useful step |
|---|---|---|
| Compiler errors | Good locations; JSON output | Parser recovery, then ownership errors that show the conflicting use |
| Trap reports | None | Reason, file, line, and flushed output |
| Formatter | Absent | Keep comments in the lexer first |
| Language server | Absent | After parser recovery. At 45 ms per 1,500 functions, full re-analysis is acceptable at first |
| Debugger | Line tables | Variable locations |
| Tests | `ashe test` | Replayable seeds for property tests |
| Profiler | Native tools work | None needed |
| Package registry | Local only | Wait |

## 11. Priorities

First-pass order, by benefit against cost and by how much delay raises the price. The final lists are in Phase 4 of [`STRATEGIC_RECOMMENDATIONS.md`](STRATEGIC_RECOMMENDATIONS.md).

| # | Work | Kind | Why now |
|---:|---|---|---|
| 1 | Share synchronous error cleanup | Defect | Ordinary code can hit 17 s builds |
| 2 | Trap reason, location, and output flush | Usability | Failing programs are silent |
| 3 | Decide unary minus | Owner decision | Changes meaning; cheaper before users exist |
| 4 | Parser depth limit and recovery | Robustness | Input can crash the compiler; also needed by editors |
| 5 | Enum tagged union | Memory | Before any exported layout |
| 6 | String building and output | Speed | The one measured gap with Rust |
| 7 | Decide error conversion | Owner decision | Affects every library signature |
| 8 | Places and nested mutation (CORE-10a) | Language | Already planned; blocks maps and sets |
| 9 | Resource type with destructor | Language | Before streaming I/O |
| 10 | Choose tree IR or control-flow IR | Architecture | Before closures and `defer` |

**What not to do:** query engine, interning, second backend, MLIR, JIT, dependent types, effect system, persistent IDs, or alternate syntax. None addresses a measured problem.

## 12. Open disagreements

Both positions stay on record where evidence does not decide.

| Question | First investigation | This review | What would settle it |
|---|---|---|---|
| Is incremental analysis a leading opportunity? | Yes, after a workload exists | No. Reduce Clang and link work first | An edit trace on a project over 20,000 lines. Build incrementality if analysis exceeds 30% of the edit loop |
| Should public semantics change now? | No. Document and add tests | Decide items 3 and 7 now | Owner decision |
| When to replace span keys? | Defer; compare snapshot maps in AI-7 | At the first generated node or second frontend | The CORE-3 design: does generic instantiation need more composite keys? |
| Are effects worth studying? | Experiment or adapt | Avoid in the language | Write one deterministic I/O test with a service parameter and compare |

## 13. Reproducing the measurements

Scripts, programs, a prototype patch, and raw results are in [`experiments/`](experiments/README.md). The main one is `cleanup_scaling.py`.

Unary minus and silent trap:

```ashe
fn twice(a: Int, tight: Bool) -> Int {
    if tight { return (-a) * 2 }
    return -a * 2
}
fn main() {
    print("before")
    print(twice(4611686018427387904, true))
    print(twice(4611686018427387904, false))
}
```

As written this prints nothing and exits 1, including the two lines that ran before the trap. With `true` in the last call it prints all three lines. With literal constants instead of parameters, the compiler rejects the program.

## 14. External sources

Accessed 2026-12-27. Primary unless noted.

- Rust compiler performance survey: <https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results/>. Over 3,700 self-selected responses; 55% wait more than ten seconds per rebuild.
- Blood at `2be9cb629007127ce459b0fe6cb4359863f5cc9d`: <https://github.com/anomalyco/blood>.
- Rattle at `3237c1496bb7566637d2bacf51c67d8c984d4e56`: <https://github.com/anthropics/rattle>.
- Type errors and agent repair: <https://arxiv.org/abs/2606.01522>. More detailed type errors generally improved repair. This supports investing in diagnostics; it did not test Ashe.
- Compiler access for agents: <https://arxiv.org/abs/2601.12146>. Access to `gcc` raised compile success by 5.3 to 79.4 points across 16 models.
- Section 15 and 16 sources are linked where used: rustc `DropTree`, Swift type layout and evolution proposals, Rust `Option` layout, and `AsyncDrop`. Swift, Zig, Ruby, and Rust behavior was also run locally.
- Not covered: Reddit (blocked), Go and Roslyn internals, and MLIR measurements.

## 15. Root causes

Section 2 lists symptoms. This section explains them. Programs, scripts, and raw numbers are in [`experiments/`](experiments/README.md).

### 15.1 Cleanup on early exits

**The defect is wider than first reported.** Early `return` grows like `try`. No error handling is needed to trigger it.

| Exits, each leaving one array live | 100 | 200 | 400 |
|---|---:|---:|---:|
| Release build, `try` | 0.68 s | 2.45 s | 16.81 s |
| Release build, `return` | 0.71 s | 3.77 s | 21.99 s |
| Drop calls in LLVM text, `try` | 5,051 | 20,101 | 80,201 |
| Same `try` program in Rust, `-O` | 0.22 s | 0.34 s | 0.66 s |
| Same `try` program in Swift, `-O` | 0.50 s | 1.62 s | 11.38 s |

**Where the growth starts.** There are three layers, and each makes the previous one worse:

1. **IR lowering creates it.** `annotate_error_drops` (`ashe-ir/src/ownership/drop_helpers.rs`) stores a complete list of live bindings on every `try` and `throw`. `return` carries a complete list too. The n-th exit lists n bindings, so the IR already holds about n²/2 entries.
2. **Codegen turns it into text.** `route_error` reuses only the most recent cleanup block with an identical key. A new live binding always changes the key. `return` does not try to share.
3. **LLVM pays for it.** With 200 exits, 76% of LLVM pass time was in one late pass, the "Control Flow Optimizer", which merges identical block endings. With that merging disabled, Clang took 0.65 s instead of 2.47 s, but the object file grew from 18 KB to 335 KB. Release builds are therefore slow *because* LLVM rebuilds the sharing that Ashe discarded.

With 400 calls, Clang compilation takes 16.5 s of 16.8 s. Linking takes about 0.1 s and is not affected.

**Duplicated cleanup paths found:** `try` and `throw` (`error_drops`), `return` (`drops`), `break` and `continue` (separate `Drop` statements), block results (`cleanup`), pending temporaries (codegen only), and task groups (codegen only).

**How others do it**

| Compiler | Approach | Result here |
|---|---|---|
| Rust | [`DropTree`](https://github.com/rust-lang/rust/blob/HEAD/compiler/rustc_mir_build/src/builder/scope.rs): each node is one drop plus a link to the next. Equal suffixes share a node | Grows mildly |
| Swift | SILGen has a cleanup stack and emits the pending cleanups at each exit. Its raw SIL held 80,209 destroys for 400 calls | **Quadratic too** |

So this is a real trap that a mature compiler also has. Swift is not a model to copy for this part.

**Prototype.** A 72-line throwaway patch in `route_error` emits one block per distinct suffix. Each block drops one binding, then jumps to the next.

| `try` calls | 100 | 200 | 400 | 800 |
|---|---:|---:|---:|---:|
| Drop calls | 200 | 400 | 800 | 1,600 |
| Release build | 0.32 s | 0.36 s | 0.46 s | 0.74 s |
| `ashe check`, before | 0.011 s | 0.026 s | 0.068 s | not repeated |
| `ashe check`, prototype | 0.008 s | 0.024 s | 0.064 s | 0.228 s |

`check` barely moves, because the lists in the IR remain. A backend fix removes about 97% of the time at 400 calls but leaves the root cause.

**Evidence that sharing is safe:** 200 random programs with conditional moves, nested catches, loops, and breaks gave the same output, exit code, and allocation counts before and after. The CLI suite passed with one exception. That test expects exactly three cleanup blocks and finds four; it checks the shape, and it stops before running the program. The prototype skips task groups, async functions, and pending temporaries.

**Alternatives**

| Option | Cost | Assessment |
|---|---|---|
| A. Share suffixes in codegen | Small | Quick relief. IR stays quadratic; each exit kind needs its own work |
| **B. Cleanup tree in the IR**: a table of nodes `(binding, next)`; each exit names a node and a target | Moderate | **Recommended.** Linear at the source, covers every exit, and keeps the tree-shaped IR |
| C. Full control-flow IR | High | Best if closures, `defer`, and partial moves arrive together |
| D. One cleanup block guarded by drop flags | Small | Linear, but writes a flag for every binding on the normal path |
| E. Separate cleanup functions | Moderate | Saves nothing over blocks and needs access to the caller's locals |

**What must hold:** newest binding first; each binding dropped at most once; moved bindings skipped through their flag; pending temporaries dropped before bindings; the error value outlives cleanup; a nested catch stops at its own depth.

**Tests needed:** linear growth for `try`, `throw`, `return`, `break`, and `continue`; drop order observed through allocation events; random equivalence as above; conditional moves and nested catches; temporaries pending in call arguments; task groups and cancellation; debug locations; AddressSanitizer. Replace exact block-count assertions with growth bounds.

**Why it matters for the roadmap:** `CORE_LANGUAGE_II.md` §8 plans to lower `defer` onto existing exit edges, and §9 says its cost "equals the cleanup code at each exit". With today's lowering, `defer` would inherit the same growth. A shared tree should come before CORE-12.

### 15.2 Enum storage

**Cause (code).** The LLVM type is a struct containing one struct *per case*. Values are built with `insertvalue` and read with `extractvalue`, which need a typed slot at a fixed index. LLVM has no union type, so sharing storage requires going through memory or a raw word array. Giving each case a slot avoids that. It is a reasonable first design and it is correct: only the active case is read, compared, or dropped.

**No constraint requires it.** Ownership works through the tag, not through storage. The language does not promise a layout. Current C exports do not pass enums. The layout is free to change now and will stop being free once an enum crosses a compiled boundary.

| Type | Ashe | Rust | Swift (size / stride) |
|---|---:|---:|---:|
| Four cases, one `Int` each | 40 B | 16 B | 9 / 16 B |
| Cases `Int8`, `Int`, `String`, none | 40 B | 24 B (`repr(C)`: 32) | 17 / 24 B |
| `Int?` | 16 B | 16 B | 9 / 16 B |
| `String?` | 16 B | 24 B, same as `String` | 16 B, same as `String` |

Ashe sizes are computed from the emitted LLVM types. The others were printed by each compiler. A `String` is 8 B in Ashe (a pointer), 24 B in Rust, and 16 B in Swift.

| 1M values | Ashe | Rust |
|---|---:|---:|
| 4 cases | 0.02 s, 84 MB | 0.01 s, 20 MB |
| 16 cases | 0.06 s, 280 MB | 0.01 s, 20 MB |
| 64 cases | 0.31 s, 1,067 MB | 0.01 s, 20 MB |

The cost is therefore time as well as memory.

**Is a tagged union viable? Yes, in two separate steps.**

1. **Shared payload:** `{ tag, [n × word] }`, sized and aligned for the largest case. To read a case, store the value and load it through that case's struct type. LLVM normally removes the temporary.
2. **Niches:** use invalid bit patterns as the tag. The first one is cheap: a `String` or `Array` pointer is never null, so `String?` could be 8 B. Swift describes five layout strategies, including these ([type layout](https://github.com/swiftlang/swift/blob/main/docs/ABI/TypeLayout.rst)). Rust guarantees only a short list of null-pointer cases ([`Option`](https://doc.rust-lang.org/std/option/index.html#representation)).

| Concern | Effect |
|---|---|
| Alignment and padding | Payload uses the largest alignment. Padding is undefined, so equality and hashing must stay per case |
| Destruction | Unchanged logic: switch on the tag, drop that case only |
| Pattern matching | Same source rules. Payload reads move from `extractvalue` to memory |
| Partial moves out of a payload | Need care: the payload must count as moved before the storage is reused |
| C boundary | Define a separate, explicit C form later. Never expose the internal layout |
| Task transfer and async frames | Smaller frames; the size guard for array elements must use the new layout |

**Classification.** *Correct first representation:* yes. *Suitable for production:* no. Syntax trees, messages, and errors with many cases are the usual reason to use enums.

**Tests needed:** sizes for each shape; every case round-trips; mixed alignment; nested, optional, and array payloads; drop once per case; equality with dirty padding; the same under AddressSanitizer in both profiles.

### 15.3 Strings

**Cause.** The time goes to a C memory stream opened for each interpolation. A C model of the generated code removes one mechanism at a time (1M strings, calm host):

| Variant | p50 | Saved |
|---|---:|---:|
| Ashe program | 331.8 ms | |
| C model of the same steps | 329.0 ms | |
| Number formatted without heap allocations | 291.5 ms | 38 ms |
| No memory stream | 98.0 ms | **194 ms** |
| Digits converted directly instead of `snprintf` | 51.2 ms | 47 ms |
| Header and bytes in one allocation | 34.9 ms | 16 ms |
| Rust `format!`, for reference | 82.6 ms | |
| Swift, text fits inline (≤ 15 bytes) | 47.8 ms | |
| Swift, longer text | 120.3 ms | |

| Suspect | Verdict | Evidence |
|---|---|---|
| Allocations | **Main cause**, through the stream | 6.0 allocations and 1.0 reallocation per string, 1.26 KB requested. Rust: 1.0 and 0.9, 95 B |
| Codegen choice of C stdio | **Main cause** | About 70% of the time disappears without the stream and the number round trip |
| Copies | Minor | Included in the steps above |
| Two allocations per string | Minor | 16 ms |
| Array growth, retain, equality | Not a cause | The same program with one constant string takes 9.6 ms |
| UTF-8 validation | Not a cause | Runs only at the foreign-function boundary |
| No `append` or `reserve` | **A separate, worse problem** | See below |

**Building a string in a loop is quadratic.** `s = "\(s)x"` is the only way to accumulate text, and it copies everything each time: 50,000 / 100,000 / 200,000 steps took 78 / 362 / 1,656 ms. This is a language and library gap, not a codegen one.

**Output** has its own cause: one `putchar` call per byte. A C program doing the same took 1,167 ms for a million lines, against 1,162 ms for Ashe. Using `fwrite` took 114 ms.

**Recommendation, in order:** (1) use `fwrite` for output; (2) replace the stream with "measure, allocate once, fill"; (3) decide on an in-place `append` for uniquely owned strings, as arrays already have; (4) only then consider one allocation per string. Inline short strings can wait: they complicate every operation and need a profile.

### 15.4 Ownership in the LLVM backend

The earlier verdict, "ownership logic lives in the backend", was too broad. Four kinds of work are mixed there:

| Kind | Examples | Right place? |
|---|---|---|
| **Language decisions** | Move state, borrow conflicts, `Copyable`, task captures | Yes. All in `ashe-semantics`. None were found in codegen |
| **Lowering of decisions already made** | Drop lists, moves, and most retains in `ashe-ir`. In codegen: drop flags found by scanning for moves (`move_sources`), which temporaries are pending, retaining a borrowed block result, payload ownership in `switch`, task-child cleanup | **Partly not.** The codegen items should be explicit in the IR |
| **Instruction generation** | Retain and release routines, reference counts, layouts, reading a flag | Yes. Backend work |
| **Backend-specific optimization** | Sharing await cleanup, coroutine frame storage | Yes, if it cannot change behavior |

**Not a design defect in itself.** Rust and Swift also generate destructor code in the backend. The question is whether the backend must *decide* anything.

**Would a second backend repeat semantic decisions?** It would not repeat type or borrow rules. It would have to rediscover five lowering facts: which bindings need flags, when a temporary dies, when a borrowed result needs a retain, who owns a `switch` payload, and the order of child cancellation. Each is a chance to disagree about double frees or leaks.

**Proposed IR contract** (internal; no source change):

- Every binding says whether it needs a drop flag.
- Every owned temporary has an ID and an explicit end: dropped, moved, or stored.
- Every exit names a cleanup node (15.1) and a target.
- Every `switch` payload says "borrow" or "move".
- Every borrowed-to-owned change is an explicit `Retain`.

A small checker can then verify, before LLVM, that each owned value ends exactly once on every path. The existing check in `function_temporaries.rs` has the right idea but runs inside the backend. Coroutine frames can stay backend-specific.

### 15.5 Traps

**Cause.** Failed checks call `llvm.trap`, which stops the process at once. The reason is known when the code is generated but is discarded. Output still in the C buffer is lost. This also happens on a terminal when using `ashe run`, which hides the signal behind exit code 1.

Same faults in other languages, output sent to a file:

| Program | Message | Location | Earlier output kept | Same in all profiles |
|---|---|---|---|---|
| Ashe | No | No | No | **Yes** |
| Rust | Yes | Yes | Yes | No: release integer overflow wraps by default |
| Swift, debug | Index: yes. Overflow: no | Library line | No | Traps, but the message changes |
| Swift, `-O` | No | No | No | Traps, but the message changes |
| Zig `Debug`, `ReleaseSafe` | Yes | Yes, with trace | Not tested: the program wrote to standard error | No |
| Zig `ReleaseFast` | None; it read out of bounds and printed `0` | – | – | No |

Ashe already has the most consistent *behavior*. It lacks the *report*.

**Cost, measured.** Replacing each trap with a call to one cold function that flushes output, prints a site number, and aborts changed no median by more than 0.6% over five programs. Code grew by 44 to 88 bytes per program.

| Option | Report | Cost | Assessment |
|---|---|---|---|
| Debug information only | Needs a debugger | None | Not enough alone |
| `llvm.ubsantrap` with a code | Reason, through the signal | Tiny | Fallback for size-limited builds |
| **Cold report function: reason, file, line** | Everything | Small | **Recommended in both profiles** |
| Full stack trace | Most | Library and debug information | Later |

**Rules to decide:** traps stay non-recoverable; the message goes to standard error; the process still ends abnormally; flushing is best effort. Flushing from a second thread could block on a lock, so revisit it before CPU parallelism. Existing tests assert that a trap prints nothing (`CORE_2_NUMERICS.md` §14.4), so they must change on purpose.

## 16. Decisions that need the owner

These are proposals. Nothing here is implemented or approved.

### 16.1 Unary minus

**Today:** `NEGATION_OPERAND` in `ashe-parser/src/expressions.rs` is one level above addition, so prefix `-` absorbs `*` and `/`. It would also absorb `%`, which CORE-2B-2 will add. `SYNTAX.md` documents it. `~` already binds tighter than `*`, so the two prefix operators differ. `CORE_2_NUMERICS.md` approved the level of `~` but does not record a decision about `-`.

**Effect of binding tighter,** checked for all 65,536 pairs of 8-bit values:

| Operator | Different values | Trap today, work after | Work today, trap after |
|---|---:|---:|---:|
| `*` | 0 | 13 | 1 |
| `/` | 0 | 0 | 253 |
| `%` (not implemented yet) | 0 | 0 | 254 |

**No program would print a different number.** Only the trapping cases change, and every new trap has `Int.min` on the left, where `-a` itself does not fit. This is the behavior of Rust and Swift. Ruby also binds tighter: `-a / 2` with `a = 7` gives `-4`.

> **Correction (2026-12-27).** The statement "No program would print a different number" is wrong; the original text above is kept as a record. The table covers only a leading sign. When the sign follows `*` or `/`, results can change: `12 / -2 * 3` prints `-2` today and would print `-18`. See [`A1_UNARY_PRECEDENCE_SPEC.md`](A1_UNARY_PRECEDENCE_SPEC.md#51-correction-to-earlier-research).

| Expression | Today | Proposed |
|---|---|---|
| `-a * 2`, `a = 2^62` | Trap | `-9223372036854775808` |
| `-9223372036854775808 / 2` | Compile error | `-4611686018427387904` |
| `-a / 2`, `a = Int.min` | `4611686018427387904` | Trap |
| `-9223372036854775808`, `- -a`, `3 - -a`, `-a << 1`, `-a.method()` | – | Unchanged |

`Int.min` literals keep working, because the checker treats a negated literal as one value.

**Proposal: ADOPT.** Change the constant to `MULTIPLICATIVE + 1`. Tried in a throwaway build: of the parser, semantics, IR, codegen, and CLI tests, one failed, and it asserts the old shape. Outside parser tests, a text search found one use, `print(-7 / 3)`, whose result is the same. Decide before CORE-2B-2 adds `%`, and update `SYNTAX.md`.

**Tests:** the parse shape of `-a * b`, `-a / b`, `-a % b`, `- -a`, `-a << b`, `-a + b`, `-a.b()`; `Int.min` for every signed width; constant and run-time results agree; trap cases in both profiles.

### 16.2 Error composition

**Today** an error is matched by exact type, and `catch` receives rendered *text*. A layer can translate an error only by turning it into a string. This runs and prints `wrapped(x(7))`:

```ashe
// IMPLEMENTED syntax
enum A { case x(Int) }
enum B { case wrapped(String) }
fn a(i: Int) throws A -> Int {
    if i > 0 { throw A.x(i) }
    return 1
}
fn b(i: Int) throws B -> Int {
    do { return try a(i) } catch error { throw B.wrapped("\(error)") }
}
fn main() { do { print(try b(7)) } catch error { print(error) } }
```

The cause is the calling convention: the error result is a pointer to text. **Any typed solution needs a typed error value first,** which is the hidden core of CORE-6.

| Approach | Ergonomics | Exhaustive handling | Run-time cost | Fit with Ashe |
|---|---|---|---|---|
| Explicit `catch` and rethrow | Verbose | Yes, once `catch` is typed | None | Needs only CORE-6 |
| Rust: `From` used by `?` | Very good | Yes | One conversion | Needs a generic conversion protocol, beyond CORE-4 |
| **Wrapping case declared in the enum** | Very good | Yes | One enum construction | Good. No general protocol needed |
| Swift: untyped `throws` | Best | No | Allocation and dynamic type | Poor. Ashe has no existential values |
| Zig: inferred error sets | Very good | Yes | None | Payloads are not supported there; inference across recursion is hard |
| Anonymous unions `A \| B` | Good | Yes | None | CORE-6 excludes them; conflicts with nominal enums |

```text
// HYPOTHETICAL syntax. Not approved.
enum LoadError {
    case storage(from StorageError)   // `try` may wrap a StorageError here
    case missing(String)
}
fn load() throws LoadError -> Data { return try readFile() }
```

**Proposal: ADAPT in two steps.** (1) In CORE-6, carry a typed error value and allow explicit rethrow. (2) Let `try` wrap through one case marked in the enum. Limits: one step only, never a chain; two cases wrapping the same type are an error; the untyped `catch error` keeps its text meaning. **EXPERIMENT** with step 2 on real layered code before fixing the spelling.

### 16.3 Resources that cannot be copied

**Correction.** The first version of this review said `own` protects little because almost every type is copyable. That was wrong in part. `own` *does* consume the binding for any type: using it afterwards is an error. Three things are still missing:

| Program | Result today |
|---|---|
| `close(file)` twice, with `close(file: own File)` | Rejected: `semantic.use_after_move` |
| `const second = file`, then close both | Accepted. Closes the same descriptor twice |
| Never call `close` | Accepted. The resource leaks silently |

So the move checker exists. The gaps are *forbidding copies* and *guaranteeing destruction*.

| Model | Copy | Destruction | Lesson |
|---|---|---|---|
| Rust | Off unless declared | `Drop`, cannot fail or wait | Explicit `close` is still needed to see errors |
| Swift | On; `~Copyable` turns it off | `deinit`, cannot throw | Shipped in stages: [SE-0390](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0390-noncopyable-structs-and-enums.md), then generics (SE-0427), standard-library types (SE-0437), and partial consumption (SE-0429) |
| C++ | On; deleted by hand | Destructor | A moved-from object still runs its destructor. Avoid this |

Asynchronous destruction is unsolved elsewhere: Rust's [`AsyncDrop`](https://doc.rust-lang.org/nightly/unstable-book/language-features/async-drop.html) is still an unstable feature.

```text
// HYPOTHETICAL syntax. Not approved.
struct File: ~Copyable {
    const descriptor: Int32
    deinit { closeDescriptor(descriptor) }         // cannot throw or await
}
fn close(file: own File) throws IOError { … }      // reports the error
```

**Minimum scope**

| Step | Adds | Needs |
|---|---|---|
| 1 | Structs that cannot be copied. A struct containing one is also non-copyable | Existing move checking |
| 2 | `deinit`: synchronous, cannot throw or suspend; runs through existing drop flags and exits | 15.1 first |
| 3 | A way for `close` to end the value without running `deinit`. Every path must do one or the other | Step 2 |
| Not yet | Generic arguments, `Array`, `Optional`, enum payloads, moving out one field, async destruction, shared ownership | Each has its own design |

**Interactions**

- **Errors:** a value alive when an error propagates is destroyed newest first, like any other binding.
- **Cancellation:** a task is joined before its resources are released, as `EXECUTOR_AND_MEMORY_CONTRACTS.md` §4.4–4.8 requires. `deinit` may start an abort but cannot wait for one. A graceful network close must be an explicit `await`.
- **Foreign functions:** the wrapper owns the handle, so exactly one release function belongs to it.
- **Generics:** an unconstrained `T` must reject these types until generic code is checked for hidden copies.

**Dependencies.** Steps 1 and 2 need neither methods (CORE-4) nor the reference-type decision that `CORE_LANGUAGE_II.md` §3.9 waits for. Methods make `file.close()` pleasant. `IO3_B2_CORE_IO_HANDOFF.md` §10, question 4, asks whether `Client` should be a non-copyable owner, so this should be decided before that API is public.

**Proposal: PREPARE now, implement before streaming I/O.**

## 17. Areas the first pass covered thinly

The existing documents already cover developer needs, competitive position, provider conformance, and the experiment protocol. Only gaps are filled here.

**Invariants and test quality.** A bug here matters only if some test can fail. Each invariant needs one owner:

| Invariant | Checked today | Gap |
|---|---|---|
| Every owned value ends exactly once | Backend check for temporaries; sanitizer tests; finite matrix | No check on the IR. No random programs |
| Cleanup work grows linearly | Async await counts only | `try` and `return` had no growth test, so the defect went unseen |
| Debug and Release agree | Selected programs | No random comparison |
| The parser never crashes | Fuzzing with inputs up to 4,096 bytes | Deep nesting that overflowed at 20,000 parentheses is outside that limit |
| Constant and run-time arithmetic agree | Numeric tests | Precedence was asserted, not questioned |

**Differential testing works here and is cheap.** The random generator used for section 15.1 is about 60 lines. It compared two compilers over 200 programs, both profiles, with allocation counts. **ADOPT** the same method in three uses: old against new compiler during refactors, Debug against Release, and constants against run time. A failing seed can be replayed. Assertions on exact block counts, by contrast, failed on a correct change.

**Reuse or build**

| Need | Choice | Reason |
|---|---|---|
| Random program generator | Build, small | It must know Ashe's ownership rules |
| Input fuzzing | Reuse `cargo-fuzz` | Already in place |
| IR ownership checker | Build | The rules are Ashe's own |
| Shortest float text | Reuse Ryu | Already evaluated in CORE-2B-0 |
| Integer text and string fill | Build, tens of lines | Smaller than any dependency; removes stdio |
| Trap report | Build on libc | One function |
| Stack traces | Reuse later | Platform-specific and hard |

**Agents and tooling.** JSON diagnostics already give stable codes and ranges. A use after a move reports only the *use*. It does not say *where the value was moved*, and an overlapping borrow does not point to the other argument. A `related` list of locations would help people, editors, and agents equally. Schema version 1 does not mention such a field, so this is a contract change. It should come before any second syntax. Whether it improves agents' results is untested: compare the same repair tasks with and without it.

**Benchmark method: lessons from this work**

- Check that the changed compiler really changed. A copied `target` directory once gave a "prototype" identical to the original.
- Grow the input. A single size hid the quadratic behavior.
- Include a control. `Int` locals proved that drops were responsible.
- Remove one mechanism at a time to find a cause. A profiler named symptoms.
- Compare with more than one language. Rust alone suggested that this problem was solved everywhere; Swift showed otherwise.

## 18. What the second investigation changed

| Status | Conclusions |
|---|---|
| **Confirmed** | One semantic authority; typed IR; no rewrite; no second backend, MLIR, or query engine now; provider substitution unproven |
| **Complemented** | Async cleanup growth (also `try` and `return`); enum storage (time as well as memory); trap reports (cost measured) |
| **Questioned** | Incremental analysis as the first optimization; Cranelift's expected benefit; centralized ownership; deferring every semantic decision |
| **Discovered** | Quadratic exits; stream-based strings; quadratic accumulation; silent precedence traps; text-only errors; double close through copies; parser stack overflow |

**Corrections to this review's own first version**

| First version | Now |
|---|---|
| Cleanup growth comes from `route_error` in codegen | It starts in the IR; codegen and LLVM amplify it (15.1) |
| Only error exits are affected | Early `return` is affected as well (15.1) |
| Ownership logic wrongly lives in the backend | Only part of the lowering does; no language rules (15.4) |
| `own` has little to protect | It prevents reuse. Copies and forgotten cleanup remain (16.3) |
| `ashe symbols` refuses packages with bridge modules | Fixed on `main` by #104 after the first version |
