# Evidence for the expression, `unsafe`, property and `Future` design

Supports [`../CORE_EXPRESSIONS_DESIGN.md`](../CORE_EXPRESSIONS_DESIGN.md) (#241). Base:
`origin/main` `129874d` (includes #239). Host: macOS ARM64, rustc 1.99.1, clang 22.1.8. Linux was not run.

Bases differ by section and are historical snapshots, so "today" means at that commit:

| Section | Commit |
| --- | --- |
| §1 table, §3 first measurement and suite | `129874d` (the timings shown in the §3 table, `8cb91af`) |
| §1.1–§1.3, §3 second measurement | `413d404` |
| Audit and `Future` scenarios of the plan | `crates/` of `main` `64213d1`, unchanged in `b0bb09b`; the audit corpus, `7a17be5` |

## 1. What `main` does today (executed)

| Program | Result |
| --- | --- |
| `const r = { ... }`, bare `{ }` statement | parse error: `expected an expression, found LeftBrace` |
| `const m = if ... else ...`, `const m = switch ...` | parse error |
| `switch` with `case 200:` | parse error: `` expected `.` before switch case `` |
| `var area: Int { ... }` in a struct | parse error: `expected `}` after struct fields, found Var` |
| `fn` or `extension` in or around a struct | parse error: no methods, no `extension` |
| Protocol `var name: String { get }` satisfied by a field | runs |
| `unsafe { 10 + 20 }`, `unsafe { unsafe { 1 } }` | runs, no diagnostic |
| `try`, `await`, moving a locally declared `Future` out of `unsafe` | runs |
| `break` in an `unsafe` statement | runs |
| `await unsafe { f }` | moves `f` (#207 step 1) |
| `fn f() -> Int { 1 + 1 }` | `not all paths return a value` |
| `await` twice on `f`, on `a[0]`, or on `f` in a loop (`Int` result) | runs |
| `own Future<Int>` parameter | `unknown type `Future``: the type cannot be written |

Defects found while probing. They are not fixed by this change:

| Program | Result |
| --- | --- |
| `const r = unsafe { return 7 }` | clang rejects the emitted IR: `%v0 = alloca void` |
| `const r = unsafe { break }` inside a loop | same |
| `const r = unsafe { const a = 1 }`, `r` unused | same |
| `const r = unsafe { const a = 1 }` then `print(r)` | `code generation error: UnsupportedType(Unit)` |
| `const r = unsafe { if true { 1 } else { 2 } }` | `UnsupportedType(Unit)`: `if` is a statement |

Line breaks are not significant: `const c = a`, newline, `-b` is one expression.

Already present and reusable: the `unsafe` block is an expression with scope, tail value,
ownership transfer and cleanup through parser, semantics, IR and LLVM. Absent: any warning
severity, methods, `extension`, literal patterns, closures.

### 1.1 Programs EXPR-01a must handle (reproduced on `413d404`)

`ashe check` prints `Checked` for the ones that fail later in clang.

| Program | Result today |
| --- | --- |
| `const r = unsafe { return }` / `{ return 7 }` / `{ break }` | invalid IR (`alloca void`) |
| `const r = unsafe { unsafe { return } }` | invalid IR |
| `const r = unsafe { const a = 1 }`, unused | invalid IR |
| same, then `print(r)`; `const r = unsafe { if true { 1 } else { 2 } }` | `UnsupportedType(Unit)` from code generation |
| `print(unsafe { return })` | `UnsupportedType(Unit)` |
| `const r: Int = unsafe { return 7 }` | rejected: `expected type Int, found Unit` |

### 1.2 Never-awaited future

```ashe
async fn v() -> Int { return 1 }
fn main() { taskgroup { const f = v() } }
```

Happens when the program has no `await` at all (an awaited sibling, an `async const` or an
`await` elsewhere avoids it). `ashe check` succeeds; `ashe run` and `build`, Debug and
Release, fail to link (`Undefined symbols: _ashe_io_queue_finish_frame`,
`_ashe_io_resume_begin`, ...). With a second, awaited future in the group it runs.

### 1.3 Line breaks change results silently

| Program (with `a = 10`, `b = 3`, `xs = [4, 5]`) | Result |
| --- | --- |
| `const c = a`, newline, `-b`, then `print(c)` | `7` |
| same inside `unsafe { ...; c }` | `7` |
| `const c = xs`, newline, `[0]`, then `print(c)` | `4` |

Swift 6 prints `10` and warns that `-b` is unused; Rust prints `7`, but its statements end in
`;`. `ashe fmt` keeps the lines and prints `- b`. This is why D2 was approved.

## 2. Comparison

**E** executed here, **D** official documentation, **S** source read, **—** not verified.
Nothing here is adopted only because another language has it.

### `unsafe`

| Language | Behaviour | Evidence |
| --- | --- | --- |
| Rust | `unsafe` block; `unused_unsafe` warns by default, on the outer block if it has no operation of its own, on the inner one if the outer has | E |
| Swift | `-strict-memory-safety` (SE-0458, 6.2): `unsafe` expression; `no unsafe operations occur within 'unsafe' expression` warning | E, D |
| Goose | No `unsafe` keyword; `extern fn` for C | D |
| Blood | Capabilities instead of `unsafe`; packages need `allow_ffi` | D |
| Rattle | `unsafe` marks what is proved in the logic; C calls are axioms | D |
| Nim | Unsafe operations are `cast` and `addr`; no block marker found | D |
| Mojo | Unsafe pointer operations are prefixed `unsafe_` | D |
| C, Ruby | No marker | E (compiled without one) |
| Zig | No `unsafe` block; `@setRuntimeSafety` was not read | — |

### Blocks and conditional expressions

| Language | Blocks | `if` / `switch` as values | Evidence |
| --- | --- | --- | --- |
| Rust | yes, moves the tail | `if`, `match`, several statements | E, D |
| Swift | no bare block (a brace is a closure) | SE-0380: one expression per branch; `let d = price / 10; price - d` is rejected | E, D |
| Zig | labeled block with `break :blk` | yes | E (0.17.1) |
| Nim | `block`, statement list | `if`, `case`; last expression of the branch | D |
| Ruby | `begin ... end`; `{ }` is a block argument | `case` and `if` are expressions | E (2.6.10) |
| C | GNU `({ ... })` extension only; `?:` | no | E (`-Wgnu-statement-expression`) |
| Goose | bare and labeled blocks | `if`, `match`; both arms required | D |
| Blood | — | `if`, `match` | D |
| Rattle | — | `if` in an example | D |
| Mojo | — | conditional expression only; `match` as value — | D |

### Computed properties

| Language | Behaviour | Evidence |
| --- | --- | --- |
| Swift | `var x: T { get set }` | E, D |
| Nim | no property syntax; getter procs with method-call syntax, `f=` setters | D |
| Goose | no methods or properties; uniform call syntax | D |
| Mojo | not listed among struct members | D |
| Blood, Rattle, Zig | no getter syntax found in what was read | — |
| Rust, C | none; methods or functions | language design |
| Ruby | methods called without parentheses | language design |

### Task and future handles

| Language | Observing twice | Evidence |
| --- | --- | --- |
| Rust | no: `.await` moves, `E0382` | E |
| Blood | `join(move t)` consumes; second use rejected (inferred) | D |
| Swift | yes: `async let` can be awaited again | D (SE-0317) |
| Zig `Io.Future` | yes: `await` takes a pointer, "Idempotent. Not threadsafe." | S (master) |
| Goose | threads with integer ids; repeated waits allowed; no `async` | D |
| Ruby | `Thread#value` twice returns the value | E |
| Nim | `Future` is a `ref object`; `read` does not consume | D, second await — |
| Rattle | dropping a `JoinHandle` detaches; await semantics — | D |
| Mojo | — | — |
| C | no futures in the language | — |

Kotlin, added for closures and line breaks (not executed here): `{ 42 }` is a lambda, `run { }`
executes a block, `it` is the single implicit parameter, `Deferred.await()` may be repeated.

Moving a handle is compared across ten languages in
[`A3_FIX_05_FUTURE_OWNERSHIP.md`](A3_FIX_05_FUTURE_OWNERSHIP.md) §6.

### Sources

Read on 2027-01-01. Manuals marked "current" or "master" are not pinned.

- Rust: <https://doc.rust-lang.org/reference/expressions/block-expr.html>, <https://doc.rust-lang.org/rustc/lints/listing/warn-by-default.html#unused-unsafe>
- Swift: [SE-0317](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0317-async-let.md), [SE-0380](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0380-if-switch-expressions.md), [SE-0458](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0458-strict-memory-safety.md), [Properties](https://github.com/swiftlang/swift-book/blob/main/TSPL.docc/LanguageGuide/Properties.md)
- Zig: <https://ziglang.org/documentation/master/>, <https://raw.githubusercontent.com/ziglang/zig/master/lib/std/Io.zig>
- Nim 2.4.4: <https://nim-lang.org/docs/manual.html>, <https://nim-lang.org/docs/asyncfutures.html>
- Mojo 1.3.0: <https://mojolang.org/docs/manual/values/ownership>, <https://mojolang.org/docs/reference/struct-declarations/>
- Goose `55c1b442`: [spec](https://github.com/aardappel/goose/blob/55c1b442f617f9d57e5a05b0d0d897b94e636b23/docs/goose_spec.md)
- Blood `3af1cf1f`: [guide](https://github.com/anomalyco/blood/tree/3af1cf1f1947cb27f66840dacbc04be06633fe11/docs/guide)
- Rattle `3237c149`: [guide](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md)

## 3. Consuming `await`: measurement

[`consume.patch`](experiments/core_future_consume/consume.patch) makes
`is_repeatable_future_type` always false. It is an experiment, not a proposed change.
[`measure.py`](experiments/core_future_consume/measure.py) builds `n` sequential
`const f = v()` / `print(await f)` pairs, keeps the emitted IR through a `clang` wrapper and
times five Debug builds.

```sh
cargo build -p ashe-cli
python3 -I measure.py <ashe> <empty output dir>   # before and after `git apply consume.patch`
```

| Result | n | IR bytes A / B | Flag loads A / B | Frame A / B | Build p50 ms A / B |
| --- | --- | --- | --- | --- | --- |
| `Int` | 1 | 27496 / 28512 | 10 / 13 | 104 / 112 | 737 / 523 |
| `Int` | 10 | 64693 / 86565 | 100 / 175 | 616 / 704 | 857 / 766 |
| `Int` | 50 | 490117 / 865680 | 1480 / 2855 | 2896 / 3344 | 823 / 1301 |
| `Int` | 200 | 5981466 / 11619616 | 20905 / 41405 | 11448 / 13248 | 3235 / 8072 |
| `Array<Int>` | 1 | 35819 / 36576 | 13 / 16 | 144 / 152 | 699 / 496 |
| `Array<Int>` | 10 | 109594 / 130849 | 103 / 178 | 1016 / 1104 | 530 / 539 |
| `Array<Int>` | 50 | 704521 / 1078218 | 1483 / 2858 | 4896 / 5344 | 689 / 838 |
| `Array<Int>` | 200 | 6866349 / 12499848 | 20908 / 41408 | 19448 / 21248 | 3619 / 9093 |

Frame is the allocation size in the lowered `-O0` IR. Timings are five samples per variant,
not interleaved: below n=50 the differences are noise and no claim is made from them. The
timings shown were taken on `8cb91af`. A repeat on `129874d`, on a busier host, gave identical
IR, flag and frame figures and, at n=200, 4081 / 14683 ms (`Int`) and 5337 / 14821 ms
(`Array<Int>`). The
baseline flag counts match [`A3_REEVALUATION.md`](A3_REEVALUATION.md) (20909 at n=200).

Workspace tests with the patch, on `129874d`: 1501 passed, 39 failed, 6 ignored. The crates and
test files with failures pass without it (583 passed, 0 failed).

| Failures | Cause |
| --- | --- |
| 21 | `await` on an array or tuple element: a partial move, or for a temporary a backend refusal |
| 12 | use after the move, including one benchmark fixture (`async_replay_failure`) |
| 4 | IR-shape or allocation assertions (`async_frame_liveness`) |
| 2 | unit tests that pin the current rule |

A second run of `measure.py` on `413d404` (independent review) gave the same IR, flag and
frame pattern; at n=200 the build p50 was 4117 / 17692 ms (`Int`) and 4460 / 14576 ms
(`Array<Int>`), that is 3.3× to 4.3×. **Outcome (D7): the consuming rule is not adopted.**
The suite under the patch was not repeated.

Not measured: Release builds, Linux, runtime memory, programs with loops or branches.

## 5. Properties and constant evaluation (P4)

Read on 2027-01-01 from the linked pages; input for a later design, not decisions.

| Language | What the page says |
| --- | --- |
| Swift ([Properties](https://github.com/swiftlang/swift-book/blob/main/TSPL.docc/LanguageGuide/Properties.md)) | Computed properties "calculate (rather than store) a value" and must be `var`; a getter without setter is read-only. A `let` struct instance cannot change even its `var` properties (classes differ). The part read says nothing about compile-time evaluation |
| Rust ([constant evaluation](https://doc.rust-lang.org/reference/const_eval.html), [mutability](https://doc.rust-lang.org/reference/expressions.html#mutability)) | Const contexts accept a listed set of expressions and `const fn` calls; overflow or out-of-bounds there is a compile error. A field takes the mutability of its base place |
| Zig ([comptime](https://ziglang.org/documentation/master/#comptime)) | Comptime code with run-time side effects or run-time dependencies is a compile error; evaluation is bounded by a branch quota (default 1000) |
| C++ ([constexpr](https://en.cppreference.com/w/cpp/language/constexpr), [cv](https://en.cppreference.com/w/cpp/language/cv)) | `constexpr` functions are restricted and may also run at run time; a non-`mutable` member of a `const` object is `const` |

Consequences to weigh then: Swift has no compile-time computed property, so Ashe's `const` form
differs from it; Ashe needs rules for determinism, side effects, a termination bound and for
arithmetic that would trap. Observed today: `2 * (width + width)` with `Float64` is rejected
(`operator `*` cannot be applied to Int and Float64`), and there are no file-level constants
(`expected a declaration, found Const`).
