use super::common::*;
use std::process::Command;

#[test]
fn reports_constant_integer_overflow_during_check() {
    let source = SourceFile::new(&format!(
        "fn main() {{\n    const overflow = {} + 1\n}}",
        i64::MAX
    ));
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("integer overflow in constant expression"));
}
#[test]
fn runs_float_and_checked_integer_division() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, ArithmeticError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    print(-7 / 3)
    show(10.checkedDivide(0))
    show((-9223372036854775808).checkedDivide(-1))
    print(7.0 / 2.0)
    print(1.0 / 0.0)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run checked integer division program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "-2\nfailure divisionByZero\nfailure overflow\n3.5\ninf\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn checked_integer_overflow_returns_a_result() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, ArithmeticError>) {
    switch result {
        case .success(value) { print(value) }
        case .failure(error) { print(error) }
    }
}
fn main() {
    show(41.checkedAdd(1))
    show(9223372036854775807.checkedAdd(1))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run compiled checked-arithmetic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\noverflow\n");
    assert!(output.stderr.is_empty());
}
#[test]
fn converts_numeric_values_and_catches_conversion_errors() {
    let source = SourceFile::new(
        r#"fn toInteger(value: Float64) throws ConversionError -> Int {
    return try Int(value)
}

fn main() {
    print(Float64(42))
    print(Float(43))
    const alias: Float = Float(0.5)
    print(alias)

    do {
        print(try toInteger(42.0))
        print(try toInteger(-9223372036854775808.0))
    } catch error {
        print(error)
    }

    do {
        print(try toInteger(42.5))
    } catch error {
        print(error)
    }

    do {
        print(try toInteger(9223372036854775808.0))
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run numeric-conversion program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "42\n43\n0.5\n42\n-9223372036854775808\nconversion error\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn user_function_named_float_takes_precedence_over_the_type_alias_constructor() {
    let source =
        SourceFile::new("fn Float(value: Int) -> Int { return 43 } fn main() { print(Float(42)) }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run a function that shares the Float type alias name");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "43\n");
    assert!(output.stderr.is_empty());
}
