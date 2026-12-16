use super::common::*;
use std::process::Command;

#[test]
fn ordinary_integer_overflow_traps_in_debug_and_release() {
    let cases = [
        (
            "addition",
            format!(
                "fn calculate(value: Int) -> Int {{ return value + 1 }} fn main() {{ print(calculate({})) }}",
                i64::MAX
            ),
        ),
        (
            "subtraction",
            format!(
                "fn calculate(value: Int) -> Int {{ return value - 1 }} fn main() {{ print(calculate({})) }}",
                i64::MIN
            ),
        ),
        (
            "multiplication",
            format!(
                "fn calculate(value: Int) -> Int {{ return value * 2 }} fn main() {{ print(calculate({})) }}",
                i64::MAX
            ),
        ),
        (
            "unary negation",
            format!(
                "fn calculate(value: Int) -> Int {{ return -value }} fn main() {{ print(calculate({})) }}",
                i64::MIN
            ),
        ),
    ];

    for (operation, source_text) in cases {
        let source = SourceFile::new(&source_text);
        for profile in [None, Some("--release")] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(source.path());
            if let Some(profile) = profile {
                command.arg(profile);
            }
            let output = command.output().expect("run overflowing integer program");
            assert!(
                !output.status.success(),
                "{operation} overflow must trap in {profile:?}"
            );
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !stderr.contains("semantic error") && !stderr.contains("unhandled error"),
                "{operation} overflow must not become a recoverable language error: {stderr}"
            );
        }
    }
}
#[test]
fn ordinary_integer_division_traps_in_debug_and_release() {
    for (numerator, denominator) in [(1, 0), (i64::MIN, -1)] {
        let source = SourceFile::new(&format!(
            "fn divide(left: Int, right: Int) -> Int {{ return left / right }} fn main() {{ print(divide({numerator}, {denominator})) }}"
        ));
        for profile in [None, Some("--release")] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(source.path());
            if let Some(profile) = profile {
                command.arg(profile);
            }
            let output = command.output().expect("run invalid integer division");
            assert!(
                !output.status.success(),
                "division must trap in {profile:?}"
            );
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !stderr.contains("semantic error") && !stderr.contains("unhandled error"),
                "division must not become a recoverable language error: {stderr}"
            );
        }
    }
}
#[test]
fn ordinary_array_reads_and_writes_trap_on_invalid_bounds_without_try() {
    let valid = SourceFile::new(
        "fn main() { var values = [10, 20] print(values[1]) values[0] = 30 print(values[0]) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(valid.path())
        .output()
        .expect("run ordinary array reads and writes");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\n30\n");

    for (operation, source_text) in [
        ("read", "fn main() { const values = [1] print(values[1]) }"),
        ("write", "fn main() { var values = [1] values[-1] = 2 }"),
    ] {
        let source = SourceFile::new(source_text);
        for profile in [None, Some("--release")] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(source.path());
            if let Some(profile) = profile {
                command.arg(profile);
            }
            let output = command.output().expect("run invalid array access");
            assert!(
                !output.status.success(),
                "ordinary array {operation} must trap in {profile:?}"
            );
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !stderr.contains("semantic error") && !stderr.contains("unhandled error"),
                "array bounds violations must trap, not become recoverable errors: {stderr}"
            );
        }
    }
}
#[test]
fn integer_wrapping_and_saturating_operations_cover_boundaries() {
    let source = SourceFile::new(
        "fn main() { const max = 9223372036854775807 const min = -9223372036854775808 print(max.wrappingAdd(1)) print(min.wrappingSubtract(1)) print(max.wrappingMultiply(2)) print(max.saturatingAdd(1)) print(min.saturatingSubtract(1)) print(max.saturatingMultiply(2)) print(min.saturatingMultiply(2)) }",
    );
    for profile in [None, Some("--release")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run").arg(source.path());
        if let Some(profile) = profile {
            command.arg(profile);
        }
        let output = command
            .output()
            .expect("run wrapping and saturating integer operations");
        assert!(
            output.status.success(),
            "profile {profile:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "-9223372036854775808\n9223372036854775807\n-2\n9223372036854775807\n-9223372036854775808\n9223372036854775807\n-9223372036854775808\n"
        );
    }
}
#[test]
fn checked_integer_operations_return_result_cases() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, ArithmeticError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    const maximum = 9223372036854775807
    const minimum = -9223372036854775808
    show(1.checkedAdd(2))
    show(maximum.checkedAdd(1))
    show(minimum.checkedSubtract(1))
    show(maximum.checkedMultiply(2))
    show(1.checkedDivide(0))
    show(minimum.checkedDivide(-1))
    show(12.checkedDivide(3))
}"#,
    );
    for profile in [None, Some("--release")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run").arg(source.path());
        if let Some(profile) = profile {
            command.arg(profile);
        }
        let output = command.output().expect("run checked integer operations");
        assert!(
            output.status.success(),
            "status: {:?}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "success 3\nfailure overflow\nfailure overflow\nfailure overflow\nfailure divisionByZero\nfailure overflow\nsuccess 4\n"
        );
        assert!(output.stderr.is_empty());
    }
}
#[test]
fn checked_array_access_returns_success_or_bounds_failure() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, BoundsError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    const values = [10, 20]
    show(values.checkedAt(1))
    show(values.checkedAt(-1))
    show(values.checkedAt(2))
}"#,
    );
    for profile in [None, Some("--release")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run").arg(source.path());
        if let Some(profile) = profile {
            command.arg(profile);
        }
        let output = command.output().expect("run checked array access");
        assert!(
            output.status.success(),
            "status: {:?}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "success 20\nfailure array index out of bounds\nfailure array index out of bounds\n"
        );
        assert!(output.stderr.is_empty());
    }
}
