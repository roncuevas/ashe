# A1: unary minus precedence specification

Status: **approved by the owner (2026-12-28), including `%`.** The specification itself changed no parser, grammar, or semantics; A1-IMPL, in its own pull request, implements it.

- **Approved:** the grammar in [section 3.3](#33-proposed-grammar), the literal and conversion rules in [section 4](#4-integer-edge-cases), and the tests in [section 8](#8-required-tests-for-a1-impl). [Section 9](#9-decisions) records each decision.
- **Authorization:** A1-IMPL may start from `main` once this document is integrated. Merging A1-IMPL needs separate explicit authorization.
- **Wording:** "Today" means the compiler before A1-IMPL, and "Proposed" means the approved behavior.
- **Origin of the direction:** [`CORE_2_NUMERICS.md`](../CORE_2_NUMERICS.md), "Cross-cutting unary-minus direction"; D1 in [`CORE_LANGUAGE_II.md`](../CORE_LANGUAGE_II.md) and [`ARCHITECTURE_DECISION_MATRIX.md`](ARCHITECTURE_DECISION_MATRIX.md).
- **Baseline:** `origin/main` at `729bb8f`, which already implements `%` and `checkedRemainder` (`ce25237`, documented in `4ac1bdd`). Earlier revisions used `ae24c80` and `5c533b0`; section 2 says which evidence comes from which.
- **Out of scope:** changing the arithmetic contract of `%` or `checkedRemainder` (rule D3), float remainder, trap reporting (A12), `Float64` text.

## 1. Summary

1. Today prefix `-` and `+` absorb a following `*`, `/`, or `%`: `-a * b` is `-(a * b)`. The proposal makes them bind like `~`: `(-a) * b`.
2. **The change can alter results, not only traps.** `12 / -2 * 3` prints `-2` today and would print `-18`. The same applies to `%`: `12 / -5 % 3` prints `-6` today and would print `-2`. Earlier research said this could not happen; [section 5.1](#51-correction-to-earlier-research) corrects it.
3. The parser change is small and needs no lexer, AST, semantic, or codegen change.
4. The accepted signed-minimum rule already holds for every signed width when a literal takes its type from context. Conversion arguments such as `Int8(-+128)` keep their own documented rule: they are evaluated as `Int` first ([section 4.2](#42-literals-by-context-and-conversion-arguments)).

## 2. Evidence

| Kind | What was done | Limit |
| --- | --- | --- |
| Source reading | Lexer, parser, constant evaluation, literal typing, and codegen at the baseline | – |
| Probes (at `5c533b0`) | About 130 small programs run with the baseline compiler and with a throwaway prototype, most in both Debug and Release | macOS ARM64, Clang 22.1.8 only. Fedora and Ubuntu were not run |
| Prototype | One changed operand power for prefix `+` and `-`, built outside the repository and discarded | Not proposed code; not implementation evidence for a gate |
| Workspace tests on the prototype | At `729bb8f`: 964 tests passed and 1 failed, `negation_keeps_its_existing_precedence_relative_to_shifts_and_bitwise`, which asserts the current shape | Existing tests do not cover the right-hand case |
| Remainder probes | Signed `%` cases, constant and run-time, on the compiler at `729bb8f` and on the prototype built from it, in Debug and Release | Same host only |
| Literal matrix (at `5c533b0`) | 14 literal forms in 17 contexts for `Int8`, `Int16`, `Int32`, `Int`, and `Int64`: 1,190 programs on the prototype, each in Debug and Release, with no difference between profiles. Also run on the baseline in Debug | Same host only |
| Grammar check | 100,000 random expressions parsed by an independent parser written from sections 3.2 and 3.3, compared with the real parser of `729bb8f` and of the prototype: no difference in either. `%` is included | Covers the operators, `try`, `await`, calls, subscripts, members, and parentheses; not tuples, arrays, or `unsafe` blocks |
| Optimized code | LLVM IR of `-a * b`, `-a / b`, and `--a` before and after `-O2` | Clang 22.1.8, ARM64 |
| Other languages | The same expressions run in Swift 6.4.4, Rust 1.99.1, and Ruby 2.6.10, with operators that print their grouping | Those versions only |
| Exhaustive models | 8-bit pairs ([`unary_minus.py`](experiments/unary_minus.py), `*` and `/`; `%` follows from its definition) and 6-bit triples ([appendix](#appendix-right-hand-model)) | Models of checked arithmetic, not compiler runs |

In the tables, "Today" is the baseline and "Proposed" is the prototype, unless a row says otherwise. Debug and Release agreed in every probe that ran in both.

## 3. Lexing and parsing

### 3.1 Lexing: no change proposed

- `-` is always its own token (`Minus`). The only longer token that starts with `-` is `->`.
- An integer literal token contains digits only. **Ashe has no negative literal token.** `-128` is `Minus` followed by `IntegerLiteral`.
- There is no `--` token. `--x` is two negations and `a--b` is `a - (-b)`.
- Spaces and line breaks around `-` have no meaning. `- 128` equals `-128`, and `x -128` is a subtraction. A line that starts with `-` continues the previous expression:

```ashe
const a = b
-2          // still `b - 2`
```

The parser decides the role by position: `-` where an operand is expected is unary, and `-` after a complete operand is binary. This stays the same.

### 3.2 Current grammar

This is the expression grammar the parser implements today, loosest first. `SYNTAX.md` describes the same order in prose.

```text
expression     := logical_or (("??" | "otherwise") expression)?
logical_or     := logical_and (("||" | "or") logical_and)*
logical_and    := equality ("&&" equality)*
equality       := comparison (("==" | "!=") comparison)*
comparison     := bit_or (("<" | "<=" | ">" | ">=") bit_or)*
bit_or         := bit_xor ("|" bit_xor)*
bit_xor        := bit_and ("^" bit_and)*
bit_and        := shift ("&" shift)*
shift          := additive (("<<" | ">>") additive)*
additive       := multiplicative (("+" | "-") multiplicative)*

multiplicative := unary (("*" | "/" | "%") unary)*
unary          := ("-" | "+" | "!") multiplicative
                | "~" unary
                | "await" unary
                | "try" expression
                | postfix

postfix        := primary ( "(" arguments? ")"
                          | "[" expression "]"
                          | "." (identifier | integer) )*
primary        := identifier | literal | "(" expression ")"
                | tuple | array | "unsafe" block
```

Repetition is greedy: the innermost open rule takes the next operator. This is why the sign in `a / -b * c` takes `b * c` today.

### 3.3 Proposed grammar

Approved on 2026-12-28. **Only `unary` changes.** Every other rule stays as written above. `*`, `/`, and `%` keep one level and left associativity. `!`, `await`, `try`, and `postfix` have no functional change.

```text
multiplicative := unary (("*" | "/" | "%") unary)*
unary          := ("-" | "+" | "~") unary
                | "!" multiplicative
                | "await" unary
                | "try" expression
                | postfix
```

### 3.4 Differences in precedence and associativity

| Aspect | Today | Proposed |
| --- | --- | --- |
| Operand of prefix `-` and `+` | A whole `*`, `/`, `%` chain | One unary expression |
| Level of `-` and `+` | Between additive and multiplicative | Tighter than multiplicative, same as `~` |
| `~`, `!`, `await`, `try` | – | Unchanged |
| Prefix nesting | Right to left: `-~a` is `-(~a)` | Same |
| `*`, `/`, `%` | Left to right, but a sign on the right starts a nested chain | Left to right, always |
| Other binary operators | Left to right; `??` right to left | Same |

| Source | Today | Proposed |
| --- | --- | --- |
| `-a * b` | `-(a * b)` | `(-a) * b` |
| `-a / b` | `-(a / b)` | `(-a) / b` |
| `-a * b / c` | `-((a * b) / c)` | `((-a) * b) / c` |
| `a * -b` | `a * (-b)` | same |
| `a / -b` | `a / (-b)` | same |
| `a * -b / c` | `a * (-(b / c))` | `(a * (-b)) / c` |
| `a / -b * c` | `a / (-(b * c))` | `(a / (-b)) * c` |
| `-a % b` | `-(a % b)` | `(-a) % b` |
| `12 / -b % c` | `12 / (-(b % c))` | `(12 / (-b)) % c` |
| `a % -b * c` | `a % (-(b * c))` | `(a % (-b)) * c` |
| `a * -b % c` | `a * (-(b % c))` | `(a * (-b)) % c` |
| `a - b * c` | `a - (b * c)` | same |
| `a - -b * c` | `a - (-(b * c))` | `a - ((-b) * c)` |
| `--x` | `-(-x)` | same |
| `--a * b` | `-(-(a * b))` | `(-(-a)) * b` |
| `~-a * b` | `~(-(a * b))` | `(~(-a)) * b` |
| `-~a * b` | `-((~a) * b)` | `(-(~a)) * b` |
| `-a + b`, `-a << b`, `-a & b`, `-a < b` | sign applies to `a` only | same |
| `-a ?? b` | `(-a) ?? b` | same |
| `(-a) * b`, `-(a * b)` | as written | same |

Explicit parentheses give the same grouping today and after the change. They are the portable spelling for migration.

### 3.5 Postfix, calls, members, and conversions

Postfix forms bind tighter than every prefix, today and after the change. A conversion `T(x)` is an ordinary call, so it follows the same rule.

| Source | Proposed grouping | Effect of A1 |
| --- | --- | --- |
| `-f(x) * y` | `(-(f(x))) * y` | Grouping of `*` only |
| `-p.x * y`, `-xs[0] * y` | `(-(p.x)) * y`, `(-(xs[0])) * y` | Grouping of `*` only |
| `12 / -xs[0].count * 3` | `(12 / (-(xs[0].count))) * 3` | Result changes |
| `-x.method()` | `-(x.method())` | None |
| `-5.checkedAdd(1)` | `-(5.checkedAdd(1))` | None: still a type error on `Result`. Write `(-5).checkedAdd(1)` |
| `Int8(-x) * y` | `(Int8(-x)) * y` | None. The negation is done in the type of `x`, then converted |
| `-Int8(x) * 2`, `x = 64` | `(-(Int8(x))) * 2` | Trap today, `-128` proposed. The negation is done in `Int8` |
| `-Int8(128)` | `-(Int8(128))` | None: rejected, because the conversion fails before the sign applies. `Int8(-128)` is accepted |
| `-await f() * 2` | `(-(await f())) * 2` | Grouping of `*` only |
| `-try f() + 1` | `-(try (f() + 1))` | None: `try` takes the whole following expression. Write `-(try f()) + 1` to limit it |

### 3.6 `!` stays unchanged

The owner approved leaving `!` as it is and documenting the difference from the reference languages. The check behind that decision:

- **No functional problem.** `!a == b` is `(!a) == b` and `!a && b` is `(!a) && b`. The odd case is `!a * b`, which groups as `!(a * b)`. It is a type error under either grouping, because `*`, `/`, and `%` never take or return `Bool`. No accepted program depends on it.
- **One documented difference.** In Swift, Rust, and Ruby, `!` binds as tightly as unary `-`, so `!a * b` is `(!a) * b`. In Ashe, `!` is the only operator prefix whose operand is a `multiplicative`, so `!a * b` is `!(a * b)`. Section 3.7 shows the measured groupings.

The difference has no effect on accepted programs. It shows only in the syntax tree and in the position of the type error. It would matter only if operator overloading let `*` accept or return `Bool`, a question that `OPEN_QUESTIONS.md` keeps open. It is recorded here instead of widening A1.

### 3.7 Comparison with Swift, Rust, and Ruby

Each cell was produced by running the expression, not taken from documentation.

| Expression | Swift | Rust | Ruby | Ashe today | Ashe proposed |
| --- | --- | --- | --- | --- | --- |
| `-a * b` | `(-a) * b` | `(-a) * b` | `(-a) * b` | `-(a * b)` | `(-a) * b` |
| `a / -b * c` | `(a / (-b)) * c` | same | same | `a / (-(b * c))` | `(a / (-b)) * c` |
| `12 / -2 * 3` | `-18` | `-18` | `-18` (`12 / -2` is exact) | `-2` | `-18` |
| `-a % b` | `(-a) % b` | `(-a) % b` | `(-a) % b` | `-(a % b)` | `(-a) % b` |
| `-a << b` | `(-a) << b` | same | same | same | same |
| `!a * b` | `(!a) * b` | `(!a) * b` | `(!a) * b` | `!(a * b)` | `!(a * b)`, always rejected |
| `-a.m()` | `-(a.m())` | same | same | same | same |
| Sign and method on a literal: `-5.abs` | `-(5.magnitude)` | `-(5.abs())` | `(-5).abs` | `-(5.m())` | same |
| Unary `+` | Yes, tight | Does not exist | Yes, tight | Takes `*`, `/`, and `%` | Tight |
| `--a` | Must be `-(-a)` | Accepted, with a warning | Accepted | Accepted | same |
| 8-bit `-128` | Accepted | Accepted | No fixed width | Accepted | same |
| 8-bit `-(128)` | **Rejected** | Accepted | No fixed width | Accepted | same |
| 8-bit `-128 / 2` | `-64` | `-64` | No fixed width | Rejected | `-64` |
| 8-bit `-128 / -1` (constant) | Rejected | Rejected by a default lint | No fixed width | Rejected | same |
| `-7 / 2` | `-3` | `-3` | `-4` (rounds down) | `-3` | same |

The proposal gives Ashe the grouping that the three languages share. Transparent parentheses in `-(128)` match Rust and differ from Swift.

### 3.8 Remainder

`%` and `checkedRemainder` are implemented. This specification first planned to land before CORE-2B-2; remainder landed first (`ce25237`), and on 2026-12-28 the owner approved applying A1 to it. No commit is reverted.

- A1 changes only which operands reach `%`: `-a % b` becomes `(-a) % b`, and `a % -b * c` becomes `(a % (-b)) * c`.
- D3 and [`CORE_2_NUMERICS.md`](../CORE_2_NUMERICS.md) §5.3 are unchanged: truncated division, the remainder takes the sign of the dividend, and a zero divisor and `MIN % -1` trap. `checkedRemainder` returns `divisionByZero` and `overflow`. `Float64` has no `%`.
- A constant `%` with divisor `-1` is not folded, because `MIN % -1` depends on the width; the run-time guard decides it. A1 does not change that.
- In the 8-bit model `(-a) % b` equals `-(a % b)` whenever both complete. They differ only in traps, in 254 pairs, all with `a = MIN`.
- The identity `x == (x / y) * y + x % y` holds with `x = -a` as written: `-a == (-a / b) * b + -a % b`.

## 4. Integer edge cases

The rules in this section exist today and stay in force. A1 changes only which operands reach them.

### 4.1 Signed minimum as a literal

The magnitude of a signed minimum does not fit its own type: `128` is not an `Int8`, and `9223372036854775808` is not an `Int`. The approved rule covers literals that take their type from context:

> An integer literal that is the direct operand of unary `-` is typed as one signed value. Parentheses around the literal are transparent. No other operator is.

`M` is the magnitude of the minimum: `128`, `32768`, `2147483648`, or `9223372036854775808`. Every row gave the same result for all signed widths on the prototype. The baseline agrees, except where a literal is followed by `*` or `/`.

| Form | Result | Reason |
| --- | --- | --- |
| `-M`, `-(M)`, `-((M))`, `(-M)` | Accepted, `MIN` | Direct operand |
| `+-M` | Accepted, `MIN` | `-M` is already a valid value and `+` keeps it |
| `-+M`, `-(+M)` | Rejected, literal out of range | `+M` must fit first |
| `--M`, `-(-M)` | Rejected, constant overflow | `-(-M)` is `M` |
| `---M` | Rejected, constant overflow | The inner `--M` overflows |
| `M`, `+M` | Rejected, literal out of range | |
| `-(M + 1)` written as digits, such as `-129` | Rejected, literal out of range | |
| `M - 1`, `--(M - 1)` written as digits, such as `127`, `--127` | Accepted, `MAX` | |
| `x - M`, `x -M` | Rejected, literal out of range | Binary minus is not a sign |

**Contexts checked, all consistent:** annotated binding, optional binding, assignment, argument, return value, either side of `+`, comparison, array element, struct field, tuple element, checked-method argument, and constant multiplication by one. `Int64` behaves as `Int`, because it is an alias.

**No context.** `const x = <literal>` is typed as `Int`, so only `M` for `Int` is at the edge. There the same forms are accepted and rejected, but an out-of-range literal is reported as a constant overflow instead of a literal out of range.

A1 also fixes four rejected forms, because the literal becomes the direct operand. No new literal rule is needed:

| Source | Today | Proposed |
| --- | --- | --- |
| `-9223372036854775808 / 2` | Rejected | `-4611686018427387904` |
| `-128 * x` with `x: Int8 = 1` | Rejected | `-128` |
| `const x: Int8 = -64 * 2` | Rejected | `-128` |
| `x * -128 / 2` with `x: Int8 = 1` | Rejected | `-64` |

### 4.2 Literals by context and conversion arguments

The owner approved **K1**: the rule in section 4.1 covers literals typed by context, and conversion arguments keep [`CORE_2_NUMERICS.md`](../CORE_2_NUMERICS.md) §14.7 and its tests. A1 adds no special case that rejects `Int8(-+128)` or `Int8(---128)`.

Five situations look alike and must stay distinct:

| # | Situation | Rule | Example |
| --- | --- | --- | --- |
| L1 | Literal typed by context | The expression has the type its context gives. Every literal and every intermediate value must fit that type | `const x: Int8 = -+128` is rejected: `128` is not an `Int8` |
| L2 | Expression evaluated as `Int`, then converted | An argument of `T(...)` that is not a direct literal is ordinary `Int` arithmetic. Only its final value must fit `T` | `Int8(-+128)`, `Int8(---128)`, and `Int8(100 + 100 - 100)` are accepted |
| L3 | Minimum literal | A literal directly under unary `-` is one signed value, in the type from context or in a signed conversion target. Parentheses are transparent | `const x: Int8 = -128`, `Int8(-128)`, `Int(-9223372036854775808)` |
| L4 | Overflow during evaluation | An intermediate value does not fit the type of the evaluation. Compile error when constant, trap otherwise. It happens before the conversion, so `exactly:` does not turn it into `failure` | `Int(-+9223372036854775808)` is rejected; `Int8(exactly: -n)` traps for `n = Int.min` |
| L5 | Value outside the target | The evaluation succeeds and the result does not fit `T`. `T(x)`: compile error when constant, trap otherwise. `T(exactly: x)`: `failure` | `Int8(--128)` is rejected; `Int8(exactly: --128)` is `failure`; `Int8(n)` traps for `n = 200` |

L4 and L5 share the constant diagnostic `integer overflow in constant expression`. The difference is visible with `exactly:`.

Results by argument form, the same today and after A1:

| Argument | `Int8(...)`, `Int16`, `Int32` | `Int(...)`, `Int64` | `Int8(exactly: ...)` |
| --- | --- | --- | --- |
| `-M`, `-(M)`, `+-M` | `MIN` | `MIN` | `success(MIN)` |
| `-+M`, `-(+M)` | `MIN` (L2) | Rejected (L4) | `success(MIN)` (L2) |
| `---M` | `MIN` (L2) | Rejected (L4) | `success(MIN)` (L2) |
| `--M` | Rejected (L5) | Rejected (L4) | `failure` (L5) |
| `M`, `+M`, `-(M + 1)` | Rejected (L5) | Rejected | `failure` (L5) |

For `Int` there is no wider signed type to evaluate in, so L2 gives no extra room.

**What A1 changes here.** Only the grouping inside an argument, as anywhere else: `Int8(12 / -2 * 3)` goes from `-2` to `-18`, and `Int8(-n * 0)` with `n = Int.min` goes from `0` to a trap. The conversion rules and checks are the same in Debug and Release.

**Existing gap, outside A1**, tracked in [issue #128](https://github.com/roncuevas/ashe/issues/128). The subject of a `switch` skips the constant check. `switch Int8(exactly: --9223372036854775808)` compiles and traps at run time, and an argument with a literal outside `Int` fails with a code generation error instead of a semantic one. Bindings report both correctly. The same happens with `5.checkedAdd(9223372036854775807 + 1)`, so signs and conversions are not the cause. It needs its own change; A1 tests must bind the result before the `switch`.

### 4.3 Ordinary operations

The owner accepted the results and traps below. Ordinary integer arithmetic traps in Debug and Release. An overflow or a zero divisor that is known at compile time is a compile error instead. `Int` cases below are run-time cases with values passed as parameters. `MIN` is `Int.min`.

| Case | Today | Proposed | Note |
| --- | --- | --- | --- |
| `-x`, `x = MIN` | Trap | same | |
| `--x`, `x = MIN` | Trap | same | The inner negation traps |
| `-a * b`, `a = 2^62`, `b = 2` | **Trap** | `MIN` | `a * b` overflowed although the result fits |
| `-a * b`, `a = MIN`, `b = 0` | `0` | **Trap** | `-a` does not fit |
| `-a * b`, `a = MIN`, `b = 1` or `-1` | Trap | Trap | |
| `a * -b * c`, `2^62, 4, 0` | `0` | **Trap** | The intermediate `a * -b` does not fit |
| `-a * b`, `a = Int.max`, `b = 1`; `b = -1` | `-Int.max`; `Int.max` | same | |
| `-a * b`, `a = Int.max`, `b = 2` | Trap | same | |
| `-a / b`, `a = MIN`, `b = 2` | `4611686018427387904` | **Trap** | `-a` does not fit |
| `-a / b`, `a = MIN`, `b = -1` | Trap | Trap | Division trapped; now the negation traps first |
| `a / -b`, `a = MIN`, `b = 1` | Trap | same | `MIN / -1` |
| `a * -b`, `b = MIN`, `a = 0` | Trap | same | The operand `-b` traps before the product |
| `-a / b`, `b = 0` | Trap | same | |
| `a / -b / c`, `12, 1, 2` | **Trap** | `-6` | `b / c` was `0`, giving a zero divisor |
| `12 / -b % c`, `12, 5, 3` | `-6` | `-2` | Value changes |
| `a % -b * c`, `7, 5, 3` | `7` | `6` | Value changes |
| `a * -b % c`, `7, 5, 3` | `-14` | `-2` | Value changes |
| `a % -b % c`, `17, 5, 3` | `1` | `2` | Value changes |
| `a * -b % c`, `2^62, 4, 3` | `-2^62` | **Trap** | The intermediate `a * -b` does not fit |
| `-a % b`, `a = MIN`, `b = 2` | `0` | **Trap** | `-a` does not fit |
| `a % -b`, `a = MIN`, `b = 1` | Trap | same | `MIN % -1` |
| `-a % b` or `a % -b`, `b = 0` | Trap | same | |
| `-128 % -1` (8-bit constant) | Compile error: `128` out of range | Compiles and **traps** | The literal is now valid; `MIN % -1` is left to run time, as `(-128) % -1` is today |
| `-1 / 0`, `1 / -0` (constants) | Compile error | same | The error for `-1 / 0` now covers the whole expression, one column earlier |
| `-9223372036854775808 / -1` (constant) | Compile error | same | Today it also reports the literal; proposed, only the overflow |
| `-x` with `x: UInt8` | Compile error (D14) | same | |
| `-1 * x` with `x: UInt8` | Compile error: `-` on `UInt8` | Compile error: `-1` out of range | Still rejected, with a different diagnostic |

`(-a) / b` and `-(a / b)` give the same value whenever both complete, because Ashe division truncates toward zero.

### 4.4 Checked, wrapping, and saturating methods

Precedence does not affect the methods themselves. Two consequences need tests:

- **The receiver binds first.** `-5.checkedAdd(1)` is `-(5.checkedAdd(1))`, a type error because the operand is a `Result`. Write `(-5).checkedAdd(1)`. This is unchanged.
- **A checked call does not protect its arguments.** `a.checkedMultiply(-b)` traps for `b = MIN` before the call. `a.checkedAdd(-b * c)` traps today for `b = 2^62`, `c = 2`; proposed, the argument fits and the call succeeds.

With `m = MIN`: `m.checkedDivide(-1)` returns `failure(overflow)`, `m.checkedDivide(0)` returns `failure(divisionByZero)`, and `0.checkedSubtract(m)` returns `failure(overflow)`. The last is today's recoverable spelling of negation. There is no `checkedNegate`, and A1 does not propose one.

### 4.5 Optimization must keep traps

The mathematical value of `-a * b` and `-(a * b)` is equal, but their traps differ, and with `%` or a sign on the right the values differ too. The compiler must therefore not treat them as interchangeable.

**Rule for A1-IMPL:** each `-`, `*`, `/`, and `%` in the source keeps its own overflow or division check, in source grouping and order, in Debug and Release. No pass may reassociate, distribute, or cancel signs across these operations unless it proves that no trap is added, lost, or replaced by a value. This is the existing rule that LLVM may remove a check only when it proves the precondition.

Evidence on the prototype:

- The emitted IR checks the negation and the multiplication separately, with `ssub.with.overflow` and `smul.with.overflow`. The inspected module contains no `nsw`, `nuw`, `reassoc`, or `fast` flag.
- After `-O2`, `-a * b`, `-a / b`, and `--a` still contain every check. `--a` is not reduced to `a`.
- In Release with `a = MIN`, all of these still trap: `-a * 0`, `0 * -a`, `-a / 1`, `-a + a`, `--a * 0`, and an unused `const u = -a`.
- At `729bb8f` with the prototype, `-a % 1`, `-a % a`, and an unused `const u = -a % 2` also trap in Release.

These cases are part of the required tests, because a later optimization could break them silently.

### 4.6 `Float64`

- A leading sign does not change numeric results: IEEE 754 multiplication and division are symmetric in sign. The sign bit of a NaN is not covered here.
- A right-hand sign changes them, as with integers: `a / -b * c` with `12.0, 2.0, 3.0` gives `-2.0` today and `-18.0` proposed.
- `a * -b * c` can also change by rounding. For `0.1, 0.2, 0.3` it equals `a * -(b * c)` today and does not after the change.

## 5. Compatibility

### 5.1 Correction to earlier research

**Incorrect statement.** [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md) §16.1: "No program would print a different number." [`LANGUAGE_COMPARATIVE_RESEARCH.md`](LANGUAGE_COMPARATIVE_RESEARCH.md) (Phase 4) and [`experiments/README.md`](experiments/README.md) repeat it.

**Correct statement.** The change can print a different number when a sign stands to the right of `*`, `/`, or `%` and another of them follows, or when `~` precedes the sign. `12 / -2 * 3` prints `-2` today and would print `-18`.

**Cause.** The earlier model compared only `-(a op b)` with `(-a) op b`. Its counts are still right for that leading-sign case. It did not test a sign on the right, and the conclusion was wider than the evidence.

The original text and data are preserved. Each of the three places now has a dated correction note that points here.

### 5.2 Affected source

| Class | Pattern | Effect |
| --- | --- | --- |
| C1 | Leading sign: `-a * b`, `-a / b`, `-a % b` | Integer: same value, different traps |
| C2 | Right-hand sign, then another `*`, `/`, or `%`: `a / -b * c`, `a * -b / c`, `12 / -b % c`, `a % -b * c` | **Different values**, and different traps |
| C3 | `a * -b * c` | Integer: same value, different traps. `Float64`: rounding can differ |
| C4 | `~` above a sign: `~-a * b` | **Different values**: `14` becomes `12` for `5, 3` |
| C5 | Signed-minimum literal before `*` or `/` | Newly accepted |
| C6 | Rejected programs | Still rejected, but the diagnostic or its position can change |

`+` behaves the same way in C2, C3, and C4 if it moves with `-`.

Leading sign, all 65,536 pairs of 8-bit values:

| Operator | Different values | Traps today only | Traps proposed only |
| --- | ---: | ---: | ---: |
| `*` | 0 | 13 | 1 |
| `/` | 0 | 0 | 253 |
| `%` | 0 | 0 | 254 |

Right-hand sign, all 262,144 triples of 6-bit values:

| Expression | Different values | Traps today only | Traps proposed only |
| --- | ---: | ---: | ---: |
| `a * -b * c` | 0 | 3,472 | 3,518 |
| `a * -b / c` | 10,857 | 0 | 176,538 |
| `a / -b * c` | 8,596 | 190,832 | 10,341 |
| `a / -b / c` | 111,518 | 123,457 | 3,889 |
| `a * -b % c` | 10,857 | 0 | 62,557 |
| `a / -b % c` | 92,039 | 29,087 | 3,328 |
| `a % -b * c` | 22,504 | 70,011 | 61 |
| `a % -b / c` | 57,236 | 123,458 | 3,889 |
| `a % -b % c` | 72,176 | 29,088 | 3,328 |

These counts show that the effect exists. They are not frequencies in real programs, because narrow uniform values overflow often.

### 5.3 Use in this repository

A text search of the `.ashe` files and of Ashe source inside Rust tests found no C2, C3, or C4 pattern. It found two C1 uses, `print(-7 / 3)` and `print(-7 % 3)`, whose results are the same, and the parser test that asserts the current shape. The search is textual and does not cover code outside the repository.

### 5.4 Migration

**Accepted:** a release note, with no compatibility mode and no flag. Explicit parentheses mean the same before and after, so code can be prepared in advance.

Draft text for the release that contains A1-IMPL:

> **Changed: unary `-` and `+` bind tighter than `*`, `/`, and `%`.** `-a * b` now means `(-a) * b`, as in Swift and Rust.
>
> - Results change when a sign follows `*`, `/`, or `%` and another of them comes after it: `12 / -2 * 3` is now `-18`, not `-2`; `12 / -5 % 3` is `-2`, not `-6`; `7 % -5 * 3` is `6`, not `7`; `7 * -5 % 3` is `-2`, not `-14`. They also change for `~-a * b`.
> - Overflow traps move: `-a * 2` no longer traps for `a = 2^62`, and `-a / 2` and `-a % 2` now trap for `a = Int.min`.
> - `-128 * x`, `-128 % 3`, and `-9223372036854775808 / 2` are now accepted. `-128 % -1` with an `Int8` type now compiles and traps at run time.
>
> To keep the old meaning, write the parentheses: `-(a * b)`, `-(a % b)`, `a / -(b * c)`.

## 6. Alternatives

| Alternative | Assessment |
| --- | --- |
| A. `-` and `+` bind like `~` | **Accepted direction** |
| B. Only `-` moves | Rejected by the owner. Leaves `a / +b * c` as `a / (b * c)`, unlike `a / -b * c` |
| C. `-`, `+`, and `!` move | Not taken; the owner keeps `!` unchanged. No accepted program would change (section 3.6) |
| D. Require parentheses when a sign meets `*` or `/` | No silent change, but rejects `-a * b`; contradicts the approved direction |
| E. Lex `-128` as one literal token | Not needed. `x -128` would become two operands with no operator, or the lexer would need context. `-a * b` would still need A |
| F. Keep the current rule | Rejected by the approved direction. Keeps the trap for `-a * 2` with `a = 2^62` |

## 7. Changes A1-IMPL would make

This is the approved scope of A1-IMPL.

| Area | Change |
| --- | --- |
| Lexer | None |
| Parser | In `crates/ashe-parser/src/expressions.rs`, parse the operand of prefix `-` and `+` at `MULTIPLICATIVE + 1` instead of `NEGATION_OPERAND`. That is the value `BITWISE_NOT_OPERAND` already has, so one constant can serve all three. `!` keeps `NEGATION_OPERAND`. `%` needs no parser change |
| AST, IR | None. The node kinds stay; only nesting and spans differ |
| Semantics, codegen | None. The direct-literal rule applies by itself to the new shape |
| Conversions | None. Section 4.2 keeps §14.7 |
| Remainder | None in lowering, codegen, or constant folding |
| Tests | Replace the assertion that `-a * b` is `(- (* a b))`; add section 8 |
| Documentation | `SYNTAX.md` precedence paragraph (with `%`), `PARSER.md`, `CORE_2_NUMERICS.md` §6.3, release note, status and roadmap |
| Fuzzing | Bounded run of the `lexer` and `parser` targets, as `AGENTS.md` requires for grammar changes |

## 8. Required tests for A1-IMPL

All of section 8 is mandatory for A1-IMPL. Run-time rows use values the compiler cannot fold, and run in **Debug and Release**. Rows that mention a minimum or a maximum run for **`Int8`, `Int16`, `Int32`, and `Int`**. Platforms follow the project gates in force at that time.

### 8.0 Incompatibility regressions

These four cases are the reported incompatibilities. Each needs its AST, a constant form where one exists, and a run-time form.

| # | Program | Old behavior | Required result | Required AST |
| --- | --- | --- | --- | --- |
| R1 | `12 / -2 * 3` | `-2` | `-18` | `(* (/ 12 (- 2)) 3)` |
| R2 | `-a * 2`, `a = 2^62` | Trap | `Int.min` | `(* (- a) 2)` |
| R3 | `-a / 2`, `a = Int.min` | `4611686018427387904` | Trap | `(/ (- a) 2)` |
| R4 | `-128 * x`, `x: Int8 = 1` | Compile error | `-128` | `(* (- 128) x)` |

The other value-changing classes from section 5.2 are also regressions:

| # | Program | Old behavior | Required result | Required AST |
| --- | --- | --- | --- | --- |
| R5 | `7 * -3 / 2` | `-7` | `-10` | `(/ (* 7 (- 3)) 2)` |
| R6 | `100 / -10 / 2` | `-20` | `-5` | `(/ (/ 100 (- 10)) 2)` |
| R7 | `12 / -1 / 2` | Compile error for constants; trap at run time | `-6` | `(/ (/ 12 (- 1)) 2)` |
| R8 | `~-5 * 3` | `14` | `12` | `(* (~ (- 5)) 3)` |
| R9 | `12 / +2 * 3` | `2` | `18` | `(* (/ 12 (+ 2)) 3)` |
| R10 | `12.0 / -2.0 * 3.0` | `-2.0` | `-18.0` | `(* (/ 12.0 (- 2.0)) 3.0)` |

### 8.1 Shape (parser)

| Test | Expected |
| --- | --- |
| `-a * b`, `-a / b`, `-a * b / c` | `(* (- a) b)`, `(/ (- a) b)`, `(/ (* (- a) b) c)` |
| `a * -b`, `a / -b * c`, `a * -b / c`, `a / -b / c` | `(* a (- b))`, `(* (/ a (- b)) c)`, `(/ (* a (- b)) c)`, `(/ (/ a (- b)) c)` |
| `a - b`, `a--b`, `a - -b * c` | `(- a b)`, `(- a (- b))`, `(- a (* (- b) c))` |
| `--x`, `~-a * b`, `-~a * b` | `(- (- x))`, `(* (~ (- a)) b)`, `(* (- (~ a)) b)` |
| `-a + b`, `-a << 1`, `-a & b`, `-a == b` | The sign applies to `a` only |
| `-(a * b)`, `(-a) * b` | As written |
| `-f(a) * b`, `-p.x * b`, `-xs[0] * b`, `-await f() * b` | Postfix, then the sign, then `*` |
| `-try f() + 1` | `try` still takes `f() + 1` |
| `+a * b`, `a / +b * c`, `~+a * b` | `(* (+ a) b)`, `(* (/ a (+ b)) c)`, `(* (~ (+ a)) b)` |
| `!a == b`, `!a && b` | `(== (! a) b)`, `(&& (! a) b)`: unchanged |
| `---x`, `-+-x`, `~~-x`, `--a * b` | `(- (- (- x)))`, `(- (+ (- x)))`, `(~ (~ (- x)))`, `(* (- (- a)) b)` |
| `((-a)) * b`, `-((a)) * b`, `-(a / b) * c` | `(* (- a) b)`, `(* (- a) b)`, `(* (- (/ a b)) c)` |
| `a * -b * -c / -d` | `(/ (* (* a (- b)) (- c)) (- d))` |
| `Int8(-x) * y`, `-Int8(x) * y`, `Int8(-a * b)` | Sign inside the argument; sign over the call; argument is `(* (- a) b)` |
| Spans | Each unary node ends at its operand, not at the end of the `*` chain |
| `- a * b`, and `-` at the start of a line | Same as without the space or line break |
| `-`, `a * -`, `-* a` | Syntax error at the right position |

### 8.2 Accepted programs

| Test | Expected |
| --- | --- |
| `-M`, `-(M)`, `-((M))`, `(-M)`, `+-M`, each width, in every context listed in section 4.1 | `MIN` |
| `MAX` and `--MAX` as literals, each width | `MAX` |
| `MIN_LITERAL / 2` and `MIN_LITERAL * 1`, each width, constant | Exact value |
| `-128 * x`, `-128 / x`, `x * -128` with `x: Int8` | Exact value |
| `-a * b` with `a = MAX` and `b = 1`, `-1`; `-a / b` with `a = MAX`, `b = -1`; `-a - 1` with `a = MAX` | `-MAX`, `MAX`; `MAX`; `MIN` |
| `-a * b` with `a = 2^62`, `b = 2` | `Int.min` |
| `-Int8(x) * 2` with `x = 64`; `Int8(-x) * y` with `128, 1` | `-128`; `-128` |
| `-7 / 2` | `-3` |
| All 8-bit pairs for `-a * b` and `-a / b`; a fixed set of triples | Equal to a checked reference model |
| `(-5).checkedAdd(1)`; `0.checkedSubtract(Int.min)`; `Int.min.checkedDivide(-1)` through a binding | `success(-4)`; `failure(overflow)`; `failure(overflow)` |
| `a.checkedAdd(-b * c)`, `0`, `2^62`, `2` | `success(Int.min)` |

### 8.3 Traps (no output, not catchable)

| Test | Cause |
| --- | --- |
| `-x`, `--x` with the minimum, every signed width | Negation overflow |
| With `a = MIN`: `-a * 0`, `0 * -a`, `-a / 1`, `-a + a`, `--a * 0`, and an unused `const u = -a` | Negation overflow; no optimization may remove it (section 4.5) |
| `a * -b * c` with `2^62, 4, 0`; `-a * b / c` with `2^62, 4, 4` | Intermediate overflow |
| `-a * b` with `MAX, 2` | Multiplication overflow |
| `-a * b` with `MIN, 0`; `-a / b` with `MIN, 2` | Negation overflow; these are the new traps |
| `-a / b` with `MIN, -1`; `a / -b` with `MIN, 1` | Overflow |
| `-a / b` and `a / -b` with `b = 0` | Division by zero |
| `-128 / x` with `x: Int8 = -1` | `MIN / -1` |
| `a.checkedMultiply(-b)` with `b = MIN` | The argument traps before the call |

### 8.4 Rejected programs (source-located diagnostic)

| Test | Reason |
| --- | --- |
| `M`, `+M`, and `-(M + 1)` as digits, each width | Out of range |
| `x - 128` and `x -128` with `x: Int8` | Binary minus does not make a negative literal |
| `--M`, `-(-M)`, `---M`, each width | Constant overflow |
| `-+M`, `-(+M)`, each width | Literal out of range |
| `MIN_LITERAL / -1`, `-1 / 0`, `1 / -0` as constants | Overflow; division by zero |
| `-x` and `-1 * x` with `x: UInt8` | No negation or negative value for unsigned types |
| `!flag * 2` | `*` on `Bool` |
| `-5.checkedAdd(1)` | `-` on a `Result` |
| `-Int8(128)` | Constant overflow in the argument |

### 8.5 Conversions (K1)

These rows protect the distinctions in section 4.2. Constant rows with `M` run for `Int8`, `Int16`, and `Int32`; every accepted and trapping row runs in Debug and Release. The existing tests of §14.7 must pass unmodified.

| # | Program | Required result | Situation |
| --- | --- | --- | --- |
| K1-1 | `const x: T = -+M`, `const x: T = ---M` | Rejected | L1 |
| K1-2 | `T(-+M)`, `T(-(+M))`, `T(---M)` | `MIN` | L2 |
| K1-3 | `T(exactly: -+M)`, `T(exactly: ---M)` | `success(MIN)` | L2 |
| K1-4 | `Int8(100 + 100 - 100)`; `const x: Int8 = 100 + 100 - 100` | `100`; rejected | L2; L1 |
| K1-5 | `T(-M)`, `T(-(M))`, `T(+-M)`, also with `T = Int` | `MIN` | L3 |
| K1-6 | `Int(-+9223372036854775808)`, `Int(---9223372036854775808)`, `Int8(-+9223372036854775808)` | Rejected | L4 |
| K1-7 | `Int8(-n)` and `Int8(exactly: -n)` with `n = Int.min` | Trap, not `failure` | L4 |
| K1-8 | `T(--M)`, `T(M)`, `T(-(M + 1))` | Rejected | L5 |
| K1-9 | `T(exactly: --M)`, `T(exactly: M)`, `T(exactly: -(M + 1))` | `failure` | L5 |
| K1-10 | `Int8(n)` with `n = 200`; `Int8(exactly: n)` with `n = 200`; `Int8(-n)` with `n = 128` | Trap; `failure`; `-128` | L5; L5; L2 |
| K1-11 | `Int8(12 / -2 * 3)`; `Int8(-n * 0)` with `n = Int.min` | `-18`; trap | New grouping |

### 8.6 Remainder

Run-time rows use values the compiler cannot fold, in Debug and Release. The existing remainder tests must pass unmodified.

| # | Program | Required result | Required AST |
| --- | --- | --- | --- |
| M1 | `12 / -5 % 3` | `-2` | `(% (/ 12 (- 5)) 3)` |
| M2 | `7 % -5 * 3` | `6` | `(* (% 7 (- 5)) 3)` |
| M3 | `7 * -5 % 3` | `-2` | `(% (* 7 (- 5)) 3)` |
| M4 | `-a % b`, `a = Int.min`, `b = 2` | Trap (today `0`) | `(% (- a) b)` |
| M5 | `a % -b % c` with `17, 5, 3`; `a % -b * -c % d` | `2`; shape only for the second | `(% (% a (- b)) c)`; `(% (* (% a (- b)) (- c)) d)` |
| M6 | `12 / -(5 % 3)`, `7 % -(5 * 3)`, `7 * -(5 % 3)`, `-(a % b)` with `Int.min, 2` | `-6`, `7`, `-14`, `0`: parentheses keep the old meaning | As written |
| M7 | `a * -b % c` with `2^62, 4, 3` | Trap on the intermediate product | `(% (* a (- b)) c)` |
| M8 | `-a % b` and `a % -b` with `b = 0`; constant `12 % -0` | Trap; trap; compile error | |
| M9 | `-a % b` with `MIN, -1`; `a % -b` with `MIN, 1`; `-a % 1`, `-a % a`, unused `const u = -a % 2` with `MIN` | Trap, every signed width | |
| M10 | Constant `-M % -1` typed by context, each width | Compiles; traps at run time | |
| M11 | Constant `-M % 3`; constant `-M % 0` | Exact value; compile error for division by zero | |
| M12 | `m.checkedRemainder(-1)`, `m.checkedRemainder(0)` with `m = MIN`; `(-7).checkedRemainder(2)`, through bindings | `failure(overflow)`; `failure(divisionByZero)`; `success(-1)` | |
| M13 | `a.checkedRemainder(-b)` with `b = MIN`; `-7.checkedRemainder(2)` | The argument traps; rejected, `-` on a `Result` | |
| M14 | `-a == (-a / b) * b + -a % b` over a fixed sample set without `MIN` | `true` | |
| M15 | Added with the owner's acceptance of this case: `const x: T = -M % -1` and `(-M) % -1`, each width; `m.checkedRemainder(-1)` with `m = -M` and `(-M)` | Compiles and traps; `failure(overflow)` | |

## 9. Decisions

### 9.1 Accepted directions

Accepted by the owner on 2026-12-27:

| # | Decision | Checked in |
| --- | --- | --- |
| 1 | `+` moves together with `-` | 3.3 |
| 2 | `!` keeps its behavior, if that adds no inconsistency | 3.6: no functional one; one documented difference |
| 3 | `-128` and `-(128)` are valid; `-+128` is invalid; `--128` overflows; `128` and `-129` are invalid. Parentheses are transparent, other unary operators are not | 4.1: holds for every signed width when the type comes from context. 4.2: conversions |
| 4 | Release note, with no compatibility mode or flag | 5.4 |
| 5 | The new results and traps, including `Int.min`. Optimizations must not remove observable traps | 4.3, 4.5 |
| 7 | Traceable correction of the earlier claim, keeping the original evidence | 5.1 |
| 8 | The incompatibilities are mandatory regression tests, with the listed coverage | 8 |

Direction 6 asked for the grammar material in section 3 before final approval.

### 9.2 Final approval

Approved by the owner on 2026-12-28:

| # | Decision | Section |
| --- | --- | --- |
| G1 | The grammar in section 3.3. `!`, `await`, `try`, and `postfix` have no functional change; the difference of `!` is documented | 3.3, 3.6 |
| G2 | K1: conversions keep §14.7 and its tests, with no special case to reject `Int8(-+128)` or `Int8(---128)`. The K1 cases are mandatory regressions | 4.2, 8.5 |
| G3 | A1 applies to `%`, which keeps the level and left associativity of `*` and `/`. The arithmetic contract of `%` and `checkedRemainder` is unchanged, and `ce25237` and `4ac1bdd` are not reverted | 3.3, 3.8, 8.6 |

The alternative K2 (reject those forms inside conversions too) was not taken. It would reverse §14.7 and treat signs differently from the other operators in the same argument.

A1-IMPL changes no remainder code: `%` picks up the new grouping from the operand of the sign.

## Appendix: right-hand model

Every triple of 6-bit values. `None` stands for a trap.

```python
LOW, HIGH = -32, 31
RANGE = range(LOW, HIGH + 1)

def checked(v):
    return v if LOW <= v <= HIGH else None

def negate(a):
    return None if a is None else checked(-a)

def multiply(a, b):
    return None if a is None or b is None else checked(a * b)

def divide(a, b):
    if a is None or b is None or b == 0:
        return None
    q = abs(a) // abs(b)
    return checked(q if (a < 0) == (b < 0) else -q)

def remainder(a, b):
    if a is None or b is None or b == 0 or (a == LOW and b == -1):
        return None
    q = abs(a) // abs(b)
    return a - b * (q if (a < 0) == (b < 0) else -q)

OPERATORS = (("*", multiply), ("/", divide), ("%", remainder))

for n1, first in OPERATORS:
    for n2, second in OPERATORS:
        different = today_only = proposed_only = 0
        for a in RANGE:
            for b in RANGE:
                for c in RANGE:
                    today = first(a, negate(second(b, c)))
                    proposed = second(first(a, negate(b)), c)
                    if today is None and proposed is not None:
                        today_only += 1
                    elif proposed is None and today is not None:
                        proposed_only += 1
                    elif today != proposed:
                        different += 1
        print(f"a {n1} -b {n2} c: {different} {today_only} {proposed_only}")
```
