use super::common::*;
use std::process::Command;

#[test]
fn runs_inferred_expression_body_functions() {
    let source = SourceFile::new(
        r#"fn echo(value: Int) = value
fn identity<T>(value: T) = value
fn later(value: Int) = value
fn forward(value: Int) = later(value)
fn main() {
    print(echo(4))
    print(identity("Ashe"))
    print(forward(8))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run expression-bodied functions");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "4\nAshe\n8\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn executes_unsafe_block_expression_with_local_statements() {
    let source = SourceFile::new(
        "fn main() { const result = unsafe { const base = 20 base + 22 } print(result) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run unsafe block expression");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"42\n");
    assert!(output.stderr.is_empty());
}
#[test]
fn runs_mixed_labeled_calls_and_reports_missing_call_labels() {
    let source_text = r#"fn combine(from left: Int, _ right: Int, with suffix: String) -> String {
    return "\(left + right)\(suffix)"
}
fn main() { print(combine(from: 2, 3, with: "!")) }"#;
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run labeled function call");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"5!\n");

    let invalid_source = "fn greet(to target: Int) {} fn main() { greet(1) }";
    let invalid = SourceFile::new(invalid_source);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(invalid.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("check missing argument label");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("\"code\":\"semantic.argument_label\""));
    assert!(stderr.contains("missing label `to`"));
    assert!(stderr.contains("\"location\":{\"line\":1,"));
}
#[test]
fn runs_labeled_calls_to_protocol_constrained_generic_functions() {
    let source = SourceFile::new(
        r#"protocol Marker {}
struct Point: Equatable, Marker { x: Int }
fn same<T: Equatable & Marker>(lhs left: T, rhs right: T) -> Bool {
    return left == right
}
fn main() {
    const first = Point(x: 3)
    const equal = same(lhs: first, rhs: Point(x: 3))
    const different = same(lhs: first, rhs: Point(x: 4))
    print(equal)
    print(different)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run a labeled protocol-constrained generic call");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\nfalse\n");
    assert!(output.stderr.is_empty());
}
#[test]
fn runs_functions_that_return_from_both_conditional_branches() {
    let source = SourceFile::new(
        r#"fn describe(value: Int) -> String {
    if value > 0 {
        return "positive"
    } else {
        return "zero or negative"
    }
}

fn main() {
    print(describe(1))
    print(describe(0))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run conditional return program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "positive\nzero or negative\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn runs_functions_that_return_from_if_let_and_do_catch_branches() {
    let source = SourceFile::new(
        r#"fn unwrap(value: String?) -> String {
    if const text = value {
        return text
    } else {
        return "missing"
    }
}

fn increment(value: Int) -> Int {
    return value + 1
}

fn recover(value: Float64) -> Int {
    do {
        return try Int(value)
    } catch error {
        return 0
    }
}

fn main() {
    print(unwrap("Ashe"))
    print(unwrap(nil))
    print(increment(41))
    print(recover(41.0))
    print(recover(9223372036854775808.0))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run conditional and error-handler return program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Ashe\nmissing\n42\n41\n0\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn runs_representative_cpu_benchmark_fixture() {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../benchmarks/fixtures/ashe/performance.ashe"
        ))
        .output()
        .expect("run the CPU benchmark fixture");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "4999950000\n");
    assert!(output.stderr.is_empty());
}
