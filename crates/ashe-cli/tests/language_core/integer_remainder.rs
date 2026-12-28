use super::common::*;
use std::process::{Command, Output};

fn run_program(source: &SourceFile, release: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
    command.arg("run").arg(source.path());
    if release {
        command.arg("--release");
    }
    command.output().expect("run integer remainder program")
}

/// Builds a program that passes each pair through a function parameter, so the
/// runtime `srem`/`urem` is exercised rather than the compile-time folder. The
/// expected lines come from Rust's `%`, which truncates toward zero exactly as
/// the approved rule requires.
macro_rules! pairs_program {
    ($ty:ident, $ashe:literal, [$(($a:expr, $b:expr)),* $(,)?]) => {{
        let pairs: &[($ty, $ty)] = &[$(($a, $b)),*];
        let mut body = format!(
            "fn remainder(a: {ashe}, b: {ashe}) -> {ashe} {{\n    return a % b\n}}\nfn main() {{\n",
            ashe = $ashe
        );
        let mut expected = String::new();
        for &(a, b) in pairs {
            body.push_str(&format!("    print(remainder({a}, {b}))\n"));
            expected.push_str(&format!("{}\n", a % b));
        }
        body.push_str("}\n");
        (body, expected)
    }};
}

#[test]
fn remainder_truncates_toward_the_dividend_for_every_integer_kind() {
    let programs = [
        pairs_program!(
            i8,
            "Int8",
            [
                (-7, 2),
                (7, -2),
                (-7, -2),
                (-128, 7),
                (127, -1),
                (-128, 127),
                (0, -3)
            ]
        ),
        pairs_program!(i16, "Int16", [(-32768, 7), (-7, 3), (32767, -2), (-1, 1)]),
        pairs_program!(i32, "Int32", [(-2147483648, 3), (2147483647, -10), (-9, 4)]),
        pairs_program!(
            i64,
            "Int",
            [
                (-9223372036854775808, 10),
                (9223372036854775807, 10),
                (-7, 2)
            ]
        ),
        pairs_program!(u8, "UInt8", [(200, 7), (255, 16), (1, 255)]),
        pairs_program!(u16, "UInt16", [(65535, 256), (9, 4)]),
        pairs_program!(u32, "UInt32", [(4294967295, 1000), (7, 9)]),
        pairs_program!(
            u64,
            "UInt64",
            [
                (18446744073709551615, 10),
                (18446744073709551615, 2),
                (9, 4)
            ]
        ),
    ];
    for (body, expected) in programs {
        let source = SourceFile::new(&body);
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
                "release={release}\n{body}"
            );
        }
    }
}

#[test]
fn quotient_and_remainder_satisfy_the_identity_on_sampled_pairs() {
    let body = r#"fn identity(a: Int8, b: Int8) -> Bool {
    return (a / b) * b + a % b == a
}
fn main() {
    print(identity(-128, 3))
    print(identity(127, -4))
    print(identity(-7, 2))
    print(identity(55, -55))
}"#;
    let source = SourceFile::new(body);
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "true\ntrue\ntrue\ntrue\n",
            "release={release}"
        );
    }
}

#[test]
fn remainder_has_multiplicative_precedence_and_left_associativity() {
    let source = SourceFile::new(
        "fn main() {\n    print(1 + 7 % 4)\n    print(2 * 7 % 4)\n    print(8 / 3 % 2)\n    print(-7 % 3)\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "4\n2\n0\n-1\n",
            "release={release}"
        );
    }
}

#[test]
fn remainder_traps_on_zero_divisor_and_signed_minimum_over_negative_one() {
    let cases = [
        ("Int8 zero divisor", "Int8", "-5", "0"),
        ("UInt8 zero divisor", "UInt8", "5", "0"),
        ("UInt64 zero divisor", "UInt64", "5", "0"),
        ("Int zero divisor", "Int", "5", "0"),
        ("Int8 minimum over -1", "Int8", "-128", "-1"),
        ("Int16 minimum over -1", "Int16", "-32768", "-1"),
        ("Int32 minimum over -1", "Int32", "-2147483648", "-1"),
        ("Int minimum over -1", "Int", "-9223372036854775808", "-1"),
    ];
    for (name, ty, a, b) in cases {
        let source = SourceFile::new(&format!(
            "fn remainder(a: {ty}, b: {ty}) -> {ty} {{\n    return a % b\n}}\nfn main() {{\n    print(remainder({a}, {b}))\n}}\n"
        ));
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
fn checked_remainder_reports_success_division_by_zero_and_overflow() {
    let source = SourceFile::new(
        r#"fn main() {
    const a: Int8 = -128
    print(a.checkedRemainder(-1))
    print(a.checkedRemainder(0))
    print(a.checkedRemainder(3))
    const e: Int8 = -7
    print(e.checkedRemainder(2))
    const b: Int = -9223372036854775808
    print(b.checkedRemainder(-1))
    const c: UInt8 = 200
    print(c.checkedRemainder(7))
    print(c.checkedRemainder(0))
    const d: UInt64 = 18446744073709551615
    print(d.checkedRemainder(10))
}"#,
    );
    let expected = "failure(overflow)\nfailure(divisionByZero)\nsuccess(-2)\nsuccess(-1)\nfailure(overflow)\nsuccess(4)\nfailure(divisionByZero)\nsuccess(5)\n";
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "release={release}"
        );
    }
}

#[test]
fn floating_point_remainder_is_rejected_with_a_located_diagnostic() {
    let source = SourceFile::new("fn main() {\n    var x: Float64 = 5.5\n    print(x % 2.0)\n}");
    let output = run_program(&source, false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("operator `%` cannot be applied to Float64 and Float64"),
        "{stderr}"
    );
    assert!(output.stdout.is_empty());
}

#[test]
fn constant_remainder_by_zero_is_diagnosed_like_division() {
    let source = SourceFile::new("fn main() {\n    print(5 % 0)\n}");
    let output = run_program(&source, false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("division by zero in constant expression"),
        "{stderr}"
    );
}
