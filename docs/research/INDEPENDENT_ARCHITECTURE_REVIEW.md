# Independent architecture review

**Date:** 2026-12-27. **Code reviewed:** `1b88ca44c62417b3aee0ef969d46e9658fd84526`. `origin/main` was `d894672` when this was written; its one extra PR (#106) changes documentation only.

This is a second investigation, done separately from the one recorded in the other eight documents here. Conclusions were written down before those documents were read, then compared with them. It is research: it does not change the language, the official roadmap, or any release gate.

## Conclusions

1. **The overall direction is right.** One semantic authority, a typed IR, LLVM kept behind that IR, and second-class (call-scoped) borrows are sound choices. No rewrite is justified.
2. **The most urgent problem is a reproducible scaling defect.** A function with many fallible calls and live owned values generates quadratic cleanup code. With 400 such calls a release build takes 17 s; the equivalent Rust takes 0.6 s (section 2.1).
3. **Backend work, not analysis, dominates build time.** Ashe's own stages take about 45 ms for 1,500 functions; Clang takes 532 ms (debug) to 985 ms (release). An incremental query engine would not help the workloads measured.
4. **Numeric and array code already matches Rust; string building does not.** Five workloads are within 3% of Rust on median time. A string-building workload is 4 times slower.
5. **Ownership has little to protect today.** Every source type except `Future` is copyable. The value of `own` arrives with a non-copyable resource type and deterministic destruction, which the roadmap leaves in "Later".
6. **The hardest part to change later is the language surface:** error composition, unary minus, enum layout exposure, and place mutation. These deserve decisions before more syntax is added.

## 1. Method and limits

| Item | Value |
|---|---|
| Host | macOS, arm64. No Linux run was made. |
| Tools | rustc 1.99.1, Homebrew Clang 22.1.8, Ashe release build of the commit above |
| Runtime samples | 11 interleaved runs per program; output compared between languages |
| Load | Load average 2.5–3.7 for the runtime and cleanup tables. Phase timings and enum memory were taken earlier at about 17, so read those as approximate. |

- These are small synthetic programs. They show mechanisms, not application performance.
- The repository test suite was not run, because no code changed.
- Blood and Rattle were read at pinned commits but not built or run.
- Rattle is published by Anthropic, which also makes the model that wrote this review. Weigh the Rattle judgments with that in mind.
- The brief for this review reached the reviewer cut off partway through its tooling section, so later requirements could not be followed.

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

**Cause (code).** `route_error` in `crates/ashe-codegen-llvm/src/function_errors.rs` (lines 182–263) reuses a cleanup block only when its key equals the *single most recent* key. Every new owned local changes the key, so every call emits a full copy of all drops. The `Int` control stays flat, which confirms that managed drops are the cause.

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
| Ownership cleanup is centralized | DISAGREED | IR lowering inserts drops, but drop flags, temporaries, and error cleanup live in the LLVM backend |
| Incremental analysis is the first-ranked optimization | DISAGREED | Analysis is a small part of measured builds |
| A Cranelift backend has potentially large benefit | DISAGREED | Rust's own figures show an average of 10–15% for a single crate (section 6) |
| No public semantic change should happen now | DISAGREED | Some decisions get more expensive with every program written (section 7) |
| `ashe-ir` depends on `ashe-parser` | DISAGREED | It is a development dependency, used only by tests |
| MLIR: "REJECT" in one table, "DEFER, not rejected" in another | OUTDATED | The later "DEFER" is the consistent position |
| PR #104 and `main` state | OUTDATED | #106 has merged, and #107 (float printing) is open. #104 is still a draft. |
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

Two details matter. The AST goes to lowering *beside* `Analysis`, so both must agree on spans. Ownership is decided in three places: semantics, IR lowering, and codegen.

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
| Query (565) | Package symbols | Refuses packages with bridge modules | Yes | Not relevant yet |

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

**Evidence that would decide A against B:** implement cleanup sharing (section 2.1) in the current tree IR. If it needs new special cases in codegen for return, error, loop, and task exits separately, choose B.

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
| `own` for copyable types | Mostly an optimization today | Gains meaning with resource types |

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

Ordered by benefit against cost and by how much delay raises the price.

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

Cleanup scaling. Run in an empty directory with the path of the `ashe` executable:

```python
import subprocess, sys, time

ASHE = sys.argv[1]

def timed(command):
    start = time.perf_counter()
    subprocess.run(command, check=True, capture_output=True)
    return time.perf_counter() - start

for n in (50, 100, 200, 400):
    calls = "".join(f"const a{i} = try g({i})\n" for i in range(n))
    source = (
        "enum E { case x }\n"
        "fn g(i: Int) throws E -> Array<Int> { if i < 0 { throw E.x }\n return [i] }\n"
        "fn h() throws E {\n" + calls + "}\n"
        "fn main() { do { try h()\n print(1) } catch error { print(error) } }\n"
    )
    with open("d.ashe", "w") as file:
        file.write(source)
    debug = timed([ASHE, "build", "d.ashe", "-o", "debug.out"])
    release = timed([ASHE, "build", "d.ashe", "-o", "release.out", "--release"])
    print(n, f"debug {debug:.2f}s release {release:.2f}s")
```

For the control, change `Array<Int>` to `Int` and `return [i]` to `return i`. The Rust version uses `Vec<i64>`, `?`, `#[inline(never)]`, and `-C panic=abort`.

String workload:

```ashe
struct U { id: Int, name: String }
fn main() {
    var us = [U(id: 0, name: "a")]
    for i in 0..<1000000 { us.append(U(id: i, name: "user \(i)")) }
    var c = 0
    for u in us { if u.name == "user 777" { c = c + u.id } }
    print(c)
}
```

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

Enum memory: an enum with *n* cases `case c0(Int)` and so on, an array of one million values, and peak resident memory from `/usr/bin/time -l`.

## 14. External sources

Accessed 2026-12-27. Primary unless noted.

- Rust compiler performance survey: <https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results/>. Over 3,700 self-selected responses; 55% wait more than ten seconds per rebuild.
- Blood at `2be9cb629007127ce459b0fe6cb4359863f5cc9d`: <https://github.com/anomalyco/blood>.
- Rattle at `3237c1496bb7566637d2bacf51c67d8c984d4e56`: <https://github.com/anthropics/rattle>.
- Type errors and agent repair: <https://arxiv.org/abs/2606.01522>. More detailed type errors generally improved repair. This supports investing in diagnostics; it did not test Ashe.
- Compiler access for agents: <https://arxiv.org/abs/2601.12146>. Access to `gcc` raised compile success by 5.3 to 79.4 points across 16 models.
- Not covered: Reddit (blocked), Go and Roslyn internals, and MLIR measurements.
