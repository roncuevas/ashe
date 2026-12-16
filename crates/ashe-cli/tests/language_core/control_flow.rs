use super::common::*;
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
