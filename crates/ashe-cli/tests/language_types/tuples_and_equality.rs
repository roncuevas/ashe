use super::common::*;
use std::process::Command;

#[test]
fn mutates_tuple_members_through_var_bindings_and_nested_aggregates() {
    let source = SourceFile::new(
        r#"struct Point { x: Int }
struct Box { point: Point, pair: (Int, Int) }
fn main() {
    var direct = (1, "before")
    direct.0 = 2
    direct.1 = "after"
    print(direct)

    var pair = ((1, "one"), (2, "two"))
    pair.0.1 = "changed"
    pair.1.0 = 9
    const snapshot = pair
    pair.0.0 = 8
    print(snapshot)
    print(pair)

    var box = Box(point: Point(x: 3), pair: (4, 5))
    box.pair.1 = 6
    var mixed = (box, Point(x: 7))
    mixed.0.point.x = 10
    mixed.1.x = 11
    print(mixed.0.pair)
    print(mixed.0.point.x)
    print(mixed.1.x)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run tuple mutation program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "(2, after)\n((1, changed), (9, two))\n((8, changed), (9, two))\n(4, 6)\n10\n11\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn compiles_positional_tuples_as_structural_value_types() {
    let source = SourceFile::new(
        r#"fn swap(pair: (Int, String)) -> (String, Int) {
    return (pair.1, pair.0)
}

fn optionalize(pair: (String?, Int)) -> (String?, Int) {
    return pair
}

fn main() {
    const original = (42, "Ashe")
    print(original)
    const reversed = swap(original)
    const text = "reversed: \(reversed)"
    print(text)
    print(reversed.0)
    print(reversed.1)

    const optional: (Int, String)? = nil
    const fallback = optional ?? (0, "none")
    print(fallback.0)
    print(fallback.1)
    const lifted = optionalize(("value", 3))
    if const value = lifted.0 {
        print(value)
    }
    const optionalWords: Array<String?> = ["first", nil]
    print(optionalWords)
    const pairs = [(1, "one"), (2, "two")]
    print(pairs)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run tuple value program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "(42, Ashe)\nreversed: (Ashe, 42)\nAshe\n42\n0\nnone\nvalue\n[first, nil]\n[(1, one), (2, two)]\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn rejects_invalid_tuple_arity_types_and_element_indices() {
    for (source_text, expected_code) in [
        (
            "fn main() { const pair = (1, \"one\") print(pair.2) }",
            "semantic.invalid_operands",
        ),
        (
            "fn accept(pair: (Int, String)) {} fn main() { accept((1, true)) }",
            "semantic.type_mismatch",
        ),
        (
            "fn accept(pair: (Int, String)) {} fn main() { accept((1, \"two\", true)) }",
            "semantic.invalid_operands",
        ),
        (
            "fn main() { const invalid = (1,) }",
            "parser.expected_expression",
        ),
        (
            "fn accept(value: (Int,)) {} fn main() {}",
            "parser.unexpected_token",
        ),
        (
            "fn accept(value: (Int?)?) {} fn main() {}",
            "parser.unexpected_token",
        ),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("check invalid tuple program");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("\"code\":\"{expected_code}\"")),
            "{stderr}"
        );
    }
}
#[test]
fn compares_struct_fields_recursively() {
    let source = SourceFile::new(
        r#"struct Point { x: Int, label: String }
struct Place { point: Point, active: Bool }
fn main() {
    const first = Place(point: Point(x: 4, label: "home"), active: true)
    const same = Place(point: Point(x: 4, label: "home"), active: true)
    const different = Place(point: Point(x: 5, label: "home"), active: true)
    if first == same { print("equal") }
    if first != different { print("different") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run struct equality program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "equal\ndifferent\n"
    );
}
#[test]
fn compares_optional_values_only_when_payloads_are_present() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    const empty: String? = nil
    const anotherEmpty: String? = nil
    const first: String? = makeText(1)
    const same: String? = makeText(1)
    const different: String? = makeText(2)
    if empty == anotherEmpty { print("both nil") }
    if empty != first { print("nil differs") }
    if first == same { print("payload equal") }
    if first != different { print("payload differs") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run optional equality program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "both nil\nnil differs\npayload equal\npayload differs\n"
    );
}
#[test]
fn compares_enum_payloads_only_after_matching_tags() {
    let source = SourceFile::new(
        r#"enum Outcome { case success(String, Int) case failure(Int) case empty }
fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    const first = Outcome.success(makeText(1), 7)
    const same = Outcome.success(makeText(1), 7)
    const changed = Outcome.success(makeText(2), 7)
    const failure = Outcome.failure(7)
    const sameFailure = Outcome.failure(7)
    const empty = Outcome.empty
    const anotherEmpty = Outcome.empty
    if first == same { print("equal payload") }
    if first != changed { print("different payload") }
    if first != failure { print("different case") }
    if failure == sameFailure { print("equal failure") }
    if empty == anotherEmpty { print("equal empty") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum payload equality program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "equal payload\ndifferent payload\ndifferent case\nequal failure\nequal empty\n"
    );
}
