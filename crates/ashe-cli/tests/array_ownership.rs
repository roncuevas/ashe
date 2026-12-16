mod common;
use common::*;
use std::process::Command;

#[test]
fn drops_owned_arrays_when_errors_are_propagated_and_caught() {
    let source = SourceFile::new(
        r#"fn fail() throws ConversionError -> Int {
    const local = [10]
    return try Int(1.5)
}
fn main() {
    const outer = [1]
    do {
        const scoped = [3]
        print(try fail())
    } catch error {
        print(outer.count)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run handled error after dropping owned arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn transfers_array_fields_before_releasing_temporary_aggregates() {
    let source = SourceFile::new(
        r#"struct Box { items: Array<Int> }
fn makeBox() -> Box { return Box(items: [10, 20]) }
fn makePair() -> (String, Array<Int>) { return ("values", [30, 40, 50]) }
fn main() {
    const items = makeBox().items
    print(items)
    print(makeBox().items.count)
    print(makePair().1.count)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run member accesses from owned aggregate temporaries");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[10, 20]\n2\n3\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn returns_heap_backed_arrays_through_functions_and_compound_values() {
    let source = SourceFile::new(
        r#"enum Packet { case values(Array<Int>) }
fn makeValues() -> Array<Int> { return [10, 20] }
fn identity<T>(value: T) -> T { return value }
fn makePacket() -> (String, Array<Int>, Packet) {
    return ("saved", identity(makeValues()), Packet.values([30, 40]))
}
fn main() {
    const (label, values, packet) = makePacket()
    print(label)
    print(values.count)
    print(values[1])
    switch packet { case .values(nested) { print(nested.count) } }
    const empty = makeEmpty()
    print(empty.count)
}
fn makeEmpty() -> Array<Int> { return [] }"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run program that returns heap-backed arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "saved\n2\n20\n2\n0\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_array_temporaries_after_reading_their_count() {
    let source = SourceFile::new(
        "fn makeValues() -> Array<Int> { return [10, 20] } fn main() { print(makeValues().count) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array count on a temporary return value");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn transfers_array_elements_before_releasing_temporary_subscript_bases() {
    let source = SourceFile::new(
        r#"fn makeGroups() -> Array<Array<Int>> { return [[10, 20], [30]] }
fn read(index: Int) -> Array<Int> {
    return makeGroups()[index]
}
fn failIndex() throws ConversionError -> Int { return try Int(1.5) }
fn readWithFailingIndex() throws ConversionError -> Int {
    return try [10][try failIndex()]
}
fn main() {
    print(read(0))
    do { print(try readWithFailingIndex()) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array subscripting from an owned temporary");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[10, 20]\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_array_temporaries_after_printing_and_interpolating_them() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> { return [4, 8] }
fn main() {
    print(makeValues())
    print("inline: \(makeValues())")
    const description = "saved: \(makeValues())"
    print(description)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run printing and interpolation of array temporaries");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[4, 8]\ninline: [4, 8]\nsaved: [4, 8]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_array_storage_when_copying_nested_value_types() {
    let source = SourceFile::new(
        r#"struct Box { items: Array<Int> }
enum Envelope { case box(Box) }
fn echo(value: Box) -> Box { return value }
fn main() {
    const original = Box(items: [10, 20])
    const alias = original
    const pair = (alias, original)
    const optional: Box? = alias
    const selected = optional ?? original
    const returned = echo(selected)
    const envelope = Envelope.box(returned)
    var replaceable = original
    replaceable = alias
    if const unwrapped = optional { print(unwrapped.items.count) } else { print(0) }
    switch envelope { case .box(value) { print(value.items.count) } }
    print(pair.0.items.count)
    print(replaceable.items.count)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array value-copy program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2\n2\n2\n2\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn drops_replaced_arrays_in_bindings_and_aggregate_fields() {
    let source = SourceFile::new(
        r#"struct Box { values: Array<Int> }
fn main() {
    var box = Box(values: [10])
    box.values = [20]
    var values = [30]
    values = [40]
    do {
        print(box.values[0])
        print(values[0])
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run assignments that replace owned arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\n40\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn preserves_optional_string_payloads_when_appending_and_detaching_arrays() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "item-\(value)" }
fn main() {
    var optionalTexts: Array<String?> = []
    optionalTexts.append(makeText(77))
    optionalTexts.append(nil)
    var originalOptionalTexts = optionalTexts
    optionalTexts[0] = makeText(78)
    print(optionalTexts)
    print(originalOptionalTexts)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array optional-string copy-on-write program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[item-78, nil]\n[item-77, nil]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn checked_access_preserves_optional_payloads_in_both_result_cases() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "item-\(value)" }
fn show(result: Result<String?, BoundsError>) {
    switch result {
        case .success(value) { print(value) }
        case .failure(error) { print(error) }
    }
}
fn main() {
    const values: Array<String?> = [makeText(81), nil]
    show(values.checkedAt(0))
    show(values.checkedAt(1))
    show(values.checkedAt(2))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run checked access for optional string elements");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "item-81\nnil\narray index out of bounds\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn checked_access_keeps_nested_payload_alive_after_source_replacement() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "item-\(value)" }
fn show(result: Result<Array<String>, BoundsError>) {
    switch result {
        case .success(value) { print(value) }
        case .failure(error) { print(error) }
    }
}
fn main() {
    var values: Array<Array<String>> = [[makeText(85)]]
    const selected = values.checkedAt(0)
    values[0] = [makeText(86)]
    show(selected)
    print(values)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run checked access with a nested payload after source replacement");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[item-85]\n[[item-86]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn checked_nested_payload_survives_function_return_and_source_replacement() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "item-\(value)" }
fn checkedNestedAt(values: Array<Array<String>>, index: Int) -> Result<Array<String>, BoundsError> {
    return values.checkedAt(index)
}
fn show(result: Result<Array<String>, BoundsError>) {
    switch result {
        case .success(value) { print(value) }
        case .failure(error) { print(error) }
    }
}
fn main() {
    var values: Array<Array<String>> = [[makeText(87)]]
    const selected = checkedNestedAt(values, 0)
    values[0] = [makeText(88)]
    show(selected)
    print(values)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run checked nested result through a function return");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[item-87]\n[[item-88]]\n"
    );
    assert!(output.stderr.is_empty());
}
