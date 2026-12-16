mod common;
use common::*;
use std::process::Command;

#[test]
fn retains_caught_errors_returned_through_generic_functions() {
    let source = SourceFile::new(
        r#"fn identity<T>(value: T) -> T { return value }
fn failConversion(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn main() {
    do {
        print(try failConversion(1.5))
    } catch error {
        const escaped = identity(error)
        print(escaped)
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run generic error-ownership program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn returns_an_owned_string_value_from_a_shared_borrow() {
    let source = r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn returnValue(value: String) -> String { return value }
fn main() {
    const original = makeText(8)
    const returned = returnValue(original)
    print(original)
    print(returned)
}"#;
    let ast = ashe_parser::parse(source).expect("parse borrowed-return program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check borrowed-return program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower borrowed-return program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit borrowed-return program");

    assert_sanitized_execution(&llvm_ir, "value=8\nvalue=8\n");
}

#[test]
fn transfers_owned_string_arguments_and_drops_them_once() {
    let source = r#"fn consume(value: own String, count: Int) {
    print(value)
    print(count)
}

fn returnOwned(value: own String) -> String { return value }
fn forward(value: own String, shouldConsume: Bool) {
    if shouldConsume { consume(value, 0) }
}

fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn main() {
    print(returnOwned("returned \(0)"))
    forward("taken \(1)", true)
    forward("dropped \(2)", false)
    var message = "reinitialized \(3)"
    consume(message, 4)
    message = "assigned again \(5)"
    print(message)
    var pending = "pending \(6)"
    do { consume(pending, try fail()) } catch error { print(error) }
}"#;
    let ast = ashe_parser::parse(source).expect("parse owned-parameter program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check owned-parameter program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower owned-parameter program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit owned-parameter program");

    assert_sanitized_execution(
        &llvm_ir,
        "returned 0\ntaken 1\n0\nreinitialized 3\n4\nassigned again 5\nconversion error\n",
    );
}

#[test]
fn transfers_owned_aggregate_parameters_and_drops_nested_values() {
    let source = r#"struct Basket { items: Array<String> }
enum Parcel { case contents(Array<String>) }
fn makeText(value: Int) -> String { return "text=\(value)" }
fn consumeArray(value: own Array<String>) { print(value) }
fn consumeBasket(value: own Basket) { print(value) }
fn consumeTuple(value: own (String, Array<String>)) { print(value) }
fn consumeParcel(value: own Parcel) { print(value) }
fn main() {
    const values = [makeText(1)]
    const basket = Basket(items: values)
    const pair = (makeText(2), [makeText(3)])
    const parcel = Parcel.contents([makeText(4)])
    consumeArray(values)
    consumeBasket(basket)
    consumeTuple(pair)
    consumeParcel(parcel)
}"#;
    let ast = ashe_parser::parse(source).expect("parse owned-aggregate program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check owned-aggregate program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower owned-aggregate program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit owned-aggregate program");

    assert_sanitized_execution(
        &llvm_ir,
        "[text=1]\nBasket(items: [text=1])\n(text=2, [text=3])\ncontents([text=4])\n",
    );
}

#[test]
fn throws_and_catches_user_defined_enum_errors() {
    let source = SourceFile::new(
        r#"enum LookupError { case missing(Int) case invalid(String) }
fn find(id: Int) throws LookupError -> String {
    if id < 0 { throw LookupError.missing(id) }
    throw LookupError.invalid("bad id")
}
fn forward(id: Int) throws LookupError -> String { return try find(id) }
fn main() {
    do { print(try forward(-7)) } catch error { print(error) }
    do { print(try forward(3)) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run custom enum error program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "missing(-7)\ninvalid(bad id)\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn catches_payload_free_errors_and_releases_the_error_descriptor() {
    let source = SourceFile::new(
        "enum Failure { case unavailable } fn fail() throws Failure { throw Failure.unavailable } fn main() { do { try fail() } catch error { print(error) } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run payload-free error program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "unavailable\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_caught_error_when_catch_body_propagates_another_error() {
    let source = r#"fn fail(value: Float64) throws ConversionError -> Int {
    return try Int(value)
}
fn main() {
    do {
        do {
            const unreachable = try fail(1.5)
        } catch inner {
            print(inner)
            const propagated = try fail(2.5)
        }
    } catch outer {
        print(outer)
    }
}"#;
    let ast = ashe_parser::parse(source).expect("parse nested error-scope program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check nested error-scope program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower nested error-scope program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit nested error-scope program");

    assert_sanitized_execution(&llvm_ir, "conversion error\nconversion error\n");
}

#[test]
fn drops_caught_error_when_handler_returns_a_formatted_recovery_value() {
    let source = r#"fn recover() -> String {
    do {
        const value = try Int(1.5)
        return "converted: \(value)"
    } catch error {
        return "recovered: \(error)"
    }
}
fn main() { print(recover()) }"#;
    let ast = ashe_parser::parse(source).expect("parse catch-return ownership program");
    let analysis =
        ashe_semantics::analyze(source, &ast).expect("check catch-return ownership program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower catch-return ownership program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit catch-return ownership program");

    assert_sanitized_execution(&llvm_ir, "recovered: conversion error\n");
}

#[test]
fn catches_errors_from_values_inside_interpolated_string_expressions() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "text=\(value)" }
fn makeValues() -> Array<String> { return [makeText(1)] }
fn fail() throws ConversionError -> String { const ignored = try Int(1.5) return "unreachable" }
fn main() {
    do {
        const message = "prefix \(makeText(2)) \(try fail())"
        print(message)
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run string interpolation with a throwing expression");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_replaced_dynamic_strings_in_bindings_and_struct_fields() {
    let source = SourceFile::new(
        r#"struct Label { value: String }
fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    var text = makeText(0)
    text = makeText(1)
    var label = Label(value: makeText(2))
    label.value = makeText(3)
    print(text)
    print(label.value)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string replacement program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "value=1\nvalue=3\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_dynamic_strings_when_copying_bindings() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn forward(value: String) -> String { return value }
fn main() {
    const first = makeText(7)
    const alias = first
    const returned = forward(alias)
    const maybe: String? = returned
    if const visible = maybe { print(visible) }
    const values = [first, alias, returned]
    var changed = values
    changed.append(makeText(9))
    for index in 0..<1000 {
        const transient = makeText(index)
    }
    print(values)
    print(changed)
    print(makeText(11))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run string value-copy program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "value=7\n[value=7, value=7, value=7]\n[value=7, value=7, value=7, value=9]\nvalue=11\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_owned_string_arguments_when_later_argument_throws() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn combine(text: String, value: Int) -> String { return text }
fn main() {
    do { print(try combine(makeText(7), fail())) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run call with a string argument before a throwing argument");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_earlier_owned_call_arguments_when_a_later_argument_throws() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> { return [10, 20] }
fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn combine(values: Array<Int>, value: Int) -> Int { return value }
fn main() {
    do { print(try combine(makeValues(), fail())) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run call with a throwing later argument");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn cleans_up_owned_enum_payloads_when_a_later_payload_throws() {
    let source = SourceFile::new(
        r#"enum Packet { case contents(Array<Int>, Int) }
fn fail(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn main() {
    do {
        const packet = Packet.contents([10, 20], try fail(1.5))
        print(packet)
    } catch error { print(error) }
    print("continued")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum construction with a throwing later payload");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\ncontinued\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_discarded_arrays_in_tuple_and_enum_payload_patterns() {
    let source = SourceFile::new(
        r#"enum Packet { case pair(Array<Int>, (Array<Int>, Int)) }
fn makePair() -> (Array<Int>, Array<Int>) { return ([1, 2], [3, 4]) }
fn main() {
    const (_, retained) = makePair()
    print(retained)
    const packet = Packet.pair([5], ([6, 7], 8))
    switch packet {
        case .pair(_, (_, count)) { print(count) }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run tuple and enum destructuring with discarded arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[3, 4]\n8\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn destructures_dynamic_string_tuples_without_consuming_a_borrowed_source() {
    let source = SourceFile::new(
        r#"fn makePair() -> (String, (String, String)) {
    return ("head=\(1)", ("middle=\(2)", "tail=\(3)"))
}
fn inspect(pair: (String, (String, String))) {
    const (head, (middle, _)) = pair
    print(head)
    print(middle)
}
fn main() {
    const pair = makePair()
    inspect(pair)
    print(pair)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string tuple destructuring program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "head=1\nmiddle=2\n(head=1, (middle=2, tail=3))\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_owned_values_built_before_later_aggregate_elements_throw() {
    let source = SourceFile::new(
        r#"struct Pair { first: Array<Int>, second: Array<Int> }
enum Packet { case pair(Array<Int>, Array<Int>) }
fn makeNested() -> Array<Array<Int>> { return [[9]] }
fn fail() throws ConversionError -> Array<Int> { const ignored = try Int(1.5) return [] }
fn main() {
    do { const value = [[1], try fail()] } catch error { print(error) }
    do { const value = ([1], try fail()) } catch error { print(error) }
    do { const value = Pair(first: [1], second: try fail()) } catch error { print(error) }
    do { const value = Packet.pair([1], try fail()) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run aggregates whose later values throw");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n".repeat(4)
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_owned_arrays_in_optional_and_enum_control_flow() {
    let source = SourceFile::new(
        r#"enum Payload {
    case empty
    case values(Array<Int>)
}
fn makeValues() -> Array<Int>? { return [1, 2] }
fn makeNone() -> Array<Int>? { return nil }
fn makePayload() -> Payload { return Payload.values([3, 4]) }
fn main() {
    const coalesced = makeValues() ?? [9]
    print(coalesced)
    if const values = makeValues() { print(values) }
    if const absent = makeNone() { print(absent) } else { print("none") }
    print(makePayload())
    switch makePayload() {
        case .empty { print("empty") }
        case _ { print("payload") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run optional and enum ownership branches");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[1, 2]\n[1, 2]\nnone\nvalues([3, 4])\npayload\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_returned_local_arrays_before_dropping_the_callee_scope() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> {
    const values = [10, 20]
    return values
}
fn main() {
    const values = makeValues()
    print(values[1])
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run function returning its owned local array");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn mutable_borrows_update_caller_values_and_array_storage() {
    let source = r#"struct Counter { value: Int }
struct Label { text: String }
fn makeLabelText(value: Int) -> String { return "value=\(value)" }
fn increment(counter: borrow mutable Counter) {
    counter.value = counter.value + 1
}
fn relay(counter: borrow mutable Counter) {
    increment(counter)
}
fn touch<T>(value: borrow mutable T) {}
fn genericRelay<T>(value: borrow mutable T) {
    touch(value)
}
fn append(values: borrow mutable Array<Int>) {
    values.append(2)
}
fn update(label: borrow mutable Label) {
    label.text = makeLabelText(2)
}
fn duplicate(label: borrow mutable Label) -> Label {
    return label
}
fn main() {
    var counter = Counter(value: 40)
    var values = [1]
    var label = Label(text: makeLabelText(1))
    increment(counter)
    relay(counter)
    genericRelay(counter)
    append(values)
    update(label)
    const duplicateLabel = duplicate(label)
    print(counter.value)
    print(values)
    print(label.text)
    print(duplicateLabel.text)
}"#;
    let ast = ashe_parser::parse(source).expect("parse mutable-borrow program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check mutable-borrow program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower mutable-borrow program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit mutable-borrow program");

    assert_sanitized_execution(&llvm_ir, "42\n[1, 2]\nvalue=2\nvalue=2\n");
}

#[test]
fn copy_parameters_preserve_callers_and_drop_independent_cow_values() {
    let source = r#"struct Basket { items: Array<String> }
enum Parcel { case contents(Array<String>) }
fn makeText(value: Int) -> String { return "text=\(value)" }
fn appendCopy(values: copy Array<String>) {
    values.append(makeText(2))
}
fn mutateWithCopy(values: borrow mutable Array<String>, snapshot: copy Array<String>) {
    values.append(makeText(7))
    print(snapshot)
}
fn editCopy(basket: copy Basket) {
    basket.items = [makeText(3)]
}
fn duplicate<T: Copyable>(value: copy T) -> T {
    return value
}
fn replaceCopy(value: copy String) -> String {
    value = "replacement"
    return value
}
fn moveCopyIntoOwner(value: copy String) -> String {
    return consumeOwned(value)
}
fn consumeOwned(value: own String) -> String { return value }
fn consumeOwnedUnit(value: own String) {}
fn maybeMoveCopy(value: copy String, shouldMove: Bool) {
    if shouldMove { consumeOwnedUnit(value) }
}
fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn consumeCopy(value: copy String, count: Int) {}
fn failAfterCopy(value: copy String) throws ConversionError {
    const converted = try Int(1.5)
}
fn main() {
    var values = [makeText(1)]
    const basket = Basket(items: values)
    const original = makeText(4)
    const copied = duplicate(original)
    const copiedScalar = duplicate(42)
    const pair = duplicate((values, original))
    const maybeOriginal: String? = original
    const maybeCopy = duplicate(maybeOriginal)
    const parcel = Parcel.contents(values)
    const copiedParcel = duplicate(parcel)
    const replaced = replaceCopy(original)
    const moved = moveCopyIntoOwner(original)
    mutateWithCopy(values, values)
    maybeMoveCopy(original, true)
    maybeMoveCopy(original, false)
    do {
        consumeCopy(original, try fail())
    } catch error {
        print(error)
    }
    do {
        try failAfterCopy(original)
    } catch error {
        print(error)
    }
    appendCopy(values)
    editCopy(basket)
    print(values)
    print(basket.items)
    print(original)
    print(copied)
    print(replaced)
    print(moved)
    print(pair)
    print(maybeCopy)
    print(copiedParcel)
    print(copiedScalar)
}"#;
    let ast = ashe_parser::parse(source).expect("parse copy-parameter program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check copy-parameter program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower copy-parameter program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit copy-parameter program");

    assert_sanitized_execution(
        &llvm_ir,
        "[text=1]\nconversion error\nconversion error\n[text=1, text=7]\n[text=1]\ntext=4\ntext=4\nreplacement\ntext=4\n([text=1], text=4)\ntext=4\ncontents([text=1])\n42\n",
    );
}
