#!/usr/bin/env python3
"""Independent oracle for float-to-integer conversions (CORE-2C, §4.4, §14.6).

Writes `float_integer_matrix.tsv` to stdout. The table is the only expected
output used by `crates/ashe-cli/tests/float_integer_conversions.rs`.

The oracle never reads Ashe or LLVM output. It uses exact rational arithmetic:

- Float64 values are the binary64 nearest to each decimal literal (Python's
  `float()` rounds correctly).
- Float32 constants round the decimal literal directly to binary32 with ties to
  even (D16). Float32 values from the dynamic path round the binary64 value
  (double rounding), because the test converts a Float64 to Float32.
- A conversion checks, in this order: non-finite, then range, then fraction.
  That is the approved precedence. The trapping form prints the legacy
  `conversion error` text for every failure.

Regenerate with:

    python3 crates/ashe-cli/tests/fixtures/float_integer_oracle.py \
        > crates/ashe-cli/tests/fixtures/float_integer_matrix.tsv
"""

from fractions import Fraction
import sys

# (Ashe name, bit width, signed)
KINDS = [
    ("Int8", 8, True),
    ("UInt8", 8, False),
    ("Int16", 16, True),
    ("UInt16", 16, False),
    ("Int32", 32, True),
    ("UInt32", 32, False),
    ("Int", 64, True),
    ("UInt64", 64, False),
]

# Decimal literals are plain notation: Ashe's lexer and Python agree on them.
# NAN, PINF and NINF are not literals; the Rust side maps them to IEEE
# expressions, and the oracle treats them as non-finite.
ZERO_TAIL_SUBNORMAL = "0." + "0" * 319 + "1"  # 1e-320: binary64 subnormal
VALUES = [
    "0.0", "-0.0", "0.5", "-0.5", "1.0", "-1.0", "0.1",
    "127.0", "127.5", "128.0", "-128.0", "-128.5", "-129.0",
    "255.0", "255.5", "256.0", "255.9999999",
    "65535.0", "65536.0",
    "2147483647.0", "2147483648.0", "-2147483648.0", "4294967295.0", "4294967296.0",
    "9223372036854775807.0", "9223372036854775808.0", "-9223372036854775808.0",
    "-9223372036854777856.0",
    "18446744073709551615.0", "18446744073709551616.0",
    "0.9999999999999999", "-0.000000000000000001",
    "0.0000000000000000000000000000000000000001",  # 1e-40: binary32 subnormal
    ZERO_TAIL_SUBNORMAL,
    "NAN", "PINF", "NINF",
]
NON_FINITE = {"NAN", "PINF", "NINF"}


def round_to_binary32(value):
    """Nearest binary32 value of an exact rational, ties to even. No overflow
    is possible here: every literal is far below 2**128."""
    if value == 0:
        return Fraction(0)
    magnitude = abs(value)
    exponent = magnitude.numerator.bit_length() - magnitude.denominator.bit_length()
    while Fraction(2) ** exponent > magnitude:
        exponent -= 1
    while Fraction(2) ** (exponent + 1) <= magnitude:
        exponent += 1
    # Normal numbers keep 24 significant bits; subnormals share the 2**-149 step.
    quantum_exponent = max(exponent, -126) - 23
    scaled = magnitude / Fraction(2) ** quantum_exponent
    rounded = round(scaled)  # Fraction rounding is ties-to-even in Python
    result = Fraction(rounded) * Fraction(2) ** quantum_exponent
    assert result < Fraction(2) ** 128, "literal overflows binary32"
    return result if value > 0 else -result


def exact_value(token, width, dynamic):
    """The exact value of one table entry, or None for a non-finite value."""
    if token in NON_FINITE:
        return None
    if width == "Float64":
        return Fraction(float(token))
    if dynamic:
        return round_to_binary32(Fraction(float(token)))
    return round_to_binary32(Fraction(token))


def outcome(value, bits, signed):
    """The conversion outcome: ('ok', n), or the failure case name."""
    if value is None:
        return ("nonFinite", None)
    low, high = (-(2 ** (bits - 1)), 2 ** (bits - 1)) if signed else (0, 2 ** bits)
    if not (low <= value < high):
        return ("outOfRange", None)
    if value.denominator != 1:
        return ("fractional", None)
    return ("ok", int(value))


TRAP_FAILURE = "conversion error"
EXACT_TEXT = {"outOfRange": "out", "fractional": "frac", "nonFinite": "nonfinite"}


def trap_text(result):
    case, number = result
    return str(number) if case == "ok" else TRAP_FAILURE


def exact_text(result):
    case, number = result
    return f"ok {number}" if case == "ok" else EXACT_TEXT[case]


def main():
    print("width\tkind\tliteral\tconst_try\tconst_exact\tdyn_try\tdyn_exact")
    for width in ["Float32", "Float64"]:
        for kind, bits, signed in KINDS:
            for token in VALUES:
                const_result = outcome(exact_value(token, width, False), bits, signed)
                dynamic_result = outcome(exact_value(token, width, True), bits, signed)
                print(
                    "\t".join(
                        [
                            width,
                            kind,
                            token,
                            trap_text(const_result),
                            exact_text(const_result),
                            trap_text(dynamic_result),
                            exact_text(dynamic_result),
                        ]
                    )
                )
    sys.stdout.flush()


if __name__ == "__main__":
    main()
