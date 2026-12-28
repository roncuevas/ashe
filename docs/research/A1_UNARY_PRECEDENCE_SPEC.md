# A1: unary minus precedence specification

Status: **proposal for owner review.** This document changes no parser, grammar, semantics, or public documentation. It does not authorize implementation (A1-IMPL).

- **Approved already:** the direction that unary `-` binds tighter than multiplication ([`CORE_2_NUMERICS.md`](../CORE_2_NUMERICS.md), "Cross-cutting unary-minus direction"; D1 in [`CORE_LANGUAGE_II.md`](../CORE_LANGUAGE_II.md) and [`ARCHITECTURE_DECISION_MATRIX.md`](ARCHITECTURE_DECISION_MATRIX.md)).
- **Not approved:** everything marked *proposed* or *open* below. The decisions needed are listed in [section 9](#9-open-questions-for-the-owner).
- **Baseline:** `origin/main` at `ae24c80`.
- **Out of scope:** implementing `%`, changing rule D3, float remainder, trap reporting (A12), PR #119.

## 1. Summary

1. Today prefix `-` and `+` absorb a following `*` or `/`: `-a * b` is `-(a * b)`. The proposal makes them bind like `~`: `(-a) * b`.
2. **The change can alter results, not only traps.** Earlier research says no program would print a different number. That holds for a leading sign (`-a * b`, `-a / b`), but not for a sign on the right of `*` or `/`: `12 / -2 * 3` prints `-2` today and would print `-18`. See [section 5](#5-compatibility).
3. The parser change is small and needs no lexer, AST, semantic, or codegen change.
4. The signed-minimum literal keeps its current rule. Whether to refine that rule is a separate, open owner decision.

## 2. Evidence

| Kind | What was done | Limit |
| --- | --- | --- |
| Source reading | Lexer, parser, constant evaluation, literal typing, and codegen at the baseline | – |
| Probes | About 100 small programs run with the baseline compiler and with a throwaway prototype, most in both Debug and Release | macOS ARM64, Clang 22.1.8 only. Fedora and Ubuntu were not run |
| Prototype | One changed operand power for prefix `+` and `-`, built outside the repository and discarded | Not proposed code; not implementation evidence for a gate |
| Workspace tests on the prototype | 937 tests passed and 1 failed: `negation_keeps_its_existing_precedence_relative_to_shifts_and_bitwise`, which asserts the current shape | Existing tests do not cover the right-hand case |
| Exhaustive models | 8-bit pairs ([`unary_minus.py`](experiments/unary_minus.py)) and 6-bit triples ([appendix](#appendix-right-hand-model)) | Models of checked arithmetic, not compiler runs |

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

### 3.2 Proposed grammar

```text
additive       := multiplicative (("+" | "-") multiplicative)*
multiplicative := unary (("*" | "/") unary)*
unary          := ("-" | "+" | "~") unary
                | "!" not_operand      // unchanged, see 3.4
                | postfix
```

`%` is not added here. The approved order in `CORE_2_NUMERICS.md` §6.3 already puts it with `*` and `/`, so it would join `multiplicative` when CORE-2B-2 is implemented.

- **Binary associativity is unchanged:** `*` and `/` associate left to right.
- **Prefix operators nest right to left:** `-~a` is `-(~a)`.
- **Postfix still binds tighter than any prefix:** calls, subscripts, and members come first, so `-p.x * 2` is `(-(p.x)) * 2`.

### 3.3 Grouping

| Source | Today | Proposed |
| --- | --- | --- |
| `-a * b` | `-(a * b)` | `(-a) * b` |
| `-a / b` | `-(a / b)` | `(-a) / b` |
| `-a * b / c` | `-((a * b) / c)` | `((-a) * b) / c` |
| `a * -b` | `a * (-b)` | same |
| `a / -b` | `a / (-b)` | same |
| `a * -b / c` | `a * (-(b / c))` | `(a * (-b)) / c` |
| `a / -b * c` | `a / (-(b * c))` | `(a / (-b)) * c` |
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

### 3.4 Other prefix forms

| Form | Today | Proposal |
| --- | --- | --- |
| `+` | Same operand rule as `-` | *Proposed:* move with `-`. Otherwise `a / -b * c` and `a / +b * c` would group differently. The approved direction names only `-`, so this needs owner confirmation |
| `~` | Already tighter than `*` | No change. `~-a * b` becomes consistent with it |
| `!` | Same operand rule as `-` | No change needed. `!a * b` is a type error under either grouping, because `*` never takes or returns `Bool`. Only the diagnostic could differ |
| `await` | Takes a postfix operand | No change. `-await f() * 2` becomes `(-(await f())) * 2` |
| `try` | Takes the whole following expression, even under a sign | No change. `-try f() + 1` stays `-(try (f() + 1))` and `12 / -try f() * 3` stays `12 / -(try (f() * 3))`. Write `-(try f()) + 1` to limit it |

## 4. Integer edge cases

The rules in this section exist today and stay in force. A1 changes only which operands reach them.

### 4.1 Signed minimum as a literal

The magnitude of a signed minimum does not fit its own type: `128` is not an `Int8`, and `9223372036854775808` is not an `Int`. The checker therefore treats an integer literal **directly under** unary `-` as one signed value. The backend emits that value as a constant, with no run-time negation.

| Source | Today | Proposed |
| --- | --- | --- |
| `-9223372036854775808` | Accepted | same |
| `const x: Int8 = -128` | Accepted | same |
| `9223372036854775808` as `Int` | Rejected | same |
| `-9223372036854775809` | Rejected | same |
| `x - 128` with `x: Int8` (binary minus) | Rejected: `128` is out of range | same |
| `-9223372036854775808 / 2` | **Rejected** | `-4611686018427387904` |
| `-128 * x` with `x: Int8 = 1` | **Rejected**: `128` is out of range | `-128` |
| `const x: Int8 = -64 * 2` | **Rejected** | `-128` |
| `x * -128 / 2` with `x: Int8 = 1` | **Rejected** | `-64` |

The last four are fixed by the grouping alone, because the literal becomes the direct operand of `-`. No new literal rule is needed.

These cases show the exact edge of the current rule. A1 does not change them:

| Source | Behavior today | Reason |
| --- | --- | --- |
| `const x: Int8 = -(128)` | Accepted | Parentheses leave no AST node, so the literal is still a direct operand |
| `const x: Int8 = -+128` | Rejected | `+128` must be an `Int8` first |
| `Int8(-(+128))` | Accepted | The argument is evaluated as `Int`, then converted |
| `const x: Int8 = --128` | Rejected | `-(-128)` is `128` |
| `const x: Int8 = ---128` | Rejected | Every intermediate value must fit |

### 4.2 Ordinary operations

Ordinary integer arithmetic traps in Debug and Release. An overflow or a zero divisor that is known at compile time is a compile error instead. `Int` cases below are run-time cases with values passed as parameters. `MIN` is `Int.min`.

| Case | Today | Proposed | Note |
| --- | --- | --- | --- |
| `-x`, `x = MIN` | Trap | same | |
| `--x`, `x = MIN` | Trap | same | The inner negation traps |
| `-a * b`, `a = 2^62`, `b = 2` | **Trap** | `MIN` | `a * b` overflowed although the result fits |
| `-a * b`, `a = MIN`, `b = 0` | `0` | **Trap** | `-a` does not fit |
| `-a * b`, `a = MIN`, `b = 1` or `-1` | Trap | Trap | |
| `-a / b`, `a = MIN`, `b = 2` | `4611686018427387904` | **Trap** | `-a` does not fit |
| `-a / b`, `a = MIN`, `b = -1` | Trap | Trap | Division trapped; now the negation traps first |
| `a / -b`, `a = MIN`, `b = 1` | Trap | same | `MIN / -1` |
| `a * -b`, `b = MIN`, `a = 0` | Trap | same | The operand `-b` traps before the product |
| `-a / b`, `b = 0` | Trap | same | |
| `a / -b / c`, `12, 1, 2` | **Trap** | `-6` | `b / c` was `0`, giving a zero divisor |
| `-1 / 0`, `1 / -0` (constants) | Compile error | same | The error for `-1 / 0` now covers the whole expression, one column earlier |
| `-9223372036854775808 / -1` (constant) | Compile error | same | Today it also reports the literal; proposed, only the overflow |
| `-x` with `x: UInt8` | Compile error (D14) | same | |
| `-1 * x` with `x: UInt8` | Compile error: `-` on `UInt8` | Compile error: `-1` out of range | Still rejected, with a different diagnostic |

`(-a) / b` and `-(a / b)` give the same value whenever both complete, because Ashe division truncates toward zero.

### 4.3 Checked, wrapping, and saturating methods

Precedence does not affect the methods themselves. Two consequences need tests:

- **The receiver binds first.** `-5.checkedAdd(1)` is `-(5.checkedAdd(1))`, a type error because the operand is a `Result`. Write `(-5).checkedAdd(1)`. This is unchanged.
- **A checked call does not protect its arguments.** `a.checkedMultiply(-b)` traps for `b = MIN` before the call. `a.checkedAdd(-b * c)` traps today for `b = 2^62`, `c = 2`; proposed, the argument fits and the call succeeds.

With `m = MIN`: `m.checkedDivide(-1)` returns `failure(overflow)`, `m.checkedDivide(0)` returns `failure(divisionByZero)`, and `0.checkedSubtract(m)` returns `failure(overflow)`. The last is today's recoverable spelling of negation. There is no `checkedNegate`, and A1 does not propose one.

### 4.4 Remainder

`%` is not implemented, and D3 (`CORE_2_NUMERICS.md` §5.3) is unchanged: truncated division, a trap for a zero divisor, and a trap for `MIN % -1`.

- If `%` landed first at its approved level, `-a % b` would mean `-(a % b)` and a later A1 would reinterpret it. This is why A1 comes first.
- With A1, `-a % b` is `(-a) % b`. In the 8-bit model it has the same value as `-(a % b)` whenever both complete. They differ only in traps, in 254 pairs, all with `a = MIN`.
- The identity `x == (x / y) * y + x % y` holds with `x = -a` as written: `-a == (-a / b) * b + -a % b`. It needs the sign to group the same way on both sides.

### 4.5 `Float64`

- A leading sign does not change numeric results: IEEE 754 multiplication and division are symmetric in sign. The sign bit of a NaN is not covered here.
- A right-hand sign changes them, as with integers: `a / -b * c` with `12, 2, 3` gives `-2` today and `-18` proposed.
- `a * -b * c` can also change by rounding. For `0.1, 0.2, 0.3` it equals `a * -(b * c)` today and does not after the change.

## 5. Compatibility

### 5.1 Correction to earlier research

[`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md) §16.1 states "No program would print a different number", and [`LANGUAGE_COMPARATIVE_RESEARCH.md`](LANGUAGE_COMPARATIVE_RESEARCH.md) and [`experiments/README.md`](experiments/README.md) repeat it. Their model compared only `-(a op b)` with `(-a) op b`. It did not include a sign to the right of `*` or `/`. For that position the statement is false. Those files are left as dated records; this section supersedes the claim.

### 5.2 Affected source

| Class | Pattern | Effect |
| --- | --- | --- |
| C1 | Leading sign: `-a * b`, `-a / b` | Integer: same value, different traps |
| C2 | Right-hand sign, then another `*` or `/`: `a / -b * c`, `a * -b / c`, `a / -b / c` | **Different values**, and different traps |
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

Right-hand sign, all 262,144 triples of 6-bit values:

| Expression | Different values | Traps today only | Traps proposed only |
| --- | ---: | ---: | ---: |
| `a * -b * c` | 0 | 3,472 | 3,518 |
| `a * -b / c` | 10,857 | 0 | 176,538 |
| `a / -b * c` | 8,596 | 190,832 | 10,341 |
| `a / -b / c` | 111,518 | 123,457 | 3,889 |

These counts show that the effect exists. They are not frequencies in real programs, because narrow uniform values overflow often.

### 5.3 Use in this repository

A text search of the `.ashe` files and of Ashe source inside Rust tests found no C2, C3, or C4 pattern. It found one C1 use, `print(-7 / 3)`, whose result is the same, and the parser test that asserts the current shape. The search is textual and does not cover code outside the repository.

### 5.4 Migration options

| Option | Effect | Cost |
| --- | --- | --- |
| M1. Change with a release note | Simple. C2 and C4 change silently | None in the compiler |
| M2. Report affected expressions before the change, then remove the report | Nothing changes silently for users who pass through that version | A temporary diagnostic, its text and code, and a removal date |
| M3. Reject C2 and C4 until parenthesized, permanently | No silent change | Rejects clear code such as `a / -b * c`; departs from the approved direction |

*Suggested:* M1, if Ashe still has no external source to protect. The owner knows whether that is true. In every case the release note should name C2 and C4 and advise parentheses, which mean the same before and after.

M2 must be detected **in the parser**, when the prefix operand is parsed. The AST does not record parentheses, so a later pass cannot reliably separate `-a * b` from `-(a * b)`.

## 6. Alternatives

| Alternative | Assessment |
| --- | --- |
| A. `-` and `+` bind like `~` | **Proposed** |
| B. Only `-` moves | Matches the literal wording of the approval. Leaves `a / +b * c` as `a / (b * c)`, unlike `a / -b * c` |
| C. `-`, `+`, and `!` move | Uniform prefix level. No accepted program changes because of `!`, so it can be a cleanup decision |
| D. Require parentheses when a sign meets `*` or `/` | No silent change, but rejects `-a * b`; contradicts the approved direction |
| E. Lex `-128` as one literal token | Not needed. `x -128` would become two operands with no operator, or the lexer would need context. `-a * b` would still need A |
| F. Keep the current rule | Rejected by the approved direction. Keeps the trap for `-a * 2` with `a = 2^62` |

## 7. Changes A1-IMPL would make

These are listed for review only.

| Area | Change |
| --- | --- |
| Lexer | None |
| Parser | In `crates/ashe-parser/src/expressions.rs`, parse the operand of prefix `-` and `+` at `MULTIPLICATIVE + 1` instead of `NEGATION_OPERAND`. That is the value `BITWISE_NOT_OPERAND` already has, so one constant can serve all three |
| AST, IR | None. The node kinds stay; only nesting and spans differ |
| Semantics, codegen | None. The direct-literal rule applies by itself to the new shape |
| Tests | Replace the assertion that `-a * b` is `(- (* a b))`; add section 8 |
| Documentation | `SYNTAX.md` precedence paragraph, `PARSER.md`, `CORE_2_NUMERICS.md` §6.3, release note, status and roadmap |
| Fuzzing | Bounded run of the `lexer` and `parser` targets, as `AGENTS.md` requires for grammar changes |

## 8. Test matrix for A1-IMPL

Run-time rows use values the compiler cannot fold, and run in Debug and Release. Platforms follow the project gates in force at that time.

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
| `+a * b`, `a / +b * c`, `!a == b` | Per the answers to Q1 and Q2 |
| `- a * b`, and `-` at the start of a line | Same as without the space or line break |
| `-`, `a * -`, `-* a` | Syntax error at the right position |

### 8.2 Accepted programs

| Test | Expected |
| --- | --- |
| Minimum literal for `Int8`, `Int16`, `Int32`, and `Int` | Exact value |
| `MIN_LITERAL / 2` and `MIN_LITERAL * 1` for each width, constant | Exact value |
| `-128 * x`, `-128 / x`, `x * -128` with `x: Int8` | Exact value |
| `-a * b` with `a = 2^62`, `b = 2` | `Int.min` |
| `12 / -2 * 3`, constant and run time; `Int` and `Float64` | `-18` |
| `7 * -3 / 2`; `100 / -10 / 2`; `12 / -1 / 2` | `-10`; `-5`; `-6` |
| `-7 / 2` | `-3` |
| All 8-bit pairs for `-a * b` and `-a / b`; a fixed set of triples | Equal to a checked reference model |
| `(-5).checkedAdd(1)`; `0.checkedSubtract(Int.min)`; `Int.min.checkedDivide(-1)` through a binding | `success(-4)`; `failure(overflow)`; `failure(overflow)` |
| `a.checkedAdd(-b * c)`, `0`, `2^62`, `2` | `success(Int.min)` |

### 8.3 Traps (no output, not catchable)

| Test | Cause |
| --- | --- |
| `-x`, `--x` with the minimum, every signed width | Negation overflow |
| `-a * b` with `MIN, 0`; `-a / b` with `MIN, 2` | Negation overflow; these are the new traps |
| `-a / b` with `MIN, -1`; `a / -b` with `MIN, 1` | Overflow |
| `-a / b` and `a / -b` with `b = 0` | Division by zero |
| `-128 / x` with `x: Int8 = -1` | `MIN / -1` |
| `a.checkedMultiply(-b)` with `b = MIN` | The argument traps before the call |

### 8.4 Rejected programs (source-located diagnostic)

| Test | Reason |
| --- | --- |
| `9223372036854775808` and `-9223372036854775809` as `Int` | Out of range |
| `x - 128` and `x -128` with `x: Int8` | Binary minus does not make a negative literal |
| `--128` as `Int8` | `128` is out of range |
| `MIN_LITERAL / -1`, `-1 / 0`, `1 / -0` as constants | Overflow; division by zero |
| `-x` and `-1 * x` with `x: UInt8` | No negation or negative value for unsigned types |
| `!flag * 2` | `*` on `Bool` |
| `-5.checkedAdd(1)` | `-` on a `Result` |
| `-(128)`, `-+128` as `Int8` | Per the answer to Q3 |

### 8.5 Later, with CORE-2B-2

`-a % b`, `a % -b`, `a % -b * c`, `-a % b` with `MIN`, `MIN_LITERAL % -1`, and the identity in section 4.4. D3 decides the expected results.

## 9. Open questions for the owner

No question below is decided by this document.

| # | Question | Options | Suggestion |
| --- | --- | --- | --- |
| Q1 | Does prefix `+` move with `-`? | Yes (A) / no (B) | Yes |
| Q2 | Does `!` move too? | Leave / move (C) | Leave it out of A1; no accepted program depends on it |
| Q3 | Which spellings may form a signed-minimum literal? | L1: keep today's rule, which accepts `-128` and `-(128)` and rejects `-+128`. L2: only a sign directly before the digits, which would newly reject `-(128)`. L3: fold any chain of signs, which would newly accept `-+128` and `---128` | None. L1 is what stays if A1 is implemented without a separate decision |
| Q4 | How are C2 and C4 communicated? | M1 / M2 / M3 | M1 if there is no external source to protect |
| Q5 | Are the new traps for `a = MIN` (`-a / 2`, `-a * 0`) accepted? | Yes / no | Yes. They follow from the approved direction and the existing negation rule |
| Q6 | Is the grammar in section 3.2 approved for A1-IMPL? | Yes / changes | – |

A1-IMPL needs answers to Q1 through Q6 and separate explicit authorization. CORE-2B-2 should wait for A1-IMPL.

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

for n1, first in (("*", multiply), ("/", divide)):
    for n2, second in (("*", multiply), ("/", divide)):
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
