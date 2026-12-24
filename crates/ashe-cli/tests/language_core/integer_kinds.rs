use super::common::*;
use std::process::{Command, Output};

fn run_program(source: &SourceFile, release: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
    command.arg("run").arg(source.path());
    if release {
        command.arg("--release");
    }
    command.output().expect("run integer kind program")
}

#[test]
fn runs_boundary_values_of_every_integer_kind_in_debug_and_release() {
    let source = SourceFile::new(
        r#"fn take(value: Int8, bound: UInt64) -> UInt64 {
    return bound + 1
}
fn main() {
    const big: UInt64 = 18446744073709551615
    print(big)
    const half: UInt = 9223372036854775808
    print(half > 9223372036854775807)
    print(half - 1)
    const low: Int64 = -9223372036854775808
    print(low)
    const byte: UInt8 = 255
    print(byte)
    print(byte > 127)
    const signed: Int8 = -128
    print(signed)
    print(signed < 0)
    print(take(-128, 18446744073709551614))
    print("pixel \(byte) and \(signed)")
}"#,
    );
    let expected = "18446744073709551615\ntrue\n9223372036854775807\n-9223372036854775808\n255\ntrue\n-128\ntrue\n18446744073709551615\npixel 255 and -128\n";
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
fn traps_on_narrow_and_unsigned_boundary_violations_in_debug_and_release() {
    let cases = [
        ("Int8 addition", "var a: Int8 = 127\n    print(a + 1)"),
        ("Int8 subtraction", "var a: Int8 = -128\n    print(a - 1)"),
        ("Int8 multiplication", "var a: Int8 = 64\n    print(a * 2)"),
        (
            "Int8 minimum over -1",
            "var a: Int8 = -128\n    var b: Int8 = -1\n    print(a / b)",
        ),
        ("Int8 negated minimum", "var a: Int8 = -128\n    print(-a)"),
        ("UInt8 addition", "var a: UInt8 = 200\n    print(a + 56)"),
        ("UInt64 subtraction", "var a: UInt64 = 0\n    print(a - 1)"),
        (
            "UInt addition",
            "var a: UInt = 18446744073709551615\n    print(a + 1)",
        ),
        (
            "UInt8 division by zero",
            "var a: UInt8 = 9\n    var b: UInt8 = 0\n    print(a / b)",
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
fn reports_out_of_range_literals_and_unsigned_negation_during_check() {
    for (body, message) in [
        (
            "var u: UInt8 = 256",
            "integer literal 256 is out of range for UInt8",
        ),
        (
            "var u: UInt8 = -1",
            "integer literal -1 is out of range for UInt8",
        ),
        (
            "var u: UInt8 = 1\n    print(-u)",
            "operator `-` cannot be applied to UInt8",
        ),
    ] {
        let source = SourceFile::new(&format!("fn main() {{\n    {body}\n}}"));
        let output = run_check(source.path());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{body}");
        assert!(stderr.contains(message), "{body}: {stderr}");
    }
}

#[test]
fn loops_do_not_fold_mutable_integers_from_before_the_loop() {
    let source = SourceFile::new(
        r#"fn main() {
    var total = 0
    for index in 0..<3 {
        const seen = total + 1
        print(seen)
        total = total + index
    }
    print(total)
}"#,
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1\n1\n2\n3\n",
            "release={release}"
        );
    }
}

#[test]
fn nil_coalescing_with_narrow_optionals_runs_in_debug_and_release() {
    let source = SourceFile::new(
        "fn main() {\n    const x: UInt8? = 255\n    print(x ?? 0)\n    const y: UInt8? = nil\n    print(y ?? 7)\n}",
    );
    for release in [false, true] {
        let output = run_program(&source, release);
        assert!(output.status.success(), "release={release}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "255\n7\n",
            "release={release}"
        );
    }
}
