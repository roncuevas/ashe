mod common;
use common::*;
use std::process::Command;

#[test]
fn checks_optional_values_and_control_flow() {
    let source = SourceFile::new(
        r#"fn main() {
    const nickname: String? = nil
    const displayName = nickname ?? "Guest"
    if const name = nickname {
        print(name)
    } else {
        print(displayName)
    }
    while false {
        print(displayName)
    }
}"#,
    );
    let output = run_check(source.path());

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_both_nil_coalescing_spellings_with_lazy_fallbacks() {
    let source = SourceFile::new(
        r#"fn fallback() -> String {
    print("fallback evaluated")
    return "fallback"
}

fn main() {
    const present: String? = "present"
    const missing: String? = nil
    print(present ?? fallback())
    print(present otherwise fallback())
    print(missing ?? fallback())
    print(missing otherwise fallback())
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run both nil coalescing spellings");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "present\npresent\nfallback evaluated\nfallback\nfallback evaluated\nfallback\n"
    );
    assert!(output.stderr.is_empty());
}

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
fn short_circuits_logical_operators_and_evaluates_bool_expressions() {
    let source = SourceFile::new(
        r#"fn touched() -> Bool { print("right side ran") return true }
fn main() {
    const skippedAnd = false && touched()
    const skippedOr = true || touched()
    const skippedWordOr = true or touched()
    const evaluatedWordOr = false or touched()
    const negated = !false
    const grouped = (1 < 2) && (2 < 3) || false
    print(skippedAnd)
    print(skippedOr)
    print(skippedWordOr)
    print(evaluatedWordOr)
    print(negated)
    print(grouped)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run logical expression program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "right side ran\nfalse\ntrue\ntrue\ntrue\ntrue\ntrue\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_wildcard_enum_switch_and_rejects_nonfinal_wildcard() {
    let source = SourceFile::new(
        r#"enum Outcome { case accepted(String) case rejected(Int) case pending }
fn main() {
    const outcome = Outcome.rejected(409)
    switch outcome {
    case .accepted(message) { print(message) }
    case _ { print("not accepted") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run wildcard switch program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "not accepted\n");

    let invalid = SourceFile::new(
        "enum Outcome { case accepted case rejected } fn main() { switch Outcome.accepted { case _ {} case .rejected {} } }",
    );
    let output = run_check(invalid.path());
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("case _` must be the last"));

    let duplicate = SourceFile::new(
        "enum Outcome { case accepted case rejected } fn main() { switch Outcome.accepted { case _ {} case _ {} } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(duplicate.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("check duplicate wildcard diagnostics");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("semantic.duplicate_switch_case"));
}

#[test]
fn runs_break_and_continue_in_nested_loops() {
    let source = SourceFile::new(
        r#"fn main() {
    var once = false
    while once == false {
        once = true
        continue
    }
    while true { break }
    for outer in 0..<3 {
        for inner in 0..<3 {
            if inner == 1 { continue }
            if inner == 2 { break }
            print(inner)
        }
        if outer == 1 { continue }
        print(outer)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested loop control program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n0\n0\n0\n2\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_do_while_at_least_once_and_honors_loop_control() {
    let source = SourceFile::new(
        r#"fn main() {
    var keepGoing = true
    var first = true
    do {
        if first {
            first = false
            continue
        }
        print("again")
        keepGoing = false
    } while keepGoing
    var stop = false
    do { print("once") } while stop
    do { print("break") break } while true
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run do-while program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "again\nonce\nbreak\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn destructures_nested_tuples_once_with_binding_mutability() {
    let source = SourceFile::new(
        r#"fn makeValue() -> (Int, (String, Int)) {
    print("evaluated")
    return (7, ("seven", 9))
}

fn main() {
    const (number, (word, code)): (Int, (String, Int)) = makeValue()
    print(number)
    print(word)
    print(code)
    var (left, right) = (1, 2)
    left = 3
    right = 4
    print((left, right))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested tuple destructuring");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "evaluated\n7\nseven\n9\n(3, 4)\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn preserves_nul_bytes_in_string_equality_printing_and_interpolation() {
    let nul = '\0';
    let source = SourceFile::new(&format!(
        "fn echo(value: String) -> String {{ return value }}\nfn main() {{\n    const left = \"a{nul}b\"\n    const same = \"a{nul}b\"\n    const different = \"a{nul}c\"\n    const short = \"a{nul}\"\n    const zero: Char = \'{nul}\'\n    const returned = echo(left)\n    const maybe: String? = left\n    const values = [left]\n    print(left == same)\n    print(left == different)\n    print(left == short)\n    print(left)\n    print(returned)\n    print(\"value: \\(left)\")\n    print(\"char: \\(zero)\")\n    print(maybe)\n    print(values)\n    print((left, 1))\n}}\n"
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run NUL-containing strings");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"true\nfalse\nfalse\na\0b\na\0b\nvalue: a\0b\nchar: \0\na\0b\n[a\0b]\n(a\0b, 1)\n"
    );
    assert!(output.stderr.is_empty());
}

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
fn runs_payload_free_enum_switches_with_exhaustive_native_dispatch() {
    let source = SourceFile::new(
        r#"enum Direction { case north case south }
fn opposite(direction: Direction) -> Direction {
    switch direction {
        case .north { return Direction.south }
        case .south { return Direction.north }
    }
}

fn main() {
    const direction = Direction.north
    print(opposite(direction) == Direction.south)
    print(direction)
    print("direction=\(direction)")
    switch direction {
        case .north { print("north") }
        case .south { print("south") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true\nnorth\ndirection=north\nnorth\n"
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
fn stores_returns_and_formats_interpolated_strings() {
    let source = SourceFile::new(
        r#"fn makeGreeting(name: String, count: Int, enabled: Bool) -> String {
    return "100%: \(name), \(count), \(enabled), \('ñ')"
}

fn main() {
    const greeting = makeGreeting("Ashe", 3, false)
    print(greeting)
    const missing: String? = nil
    const present: String? = "mundo"
    const missingText = "optional \(missing)"
    print(missingText)
    print("optional \(present)")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run interpolated-string value program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "100%: Ashe, 3, false, ñ\noptional nil\noptional mundo\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn interpolates_arrays_as_readable_lists() {
    let source = SourceFile::new(
        r#"fn describe(values: Array<Int>) -> String {
    return "values: \(values)"
}

fn main() {
    const values = [4, 8, 15]
    print("local \(values)")
    print(describe(values))
    const empty: Array<Int> = []
    print("empty \(empty)")
    const words = ["100%", "Ashe"]
    print("words \(words)")
    const groups = [[1, 2], [3]]
    print("groups \(groups)")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array interpolation program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "local [4, 8, 15]\nvalues: [4, 8, 15]\nempty []\nwords [100%, Ashe]\ngroups [[1, 2], [3]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn executes_mutable_while_and_if_else_control_flow() {
    let source = SourceFile::new(
        r#"fn main() {
    var shouldRun = true
    var value = 0
    do {
        while shouldRun {
            const previous = value
            value = value + 1
            print(previous)
            shouldRun = false
        }
    } catch error {
        print(error)
    }

    if shouldRun {
        print("unexpected")
    } else {
        print(value)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run mutable-control-flow program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n1\n");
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

#[test]
fn compares_owned_dynamic_strings() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    print(makeText(7) == makeText(7))
    print(makeText(7) != makeText(8))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string comparison program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\ntrue\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn interpolates_caught_error_without_freeing_static_error_text() {
    let source = SourceFile::new(
        r#"fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn main() {
    do { const value = try fail() }
    catch error {
        const message = "caught: \(error)"
        print(message)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run error interpolation program");

    assert!(
        output.status.success(),
        "status: {:?}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "caught: conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn compares_values_and_reevaluates_mutable_loop_conditions() {
    let source = SourceFile::new(
        r#"fn main() {
    var count = 0
    do {
        while count < 3 {
            print(count)
            count = count + 1
        }
    } catch error { print(error) }
    if count == 3 { print("equal") }
    if count != 4 { print("not equal") }
    if count <= 3 { print("less or equal") }
    if count >= 3 { print("greater or equal") }
    if 1.5 < 2.0 { print("float order") }
    if "Ashe" == "Ashe" { print("string equality") }
    if "ñ" == "ñ" { print("unicode equality") }
    if 'A' != 'B' { print("character equality") }
    if true == false { print("unexpected bool equality") }
    if 1 + 2 * 3 == 7 { print("precedence") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run comparison program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0\n1\n2\nequal\nnot equal\nless or equal\ngreater or equal\nfloat order\nstring equality\nunicode equality\ncharacter equality\nprecedence\n"
    );
}

#[test]
fn runs_half_open_and_inclusive_integer_ranges() {
    let source = SourceFile::new(
        r#"fn lower() -> Int { print("start") return 1 }
fn upper() -> Int { print("end") return 4 }
fn main() {
    for value in 0..<3 { print(value) }
    for value in 3...5 { print(value) }
    for value in 7...7 { print(value) }
    for value in 8..<8 { print("unexpected") }
    for value in 9223372036854775807...9223372036854775807 { print(value) }
    for value in lower()..<upper() { print(value) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run integer range program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0\n1\n2\n3\n4\n5\n7\n9223372036854775807\nstart\nend\n1\n2\n3\n"
    );
    assert!(output.stderr.is_empty());
}
