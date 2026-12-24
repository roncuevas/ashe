# Core Language II, CORE-2: numerics design

Status: **technical proposal, documentation only**. No code is changed. CORE-2A and CORE-2B may not start until the owner approves the decisions in [§11](#11-pending-decisions-for-the-owner) and the staged plan in [§10](#10-incremental-plan-and-acceptance-criteria).

Parent document: [`CORE_LANGUAGE_II.md`](CORE_LANGUAGE_II.md) (CORE-0, merged in #53). This document refines CORE-2 into CORE-2A (integers) and CORE-2B (floats and operators), as the owner requested.

Baseline: `origin/main` at `bba33e2`, which includes CORE-0 and the CORE-1 branch is not yet merged.

Identity constraints (unchanged): every existing operator and equivalence is kept. Ordinary arithmetic traps on overflow in Debug and Release. Checked operations return `Result`. No implicit conversion that can lose information or change meaning.

---

## 1. Current state, verified

Each row was checked against source or probes at `3066814` (see [Appendix A](#appendix-a-probes)).

| Area | Current behavior | Evidence |
| --- | --- | --- |
| Integer types | Only `Int`. Lowered as `i64` on supported hosts. | `Type::Int`; `function_numeric.rs` emits `i64`, `sdiv i64`, `fptosi double … to i64` |
| Hard-coded width | 342 occurrences of `i64` and 15 of `double` in `ashe-codegen-llvm` (non-test) | `grep` on the crate |
| `Type::Int` references | 85 outside tests in the workspace; 10 in `ashe-ir` | `grep` |
| Literals | Parsed as `i64` in codegen; an out-of-range literal in a constant expression is a semantic error | `function_expressions.rs:70`; probe `literal_overflow` |
| Constant folding | Overflow and division by zero in constant expressions are reported at check time | probes `neg_min`, `div_zero` |
| Division | Traps on zero divisor and on `Int.min / -1` | `function_numeric.rs:42-95` |
| Checked and saturating | `checkedAdd/Subtract/Multiply/Divide` return `Result<Int, ArithmeticError>`. Saturating and wrapping are intrinsics named `__ashe_int_*` with `i64` overflow intrinsics | `function_checked_arithmetic.rs:29-31`, `function_numeric.rs:194-196` |
| Mixed operands | `Int + Float64` is rejected | probe `mixed_add` |
| `Int(Float64)` | Requires `try`. Rejects NaN, out-of-range, and fractional values. The error is text `"conversion error"`, not the `ConversionError` enum | `function_numeric.rs:103-168`; probe `float_to_int_frac` |
| `Float(Int)` | Explicit, rounds silently beyond 2^53 | probe `int_to_float_precision` |
| `Float64` printing | Prints 15 significant digits, so it is not round-trip exact. `-0.0` prints `-0`, NaN prints `nan` | probes `float_special`, `int_to_float_precision` |
| Bitwise operators | Absent. `&` is the borrow token and is rejected as an expression | probe `bitwise_and` |
| Float remainder | Absent | `function_operators.rs` has `fadd`, `fdiv` only |
| `UInt`, `Float32` | Absent | `uint8`, `float32` probes |
| Protocol conformance for primitives | `Int` and `Float64` are `Equatable` automatically | SYNTAX §Comparisons |

**Two existing rules shape the design and must not change silently:**

1. The `Int(Float64)` conversion throws a text error. Existing `catch error` bindings receive that text (see CORE-0 §3.5 compatibility). Changing the error to a typed enum would change what existing programs print. Any change needs a compatibility decision.
2. `ConversionError` exists as a builtin enum, but the existing conversion does not use it. The two must be reconciled, and the reconciliation needs the same decision.

---

## 2. Research with primary sources

Sources are linked in [Appendix B](#appendix-b-sources). The **verified** column says whether the claim was confirmed by a primary source in this pass. Where it was not, the claim is marked unverified and is not used as a basis for a decision.

| Topic | Rust | Swift | Go | C / C++ | Kotlin | Nim | Zig |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `MIN % -1` | Plain `%` panics unconditionally (issue report); a checked remainder method is the safe form. Official `checked_rem` page not read. **Partially verified** | `remainderReportingOverflow` reports overflow with a partial value. Exact partial value not read. **Partially verified** | Spec: quotient equals the dividend, remainder is `0`. **Verified** | Undefined behavior (C standard, CERT). **Verified** | Not checked | Not checked | Not checked |
| Float to int | `as` saturates; NaN becomes `0`. **Verified** | Not read in this pass | Implementation-defined for out-of-range (not re-read) | Undefined behavior when out of range. **Verified** (CERT) | Not checked | Not checked | Safety-checked builtins (secondary source, unverified) |
| Conversion variants | Not checked | `init(exactly:)` returns `nil` on loss, `init(clamping:)` clamps, `init(truncatingIfNeeded:)` wraps. **Verified** | Not checked | Not checked | Not checked | Not checked | Not checked |
| Unsigned overflow | Not checked | Not checked | Integer overflow wraps (spec). **Verified** | Unsigned wraps; signed overflow undefined. **Verified** (CERT) | Unsigned types wrap by third-party evidence; official page not confirmed. **Unverified** | Unsigned should wrap, signed overflow checked (secondary). **Unverified** | Arithmetic overflow traps in safe modes (secondary). **Unverified** |
| Float `%` | Not checked | Not checked | Not checked | `fmod` family. **Not read** | Not checked | Not checked | Not checked |

**Problems known from these sources:**

- **`MIN % -1` is undefined in C but defined as `0` in Go.** Ashe cannot follow C's behavior. Choosing `0` (Go) or a trap (consistent with Ashe's division rule) are the real options.
- **Float to integer conversion is a common source of undefined behavior in C and of silent clamping in Rust `as`.** Ashe already rejects NaN, out-of-range values, and fractions. This is safer than both, and it should be kept.
- **Swift's conversion family splits the choice into three functions.** That separation is useful because it avoids a single conversion that silently means "truncate", "clamp", or "fail".

---

## 3. Representation: one parameterized integer or many variants

### 3.1 Options

| Option | Description | Cost |
| --- | --- | --- |
| A | One enum variant per type: `Int8`, `Int16`, …, `UInt`, each with its own lowering code | Large duplication in lowering, literals, comparisons, conversions, intrinsics, FFI, and tests. Every new operation multiplies by 10 |
| B | One enum variant `Integer(IntegerKind)` where `IntegerKind` is `{ signed: bool, bits: u8 }`. `Int` is a named constant `IntegerKind { signed: true, bits: 64 }`, not a second variant | One lowering path with width and signedness as parameters. Requires touching every `Type::Int` match |
| C | Keep `Type::Int` and add `Type::Integer(IntegerKind)` for the new types | Two representations for one concept. Equality, pattern matching, and diagnostics must special-case `Int`. Rejected |

### 3.2 Recommendation: option B, staged

The analysis above shows that the mechanical cost is paid either way: 342 `i64` occurrences and about 95 `Type::Int` references have to be reviewed. Option A would copy that work ten times. Option B concentrates it once.

To keep each change reviewable and behavior-preserving, the work is staged:

- **CORE-2A-0 (refactor, no behavior change):** introduce `IntegerKind` and replace `Type::Int` with `Type::Integer(IntegerKind::INT)` in both enums. Parameterize the lowering by the LLVM type name (`i64`) and intrinsic suffix (`i64`). All existing tests pass unchanged.
- **CORE-2A-1 (features):** add the other widths to `IntegerKind`, literals, conversions, and comparisons.

This is the same pattern CORE-1 used: a behavior-preserving refactor first, features second.

Trade-off accepted: `Type` gets a payload, and every `match` on it changes shape. The change is compile-checked by the Rust compiler, so missed sites are errors, not silent behavior changes.

### 3.3 What does not change

- Semantic `Type` and IR `Type` remain mirrors and are changed together. The IO line adds variants to the same enums (see [§9](#9-coordination-with-the-io-line)).
- No generic arithmetic protocol (`Numeric`) is introduced in CORE-2. Arithmetic on generic `T` is rejected until protocols are stable (CORE-4) and a decision is made.

---

## 4. CORE-2A: integers

### 4.1 Types

| Type | Bits | Signed | LLVM | Notes |
| --- | --- | --- | --- | --- |
| `Int8`, `Int16`, `Int32`, `Int64` | 8, 16, 32, 64 | yes | `i8`…`i64` | Fixed width |
| `UInt8`, `UInt16`, `UInt32`, `UInt64` | 8, 16, 32, 64 | no | `i8`…`i64` with unsigned operations | Fixed width |
| `Int` | 64 | yes | `i64` | Unchanged name and behavior |
| `UInt` | 64 | no | `i64` with unsigned operations | Proposed: fixed 64, same as `UInt64` (decision D2) |

**Why fixed 64 for `Int` and `UInt`:** the current documentation describes `Int` as target-sized, currently 64-bit on supported hosts. Fixed 64 gives a deterministic layout and a deterministic C boundary (`int64_t`, `uint64_t`). Swift and Rust make `Int` pointer-sized. Ashe would take a different trade-off, and the trade-off should be stated in the language documentation. If the owner prefers target-sized `Int`, the change is local to `IntegerKind::INT`.

### 4.2 Literals

- An integer literal takes the **expected integer type** from context: a binding annotation, a parameter, a return type, or the other operand of a binary operator. Without context it is `Int`.
- An out-of-range literal is a **semantic error at the literal's span** (`literal 300 does not fit UInt8`). Today the range check for `i64` is reported only in codegen (`CodegenErrorKind::InvalidLiteral`), which is too late and has no good span. Fixing this is part of CORE-2A-1.
- A negative literal for an unsigned type is an error: `const x: UInt8 = -1` is rejected.
- No implicit literal conversion from `Float` literals to integer types.

### 4.3 Operators

| Operator | Signed | Unsigned | Trap |
| --- | --- | --- | --- |
| `+`, `-`, `*` | `sadd/ssub/smul.with.overflow` | `uadd/usub/umul.with.overflow` | Overflow traps in Debug and Release |
| `/` | `sdiv`, trap on zero and `MIN / -1` | `udiv`, trap on zero | Zero traps |
| `%` (CORE-2B) | `srem`, see §5.3 | `urem`, trap on zero | Zero traps |
| unary `-` | Overflow on `MIN` traps | Not allowed | Compile error for unsigned |
| `==`, `!=` | `icmp eq/ne` | same | none |
| `<`, `<=`, `>`, `>=` | `icmp slt/sle/sgt/sge` | `icmp ult/ule/ugt/uge` | none |

**Critical point:** comparisons on unsigned types must use the unsigned predicates. Using signed predicates on `UInt64` values above `2^63` gives wrong results with no diagnostic. This is the single most likely silent bug in CORE-2A, and it needs a dedicated test with values above the signed maximum.

**Mixed signedness and width:** `Int + UInt8`, `UInt8 + UInt16`, and comparisons across types are compile errors. There is no implicit widening or sign change. Literals are the only exception, through §4.2.

### 4.4 Conversions

The owner asked for explicit and checked conversions. The proposal uses three forms, all explicit:

| Form | Semantics | Failure |
| --- | --- | --- |
| `UInt8(x)` (trapping) | Converts if the value fits; otherwise traps | Trap on loss |
| `UInt8(exactly: x)` | Returns `Result<UInt8, ConversionError>` | `.failure(ConversionError)` on loss |
| `Int64(x)` widening | Always lossless; allowed without `exactly:` | none |

Rules:

- Widening between integers is explicit, even when lossless. Implicit widening is not part of the design, because it hides sign changes and makes diagnostics harder to read.
- The trapping form follows the same policy as ordinary arithmetic: a value that cannot be represented is a fault, not silent truncation.
- `exactly:` is the Ashe analogue of Swift's `init(exactly:)`. It uses the existing `Result` machinery and the labeled-call syntax from ARGUMENT_LABELS.md.
- `truncatingIfNeeded:` and `clamping:` are **not** in CORE-2A. The reasons are the principle of minimal public surface and that no current program needs them. They can be added in a later stage with a demonstrated use.

**Float to integer:** the existing `Int(Float64)` rule is kept: it requires `try`, rejects NaN, out-of-range, and fractional values. The new integer types follow the same rule. The error text remains `"conversion error"` for compatibility with existing `catch` bindings (see decision D5). The typed `ConversionError` is returned only by the new `exactly:` form.

### 4.5 Checked, wrapping and saturating families

Each integer type gets the same methods that `Int` has today:

- `checkedAdd`, `checkedSubtract`, `checkedMultiply`, `checkedDivide`, `checkedRemainder` (2B): `Result<T, ArithmeticError>`.
- `wrappingAdd`, `wrappingSubtract`, `wrappingMultiply`.
- `saturatingAdd`, `saturatingSubtract`, `saturatingMultiply`.

The `ArithmeticError` enum is reused without change. Division by zero and quotient overflow stay distinct, as the owner's confirmed rule requires.

### 4.6 Interaction with arrays

- **Subscripts require `Int`.** `values[index]` with a `UInt8` index is a compile error. The caller converts explicitly (`values[Int(index)]`, or with the new integer conversion). Reason: one index type keeps bounds checks and diagnostics uniform, and avoids a signedness question for indexing.
- `checkedAt(index)` keeps `Int` as the index type.
- `Array<UInt8>` is the provisional storage for `Bytes` (CORE-0 decision 6). Element stride is computed from the element type by the existing runtime. The stride for a one-byte element must be verified, not assumed.

### 4.7 Interaction with generics and protocols

- `Equatable` and `Hashable` conformance are automatic for all integer types, the same rule as `Int` today. `Hashable` enters the registry in CORE-5 (CORE-0 decision 15).
- `Copyable` is automatic for all primitive types.
- Generic code can compare integers through `T: Equatable`. Arithmetic on generic `T` is not available.

### 4.8 Printing

`print` and interpolation format each integer type with its exact decimal value. Unsigned values above `2^63` must print correctly. This is a test requirement, not an assumption.

---

## 5. CORE-2B: floats and operators

### 5.1 `Float32`

- IEEE 754 binary32. LLVM type `float`.
- An untyped fractional literal stays `Float64`. A literal in a `Float32` context takes `Float32`, rounded to nearest at compile time. A literal that overflows `Float32` (for example `1e40`) is a semantic error.
- Mixing `Float32` and `Float64` in an operation is a compile error.
- `Float64(x)` from `Float32` is exact and allowed without `exactly:`.
- `Float32(x)` from `Float64` **rounds to nearest and does not fail**. This is an explicit loss of precision, documented as such. A checked form `Float32(exactly:)` returns `Result` and fails when rounding would change the value.
- Printing: `Float32` needs a shortest round-trip representation of its own width. The current `Float64` printing (15 significant digits) is not round-trip exact, which is a separate defect to fix before `Float32` printing is accepted (decision D9).

### 5.2 `Float(Int)` and `Int → Float` precision

- The existing `Float(Int)` is explicit and rounds to nearest. It stays that way.
- Beyond `2^53`, the result is not exact. The language documentation must say so. A `Float(exactly:)` form is proposed for symmetry with §4.4, but it is optional (decision D10).

### 5.3 `%` for integers

- Sign of the result follows the dividend, so `x == (x / y) * y + x % y` holds for every `x` and every non-trapping `y`. This matches C99, Go, Rust, and Swift.
- Division by zero traps for `%`. `checkedRemainder` returns `.failure(ArithmeticError.divisionByZero)`.
- **`MIN % -1` (decision D3):**
  - Option (a): **trap**, consistent with `MIN / -1` trapping and with Ashe's overflow policy.
  - Option (b): return `0`, as Go's specification does. Mathematically correct, but it accepts an operation whose paired division traps.
  - Option (c): return `.failure(ArithmeticError.overflow)` from `checkedRemainder`, and trap from `%`.
  - **Recommendation: (c).** `%` traps and `checkedRemainder` fails with `overflow`, which matches `checkedDivide` for quotient overflow. The result is consistent across both operators, and the only mathematically "clean" answer (0) is documented as a deliberate difference from Go.
- `%` on `UInt` has no `MIN` case.

### 5.4 `%` for floats (decision D4)

Not included in CORE-2B by default. Options:

- Exclude `%` for floats in v1. Recommended: keeps the operator's meaning unambiguous for both humans and agents.
- Include `truncatingRemainder` (C `fmod` semantics) as a named method, not as `%`. This follows Swift's choice of a named method for floats.

### 5.5 Division, NaN, infinity, negative zero

These are IEEE 754 rules and do not trap:

- `x / 0.0` yields `±inf` or `NaN` by IEEE rules. Ashe keeps this (it is already the `Float64` behavior and already documented).
- `NaN == NaN` is `false`; `NaN != NaN` is `true`; ordering comparisons with NaN are `false`.
- `-0.0 == 0.0` is `true`.
- **Hashable:** `Float32` and `Float64` are **not** `Hashable` in v1 (decision D6). Reason: `NaN != NaN` breaks the `Hashable` contract `k == k`, and `-0.0 == 0.0` requires normalization of the hash input. Swift makes `Double` `Hashable`; Ashe takes a stricter position until a normalization rule is specified and tested.
- **Printing:** `-0.0` prints `-0.0`, not `-0` (decision D9 covers the precision part). NaN prints `nan`; infinities print `inf` and `-inf`.

### 5.6 Float to integer, full table

| Input | `Int(x)` (existing) | New integer types | `exactly:` form |
| --- | --- | --- | --- |
| `2.0` | `2` | `2` | `.success(2)` |
| `2.5` | error (fraction) | error (fraction) | `.failure` |
| `1e30` | error (range) | error (range) | `.failure(overflow)` |
| `NaN` | error | error | `.failure` |
| `±inf` | error | error | `.failure` |
| `-0.0` | `0` | `0` | `.success(0)` |

The existing rule is kept. It is stricter than Rust's saturating `as`, which clamps out-of-range values and maps NaN to `0` (verified). That strictness is the reason to keep it.

---

## 6. Impact on ownership and safety

- **Trapping arithmetic** is the default in every profile, which keeps memory safety for bounds checks that use `Int` indices.
- **Signedness mistakes are the main risk.** Unsigned comparisons and unsigned division must be tested with values above `2^63`.
- **Implicit conversions are prohibited**, so no silent sign change or truncation can enter a program without a visible conversion.
- **Float to integer** keeps the strict rule, so no silent truncation or clamping happens.
- **Float32 rounding** is explicit and documented.
- Numeric values are `Copyable`. No ownership or drop behavior changes.

---

## 7. Impact on ABI, IR, and LLVM

- **Types:** `iN` for integers of width N; `float` for `Float32`. The mapping is a single function, not repeated per type.
- **Intrinsics:** overflow intrinsics are named per width and signedness: `llvm.sadd.with.overflow.i8`, `llvm.uadd.with.overflow.i8`, and so on. Saturating and wrapping families are generated from the same table.
- **Instructions:** signed and unsigned division, remainder, comparison, shift (when added), and conversion (`trunc`, `zext`, `sext`, `fptosi`, `fptoui`, `sitofp`, `uitofp`, `fpext`, `fptrunc`) selected from `IntegerKind`.
- **C boundary:** the current mapping (`Int` to `int64_t`, `Float64` to `double`) does not change. New widths are **not** exposed through `@export` or generated bindings in CORE-2 (decision D11). A separate ABI stage decides the mapping (CORE-0 decision 16).
- **Rust API discovery:** the generated bindings currently map `i64` to `Int` and `f64` to `Float64`. This mapping is not changed in CORE-2. Any new width in bindings is a later decision.
- **Layout:** struct and array element layouts use the LLVM width. The runtime's array element stride must be checked for 1- and 2-byte elements.

---

## 8. Impact on compilation time and runtime performance

No timing claims are made. Each effect is to be measured under `docs/performance.md`.

- **Lowering code size:** a single parameterized path should reduce code, not increase it. Measure the number of emitted lines per fixture before and after CORE-2A-0.
- **Overflow checks:** fixed-width checks cost the same as the 64-bit checks they replace. Measure on a fixed arithmetic fixture for Debug and Release.
- **Unsigned comparisons:** no measurable cost expected.
- **Constant folding:** the check-time overflow detection covers all widths. Expect more folding diagnostics, not more runtime work.
- **Binary size:** more intrinsic declarations, emitted only when used.

---

## 9. Coordination with the IO line

The IO line (Tokio, admission limits, memory, and HTTP readiness, as documented on `docs/io25c-closeout-io3-readiness`) depends on byte buffers. Its readiness document says buffers use explicit pointer-plus-length and that a bounded buffer example waits for approved ownership and error rules. That makes `UInt8`, `Bytes`, and a single error model shared dependencies.

### 9.1 Dependencies

| Item | This line (numerics and language) | IO line | Dependency |
| --- | --- | --- | --- |
| `UInt8` | Defines the type, layout, and operators (CORE-2A) | Consumes it for buffers | IO3 buffer work waits for CORE-2A-1 |
| `Bytes` | Public type (CORE-0 decision 6), provisional storage `Array<UInt8>` | Runtime buffers and networking | Public `Bytes` surface agreed before IO3 uses it |
| Typed errors | `ConversionError` in `exactly:` forms; typed catch (CORE-6) | Taskgroup, `Future`, and async error selection | Typed catch must not change async error selection |
| `Type` enums | Adds `Integer(IntegerKind)` and `Float32` | Adds `Future` and async types | Sequential changes with rebases |
| ABI and LLVM | Integer and float lowering | Async lowering and C runtime boundary | No overlap in functions; both touch `function_numeric.rs` only if IO changes it |
| Benchmarks | Language fixtures | Bridge profiling harness | Separate harnesses |

### 9.2 Responsibility proposal (for owner confirmation)

- **Language line owns:** integer and float types, their lowering, conversions, checked families, `Bytes` as a language type, and the `Integer` variant of `Type`.
- **IO line owns:** runtime buffer ownership, pointer-plus-length protocols, the Tokio bridge, admission limits, memory accounting, networking, and the async lowering.
- **Shared, with one writer at a time:** the two `Type` enums, `ConversionError`, `ArithmeticError`, and `Bytes`. Changes land in one PR, reviewed by both lines, before the other rebases.
- **Handoff:** the language line publishes the `UInt8` surface and `Bytes` API as a design PR. The IO line comments on buffer ownership before IO3 implementation starts. Neither line merges a change to a shared item without the other's review.

### 9.3 Not touched by either change

- Exported symbols and `@export` signatures.
- Async lowering in `function_async*.rs`, `async_runtime.rs`, and the taskgroup code.
- The wake sink, Tokio bridge, and networking code.

---

## 10. Incremental plan and acceptance criteria

| Stage | Scope | Depends on |
| --- | --- | --- |
| **CORE-2A-0** | Refactor only: `IntegerKind`; `Type::Int` becomes `Type::Integer(IntegerKind::INT)`; lowering parameterized by width and signedness for `i64`. No new types. | CORE-1 merged |
| **CORE-2A-1** | `Int8…Int64`, `UInt8…UInt64`, `UInt`; literals with context; literal range diagnostics at semantic time; comparisons and arithmetic with signedness; explicit conversions (trapping and `exactly:`); checked, wrapping, and saturating families. | CORE-2A-0 |
| **CORE-2A-2** | Bitwise operators and shifts, **if approved** (decision D12). Required for practical `UInt8` use. | CORE-2A-1 |
| **CORE-2B-0** | Printing fixes: exact `Int` and unsigned printing; shortest round-trip `Float64` printing. | CORE-2A-1 |
| **CORE-2B-1** | `Float32`, literals, explicit rounding conversions, `Float32(exactly:)`. | CORE-2B-0 |
| **CORE-2B-2** | `%` for integers; `checkedRemainder`; the `MIN % -1` rule in D3. | CORE-2A-1 |
| **CORE-2B-3** | Float special values: NaN, infinity, negative zero; `Float` not `Hashable`; `truncatingRemainder` if approved (D4). | CORE-2B-1 |

### 10.1 Acceptance criteria

Common to every stage: existing tests unchanged unless the stage changes the diagnostic under test; `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check`, and `git diff --check` pass; lexer and parser fuzzers run when the grammar changes; separate commits for refactor and feature.

- **CORE-2A-0:** no diagnostic, output, or LLVM change for existing `Int` programs. Verified by comparing emitted LLVM for the existing fixtures before and after.
- **CORE-2A-1:**
  - Each type has `MIN` and `MAX` tests. Overflow traps in Debug and Release for `+`, `-`, `*`.
  - Unsigned comparisons with values above `2^63` return correct results.
  - `UInt` and `UInt64` produce the same results on every operation.
  - Out-of-range literals are semantic errors with the literal's span. Negative literals for unsigned types are errors.
  - Mixed signedness and width operations are compile errors, with a diagnostic that names both types.
  - Explicit conversions: trapping form traps on loss; `exactly:` returns `.failure(ConversionError)` on loss; widening is lossless.
  - Checked, wrapping, and saturating families match a reference model on edge values.
  - Printing is exact for all widths.
  - Subscript with a non-`Int` index is a compile error.
- **CORE-2A-2:** operators on each width match a reference model; shifts by a count at or above the width are specified and tested (decision D12).
- **CORE-2B-0:** `Float64` printing round-trips for a fixed sample set; `-0.0` prints `-0.0`.
- **CORE-2B-1:** `Float32` values round-trip with `Float32` printing; a literal out of `Float32` range is an error; mixing `Float32` and `Float64` is an error.
- **CORE-2B-2:** `%` sign rule verified with the identity `x == (x / y) * y + x % y` over a fixed sample set; `MIN % -1` follows D3; `checkedRemainder` distinguishes zero divisor from overflow.
- **CORE-2B-3:** NaN comparisons are IEEE; `-0.0 == 0.0`; `Float32` and `Float64` are not `Hashable`; `truncatingRemainder` (if approved) matches `fmod` on the sample set.

Benchmarks follow `docs/performance.md`: fixed fixtures with expected output, exact stdout, interleaved runs, p50, p95, and a 95% bootstrap interval for median deltas.

---

## 11. Pending decisions for the owner

Each item has a recommendation. Nothing in this document is implemented until the owner approves it.

| ID | Topic | Options | Recommendation |
| --- | --- | --- | --- |
| **D1** | Representation | A: one variant per type. B: `Integer(IntegerKind)` with staged refactor. C: two representations | **B**, with CORE-2A-0 as a behavior-preserving first step |
| **D2** | `Int` and `UInt` width | Fixed 64, or target-sized (pointer-width) | **Fixed 64** for both. `UInt` is the unsigned 64-bit type. Deterministic layout and C boundary |
| **D3** | `MIN % -1` | (a) trap; (b) return `0`; (c) `%` traps, `checkedRemainder` returns `.failure(overflow)` | **(c)**, consistent with `checkedDivide` |
| **D4** | Float `%` | Excluded; or `truncatingRemainder` as a named method | **Excluded** from `%`; named method only if needed |
| **D5** | Float to integer error type | Keep text `"conversion error"`; or change to `ConversionError` (changes what existing `catch` bindings print) | **Keep text** for `Int(x)` and the trapping forms. Typed `ConversionError` only in `exactly:` forms. Revisit with typed catch (CORE-6) |
| **D6** | `Float` `Hashable` | Not `Hashable`; or `Hashable` with normalization | **Not `Hashable`** in v1 |
| **D7** | Integer conversion syntax | `UInt8(x)` trapping; `UInt8(exactly: x)` returning `Result` | **Adopt both.** Labeled `exactly:` uses ARGUMENT_LABELS rules |
| **D8** | Implicit widening | Explicit always; or implicit lossless widening | **Explicit always** |
| **D9** | Float printing | Keep 15 digits; or shortest round-trip per width | **Shortest round-trip** per width, implemented in CORE-2B-0 before `Float32` printing |
| **D10** | `Float(exactly:)` | Include or omit | **Omit** in CORE-2B; add with demonstrated need |
| **D11** | New widths in `@export` and generated bindings | Expose now or later | **Later**, with a separate ABI decision |
| **D12** | Bitwise operators and shifts | Add in CORE-2A-2, or defer | **Add in CORE-2A-2**. Needed for `UInt8` and `Bytes`. Shift counts at or above the width: **trap**, consistent with overflow policy. Operator spelling needs an owner decision, because `&` is the borrow token today |
| **D13** | Subscript index type | `Int` only, or any integer with conversion | **`Int` only** |
| **D14** | Unary minus on unsigned | Compile error | **Compile error** |
| **D15** | Numeric protocol for generic arithmetic | None in v1, or a protocol | **None** in v1. Revisit after CORE-4 |

Open question that blocks CORE-2A-2: **the bitwise operator spelling.** `&` is used for borrowing. The owner must pick the spelling (for example `&`-free names or the existing `and`/`or` word aliases) before the operator syntax is approved.

---

## 12. Risks

| Risk | Likelihood | Mitigation |
| --- | --- | --- |
| Signed predicate used for unsigned comparison | Medium | Dedicated tests with values above `2^63`; code review of predicate selection |
| Refactor changes diagnostics or LLVM output | Medium | CORE-2A-0 compares emitted LLVM for existing fixtures |
| Literal diagnostics move from codegen to semantics and change spans | Low | Compare before and after on the existing literal tests |
| `Float64` printing change breaks existing expected outputs | Medium | Fix planned in CORE-2B-0 with its own fixture update, reviewed separately |
| IO line changes the same `Type` enums concurrently | Medium | Sequencing rule in §9.2; one shared PR at a time |
| Bitwise spelling conflicts with the borrow token | Low, but blocks CORE-2A-2 | Owner decision D12 |
| Unverified claims (Kotlin unsigned wrap, Nim checks, Zig checks) | Not a code risk | Not used as basis for any decision here |

---

## 13. Dependency on CORE-0 and CORE-1

- **CORE-1** must be merged before CORE-2A-0. The registry it creates is where `UInt8` and the other new names are registered.
- **CORE-0 decision 5** (prelude) is needed for `Bytes` to be available without import; that is a CORE-5 concern, not CORE-2.
- **CORE-0 decision 6** (`Bytes` public type) depends on CORE-2A-1 (`UInt8`) and the IO coordination in §9.
- **CORE-0 decision 15** (`Hashable`) excludes `Float` by D6 here.

---

## Appendix A: probes

Built from `origin/main` at `3066814` with `ashe check` or `ashe run`.

| Probe | Program | Result |
| --- | --- | --- |
| `mixed_add` | `1 + 2.0` | `operator + cannot be applied to Int and Float64` |
| `float_special` | `print(-0.0)`, `0.0 / 0.0`, `1.0 / 0.0` | `-0`, `nan`, `inf` |
| `literal_overflow` | `9223372036854775808` | `integer overflow in constant expression` (semantic) |
| `neg_min` | `-m` where `m` is `Int.min` (constant) | `integer overflow in constant expression` (semantic) |
| `float_to_int_frac` | `try Int(2.5)` inside `do/catch` | prints `conversion error` |
| `div_zero` | `7 / z` where `z` is constant `0` | `division by zero in constant expression` (semantic) |
| `int_to_float_precision` | `Float(9007199254740993)` | `9.00719925474099e+15` |
| `bitwise_and` | `5 & 3` | `expected an expression, found Ampersand` |

Note on the constant-folding probes: they show the check-time diagnostics. The runtime trap path for a non-constant divisor is covered by the existing division lowering (`function_numeric.rs:42-95`) but was not exercised in this pass.

## Appendix B: sources

Verified in this pass (primary or official):

- Rust `Hash` contract: https://doc.rust-lang.org/std/hash/trait.Hash.html
- Rust saturating float-to-integer casts (`as`): https://doc.rust-lang.org/unstable-book/compiler-flags/saturating-float-casts.html and https://doc.rust-lang.org/rust-by-example/types/cast.html
- Swift integer conversions (`init(exactly:)`, `init(clamping:)`, `init(truncatingIfNeeded:)`): https://developer.apple.com/documentation/swift/binaryinteger/init(clamping:)-6bply.md and https://developer.apple.com/documentation/swift/binaryinteger/init(truncatingifneeded:)-54a40.md
- Swift `remainderReportingOverflow` (page reached; partial value not read): https://developer.apple.com/documentation/swift/int/remainderreportingoverflow(dividingby:).md
- Go specification, integer operators (quotient equals dividend for most negative value and divisor `-1`; remainder `0`): https://go.googlesource.com/go/+/HEAD/doc/go_spec.html and https://tip.golang.org/doc/go1.17_spec
- CERT and GNU Autoconf on signed division and `INT_MIN % -1`: https://www.gnu.org/software/autoconf/manual/autoconf-2.71/html_node/Signed-Integer-Division.html and https://wiki.sei.cmu.edu/confluence/x/_NUxBQ
- Rust issue on unconditional panic for `MIN / -1` and `MIN % -1` (issue report, not the official method page): https://github.com/rust-lang/rust/issues/86099

Partially verified or unverified (not used as a basis for decisions):

- Rust `checked_rem`: the official `i32` method page was not read. The conclusion that it returns `None` for `MIN % -1` is an inference from related methods.
- Kotlin unsigned types: the official pages were reachable but the overflow sentence was not confirmed; only a third-party library was confirmed to wrap.
- Nim overflow checks: secondary sources only.
- Zig safety checks and `@rem`/`@mod`: secondary sources only; the official reference section was not read.
- Swift `Double` hashing of `-0.0` and NaN: the `hash(into:)` page was not read.
- C++ float-to-integer undefined behavior: covered by the CERT source for C; the C++ standard text was not read.

Repository documents referenced: `docs/CORE_LANGUAGE_II.md`, `docs/ARGUMENT_LABELS.md`, `docs/SYNTAX.md` (§Comparisons, §Optionals), `docs/C_RUNTIME_BOUNDARY.md`, `docs/ENGINEERING_GUIDELINES.md`, `docs/performance.md`, `docs/V0.8_A_DATA_BOUNDARY.md`, `docs/V0.9_IO0_PROVIDER_CONTRACT.md`, and the IO readiness document on `origin/docs/io25c-closeout-io3-readiness`.
