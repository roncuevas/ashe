# Float64 and Float32 text format (CORE-2B-0 policy)

Status: **approved by the owner, 2026-12-27**, including the visible output changes listed in §4. Implementation is CORE-2B-0 and is not part of this document. Behavior listed here as "current" is observed from the runtime's `%.15g` path and is not a guarantee. Nothing in this document is implemented yet.

Scope: the text produced when a `Float64` (and later a `Float32`) is printed or interpolated. This document does not change literal syntax, conversions, or `Float(Int)` precision (those are in `docs/CORE_2_NUMERICS.md` §4 and §5).

## 1. Two separate decisions

The textual layout is a public Ashe semantic. The digit algorithm is a private implementation detail. The layout must not depend on which provider produces the digits, so that the provider can be replaced later without changing the public behavior described here.

1. **Digit generation (shortest round-trip).** For a finite value, choose the fewest significant decimal digits whose parsed value rounds back to the same bit pattern of its width. When several digit strings have that minimal length, choose the one closest to the exact binary value. If two candidates are equally close, choose the one whose last digit is even (round-half-even). This matches correctly rounded decimal conversion and is the choice Ryu makes; on the 473 exact ties in the evaluation set, Ryu's last digit was even in all cases. It is a digit rule only.
2. **Textual layout.** Where the decimal point goes, when to use scientific notation, how zero, infinities and NaN are written, and whether the output depends on locale. This is the rule defined in this document.

Shortest round-trip alone does not define the output. The two decisions are kept apart so that a change in one does not silently change the other.

## 2. Textual layout (proposed)

| Value | Output (proposed) | Current (`%.15g`) |
|---|---|---|
| `42.0` | `42.0` | `42` |
| `0.0` | `0.0` | `0` |
| `-0.0` | `-0.0` | `-0` |
| `0.1 + 0.2` | `0.30000000000000004` | `0.3` |
| `1.0 / 3.0` | `0.3333333333333333` | `0.333333333333333` |
| `2.5` | `2.5` | `2.5` |
| `1e15` | `1000000000000000.0` | `1e+15` |
| `1e16` | `1e+16` | `1e+16` |
| `0.0001` | `0.0001` | `0.0001` |
| `1e-5` | `1e-05` | `1e-05` |
| `1.25e-7` | `1.25e-07` | `1.25e-07` |
| `+inf` | `inf` | `inf` |
| `-inf` | `-inf` | `-inf` |
| NaN (either sign bit) | `nan` | `nan` on the macOS host; `-nan` is possible on glibc |

Rules:

- **Decimal point:** every finite value that has no fractional digit still prints `.0`. The decimal point is always `.`.
- **Signed zero:** `0.0` and `-0.0` are preserved. The sign of a zero is part of its output, as the IEEE 754 sign bit.
- **Special values:** `inf`, `-inf`, and `nan`, lowercase. NaN is normalized: its sign bit and payload are not preserved in the text, and every NaN prints `nan`.
- **Scientific notation:** used when the decimal exponent `e` of the shortest representation satisfies `e < -4` or `e >= 16`. Mantissa has one leading digit and the minimal fractional digits. The separator is lowercase `e`, the exponent always has a sign, and it has at least two digits (`1e+16`, `1e-05`). This keeps existing `e`-notation output unchanged.
- **Locale:** the output never reads the locale. The digit and layout code is written by Ashe's runtime and does not call `printf`, `setlocale`, or `localeconv`.
- **Width:** each width uses its own shortest rule. `Float64` output is shortest for binary64. `Float32` output (CORE-2B-1) is shortest for binary32 and is not the `Float64` shortest of the same value.

## 3. Threshold for scientific notation

The approved threshold (`e < -4` or `e >= 16`) follows the rule used by CPython's `repr`, which is the reference in this evaluation. It is not taken from the C standard, where `%g` switches at the precision (`e >= 15` for `%.15g`). The owner approved this threshold on 2026-12-27.

## 4. Compatibility with existing programs

The change is observable. Programs that print `Float64` values change text in these cases:

- integral values: `42` becomes `42.0`, `0` becomes `0.0`, `-0` becomes `-0.0`;
- values that need more than 15 significant digits: `0.1 + 0.2` prints `0.30000000000000004` instead of `0.3`;
- values from `1e15` up to `1e16`: `1e+15` becomes `1000000000000000.0`;
- NaN: the sign is never printed.

Values that print in `e`-notation with the same digits and exponent are unchanged (`1e+16`, `1e-05`, `1.25e-07`).

Existing tests that pin float text must be updated in the same change. I have not yet inventoried every checked-in test that pins float text; that inventory is the first step of the implementation change. The probes `float_special` and `int_to_float_precision`, named in `docs/CORE_2_NUMERICS.md` §4 and §5 with the expected text `-0`, `nan`, `inf`, have **no test file in the repository**. They are documentation only and need a test before they can be cited as evidence.

This is a visible output change. The owner approved it explicitly on 2026-12-27, including `0.30000000000000004` for `0.1 + 0.2`.

## 5. Special values in source text

- **Literals:** `inf`, `-inf`, and `nan` are **not** Ashe literals. Source text cannot spell them; infinities and NaN come only from arithmetic (`1.0 / 0.0`, `0.0 / 0.0`).
- **Parsing text back into a float:** not in scope for CORE-2B. If a parse API is added later, it accepts exactly the text this document prints (`inf`, `-inf`, `nan`, decimal and `e`-notation) and rejects everything else, so that `parse(print(x))` round-trips bit for bit for every finite value.
- **Hashing and equality:** unchanged. `NaN != NaN`, `-0.0 == 0.0`, and `Float` is not `Hashable` (D6).

## 6. Implementation constraints (CORE-2B-0)

- Digits come from Ryu's `d2s_buffered_n` text (`<digits>[.<digits>]E<sign?><exponent>`, with no trailing zeros; zero prints `0E0` or `-0E0`). Ryu's internal `d2d` is `static`, so the runtime reformats this text instead of modifying the vendored source. The reformatting is a small pure function that is tested directly.
- The layout function is written once in the runtime and is used for both `print` and interpolation (`function_string_output.rs` currently has three `%.15g` sites that would all be replaced).
- Ryu's `d2s()` (heap) and `d2fixed` are not used.

## 7. Evidence still required before implementation

- Bit-exact round-trip on the two-million-value set: **done on macOS ARM64**, 0 failures. Harness: `benchmarks/float-printing/`.
- Minimal digit count and nearest correct rounding for the same set: **done on macOS ARM64**, 0 failures. Harness: `benchmarks/float-printing/`.
- Fedora 44 x86_64 and aarch64 containers: **not done**. Ryu must be built and compared there with the same vectors.
- Performance and object size on those hosts: macOS ARM64 is measured; Fedora is not.
- Unit tests for the layout function, one per rule above, including zero, `-0.0`, the scientific thresholds, `inf`/`-inf`/`nan`, and the `e`-notation exponent width.
- The pinned probe tests named in §4, written as real tests.
