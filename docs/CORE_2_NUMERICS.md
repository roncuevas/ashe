# Core Language II, CORE-2: numerics design

Status: **decisions D1–D15 approved by the owner (2026-12-23)**. CORE-2A-0 is merged (PR #56, `78f76ec`). CORE-2A-1a is merged (PR #58, `86cad10`: types, aliases, literals, comparisons, checked arithmetic, negation, printing). CORE-2A-1b is merged in two parts: the checked, wrapping, and saturating families for every width (PR #60, `d9b443f`), and ordinary integer conversions `T(value)` (branch `feat/core-2a-1b2-integer-conversions`, pending review). `T(exactly: value)` is **not implemented**: the `ConversionError` representation is decided (option A, §14.5) and implemented in its refactor PR, not yet merged. CORE-2A-2 is merged (PR #97). CORE-2B and CORE-3 are **not** started beyond the documented evaluation in `docs/reuse-decisions.md`.

Parent document: [`CORE_LANGUAGE_II.md`](CORE_LANGUAGE_II.md). This document refines CORE-2 into CORE-2A (integers) and CORE-2B (floats and operators).

Baseline for this revision: `origin/main` at `4e29dbb` (CORE-0 and CORE-1 merged).

Constraints (unchanged): every existing operator and equivalence is kept. Ordinary arithmetic traps on overflow in Debug and Release. Checked operations return `Result`. No implicit numeric conversion. Unverified claims are not used as a basis for decisions.

### Cross-cutting unary-minus direction (owner-approved, details open)

The owner approved the design direction that unary `-` bind more tightly than multiplication, following Rust, Swift and Ruby conventions. This direction is separate from CORE-2's numbered D1–D15 list above and does not change the implemented parser or current language behavior. Specify grammar, associativity, ordering relative to other prefix operators, negative literal parsing, `Int.min`, overflow, division/remainder interactions and compatibility before implementing remainder in CORE-2B-2. Keep the detailed grammar and semantic edge cases open until that specification is reviewed. The existing research prototype and measurements are not implementation evidence.

> **Update (2026-12-28).** `%` landed before this specification, so the ordering above no longer applies. The owner approved the grammar with `%` at the level of `*` and `/`; see [`A1_UNARY_PRECEDENCE_SPEC.md`](research/A1_UNARY_PRECEDENCE_SPEC.md). The sign precedence is now implemented as specified there, and `SYNTAX.md` describes the current behavior; the paragraph above records the earlier state.

---

## 1. Current state, verified

Each row was checked against source or probes at `4e29dbb`.

| Area | Current behavior | Evidence |
| --- | --- | --- |
| Integer types | Only `Int`, lowered as `i64`. After PR #56: `Type::Integer(IntegerKind::INT)` | `ashe-semantics`, `ashe-ir` |
| Hard-coded width | Before CORE-2A-0: 342 `i64` and 15 `double` in codegen. After: integer language-value lowering reads width from `IntegerKind`; 306 `i64` remain for runtime, ABI, indices, and constants (see §3.3) | `grep` on `crates/ashe-codegen-llvm` |
| Literals | Parsed as `i64` in codegen; out-of-range in constant expressions is a semantic error | `function_expressions.rs`; probe `literal_overflow` |
| Constant folding | Overflow and division by zero in constant expressions are reported at check time | probes `neg_min`, `div_zero` |
| Division | Traps on zero divisor and on `Int.min / -1` (runtime) | `function_numeric.rs` |
| Checked methods | `value.checkedAdd/Subtract/Multiply/Divide(y)` return `Result<Int, ArithmeticError>` | `tests/language_core/arithmetic_and_conversions.rs` |
| Wrapping and saturating | Builtins `__ashe_int_wrapping*` and `__ashe_int_saturating*` | `function_numeric.rs` |
| Mixed operands | `Int + Float64` is rejected | probe `mixed_add` |
| `Int(Float64)` | Requires `try`. Rejects NaN, out-of-range, and fractional values. Error is text `"conversion error"`, not the `ConversionError` enum | probe `float_to_int_frac` |
| `Float(Int)` | Explicit; rounds beyond 2^53 | probe `int_to_float_precision` |
| `Float64` printing | Shortest round-trip digits with the layout in `docs/FLOAT64_TEXT_FORMAT.md` (CORE-2B-0): `-0.0` prints `-0.0`, NaN prints `nan`, `42.0` keeps `.0` | tests `float_special`, `int_to_float_precision`, `float_text_*` (`language_core/float_text.rs`), `float_text_runtime.rs` |
| Bitwise operators | Absent. Lexer has `&` (`Ampersand`) and `||`, but no `\|`, `^`, `~`, `<<`, `>>` tokens | `ashe-lexer` token set |
| Float remainder | Absent | `function_operators.rs` has `fadd`, `fsub`, `fmul`, `fdiv` only |
| `UInt`, `Float32` | Absent | probes |

Two existing rules must not change silently:

1. `Int(Float64)` throws text `"conversion error"`, so existing `catch error` bindings print that text (CORE-0 §3.5). D5 keeps it.
2. `ConversionError` exists as a builtin enum but is not used by the existing conversion. D5 keeps that observable behavior and uses the typed error only for new recoverable conversions.

---

## 2. Research with primary sources

Sources are in [Appendix B](#appendix-b-sources). **Verified** means a primary or official page was read, quoted, or reliably summarized in this pass. **Unverified** claims are not used for any decision.

| Topic | Rust | Swift | Go | C | C++ | Kotlin | Nim | Zig |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Signed overflow | Not re-read | Not re-read | Integer overflow wraps (spec). **Verified** | Undefined. **Verified** (CERT, Autoconf) | Undefined (same rule as C). **Not re-read** | Int wraps around: "the result wraps around because the value no longer fits." **Verified** (official numbers page); the compiler produces no error. **Verified** | Checked at runtime in default builds for signed ints. **Not verified** (manual not read verbatim) | Traps in Debug and ReleaseSafe; unchecked in ReleaseFast and ReleaseSmall. **Verified** (langref) |
| Unsigned overflow | Not re-read | Not re-read | Wraps. **Verified** (spec) | Wraps. **Verified** | Wraps. **Not re-read** | Not stated on official unsigned page. **Unverified** | Wraps, per a summary of the manual; not quoted verbatim. **Unverified** | Same checks as signed in safe modes (langref). **Verified** in safe modes |
| `MIN % -1` | `checked_rem` returns `None` (doc example in the page summary). `wrapping_rem` returns `0`. `%` operator panic not stated on that page. **Partially verified** | `remainderReportingOverflow` reports overflow; partial value not read. **Unverified** | Quotient is the dividend, remainder `0` (spec). **Verified** | Undefined behavior. **Verified** | Undefined (same as C). **Not re-read** | Not checked | Not checked | `@divTrunc`, `@divFloor`, `@divCeil` list it as a caller guarantee; violation behavior not stated. **Verified** as not stated |
| Division by zero | Checked method `None`. **Partially verified** | Not re-read | Runtime panic (spec). **Not re-read** | Undefined. **Verified** (CERT INT33-C) | Undefined. **Not re-read** | Not checked | Not checked | Safety-checked in safe modes. **Verified** |
| Remainder sign | Truncated division. **Not re-read** | Not re-read | Sign of dividend (spec). **Verified** | Truncated since C99. **Not re-read** | Same as C. **Not re-read** | Not checked | Not checked | `@rem(-5, 3) == -2`: sign of numerator. **Verified** |
| Shift count ≥ width | `checked_shl` returns `None` (page summary, example `0x1i64.checked_shl(129)`). **Partially verified** | Not re-read | Not re-read | Undefined. **Not re-read** | Undefined. **Not re-read** | Not checked | Not checked | Operator behavior not stated; `@shlExact`/`@shrExact` are safety-checked illegal behavior. **Verified** as not stated for the operator |
| Float to integer | `as` saturates; NaN becomes `0`. **Verified** | `init(exactly:)` returns `nil` on loss, `init(clamping:)` clamps, `init(truncatingIfNeeded:)` wraps. **Verified** | Not re-read | Undefined when out of range. **Verified** (CERT) | Same as C. **Not re-read** | Not checked | Not checked | Not checked |
| Float shortest round-trip printing | Not checked | Not checked | Not checked | No standard shortest printing; `%.17g` is not shortest. **Not verified** | `std::to_chars` without format argument produces the shortest round-trip representation, C++17, locale-independent. **Verified** (cppreference, summary) | Not checked | Not checked | Not checked |
| `Hashable` for floats | `Hash` contract requires equal values to hash equally. **Verified** | `Double` is `Hashable`. Normalization of `-0.0` not confirmed. **Unverified** | Not checked | Not checked | Not checked | Not checked | Not checked | Not checked |

**Problems known from these sources:**

- `MIN % -1` is undefined in C and defined as `0` in Go. Ashe cannot follow C. D3 chooses a trap for `%` and `.failure(overflow)` from `checkedRemainder`.
- Float to integer conversion is undefined in C and silently clamped in Rust `as`. Ashe keeps its strict rule.
- Swift splits conversion into three initializers, so the choice between failing, clamping, and wrapping is visible at the call site. D7 adopts the same separation with Ashe syntax.
- Kotlin's official numbers page says the compiler does not produce an error on integer overflow. Ashe keeps the opposite policy, which is the reason for D5's trap rule.

---

## 3. Representation (D1, implemented in CORE-2A-0)

### 3.1 Decision

**D1: `Integer(IntegerKind)`, by gradual refactor.** `IntegerKind { signed, bits }` replaces the `Int` variant in both the semantic and IR `Type` enums. `IntegerKind::INT` is signed 64-bit. Each new width is a value of the same variant, so lowering is parameterized once.

Rejected alternatives:

- One variant per type: duplicates lowering, literals, comparisons, conversions, and tests for every width.
- Parallel `Integer` variant next to `Int`: two representations for one concept.

### 3.2 Implementation status

PR #56 (`refactor/core-2a-0-integer-kind`) implements this decision with no behavior change. Evidence and classification are in that PR.

### 3.3 Classification of remaining `i64`

| Class | Where | Decision |
| --- | --- | --- |
| Language integer values | arithmetic, comparisons, checked and saturating families, division, float↔integer conversion, unary negation | Lowered through `IntegerKind` (done in PR #56) |
| Runtime layout and ABI | array and string headers, `ashe_string_length`, `memcmp` size, C `int64_t` mapping, Rust bindings | Kept. New widths are not exposed (D11) |
| Indices and lengths | array subscripts, loop counters, array count | Kept `Int`-typed; storage layout is runtime-defined |
| Constant representation | `Analysis::constant_integers`, literal parsing | Kept `i64`; revisited in CORE-2A-1 for literal diagnostics |
| Defensive fallbacks | `unwrap_or_else` to `"i64"` on validated `Int` operands | Kept; removed when the owning code is touched in CORE-2A-1 |
| Debug metadata | no integer width spelling | Nothing to change |

---

## 4. CORE-2A: integers

### 4.1 Types and identity (D2)

| Type | Kind | LLVM | Notes |
| --- | --- | --- | --- |
| `Int`, `Int64` | signed 64 | `i64` | **Equivalent aliases**: same kind, same type. Prefer aliasing because no technical reason to distinguish them was found |
| `UInt`, `UInt64` | unsigned 64 | `i64` with unsigned operations | **Equivalent aliases** |
| `Int8`, `Int16`, `Int32` | signed 8/16/32 | `i8`, `i16`, `i32` | Added in CORE-2A-1a |
| `UInt8`, `UInt16`, `UInt32` | unsigned 8/16/32 | same widths | Added in CORE-2A-1a |

Decisions and rules:

- `Int` and `Int64` have the same semantics and layout. The language documentation should describe `Int64` as an alias of `Int`. Diagnostics print the canonical name `Int`; the exact diagnostic spelling for an `Int64` source is a detail to confirm in CORE-2A-1.
- `UInt` and `UInt64` likewise.
- **Platform-dependent sizes** (pointer-width, memory sizes, offsets) are a separate future type family. They are **not** aliased to `Int` or `UInt`, even though both are 64-bit on supported hosts. This keeps the C boundary and memory-layout decisions explicit.

### 4.2 Literals

- An integer literal takes the **expected integer type from context** if the value is representable: binding annotation, parameter, return type, or the other operand of a binary operator. Without context it is `Int` (D8).
- A literal that does not fit the target is a **semantic error at the literal's span**, `semantic.integer_literal_out_of_range` (CORE-2A-1a). Codegen keeps a defensive check only.
- A negative literal for an unsigned type is an error: `const x: UInt8 = -1` is rejected.
- No implicit literal conversion from `Float` literals to integer types.

### 4.3 Operators

| Operator | Signed | Unsigned | Trap |
| --- | --- | --- | --- |
| `+`, `-`, `*` | `sadd/ssub/smul.with.overflow` | `uadd/usub/umul.with.overflow` | Overflow traps in Debug and Release |
| `/` | `sdiv` with explicit guards | `udiv` with zero guard | Zero traps; `MIN / -1` traps (signed) |
| `%` (CORE-2B-2) | `srem` with explicit guards (see §5.3) | `urem` with zero guard | Zero traps; `MIN % -1` traps (signed) |
| unary `-` | overflow on `MIN` traps | not allowed (D14) | compile error for unsigned |
| `==`, `!=` | `icmp eq/ne` | same | none |
| `<`, `<=`, `>`, `>=` | `icmp slt/sle/sgt/sge` | `icmp ult/ule/ugt/uge` | none |

**Critical point:** unsigned comparisons must use unsigned predicates. A signed predicate on `UInt64` values above `2^63` gives wrong results with no diagnostic. CORE-2A-1 needs tests with values above the signed maximum.

**Mixed signedness and width:** `Int + UInt8`, `UInt8 + UInt16`, and cross-type comparisons are compile errors. The diagnostic names both types. Only literals are exempt, through §4.2.

Unary `-` and `+` bind tighter than `*`, `/`, and `%`, as approved in [the A1 specification](research/A1_UNARY_PRECEDENCE_SPEC.md).

### 4.4 Conversions (D5, D7, D8)

Three explicit forms, with different failure models. The owner asked to distinguish **trap, throws, and Result** clearly:

| Form | Example | Failure model | Failure value |
| --- | --- | --- | --- |
| Trapping integer conversion | `UInt8(x)` where `x: Int` | **trap** (programmer fault; same policy as overflow) | process aborts in Debug and Release |
| Recoverable conversion (typed) | `try UInt8(f)` where `f: Float64` | **throws** typed `ConversionError` | propagates via `try` / `catch` |
| Checked conversion | `UInt8(exactly: x)` | **Result** `Result<UInt8, ConversionError>` | `.failure(ConversionError)` |

Rules:

- Widening between integers is explicit, even when lossless (D8). No implicit widening.
- `Int(Float64)` **keeps its current observable behavior** (D5): `try` is required, the error is text `"conversion error"`. This is documented compatibility debt. A migration to the typed error belongs to the typed-catch work (CORE-6, decision 7a) and needs its own approval.
- New recoverable conversions use the typed `ConversionError`, not text.
- `truncatingIfNeeded:` and `clamping:` are not part of CORE-2A.

**Amendment 2026-12-28 (owner-approved, before implementation):**

- **Typed recoverable conversion for every integer target.** `try T(f)` is available for every integer kind `T` and for `Float32` and `Float64` sources. The static error type is `ConversionError`. The same range, NaN, infinity and fraction rules as `T(exactly:)` apply, and the trap-free failure is a thrown error, not a trap. `Int(f)` keeps D5 behaviour: its runtime text is unchanged.
- **Runtime channel.** Every `throws` in Ashe carries the legacy descriptor today (§14.5). A typed `ConversionError` value is therefore observable at runtime only through `T(exactly:)`, which returns `Result`. Typed `catch` is CORE-6. The conversion uses the existing text channel, exactly as `Int(Float64)` does.
- **`T(exactly:)` from `Float32`.** Accepted for every integer target, with the same contract as `Float64`. `Float32` widens exactly and then uses the `Float64` lowering, with no second implementation. Float targets remain deferred.
 They can be added later with a demonstrated use.

### 4.5 Checked, wrapping, saturating

Each integer type gets the same method families as `Int`:

- `checkedAdd`, `checkedSubtract`, `checkedMultiply`, `checkedDivide`, `checkedRemainder` (2B): `Result<T, ArithmeticError>`.
- `wrappingAdd`, `wrappingSubtract`, `wrappingMultiply`.
- `saturatingAdd`, `saturatingSubtract`, `saturatingMultiply`.

`ArithmeticError` is reused without change. Division by zero and quotient overflow stay distinct.

### 4.6 Arrays and indices (D13)

- **Subscripts require `Int`** for now. `values[index]` with a `UInt8` index is a compile error; the caller converts explicitly. A later decision may broaden this.
- `checkedAt(index)` keeps `Int`.
- `Array<UInt8>` is the provisional storage for `Bytes` (CORE-0 decision 6). The element stride for one-byte elements must be verified, not assumed.

### 4.7 Generics and protocols

- `Equatable` is automatic for all integer types (same rule as `Int` today).
- `Copyable` is automatic for all integer types.
- `Hashable` enters the registry in CORE-5 (CORE-0 decision 15); the integer types are eligible.
- Generic code compares integers through `T: Equatable`. Arithmetic on generic `T` is not available (D15).

### 4.8 Printing

Each integer type prints its exact decimal value, including unsigned values above `2^63`. This is a test requirement.

---

## 5. CORE-2B: floats and operators

### 5.1 `Float32` and float printing (D9)

- `Float32` is IEEE 754 binary32, LLVM `float`.
- An untyped fractional literal stays `Float64` unless its context is `Float32`. In a `Float32` context it is rounded directly to binary32, not through binary64 (D16). A literal outside `Float32` range is a semantic error. A `Float64` literal whose rounding overflows to infinity is a semantic error too (D18).
- Mixing `Float32` and `Float64` is a compile error.
- `Float64(x)` from `Float32` is exact and allowed without `exactly:`.
- `Float32(x)` from `Float64` rounds to nearest, ties to even, and does not fail (D17). Overflow yields infinity with the sign of the value; underflow follows IEEE 754 including subnormals and signed zeros; NaN and infinity classes are preserved, the NaN payload is not guaranteed. The lowering is `fptrunc` without fast-math. It is an explicit value conversion and is distinct from the compile-time diagnostic for contextual `Float32` literals that round to infinity. `Float32(exactly:)` is deferred (D10, D17) and is rejected with a diagnostic. It is not a `Result` conversion until a later decision.
- **D9: shortest round-trip decimal representation per width**, implemented in CORE-2B-0 before `Float32` printing. The textual layout (decimal point, zero, special values, notation threshold, locale) is approved in `docs/FLOAT64_TEXT_FORMAT.md` (2026-12-27) and is kept separate from the digit provider. The current 15-digit printing is a defect to fix first.
- **Reuse (required before CORE-2B-0):** candidates to evaluate, with license and maintenance, before choosing:
  - C++17 `std::to_chars` (floating-point overload without format argument produces the shortest round-trip representation, locale-independent, verified in summary). Requires a C++ dependency in the runtime path, which the current runtime does not have.
  - Rust's standard float formatting (shortest; not re-read here).
  - Ryu-family C implementations (licensing and maintenance not checked here).
  - Recording the choice in `docs/reuse-decisions.md` is required by AGENTS.md.

### 5.2 `Float(Int)` precision

- `Float(Int)` is explicit and rounds to nearest. Beyond `2^53` the result is not exact, and the language documentation says so.
- `Float(exactly:)` is deferred (D10).

### 5.3 `%` and `/` for integers (D3)

**Division by zero.** `/` and `%` trap. `checkedDivide` and `checkedRemainder` return `.failure(ArithmeticError.divisionByZero)`.

**Sign rule (truncated division).** The quotient is truncated toward zero, and the remainder has the sign of the dividend, with `|r| < |y|`. Examples: `-7 / 2 == -3`, `-7 % 2 == -1`, `7 % -2 == 1`. The identity `x == (x / y) * y + x % y` holds for every `x` and every non-trapping `y`.

**`MIN % -1` (D3, approved: trap).**

- `%` traps when the dividend is the signed minimum and the divisor is `-1`.
- `checkedRemainder` returns `.failure(ArithmeticError.overflow)` in that case.
- This is consistent with `MIN / -1`, which traps and makes `checkedDivide` fail with overflow.
- Go's answer (`0`) is a deliberate difference and must be documented as such.

**Avoiding LLVM undefined behavior.** In LLVM, `sdiv` and `srem` are undefined when the dividend is the signed minimum and the divisor is `-1`. Ashe checks **explicitly before the instruction** for both `sdiv` and `srem`. The existing division lowering already does this; `srem` needs the same guard. Division by zero is also checked before the instruction.

`%` on unsigned has no `MIN` case; it needs only the zero check.

**Implementation status (CORE-2B-2, PR #125).** Constant folding works on `i128` and does not model the width or sign of the operands. A constant `MIN % -1` is therefore left to runtime, and the trap happens at runtime. Folding that uses the operand width and sign is **common integer technical debt**, not a `%`-specific workaround: it applies to every integer operator that folds constants and is recorded once here, so no operator gets its own special case. Until it is implemented, folding must never change runtime results.

### 5.4 `%` for floats (D4)

Excluded from `%` in CORE-2B. If a float remainder is needed, it is a **named method** (`truncatingRemainder`, C `fmod` semantics), added only with demonstrated use.

### 5.5 NaN, infinity, negative zero, `Hashable` (D6)

These are IEEE 754 rules and do not trap:

- `x / 0.0` is `±inf` or `NaN`. Existing behavior, kept.
- `NaN == NaN` is `false`; `NaN != NaN` is `true`; ordering with NaN is `false`.
- `-0.0 == 0.0` is `true`.
- **Float is not `Hashable` (D6).** Reason: `NaN != NaN` breaks `k == k`, and equal values with different bit patterns (`-0.0`, `0.0`) need a normalization rule that is not yet specified or tested. Swift's `Double` is `Hashable`; Ashe waits for an explicit normalization rule before accepting it.
- Printing: `-0.0` prints `-0.0` after CORE-2B-0 (see D9). NaN prints `nan`; infinities print `inf` and `-inf`.

### 5.5a CORE-2B-3 evidence

- **Rules (D18, D19):** a `Float64` literal that rounds to infinity is `semantic.float_literal_out_of_range` at the literal's span; check, build and run agree. IEEE 754 runtime semantics in both profiles. The frontend has no float constant evaluator; LLVM may fold when results are observably identical.
- **Matrix:** every case prints one expression over constant operands and again over operands returned by an external C function, which LLVM cannot inline or fold. Both prints equal an oracle computed without Ashe or LLVM: binary64 with hardware arithmetic, binary32 with exact rational rounding (ties to even). Covered: division by zero, signed zeros, NaN and infinity from arithmetic, all six comparisons over NaN, infinities and signed zeros, overflow, gradual underflow to subnormals and to signed zero, rounding ties, and ordinary rounding. NaN is checked by comparison and printed as `nan`; NaN payload and sign are not asserted.
- **IR:** emitted float operations carry no fast-math flags (`fast`, `nnan`, `ninf`, `nsz`, `arcp`, `contract`, `afn`, `reassoc`). Under `clang -O2` the calls into the opaque library are kept.
- **Checked conversion:** `Int(Float64)` and `Int(Float32)` raise `ConversionError` for NaN and infinities and return `0` for `-0.0`.
- **Limits:** `Float32` cannot cross the FFI boundary (rejected, §5.1), so the dynamic `Float32` variant passes through `Float64` and then `Float32(...)`. That conversion is correctly rounded, and the test inputs were checked to round the same way directly. Only one host was exercised for this slice; no performance claim is made.

### 5.5b CORE-2B-3 audit classification

Each item was checked against the code and by running probes in Debug and Release before implementation. Classes: **implemented** (behaviour already correct), **tests** (behaviour correct, test added), **functional** (behaviour changed).

| Item | Class | Result |
| --- | --- | --- |
| NaN comparisons | tests | IEEE: `==`, `<`, `<=`, `>`, `>=` false and `!=` true for NaN |
| Infinities | tests | `inf - inf` and `0 * inf` are NaN; `inf == inf` is true |
| Signed zero | tests | `-0.0 == 0.0`; `-0.0` prints `-0.0`; `1 / -0.0` is `-inf` |
| Division by zero | tests | no trap; `±inf` or NaN |
| Overflow | tests | to signed infinity |
| Underflow, subnormals | tests | gradual; `min * 0.5` is `0.0` (tie to even); signed zero from underflow |
| Rounding ties | tests | binary64 and binary32 add, mul, div round to nearest, ties to even |
| Literal overflow | **functional** | `Float64` literal rounding to infinity was a codegen error; now semantic (D18), same rule as `Float32` |
| Debug and Release | tests | the matrix runs in both profiles |
| Fast-math and contraction | implemented, tests | no flags in emitted IR; checked by an IR assertion |
| Constant vs runtime | tests | the frontend has no float folder; LLVM folding is checked against dynamic results |
| Int to Float | implemented | rounds to nearest, ties to even (`Float(9007199254740993) == 9007199254740992.0`) |
| Float to Int | implemented, tests | checked; NaN, infinities and fractions throw `ConversionError`; `-0.0` gives `0` |
| `Hashable` for Float | deferred | D6 |
| `truncatingRemainder` | deferred | D4 |
| `Float(exactly:)`, `Float32(exactly:)` | deferred | D10, D17 |
| NaN payload and sign | not guaranteed | D19; only the class `nan` is asserted |

References used for comparison: Rust's `f64` documentation (`as` saturates and maps NaN to `0`; `to_int_checked` returns `None` on NaN, infinity, fraction or range); Swift's stdlib (`Int(_:)` traps on NaN, infinity or out of range and truncates; `Int(exactly:)` returns `nil` for fractions); IEEE 754 for the arithmetic rules. The Rust and Swift sources were fetched in this audit. The IEEE rules come from the standard, not from a fetched copy.

### 5.6 Float to integer, full table

| Input | `Int(x)` (existing) | `try UInt8(x)` (new, typed) | `UInt8(exactly: x)` |
| --- | --- | --- | --- |
| `2.0` | `2` | `2` | `.success(2)` |
| `2.5` | throws text `conversion error` | throws `ConversionError` (fraction) | `.failure(fraction)` |
| `1e30` | throws text | throws `ConversionError` (range) | `.failure(range)` |
| `NaN`, `±inf` | throws text | throws `ConversionError` | `.failure` |
| `-0.0` | `0` | `0` | `.success(0)` |

---

### 5.6b Float32 to integer

- `Int(f)` and `try UInt8(f)` take a `Float32` source only where the same operation accepts `Float64`: a `Float32` widens exactly to `Float64` and then follows the §5.6 rules. The ordinary checked `Int(Float32)` is implemented and tested (`crates/ashe-cli/tests/language_core/float32.rs`).
- `T(exactly: f)` from a `Float32` source is **approved and implemented** in CORE-2C (2026-12-28, owner decision). It returns `Result<T, ConversionError>`, has no `throws` or trap, and uses the `Float64` lowering after an exact widening.
- The typed `try T(f)` for `Float32` and `Float64` and every integer target is **approved and implemented** in CORE-2C (§4.4, §16.2). Its runtime channel is the legacy conversion text, as for `Int(f)`.

## 6. Bitwise operators (D12)

### 6.1 Approved direction

`&` binary AND, `|` binary OR, `^` XOR, `~` NOT, `<<` left shift, `>>` right shift. `and` and `or` are **not** reused for bitwise operations. Bitwise operators do not block `UInt8`; they are in CORE-2A-2.

### 6.2 Investigation findings

**Lexer.** Current tokens: `&` (`Ampersand`), `||`. No `|`, `^`, `~`, `<<`, `>>` tokens exist. Adding `|` must not change `||`.

**Existing use of `&`.** The parser already uses `&` in one place: the **protocol constraint separator** in generic declarations (`T: A & B`, `declarations.rs`). Expressions and constraints occur in different grammar positions, so one token serves both only if the parser keeps them separate. This is the contextual distinction the owner asked for.

**Prefix borrow `&`: open finding.** The owner asked to keep `&` as the prefix for borrows. **The current implementation has no prefix `&` borrow expression.** Ownership is spelled with keywords (`borrow`, `borrow mutable`, `own`, `copy`) in parameters (`docs/SYNTAX.md`, `docs/ARGUMENT_LABELS.md`). Keeping `&` for a prefix borrow therefore means reserving the spelling and proving no collision with binary `&`. It does **not** introduce a new prefix borrow form. **Owner confirmation needed:** whether a prefix borrow expression is expected, and in which positions.

**Prefix and infix `&` in expressions.** A prefix `&` at expression start and an infix `&` after an operand are unambiguous in a Pratt parser (the operand position decides). The risk is limited to the future prefix borrow form (above).

**Nested generics and `>>`.** Generic closing brackets are separate `Greater` tokens today (`declarations.rs:400`, `declarations.rs:494`). Adding `>>` as a single token would make `Array<Array<Int>>` ambiguous. Proposal: the lexer emits `>>`, and the parser **splits** it when it closes generic arguments in type position. This is a parser-local split; no whitespace-sensitive lexing.

**Other ambiguities.** `<` and `>` are comparisons in expressions and generic brackets in types. Expression generic calls are not part of the current grammar; this must be re-checked before any expression-position generic syntax is added.

### 6.3 Precedence and associativity (approved)

Current binary levels: comparisons at 8/9 (`expressions.rs:367–370`). The approved bitwise ordering, from tightest to loosest, is:

1. `-`, `+`, `~` (unary, prefix; see [the A1 specification](research/A1_UNARY_PRECEDENCE_SPEC.md))
2. `*`, `/`, `%`
3. `+`, `-`
4. `<<`, `>>`
5. `&`
6. `^`
7. `|`
8. comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`)
9. `&&`/`and`, `||`/`or`

Under this ordering `a & b == 0` parses as `(a & b) == 0`, which is the intuitive reading. C's order (comparison binds tighter than `&`) is a known source of errors, and Ashe should not copy it. Shifts sit between additive and bitwise because they are closer to arithmetic in common code. Associativity is left-to-right for all of them.

Reference model for this order: Swift's precedence groups (not re-read in this pass; **unverified** as a basis for the ordering).

### 6.4 Shift semantics (proposal, needs approval)

- **Shift count:** must be `Int` (consistent with D13). Shifting by a non-`Int` count is a compile error.
- **Count negative or ≥ bit width:** **trap** in Debug and Release, consistent with the overflow policy. Rust's `checked_shl` returns `None` for count ≥ width (verified in summary); a checked form may be added later and is not part of CORE-2A-2 unless approved.
- **Signed `>>`:** arithmetic shift (sign bit fills the top).
- **Unsigned `>>`:** logical shift (zero fills).
- **`<<` on signed and unsigned:** logical left shift on the bit pattern.
- **Bit-loss policy (proposal):** `<<` **discards bits shifted out** without a trap. This is a defined bit operation, not an arithmetic overflow, so the bitwise family is not an overflow-checked family. This differs from the arithmetic rule ("ordinary arithmetic traps on overflow"), so the policy is stated explicitly here. Owner must confirm. A checked left shift that fails on bit loss is a future option, not in CORE-2A-2.

LLVM mapping: `shl`, `lshr` (unsigned `>>`), `ashr` (signed `>>`), and `and`, `or`, `xor`. The count guard is emitted before the instruction, because LLVM `shl`/`lshr`/`ashr` with a count ≥ width is poison.

---

## 7. Impact on ownership and safety

- Trapping arithmetic is the default in every profile, which keeps array bounds checks on `Int` indices sound.
- The main risk is signedness. Unsigned comparison and unsigned division are tested with values above `2^63`.
- No implicit conversion can change sign or truncate silently.
- Float to integer keeps the strict rule. Float32 rounding is explicit.
- Numeric values are `Copyable`. No ownership or drop behavior changes.

## 8. Impact on ABI, IR, and LLVM

- Types: `iN` for integer width N; `float` for `Float32`. One mapping function (`llvm_integer` in `integers.rs`).
- Intrinsics: overflow intrinsics are named per width and signedness. CORE-2A-0 emits signed only (`llvm.sadd.with.overflow.i64`, etc.).
- Instructions: signed and unsigned division, remainder, comparison, shifts, and conversions (`trunc`, `zext`, `sext`, `fptosi`, `fptoui`, `sitofp`, `uitofp`, `fpext`, `fptrunc`) selected from `IntegerKind`.
- **C boundary (D11):** `@export`, generated C headers, and Rust bindings keep the current mapping (`Int` ↔ `int64_t`, `Float64` ↔ `double`). New widths are **not** exposed until a separate ABI decision (CORE-0 decision 16).
- Layout: struct and array element layouts use the LLVM width. The runtime's array element stride is verified for 1- and 2-byte elements before `UInt8` storage is accepted.

## 9. Contracts at the IO boundary

IO depends on byte buffers and typed async errors. `UInt8`, `Bytes`, and error propagation cross component boundaries. `origin/main` and integrated contracts are the only shared dependency; an open branch or direct agent agreement is not a prerequisite.

### 9.1 Dependencies

| Item | Language line (CORE) | IO line | Dependency |
| --- | --- | --- | --- |
| `UInt8` | type, layout, operators (CORE-2A-1) | may be used by IO buffer APIs | Integrated in main; no branch dependency |
| `Bytes` | independent public type direction; provisional internal `Array<UInt8>` allowed | runtime buffers and networking | Public surface remains open; buffer/provider research may continue without implementing public `Bytes` |
| Typed errors | `ConversionError`, typed throws/catch and future value-preserving propagation | taskgroup, `Future`, async error selection | Preserve current integrated async error-selection rules; new public representation needs a contract in main |
| `Type` enums | `Integer(IntegerKind)` integrated; `Float32` later | `Future` and async types | Update integrated contracts in main; no rebase or unmerged-branch dependency |
| ABI and LLVM | integer and float lowering | async lowering and C runtime boundary | overlap only if IO changes `function_numeric.rs` |
| Benchmarks | language fixtures | bridge profiling harness | separate harnesses |

### 9.2 Responsibility split (approved by the owner)

- **CORE owns:** numeric types, their lowering and conversions, checked families, `Bytes` as a language type, and the `Integer` variant of `Type`.
- **IO owns:** runtime buffer ownership, pointer-plus-length protocols, Tokio bridge, admission limits, memory accounting, networking, and async lowering.
- **Cross-component contracts:** the two `Type` enums, `ConversionError`, `ArithmeticError`, and `Bytes` have one documented contract in integrated `main`. Each line works independently from main and may propose its own changes; integration happens through sequential PRs, not direct agent coordination or dependence on another open branch.
- **No duplicate implementations** of `Bytes`, `ConversionError`, or `ArithmeticError`.

## 10. Incremental plan and acceptance criteria

| Stage | Scope | Status |
| --- | --- | --- |
| **CORE-2A-0** | `IntegerKind`; `Type::Integer(IntegerKind::INT)`; lowering by kind; behavior-preserving | **Merged**, PR #56 (`78f76ec`) |
| **CORE-2A-1a** | `Int8…Int32`, `UInt8…UInt32`, `Int64`/`UInt64` aliases; literal context and span diagnostics; signed and unsigned comparisons; checked arithmetic and division for every width; negation rules; printing for every width | **Merged**, PR #58 (`86cad10`) |
| **CORE-2A-1b** | Explicit conversions; `exactly:` conversions returning `Result`; checked, wrapping, and saturating families for every width | **Partially merged.** Merged: families (PR #60); ordinary integer conversions (PR #61); `ConversionError` enum (PR #66, §14.5); `T(exactly:)` from integers and `Float64`, including literal boundaries (PR #75, `ae5625f`, §14.6); contextual literal arguments (PR #77). **Open, approved and not implemented:** typed `try UInt8(f)` for a `Float64` source, which §4.4 requires to throw `ConversionError`. `Int(exactly:)` from a `Float32` source is not decided and is rejected with a diagnostic (§5.6b) |
| **CORE-2A-2** | Bitwise operators and shifts per §6 | **Merged** via PR #97 (`1b88ca44`, merge commit on main); §6.2 and §6.4 approved by the owner. Post-merge CI and fuzzing on `1b88ca44` passed; Fedora 44 runs on main only per #103. Evidence: section 15 |
| **CORE-2B-0** | Shortest round-trip `Float64` printing; exact integer printing | **Integrated** (PR #119, merge `5c533b0`): vendored Ryu digit core, Ashe layout, tests. Validated on Fedora ARM64, Ubuntu x86_64 and macOS ARM64; post-merge CI and Fedora 44 pass on `main`. Reuse record: `docs/reuse-decisions.md`. Debt: `docs/FLOAT64_TEXT_FORMAT.md` §8 |
| **CORE-2B-1** | `Float32`, literals, explicit rounding, `Float32(exactly:)` | **Integrated** (PR #134, merge `cd89fe1`, 2026-12-28; post-merge CI and fuzzing on `main` passed): binary32 type, contextual literals rounded once, arithmetic, comparisons, `Float64(x)` widening, `Float32(Int)`, shortest binary32 text from vendored `ryu_f2s.c`, composition with locals, parameters, structs, arrays, optionals, generics and values live across `await`. Explicit `Float64` to `Float32` narrowing per D17 (IEEE 754 rounding, no `Result`, `fptrunc`). Deferred: `Float32(exactly:)`, FFI/C-module/Rust boundaries (rejected with diagnostics) |
| **CORE-2B-2** | `%` for integers; `checkedRemainder`; `MIN % -1` per D3 | **Integrated** (PR #125, merge `729bb8f`): `srem`/`urem` behind the zero and `MIN`/`-1` guards in Debug and Release, `checkedRemainder`, integer-only typing; float `%` rejected. Post-merge CI and fuzzing on `main` passed. Debt: width- and sign-aware constant folding (§5.3) |
| **CORE-2B-3** | NaN, infinity, negative zero; IEEE special cases in Debug and Release; float not `Hashable`; `truncatingRemainder` only if needed | **Merged**, PR #144 (merge `8037c0f`, 2026-12-28; post-merge CI on Ubuntu and Fedora 44, and the three fuzzers, passed): D18 literal diagnostic for `Float64` (same rule as `Float32`, now reporting the literal's type); IEEE matrix in `crates/ashe-cli/tests/float_ieee.rs` (89 cases × 2 widths × 2 profiles, independent oracle, constant and dynamic variants, optimizer and fast-math checks). Audit classification in §5.5b. `Hashable` and `truncatingRemainder` stay deferred |

### 10.1 Acceptance criteria

Common to every stage: `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check`, and `git diff --check` pass. Lexer and parser fuzzers run when the grammar changes. Refactor and feature changes are separate commits. Baseline and candidate comparisons use the LLVM and CLI harness described in PR #56.

- **CORE-2A-0 (done):** emitted LLVM byte-identical for the compared programs; diagnostics and run output identical; sanitizer tests pass.
- **CORE-2A-1:**
  - Each type has `MIN` and `MAX` tests; overflow traps in Debug and Release for `+`, `-`, `*`.
  - Unsigned comparisons with values above `2^63` return correct results.
  - `UInt64` and `UInt` produce identical results on every operation; `Int64` and `Int` likewise.
  - Out-of-range literals are semantic errors at the literal's span; negative literals for unsigned types are errors.
  - Mixed signedness and width operations are compile errors naming both types.
  - Conversions: trapping form traps on loss; `exactly:` returns `.failure(ConversionError)`; widening is lossless.
  - Checked, wrapping, and saturating families match a reference model on edge values.
  - Printing is exact for all widths. Subscript with non-`Int` index is a compile error.
- **CORE-2A-2:** operators on each width match a reference model; shifts with negative or ≥-width counts trap; `>>` is arithmetic for signed and logical for unsigned; parser test for `Array<Array<Int>>` after `>>` is introduced; precedence test `a & b == 0`.
- **CORE-2B-0:** `Float64` printing: 200,000-value runtime sample plus edge vectors round-trip bit for bit, have minimal digit counts, and follow the layout rules; `-0.0` prints `-0.0`; the tie rule and notation thresholds are tested; the layout runs clean under ASan and UBSan.
- **CORE-2B-1:** `Float32` values round-trip with `Float32` printing; out-of-range literal is an error; mixing widths is an error.
- **CORE-2B-2:** identity `x == (x / y) * y + x % y` over a fixed sample set; `MIN % -1` traps and `checkedRemainder` returns overflow; division by zero is distinct.
- **CORE-2B-3:** NaN comparisons are IEEE; `-0.0 == 0.0`; floats are not `Hashable`.

Benchmarks follow `docs/performance.md`: fixed fixtures with expected output, exact stdout, interleaved runs, p50, p95, and a 95% bootstrap interval for median deltas. No performance claim is made without such a measurement.

## 11. Decisions

Status of each decision after the owner's review on 2026-12-23 and the authorization of 2026-12-24 (CORE-2A-1).

| ID | Topic | Decision | Notes |
| --- | --- | --- | --- |
| D1 | Representation | **Approved:** `Integer(IntegerKind)`, gradual refactor | Implemented in PR #56 |
| D2 | `Int` and `UInt` width and identity | **Approved:** 64-bit fixed. `Int64`≡`Int` and `UInt64`≡`UInt` as equivalent aliases. Platform-dependent sizes stay separate | §4.1 |
| D3 | `MIN % -1` and remainder semantics | **Approved:** `%` traps; `checkedRemainder` returns `overflow`. Division by zero and negative operands defined in §5.3. Explicit guards before `sdiv` and `srem` | §5.3 |
| D4 | Float `%` | **Approved:** excluded initially | §5.4 |
| D5 | Conversion error model | **Approved:** preserve existing observable conversions. New recoverable conversions use typed errors. Trap, throws, and Result distinguished | §4.4. `Int(Float64)` migration is a later decision |
| D6 | `Hashable` for floats | **Approved:** deferred | §5.5 |
| D7 | `UInt8(x)` and `UInt8(exactly: x)` | **Approved** | §4.4 |
| D8 | Numeric conversions | **Approved:** explicit conversions; contextual literal inference kept when representable | §4.2 |
| D9 | Float printing | **Approved:** shortest round-trip per width, implemented in CORE-2B-0 with reuse evaluation first | §5.1 |
| D10 | `Float(exactly:)` | **Approved:** deferred | §5.2 |
| D11 | New widths in `@export`, ABI, bindings | **Approved:** deferred to a separate decision | §8 |
| D16 | Float32 literals and conversions | **Approved 2026-12-27:** `Float64` stays the default float type. Untyped fractional literals may take a `Float32` context and are rounded directly to binary32, never through binary64 (no double rounding). No implicit conversion between typed `Float32` and `Float64` values. Explicit conversions have documented semantics (§5.1). `Float32(exactly:)` and `Float64(exactly:)` stay deferred under D10. `Hashable` for floats stays deferred under D6. No fast-math and no relaxation of IEEE 754 guarantees without separate authorization | §5.1 |
| D18 | Float64 literal overflow diagnostic | **Approved 2026-12-28:** a `Float64` literal whose rounding overflows to infinity is a semantic error at the literal's span, the same rule as `Float32` (`semantic.float_literal_out_of_range`). It is a literal diagnostic, distinct from the result of an arithmetic operation. Literals are parsed directly to their width; check, build, run and semantic queries agree. Implementation is CORE-2B-3 | §5.1 |
| D19 | IEEE 754 runtime semantics and constant folding | **Approved 2026-12-28:** `Float32` and `Float64` keep IEEE 754 semantics in every build profile: division by zero yields `±inf` or NaN without trap; overflow yields signed infinity; gradual underflow with subnormals and signed zeros; IEEE comparisons (NaN unordered). Rounding is to nearest, ties to even. No fast-math and no contraction that changes the approved rounding. The frontend implements no float constant evaluator. LLVM constant folding is allowed when observable results are preserved. NaN payload and NaN sign are not guaranteed. The integer conversion policy is unchanged | §5.5 |
| D17 | Explicit `Float64` to `Float32` conversion | **Approved 2026-12-28:** `Float32(value)` from a `Float64` value rounds to nearest, ties to even (IEEE 754 binary64 to binary32). Overflow yields infinity with the sign of the value. Underflow follows IEEE 754, including subnormal results and signed zeros. NaN stays NaN and infinities stay infinities; the NaN payload is not guaranteed to be preserved. Lowering uses LLVM `fptrunc` without fast-math flags. The conversion does not return `Result`, does not trap, and is never implicit. A contextual `Float32` literal whose rounding overflows to infinity remains a compile-time diagnostic; that rule is for literals only and is distinct from this explicit conversion of a value. `Float32(exactly:)` and other labelled forms stay deferred | §5.1 |
| D12 | Bitwise operators | **Approved:** `& \| ^ ~ << >>`; no `and`/`or` for bitwise; CORE-2A-2. Prefix borrow form: **not introduced**, reserved for a future decision. Precedence (§6.3) and shift policy (§6.4) **approved** on 2026-12-24 | §6 |
| D13 | Subscript index type | **Approved:** `Int` only, initially | §4.6 |
| D14 | Unary minus on unsigned | **Approved:** compile error | §4.3 |
| D15 | Numeric protocols | **Approved:** deferred until after CORE-4 | §4.7 |

### 11.1 Items raised by this review

Resolved on 2026-12-24:

1. **Borrow prefix `&`.** Not introduced. `borrow` and `borrow mutable` remain the only borrow forms. `&` stays the protocol-constraint separator (`T: A & B`) and may later be used as binary AND. A future prefix form needs its own decision and must not compromise the current grammar.
2. **Bitwise precedence (§6.3).** Approved, highest to lowest: unary `~`; `* / %`; `+ -`; `<< >>`; `&`; `^`; `|`; `== != < > <= >=`; `&&`; `||`. Bitwise operators bind tighter than comparisons, which departs from C. Existing operator behavior is unchanged.
3. **Shift and bit-loss policy (§6.4).** Approved: `<<` discards bits that leave the width without a trap. `>>` is logical for unsigned and arithmetic for signed. Negative counts and counts at or above the width produce a diagnostic when statically provable and trap at run time. No poison, no LLVM undefined behavior, no `nsw`/`nuw` without a proof, and no silent masking.
5. **Diagnostic spelling for `Int64`/`UInt64`.** Canonical names are used: `Int` and `UInt`. Preserving the written alias spelling is deferred because it would add type-system state that the current code does not need.

Open:

4. **Float shortest-printing reuse (§5.1).** Closed for CORE-2B-0: the evaluation is in `docs/reuse-decisions.md`, Ryu (C, Apache-2.0 OR BSL-1.0) is vendored as a private runtime dependency, and no C++ runtime is added.

## 12. Risks

| Risk | Likelihood | Mitigation |
| --- | --- | --- |
| Signed predicate used for unsigned comparison | Medium | Tests with values above `2^63`; review of predicate selection |
| `srem` or `sdiv` reached with `MIN` and `-1` | Low | Explicit guards before instructions; tests for `%` and `/` |
| Refactor changes diagnostics or LLVM | Medium | Byte-identical LLVM comparison (done for CORE-2A-0) |
| `Float64` printing change breaks expected outputs | Medium | Separate CORE-2B-0 with its own fixture update |
| Precedence change surprises users coming from C | Medium | Documented as deliberate; confirm (§11.1 item 2) |
| `>>` token breaks nested generics | Medium | Parser-side split in type position; parser tests before merge |
| Cross-component type contract changes diverge | Medium | Base each PR on integrated `main`; update mirrored semantic/IR types together and validate the integrated boundary (§9) |
| Claims from unverified sources used by mistake | Low | Verification status shown per claim (§2); not used for decisions |

## 13. Dependency on CORE-0 and CORE-1

- CORE-1 is merged (PR #54). The registry is where new integer type names will be registered.
- CORE-0 decision 5 (prelude) is needed for `Bytes` without import; a CORE-5 concern.
- CORE-0 decision 6 (`Bytes`) depends on CORE-2A-1 (`UInt8`) and §9.
- CORE-0 decision 15 (`Hashable`) excludes floats by D6.

---

## 14. Integer family verification (CORE-2A-1b)

### 14.1 Runtime harness (families)

`scripts/integer_families_check.py` generates Ashe programs, runs them in Debug and Release, and compares stdout and exit status with an exact reference computed with Python integers. The generated programs contain no absolute paths.

| Mode | Scope | Pairs | Measured cost (macOS arm64, debug `ashe`) |
| --- | --- | --- | --- |
| `exhaustive` | `Int8`, `UInt8`: every operand pair, ten families | 1,310,720 | 14.4 s |
| `boundary` | `Int16`, `UInt16`, `Int32`, `UInt32`, `Int`/`Int64`, `UInt`/`UInt64`: MIN, MIN+1, −1, 0, 1, MAX−1, MAX, midpoints, and 8 seeded values (seed 20261224) | 22,010 | 51.8 s |

Reproduce from the repository root after `cargo build -p ashe-cli`:

```sh
python3 scripts/integer_families_check.py --mode exhaustive
python3 scripts/integer_families_check.py --mode boundary
python3 scripts/integer_families_check.py --mode boundary --kinds UInt64 --families checkedDivide
```

Use `--keep DIR` to keep the generated programs. `--ashe PATH` selects another executable.

**CI decision:** the harness is an on-demand suite, not part of ordinary CI. Its full run takes about 66 s on a development machine, most of it in `boundary`. The ordinary suite keeps permanent runtime tests for the same families (`integer_kinds.rs`, about 1 s). The harness has been checked against a mutated executable that changes one result, and it reports the mismatch.

### 14.2 Sanitizers

| Component | Covered by | Status |
| --- | --- | --- |
| Generated LLVM for families and narrow results | `executes_narrow_integer_families_and_results_under_sanitizers`: ASan through injected `sanitize_address` attributes; Debug and Release | instrumented |
| UBSan on generated LLVM | none | **not instrumented**. Clang with `-x ir` and `-fsanitize=undefined` adds no checks to hand-written IR (verified with a `nsw` overflow probe that did not trap). The UBSan runtime is linked only. |
| Ashe-generated `ashe` compiler itself | existing workspace tests | not run under sanitizers in this stage |

### 14.3 FFI boundary

Narrow types (`Int8`–`Int32`, `UInt8`–`UInt32`, `UInt`, `UInt64`) are rejected in `foreign` parameters and results and in `@export` parameters and results. `Int64` is accepted because it is an alias of `Int`. The negative cases are in `integer_kinds.rs`. No public ABI is added. Before exposing any narrow type through FFI, the following must be audited: signed and unsigned extension rules, layout and alignment, and calling conventions.

## Appendix A: probes

Built from `origin/main` at `4e29dbb`, and from the PR #56 candidate for the comparison runs.

| Probe | Program | Result |

Results below are historical, recorded at `origin/main` `4e29dbb`. CORE-2B-0 changes the `Float64` rows (`float_special`, `int_to_float_precision`); the current expected text is in `crates/ashe-cli/tests/language_core/float_text.rs`.

| --- | --- | --- |
| `mixed_add` | `1 + 2.0` | `operator + cannot be applied to Int and Float64` |
| `float_special` | `print(-0.0)`, `0.0 / 0.0`, `1.0 / 0.0` | `-0`, `nan`, `inf` |
| `literal_overflow` | `9223372036854775808` | `integer overflow in constant expression` (semantic) |
| `neg_min` | `-m` where `m` is `Int.min` (constant) | `integer overflow in constant expression` (semantic) |
| `float_to_int_frac` | `try Int(2.5)` inside `do/catch` | prints `conversion error` |
| `div_zero` | `7 / z` with constant `z = 0` | `division by zero in constant expression` (semantic) |
| `int_to_float_precision` | `Float(9007199254740993)` | `9.00719925474099e+15` |
| `bitwise_and` | `5 & 3` | `expected an expression, found Ampersand` |
| `checked_edges` (runtime) | `checkedDivide(MIN, -1)`, `checkedMultiply(MIN, -1)`, `checkedAdd(MAX, 1)`, `checkedDivide(2, 0)`, `checkedSubtract(MAX, MIN)` | `failure(overflow)` ×3, `failure(divisionByZero)`, `failure(overflow)` |
| `trap_add`, `trap_div_zero`, `trap_min_div`, `trap_mul`, `trap_neg_min` (runtime) | non-foldable values from an array | exit status 1 and no message, in both Debug and Release |

Note: `trap_*` probes exit with status 1 and print nothing. That is the existing behavior. Whether a trap should carry a diagnostic message is an observation for the diagnostics work, not part of CORE-2.

## Appendix B: sources

Verified (primary, official, or reliable summary read in this pass):

- Kotlin numbers page (`Int` wraps around; no compiler error on overflow): https://kotlinlang.org/docs/numbers.html
- Kotlin unsigned types (sizes and ranges; overflow sentence not stated): https://kotlinlang.org/docs/unsigned-integer-types.html
- Zig language reference, integer overflow, division, and shifts (safety checks in Debug and ReleaseSafe; `@rem` sign; `@shlExact` illegal behavior at width): https://ziglang.org/documentation/master/
- Rust `i64` methods `checked_rem`, `wrapping_rem`, `checked_shl` (examples and descriptions read through a summary): https://doc.rust-lang.org/std/primitive.i64.html
- Rust `Hash` contract: https://doc.rust-lang.org/std/hash/trait.Hash.html
- Rust saturating float-to-integer casts: https://doc.rust-lang.org/unstable-book/compiler-flags/saturating-float-casts.html
- Swift integer conversions (`init(exactly:)`, `init(clamping:)`, `init(truncatingIfNeeded:)`): https://developer.apple.com/documentation/swift/binaryinteger/init(clamping:)-6bply.md and https://developer.apple.com/documentation/swift/binaryinteger/init(truncatingifneeded:)-54a40.md
- Go specification, integer operators: https://go.googlesource.com/go/+/HEAD/doc/go_spec.html
- cppreference `std::to_chars` (shortest representation, C++17, locale-independent; read through a summary): https://en.cppreference.com/w/cpp/utility/to_chars
- GNU Autoconf manual on signed division (`INT_MIN / -1`): https://www.gnu.org/software/autoconf/manual/autoconf-2.71/html_node/Signed-Integer-Division.html
- SEI CERT wiki on the division and remainder rules: https://wiki.sei.cmu.edu/confluence/x/_NUxBQ

Partially verified or unverified (not used as a basis for decisions):

- Nim manual (integer overflow, `shl`/`shr`): only a summary was obtained; the manual was not read in full, and the claim "unsigned operations wrap" is from the summary, not quoted. https://nim-lang.org/docs/manual.html
- Swift `remainderReportingOverflow` partial value and `Double` hash normalization of `-0.0`: pages not read in full.
- Rust `%` operator panic for `MIN % -1`: not stated on the page read; the Rust reference was not fetched.
- Rust's own float shortest formatting and Ryu-family licensing: not checked.
- C++ standard text for shifts and remainder: not read.

Repository documents referenced: `docs/CORE_LANGUAGE_II.md`, `docs/ARGUMENT_LABELS.md`, `docs/SYNTAX.md`, `docs/C_RUNTIME_BOUNDARY.md`, `docs/ENGINEERING_GUIDELINES.md`, `docs/performance.md`, `docs/reuse-decisions.md`, and the IO readiness document on `origin/docs/io25c-closeout-io3-readiness`.

### 14.4 Ordinary integer conversions (`T(value)`)

- Every integer kind converts to every other kind. `Int64` and `UInt64` are the same types as `Int` and `UInt`.
- The value is extended (`sext` for signed sources, `zext` for unsigned), truncated, or kept, and then checked. Only the checks that the source range can violate are emitted (§14.4 table below). Widening conversions emit no check. The argument is evaluated once.
- A provably out-of-range constant is a compile-time error, `integer overflow in constant expression`. Runtime values out of range trap in Debug and Release, with no output.
- `T(exactly: value)` is implemented (§14.6). Other labeled integer conversions are still rejected with `semantic.unsupported_integer_conversion`.
- `Int(Float64)` keeps its behavior, including `try`. `Int64(Float64)` now behaves exactly like `Int(Float64)`: the alias check that decides failability was comparing the spelling `Int` and missed the alias.

| Source → target | Emitted check | Reason |
| --- | --- | --- |
| `UInt8` → `Int16`, `Int8` → `Int32`, any widening | none | every source value fits |
| `Int8` → `UInt16` | `slt v, 0` | negative values |
| `UInt64` → `Int64` | `ugt v, MAX_Int64` | values above `Int64.max` |
| `Int64` → `UInt64` | `slt v, 0` | negative values |
| `Int32` → `UInt32` | `slt v, 0` | negative values; no upper check because `UInt32.max` exceeds `Int32.max` |
| identical kinds (including aliases) | none, no instructions | identity |

**Verification:**
- `scripts/integer_conversions_check.py --mode exhaustive`: all values of `Int8` and `UInt8` to each of the ten spelled targets. 132 runs, 0 mismatches, 38 s. Runtime results in Debug and Release; trap samples (adjacent to both bounds and seeded); constant classification of every literal in the `Int` range.
- `--mode boundary`: `Int16`, `UInt16`, `Int32`, `UInt32`, `Int`/`Int64`, `UInt`/`UInt64`, with boundary and seeded values. 876 runs, 0 mismatches, 273 s. Not run in ordinary CI.
- Control: a silenced executable produces 13 mismatches for `Int8`→`UInt8`, so the harness does detect failures.
- Permanent tests (fast, in the suite): all pairs type-check; boundary matrix in Debug and Release; trap cases in both profiles; constant rejection and acceptance; IR: widening emits no `icmp`, narrowing emits only the required comparison; a conversion sanitizer test under ASan.
- LLVM for the 83-program corpus is byte-identical to `origin/main` (d9b443f).

**Limits found while verifying:**
- An untyped literal is `Int`. A literal argument takes its target's kind when that kind holds it (§14.7). Typed constants (`const big: UInt64 = ...`) work.
- Trap output: a trapping program prints nothing even when earlier lines ran, because the process is killed before the buffered stdout is flushed. This is existing behavior and is what the tests assert.
- Exhaustive trap detection is sampled per pair, not complete: one process per unrepresentable value would take hours. The runtime check of all representable values and the constant check of every literal cover the complement.

### 14.5 Decision and audit: `ConversionError` and `T(exactly: value)`

**Status:** decision approved (option A, 2026-12-25). Merged in PR #66 (`cd4f5e6`). `exactly:` is merged in §14.6.

**Implemented in the refactor**

- `ConversionError` is a synthetic enum, registered beside `ArithmeticError` (`analyzer/mod.rs`) with cases `outOfRange`, `fractional`, `nonFinite`. The builtin `Type::ConversionError` variant is removed from semantics, IR, and LLVM; the type is `Type::Enum("ConversionError")` and uses the existing enum path.
- Text conversion is centralized in one constant, `CONVERSION_ERROR_TEXT` (`function_errors.rs`). The `Int(Float64)` failure and every case of the enum print the same legacy text, `conversion error`, through the existing error descriptor. The case tag is not read on the text path.
- The error ABI is unchanged: `route_error`, the async promise error slot, and taskgroup primary errors still carry the same descriptor. `catch` still binds `Error` text. Typed cases are observable through `switch` and, once `exactly:` lands, through `Result`.
- Verified: `throws`/`catch` and uncaught legacy text match the baseline binary (`conversion error`, `other`); the switch over the three cases is exhaustive; a missing case is rejected.
- Consequence to review: like `ArithmeticError.overflow()`, `ConversionError.outOfRange()` and the other cases are constructible from user code. This follows from reusing the synthetic-enum infrastructure and is part of the reviewed surface.

**Typed errors in `catch` (CORE-6, with an integrated IO contract)**

Binding a caught error as its typed case (rather than legacy text) would require carrying a case tag through `route_error`, promise error slots, and taskgroup primary errors. That changes the error ABI and async propagation, so it is out of this refactor. It belongs to CORE-6 and must preserve the integrated taskgroup join, cancellation, and error-selection contract. Until then, `catch` binds legacy text. The owner-approved direction to preserve typed error values does not approve a new representation, conversion, or syntax.

**Approved decisions**

1. `ConversionError` becomes a native synthetic enum, reusing the `ArithmeticError` infrastructure (`SyntheticEnum`, `enum_cases`, `build_enum_aggregate`). Proposed cases: `outOfRange`, `fractional`, `nonFinite`. Only the producers in current scope are implemented: `outOfRange` for integer conversions and `Int(Float64)` range failures, and `fractional` and `nonFinite` for the existing `Int(Float64)` failure paths. No other producer is added.
2. Observable compatibility of `throws`/`catch` and of `Int(Float64)` is preserved, including the legacy text `conversion error` printed for an uncaught error.
3. `T(exactly: value)` returns `Result<T, ConversionError>`. A literal representable in a supported integer type but not in the target yields `failure`; it neither traps nor produces a range diagnostic.
4. Contextual literals (`T(literal)` takes its target's context; `Int` remains the default without context; implicit conversions between typed values stay forbidden) follow the refactor, not precede it.

**Audit of the current representation (verified in `origin/main` 88f30f3)**

- *Semantics:* `Type::ConversionError` is an opaque builtin variant (`ashe-semantics/src/lib.rs`), registered in `analyzer/builtins.rs` and recognized by name in `analyzer/types.rs`. `try Int(x)` and `Int64(x)` on `Float64` record `ConversionError` through `error_type_of_expression`, and `catch` records it in `caught_errors` (`analyzer/statements.rs`).
- *IR:* `ashe-ir/src/lower.rs` maps it to `Type::ConversionError`; declarations resolve the name in `lower/declarations.rs`. No value producer exists.
- *LLVM layout:* `llvm_type` maps `ConversionError` to `ptr` together with `OverflowError`, `DivisionError`, `BoundsError`, and `Error`. Mangling uses `ce`. The string output path (`function_string_output.rs`) prints it as text.
- *Runtime value:* the `Int(Float64)` failure is `wrap_error_text("conversion error")` (`ashe_wrap_c_string`) followed by `route_error` (`function_errors.rs`). That error is a descriptor pointer, not an enum value. The refactor must keep this text and descriptor route for the legacy path, or change `throws` and `catch` in the same PR.
- *Propagation:* `route_error` stores the error into the catch slot or returns it through `emit_error_drops` and `emit_taskgroup_exit_cleanup`. Task error routing (`task_error_types`, `task_error_contexts`) is generic over error types and has no `ConversionError`-specific branch. Async and taskgroup propagation must be re-verified by tests in the refactor PR, not inferred.
- *Ownership:* the current descriptor is not managed storage in the lowering, and an enum value holding only tags and no payload is also not managed. The refactor must keep the drop and cleanup rewrite decisions consistent (see `docs/ENGINEERING_GUIDELINES.md` on owned-storage predicates) and must not add retains.
- *Historical branch check:* the research-time comparison of `origin/feat/io3b1-reqwest`, `feat/io2-5-runtime-hardening`, and `perf/io2-5d-provider-hardening` found no `ConversionError` representation change. Those branches are not dependencies or current authority. Any future proposal must be based on and validated against current integrated `main` and list the IO-facing contract tests it touches.

**Consequence for the representation change**

The change is an in-scope representation change of a builtin type, not a new public ABI. `ConversionError` is not exposed to `foreign` or `@export` (narrow and error types are already rejected there), so no ABI is expanded. The FFI gate (§14.3) remains a prerequisite before any new type is exposed through a public ABI.

### 14.6 `T(exactly: value)` (CORE-2A-1b-3)

**Status:** merged in PR #75 (`ae5625f`). Contract: §4.4 (checked conversion), §5.6 (float table), and §14.5 decision 3.

**Contract**

- `T(exactly: value)` takes one integer or `Float64` value and returns `Result<T, ConversionError>`. It never traps, never throws, and never produces a range diagnostic.
- Failure cases: `outOfRange` for integers outside `T`, and for finite floats outside `T`; `fractional` for finite floats that are not whole; `nonFinite` for NaN and both infinities.
- `-0.0` converts to `0`.
- Other labels on integer conversions stay rejected.
- Trapping `T(x)` and `try T(f)` are unchanged, including the legacy text `conversion error`.

**Reuse**

- Analysis reuses `result_enum_type` and the synthetic `ConversionError` enum. It records the accepted spans in `Analysis.exact_integer_conversions`, so a user function with the same name stays an ordinary labeled call.
- IR lowers an accepted call to the builtin `exactly:<T>`. The name contains `:`, which no identifier can contain, so a user function of any name cannot collide with it.
- Integer sources reuse the representability checks of the trapping conversion. `integer_conversion` and `exact_conversion` both call `integer_conversion_parts` and `combine_failures`, so the bounds exist in one place.
- The failure constructor is generalized to any error enum (`emit_result_failure`). `ArithmeticError` keeps its existing path.

**Precondition order (LLVM)**

- Integer sources: the converted value is computed unconditionally. Each failure check runs before the outcome, and the failure branch never carries the value.
- Float sources: NaN and infinities are tested first. The range is tested second, with `fcmp oge`/`olt` against `[minimum, maximum)`. Only then does `fptosi` (signed) or `fptoui` (unsigned) run, so truncation never sees an out-of-range or non-finite input. Fraction is tested last, by truncating and widening back.

**Tests**

- Semantics: accepted integer, `Float64`, and unsigned sources; a `Bool` source is rejected; another label is rejected; a user function named like a conversion keeps its labeled call.
- CLI, Debug and Release: a boundary matrix of 411 results (`tests/fixtures/exactly_matrix.ashe`) over Int, UInt64, and Float64 sources and eight target kinds, with expected output computed by an independent Python oracle; exhaustive `Int8`/`UInt8` source and target conversions (`256` values each direction); the three `ConversionError` cases through `switch`; check-time acceptance.

**Limitations**

- Literal context is implemented in §14.7.
- `Float64` sources are supported only through `exactly:`. Typed `try T(f)` for other kinds is not part of this change.
- `exactly:` is not constant-folded. A constant call is evaluated at runtime.
- `print` of a `ConversionError` keeps the legacy text `conversion error` for every case. Cases are observable through `switch`.
- The trapping conversion's LLVM IR was compared byte for byte with `origin/main` on a three-program corpus (`000`, `001`, `002`): identical.

**Failure precedence (Float64 sources)**

When several conditions hold, the first failing check in this order is the reported case:

1. `nonFinite`: NaN, `+inf`, or `-inf`. Tested first because range and truncation are undefined for them.
2. `outOfRange`: finite and outside `[minimum, maximum)`. Tested before fraction, so a fractional value outside the range reports `outOfRange` (for example `-129.5` for `Int8`).
3. `fractional`: finite, inside the range, and not whole.

Integer sources have one failure case, `outOfRange`.

Fractional values next to the representable limits follow the same order: `127.5` for `Int8` is `fractional` (inside the range), `128.5` and `-128.5` are `outOfRange` (outside the range, so the fraction is not examined), `-0.5` for `UInt8` is `outOfRange`, and `255.5` for `UInt8` is `fractional`. These are covered by a case test and by the matrix.

**Boundary coverage**

The matrix includes the exact doubles adjacent to `2^63` and `2^64` (`2^63 - 1024`, `2^63`, `2^63 + 2048`, `2^64 - 2048`, `2^64`, `2^64 + 4096`) and their negative neighbours. The oracle takes the exact rational of each literal's `Float64` value, since a literal is a `Float64` and not its decimal text.

**Sanitizers**

- ASan and UBSan are applied to the runtime in Debug (`-O0`) and Release (`-O2`), and the helper checks for leaked allocations, on the full boundary matrix.
- UBSan does not instrument generated Ashe IR. The evidence that truncation never runs on an invalid input is a control-flow check on the emitted IR: the block containing `fptosi`/`fptoui` has exactly one predecessor and is dominated by the NaN/infinity test and by both range comparisons, for `Int8`, `Int`, `UInt8`, and `UInt64`. A negative control shows that the checker rejects a truncation reached without its guards.

**Impact of `Analysis.exact_integer_conversions`**

- `Analysis` is constructed only in `analyzer/mod.rs`. No crate destructures it, and the only reader is the IR lowerer.
- The field follows the existing span-keyed pattern of `generic_call_targets`, which the IR already uses for call decisions. No existing semantic metadata records "this span is a builtin conversion", so a dedicated set is needed. The set is a subset of `expression_types` keys.
- The field is additive and public. A future consumer that builds `Analysis` with a struct literal must add it.

### 14.7 Contextual literals in conversions

- A single integer literal, optionally under unary `+` or `-`, takes the target kind of `T(literal)` when that kind holds its value. `UInt64(18446744073709551615)` and `Int8(-128)` are accepted; `Int8(200)` and `UInt8(-1)` are constant overflows, as before.
- `T(exactly: literal)` tries the target, then `Int`, then `UInt64`. A literal outside the target therefore yields `failure` at run time.
- A literal that no source type holds is rejected at compile time with `integer overflow in constant expression`, at the literal's span. This covers a negative value below `Int.min` (`UInt8(exactly: -9223372036854775809)`), a positive value above `UInt64.max` (`UInt8(exactly: 18446744073709551616)`), and compound forms that overflow in `Int` (`UInt8(exactly: 18446744073709551616 - 1)`). This is the same diagnostic as before this change: `exactly:` never produces `failure` for a value with no source type. The compound case may report the same error twice at one span, because the constant evaluator checks both the literal and its parent node. That duplication predates this change.
- Literal arithmetic is not retyped: `UInt8(200 + 100 - 100)` and `UInt8(exactly: 200 + 100 - 100)` keep their `Int` evaluation. `exactly: 200 + 100` is `failure`, and `UInt8(200 + 100)` is a constant overflow, as before.
- Nested signs are not retyped: `Int8(-(+128))` keeps its `Int` evaluation and is accepted. `UInt8(-0)` and `UInt8(exactly: -0)` keep their `Int` typing, because a sign under an unsigned target is not a negation of an unsigned value.
- The range test reuses the constant evaluator (`const_integer_value`) and the representability check (`IntegerKind::contains`). No second evaluator was added.
- Tests: semantic cases in `tests/integer_kinds.rs`, and a runtime test in Debug and Release in `tests/language_core/integer_kinds.rs`.
- Not included: contextual typing of literals through `exactly:` in expressions other than a direct conversion argument, and constant folding of conversions.

---

## 15. CORE-2A-2 evidence

Scope: `& | ^ ~ << >>` for every integer kind, per the approved §6.3 precedence and §6.4 shift policy. Shift counts are `Int`. A count that is negative or not less than the bit width traps in Debug and Release. `<<` drops bits shifted out. `>>` is arithmetic for signed values and logical for unsigned values. Operators are not constant folded.

- **Precedence:** named binding-power constants (`refactor(parser)`, then the feature commit). The bitwise levels sit between comparisons and additive operators; prefix `~` binds tighter than `*`. Prefix `!` keeps its existing binding. Prefix `-` and `+` kept their earlier binding in that slice; they changed later under [the A1 specification](research/A1_UNARY_PRECEDENCE_SPEC.md).
- **Generic closers:** `>>` is one token. A nested generic list that closes on it consumes its first `>`, and the second stays current (`Array<Array<Int>>`).
- **Codegen:** shifts are emitted as `shl`, `lshr`, or `ashr` after `icmp uge i64 count, width`, which covers negative counts in one comparison. No shift or bitwise instruction carries `nsw` or `nuw`. Bitwise operators emit `and`, `or`, `xor` without a check.
- **Optimizer:** at `-O2`, the guards for constant counts in the test program are removed; `ashe_main` has no `llvm.trap` left.
- **Tests:** an exhaustive matrix of all 256 `UInt8` and all 256 `Int8` values, shift counts 0 to 7, and eight mask operands, compared with a Rust reference in Debug and Release. Constant-context and runtime shifts agree at width boundaries, including `Int.min >> 63` and `UInt64.max >> 63`. Invalid counts trap with no output. ASan and UBSan run the shift program with the leak check.
- **Validation on macOS arm64:** `cargo test --workspace --locked --no-fail-fast`: 877 passed, 0 failed. `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean. `cargo fmt --all -- --check`: clean. No Rust file exceeds 1,000 lines.
- **Fuzzing:** `lexer` 1,676,174 runs and `parser` 1,448,295 runs in 31 seconds each, with the documented flags. No crashes or timeouts.

Guard placement and flags, checked on the emitted IR:
- The count is compared as `i64` against the operand width before it is truncated to that width. The truncation and the shift sit in a `shift.count.ok` block whose only predecessor is the guard's branch.
- No shift or bitwise instruction carries `nsw`, `nuw`, or `exact`, and the emitted shift code contains no `poison`.
- Negative counts, counts equal to the width, counts above the width, and `Int.max` and `Int.min` counts trap, for narrow operands (`Int8`, `UInt8`) and for `Int` and `UInt`.

Not in this stage, by decision:
- `checkedShl` and checked right shift, and any borrowing form.
- Constant folding of bitwise and shift operators. They are deliberately left to the runtime, because folding them in `i128` would disagree with the operand width and sign. Width- and sign-aware folding is **pending optimization** and must reproduce the runtime result exactly before it is added.

Sanitizer scope:
- AddressSanitizer and UndefinedBehaviorSanitizer instrument the generated LLVM IR, and they report the failures they can observe at run time. They show that the tested programs do not touch invalid memory and do not reach UB in the instrumented paths. They do not prove that the emitted IR is free of poison or of UB in every path. The poison and flag properties above are established by IR inspection and the guard-order test, not by the sanitizers.

Known limits:
- A trap carries no message, as in the existing division traps.
- A literal shift count that is out of range is not a compile-time diagnostic; it traps at runtime.
- The `checkedShl`-style variants and any prefix borrow `&` are not part of this stage.
- Fedora 44 was validated by CI on the pull request (PR #97), not on this machine. Fedora now runs only after merge to `main` and on manual dispatch.

## 16. CORE-2 closure audit (2026-12-28)

Checked against `main` at `8037c0f`, the merge history, the implementation, and the tests. Each approved item is listed once.

### 16.1 Integrated

| Item | Evidence |
| --- | --- |
| CORE-2A-0 `IntegerKind` | PR #56 |
| CORE-2A-1a integer types, literals, comparisons, checked arithmetic, printing | PR #58 |
| CORE-2A-1b families (checked, wrapping, saturating) | PR #60 |
| CORE-2A-1b ordinary integer conversions `T(value)` with the trap rules of §14.4 | PR #61 |
| CORE-2A-1b `ConversionError` synthetic enum (§14.5) | PR #66 |
| CORE-2A-1b `T(exactly:)` from integers and `Float64`, with literal boundaries (§14.6) | PR #75 |
| CORE-2A-1b contextual literal arguments for conversions | PR #77 |
| CORE-2A-2 bitwise operators and shifts (§6) | PR #97 |
| CORE-2B-0 shortest `Float64` printing | PR #119 |
| CORE-2B-1 `Float32`, literals, `Float64` to `Float32` narrowing (D16, D17) | PR #134 |
| CORE-2B-2 `%`, `checkedRemainder` | PR #125 |
| CORE-2B-3 IEEE 754 matrix, D18 literal diagnostic (D18, D19) | PR #144 |
| Checked `Int(x)` from `Float64` (existing, kept) and from `Float32` (widening, PR #134) | `arithmetic_and_conversions.rs`, `float32.rs` |

### 16.2 Open: approved and not implemented (empty after CORE-2C)

- None after CORE-2C. The gap previously listed here, typed `try T(f)` for `Float64` (§4.4), is implemented in CORE-2C: every integer target, both widths, validated in Debug and Release against the independent oracle `crates/ashe-cli/tests/fixtures/float_integer_oracle.py`, with sanitizers and dominance checks on the emitted graph. It is integrated once its PR is merged to `main`.

### 16.2a Implemented in CORE-2C (merged in PR #148, `6e2816c`)

| Item | Evidence |
| --- | --- |
| Typed `try T(f)` for `Float32` and `Float64`, every integer kind (§4.4, D5 kept for `Int(f)`) | `float_integer_conversions.rs`, `sanitizers_exact_conversions.rs` (dominance) |
| `T(exactly: f)` from `Float32` (§5.6b, owner decision 2026-12-28) | same matrix, `Float32` rows |
| Shared bounds and checks: `float_integer_bounds`, `float_to_integer_in_range`, `float_to_integer_truncate` | `function_numeric.rs` |
| Unsigned targets use `fptoui` and a zero lower bound; signed targets keep the symmetric range | matrix rows with `-0.0`, `-0.5`, `-1.0` |

### 16.3 Undecided (not approved, not implemented)

- `Float(exactly:)`, `Float32(exactly:)` and `Float64(exactly:)` (D10, D16, D17): deferred. Currently rejected with a diagnostic. Note: `Float32(exactly: x)` reports two diagnostics for one call (a label error and an unsupported-form error); this is cosmetic and recorded as debt.
- `Int(Float64)` migration to the typed error (D5, CORE-6).

### 16.4 Explicitly deferred

- Float remainder (D4, only `truncatingRemainder` if a use appears).
- `Hashable` for floats (D6, CORE-5 with a normalization rule).
- New math APIs, rounding modes, and fast-math: not planned.
- Numeric protocols (D15, after CORE-4).
- Widths in `@export`, ABI and bindings (D11).

### 16.5 Technical debt (consolidated, not implemented)

- Constant folding that is aware of width and sign, for integer operators (§5.3, §6). Until then folding must not change runtime results.
- General cache of runtime objects.
- Dead stripping and section removal.
- Evaluation of LTO.
- Multiplatform benchmarks (CORE-2B-0 and CORE-2B-2 measurements are single-host).
- Size and link measurements (binary size for generic instantiations is recorded in the CORE-3 audit, not as a gate).
- Split of `crates/ashe-cli/tests/float_ieee.rs` (973 lines) if it exceeds the 1,000-line limit.
- Codegen keeps a defensive `InvalidLiteral` guard for float literals. It is unreachable for literals after D18.
- `Float64` text layout debt (`docs/FLOAT64_TEXT_FORMAT.md` §8).

### 16.6 Closure status

**CORE-2 is closed.** The CORE-2C PR (§16.2a) merged to `main` as PR #148 (`6e2816c`). Post-merge on `6e2816c`: `CI` and `Frontend fuzzing` completed with success. No approved CORE-2 item remains open. The remaining items are debt (§16.5), deferred (§16.4), or undecided (§16.3); none is a CORE-2 requirement.

Independent investigations, not part of CORE-2: #129 (TSan report, high priority) and #141 (`ashe_make` symbol collision).

