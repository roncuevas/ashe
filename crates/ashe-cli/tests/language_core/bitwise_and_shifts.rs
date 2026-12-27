//! End-to-end checks for `& | ^ ~ << >>`. The 8-bit matrices are compared with
//! an independent reference model in Rust, in Debug and Release. Constant and
//! runtime shifts are compared on the same values, because constant folding does
//! not evaluate these operators.

use super::common::*;
use std::process::{Command, Output};

fn run_program(source: &SourceFile, release: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
    command.arg("run").arg(source.path());
    if release {
        command.arg("--release");
    }
    command.output().expect("run bitwise program")
}

/// Mask operands used with every value: zero, low and high nibbles, alternating
/// bits, all ones, a single high bit, and its complement.
const UNSIGNED_MASKS: [u8; 8] = [0, 15, 85, 170, 240, 255, 128, 127];

fn unsigned_program() -> String {
    format!(
        "fn main() {{\n    const masks: Array<UInt8> = [{}]\n    for raw in 0..<256 {{\n        const v: UInt8 = UInt8(raw)\n        for c in 0..<8 {{\n            print(v << c)\n            print(v >> c)\n        }}\n        print(~v)\n        for m in 0..<8 {{\n            const w: UInt8 = masks[m]\n            print(v & w)\n            print(v | w)\n            print(v ^ w)\n        }}\n    }}\n}}\n",
        UNSIGNED_MASKS.map(|mask| mask.to_string()).join(", ")
    )
}

fn unsigned_expected() -> String {
    let mut out = String::new();
    for raw in 0u16..256 {
        let v = raw as u8;
        for c in 0u32..8 {
            // `<<` drops the bits that leave the top of the 8-bit value.
            out.push_str(&format!("{}\n", ((u16::from(v)) << c) as u8));
            out.push_str(&format!("{}\n", v >> c));
        }
        out.push_str(&format!("{}\n", !v));
        for mask in UNSIGNED_MASKS {
            out.push_str(&format!("{}\n", v & mask));
            out.push_str(&format!("{}\n", v | mask));
            out.push_str(&format!("{}\n", v ^ mask));
        }
    }
    out
}

/// The signed masks are the same bit patterns as `UNSIGNED_MASKS`, read as `Int8`.
const SIGNED_MASKS: [i8; 8] = [0, 15, 85, -86, -16, -1, -128, 127];

fn signed_program() -> String {
    format!(
        "fn main() {{\n    const masks: Array<Int8> = [{}]\n    for raw in 0..<256 {{\n        const v: Int8 = Int8(raw - 128)\n        for c in 0..<8 {{\n            print(v << c)\n            print(v >> c)\n        }}\n        print(~v)\n        for m in 0..<8 {{\n            const w: Int8 = masks[m]\n            print(v & w)\n            print(v | w)\n            print(v ^ w)\n        }}\n    }}\n}}\n",
        SIGNED_MASKS.map(|mask| mask.to_string()).join(", ")
    )
}

fn signed_expected() -> String {
    let mut out = String::new();
    for raw in 0i16..256 {
        let v = (raw - 128) as i8;
        for c in 0u32..8 {
            // The bit pattern shifts left, and `>>` on a signed value is arithmetic.
            out.push_str(&format!("{}\n", ((v as u8) << c) as i8));
            out.push_str(&format!("{}\n", v >> c));
        }
        out.push_str(&format!("{}\n", !v));
        for mask in SIGNED_MASKS {
            out.push_str(&format!("{}\n", v & mask));
            out.push_str(&format!("{}\n", v | mask));
            out.push_str(&format!("{}\n", v ^ mask));
        }
    }
    out
}

#[test]
fn every_8_bit_value_and_count_matches_the_reference_in_debug_and_release() {
    let cases = [
        ("UInt8", unsigned_program(), unsigned_expected()),
        ("Int8", signed_program(), signed_expected()),
    ];
    for (name, program, expected) in cases {
        let source = SourceFile::new(&program);
        for release in [false, true] {
            let output = run_program(&source, release);
            assert!(
                output.status.success(),
                "{name} release={release}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let actual = String::from_utf8_lossy(&output.stdout);
            assert_eq!(
                actual.lines().count(),
                expected.lines().count(),
                "{name} release={release}: line count"
            );
            assert!(
                actual == expected,
                "{name} release={release}: first mismatch at line {}",
                actual
                    .lines()
                    .zip(expected.lines())
                    .position(|(left, right)| left != right)
                    .map_or(0, |line| line + 1)
            );
        }
    }
}

#[test]
fn constant_and_runtime_shifts_agree_at_the_boundaries_of_every_width() {
    let source = SourceFile::new(
        r#"fn main() {
    const folded: UInt8 = 200 << 1
    var value: UInt8 = 200
    var one: Int = 1
    print(folded)
    print(value << one)
    const signedFolded: Int8 = -128 >> 1
    var signed: Int8 = -128
    print(signedFolded)
    print(signed >> one)
    const allOnes: UInt8 = ~0
    print(allOnes)
    const precedence: Int = 1 << 3 & 15 | 2 ^ 1
    print(precedence)
    var minimum: Int = -9223372036854775807 - 1
    print(minimum >> 63)
    print(minimum << 1)
    var top: UInt64 = 18446744073709551615
    print(top >> 63)
    var bit: UInt = 1
    print(bit << 63)
    var highBit: Int = 1
    print(highBit << 63)
    var shift: Int = 63
    print(top << shift == 9223372036854775808)
}"#,
    );
    let expected =
        "144\n144\n-64\n-64\n255\n11\n-1\n0\n1\n9223372036854775808\n-9223372036854775808\ntrue\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(
            output.status.success(),
            "release={release}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn invalid_shift_counts_trap_before_printing_in_debug_and_release() {
    let cases = [
        ("negative count", "var c: Int = -1\n    print(1 << c)"),
        (
            "count equal to UInt8 width",
            "var c: Int = 8\n    var a: UInt8 = 1\n    print(a << c)",
        ),
        (
            "count equal to Int8 width",
            "var c: Int = 8\n    var a: Int8 = 1\n    print(a >> c)",
        ),
        (
            "count equal to Int width",
            "var c: Int = 64\n    print(1 << c)",
        ),
        (
            "count above Int width",
            "var c: Int = 100\n    var b: Int = 1\n    print(b >> c)",
        ),
        (
            "negative count on unsigned",
            "var c: Int = -8\n    var a: UInt = 1\n    print(a >> c)",
        ),
        (
            "Int.max count on Int8",
            "var c: Int = 9223372036854775807\n    var a: Int8 = 1\n    print(a << c)",
        ),
        (
            "Int.max count on UInt8",
            "var c: Int = 9223372036854775807\n    var a: UInt8 = 255\n    print(a >> c)",
        ),
        (
            "Int.max count on Int",
            "var c: Int = 9223372036854775807\n    var b: Int = 1\n    print(b << c)",
        ),
        (
            "Int.min count on Int",
            "var c: Int = -9223372036854775807 - 1\n    var b: Int = 1\n    print(b >> c)",
        ),
    ];
    for (name, body) in cases {
        let source = SourceFile::new(&format!("fn main() {{\n    {body}\n}}"));
        for release in [false, true] {
            let output = run_program(&source, release);
            assert_eq!(
                output.status.code(),
                Some(1),
                "{name} release={release}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                output.stdout.is_empty(),
                "{name} release={release} printed before trapping"
            );
        }
    }
}

#[test]
fn counts_within_the_width_do_not_trap() {
    let source = SourceFile::new(
        "fn main() {\n    var c: Int = 7\n    var a: Int8 = 1\n    print(a << c)\n    var d: Int = 0\n    print(a << d)\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "-128\n1\n",
            "release={release}"
        );
    }
}
