mod common;
use common::*;
use std::process::Command;

#[test]
fn runs_transparent_type_aliases_in_composed_type_positions() {
    let source = SourceFile::new(
        r#"typealias UserId = Identifier
typealias Identifier = Int
typealias UserIds = Array<UserId>
typealias MaybeId = UserId?
typealias UserLabel = (UserId, String)
protocol Identified { var id: UserId { get } }
struct User: Identified { id: UserId }
enum Event { case created(UserId) }
fn identity(value: UserId) -> Identifier { return value }
fn main() {
    const user = User(id: identity(42))
    const ids: UserIds = [user.id]
    const event = Event.created(user.id)
    do {
        const first = ids[0]
        const label: UserLabel = (first, "primary")
        const maybe: MaybeId = label.0
        print(maybe ?? 0)
        print(label.1)
        switch event {
        case .created(id) { print(id) }
        }
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run type alias program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\nprimary\n42\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_enum_switch_with_discarded_associated_value() {
    let source = SourceFile::new(
        r#"enum Outcome { case accepted(String, Int) case rejected }
fn main() {
    const outcome = Outcome.accepted("saved", 201)
    switch outcome {
    case .accepted(_, status) { print(status) }
    case .rejected { print("rejected") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run discarded-payload switch program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "201\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_associated_enum_payloads_and_switch_bindings() {
    let source = SourceFile::new(
        r#"struct Receipt { code: Int }
enum Outcome { case accepted(String, Receipt) case rejected(Int) case noContent }
enum Batch { case items(Array<Int>) }
fn makeMessage() -> String { print("message") return "saved" }
fn makeReceipt() -> Receipt { print("receipt") return Receipt(code: 201) }
fn makeOutcome() -> Outcome { return Outcome.accepted(makeMessage(), makeReceipt()) }
fn main() {
    const outcome = makeOutcome()
    switch outcome {
        case .accepted(message, receipt) {
            print(message)
            print(receipt.code)
        }
        case .rejected(reason) { print(reason) }
        case .noContent { print("empty") }
    }
    const batch = Batch.items([10, 20, 30])
    switch batch {
        case .items(values) { print(values.count) }
    }
    const rejected = Outcome.rejected(409)
    switch rejected {
        case .accepted(message, receipt) { print(message) }
        case .rejected(reason) { print(reason) }
        case .noContent { print("empty") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run associated enum program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "message\nreceipt\nsaved\n201\n3\n409\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn formats_enum_payloads_recursively_in_print_and_interpolation() {
    let source = SourceFile::new(
        r#"enum Detail { case values(Array<Int>, (Bool, String)) case empty }
enum Outcome { case success(Detail, String) case failure(Int) }
fn makeResult() -> Outcome {
    return Outcome.success(Detail.values([1, 2], (true, "ready")), "ok")
}
fn main() {
    print(makeResult())
    print("result=\(makeResult())")
    print(Detail.empty)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum payload formatting program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "success(values([1, 2], (true, ready)), ok)\nresult=success(values([1, 2], (true, ready)), ok)\nempty\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn formats_struct_fields_recursively_in_print_and_interpolation() {
    let source = SourceFile::new(
        r#"struct Point { x: Int, y: Int }
struct Map { label: String, origin: Point?, points: Array<Point>? }
fn makeMap(origin: Point, points: Array<Point>, label: String) -> Map {
    return Map(points: points, label: label, origin: origin)
}
fn main() {
    const origin = Point(y: 2, x: 1)
    var points = [origin, Point(y: 4, x: 3)]
    const label = "grid \(42)"
    const map = makeMap(origin, points, label)
    print(makeMap(origin, points, label))
    points.append(Point(y: 6, x: 5))
    print(origin)
    print(map)
    print("map=\(map)")
    const description = "map=\(map)"
    print(description)
    print(points)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run struct formatting program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = "Map(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\nPoint(x: 1, y: 2)\nMap(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\nmap=Map(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\nmap=Map(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\n[Point(x: 1, y: 2), Point(x: 3, y: 4), Point(x: 5, y: 6)]\n";
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_nested_tuple_patterns_in_enum_payloads() {
    let source = SourceFile::new(
        r#"enum Event { case record((String, (Int, Bool))) case empty }
fn main() {
    const event = Event.record(("order", (202, true)))
    switch event {
        case .record((name, (code, _))) { print(name) print(code) }
        case .empty { print("empty") }
    }
    const (_, retained) = (false, 7)
    print(retained)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested tuple enum pattern program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "order\n202\n7\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_struct_values_with_named_fields_and_preserves_argument_evaluation_order() {
    let source = SourceFile::new(
        r#"struct Point { x: Int, y: Int }
struct Box { point: Point }
struct Node { children: Array<Node>, value: Int }
fn makeX() -> Int { print("x") return 1 }
fn makeY() -> Int { print("y") return 2 }
fn echo(point: Point) -> Point { return point }
fn main() {
    const point = Point(y: makeY(), x: makeX())
    const copy = echo(point)
    print(copy.x)
    print(copy.y)
    var mutablePoint = Point(x: 3, y: 4)
    mutablePoint.x = 5
    const snapshot = mutablePoint
    mutablePoint.x = 8
    print(snapshot.x)
    print(mutablePoint.x)
    var box = Box(point: mutablePoint)
    box.point.y = 9
    print(box.point.y)
    const root = Node(value: 7, children: [])
    print(root.children.count)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run struct program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "y\nx\n1\n2\n5\n8\n9\n0\n"
    );
    assert!(output.stderr.is_empty());
}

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
fn specializes_generic_functions_for_distinct_argument_types() {
    let source = SourceFile::new(
        "struct Point { x: Int } fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn count<T>(values: Array<T>) -> Int { return values.count } fn countOr<T>(values: Array<T>, fallback: T) -> Int { return values.count } fn fallback<T>(value: T?, other: T) -> T { return value ?? other } fn main() { const number = identity(42) const repeated = identity(7) const label = identity(\"Ashe\") const point = identity(Point(x: 9)) const values = pair(number, label) const intCount = count([1, 2]) const stringCount = count([\"a\", \"b\", \"c\"]) const selected = fallback(nil, 11) const emptyCount = countOr([], 12) print(number) print(repeated) print(label) print(point.x) print(values.0) print(values.1) print(intCount) print(stringCount) print(selected) print(emptyCount) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run generic program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "42\n7\nAshe\n9\n42\nAshe\n2\n3\n11\n0\n"
    );
}

#[test]
fn runs_equatable_constrained_generic_functions() {
    let source = SourceFile::new(
        r#"struct Point: Equatable { x: Int }
enum Direction: Equatable { case north case south }
fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right }
fn alsoSame<U: Equatable>(left: U, right: U) -> Bool { return same(left, right) }
fn main() {
    print(alsoSame(7, 7))
    print(same("Ashe", "Swift"))
    print(same(Point(x: 3), Point(x: 3)))
    print(same(Direction.north, Direction.south))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run Equatable-constrained generic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true\nfalse\ntrue\nfalse\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_user_defined_marker_protocol_constrained_generics() {
    let source = SourceFile::new(
        r#"protocol PacketMarker {}
protocol SecondaryMarker {}
struct Message: PacketMarker, SecondaryMarker { text: String }
enum Event: PacketMarker { case delivered }
fn forward<T: PacketMarker>(value: T) -> T { return value }
fn nested<U: PacketMarker>(value: U) -> U { return forward(value) }
fn main() {
    print(nested(Message(text: "ready")).text)
    print(forward(Event.delivered))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run marker-protocol generic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ready\ndelivered\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_generics_with_composed_protocol_constraints() {
    let source = SourceFile::new(
        r#"protocol Marker {}
struct Point: Equatable, Marker { x: Int }
fn same<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right }
fn forward<U: Equatable & Marker>(left: U, right: U) -> Bool { return same(left, right) }
fn main() { print(forward(Point(x: 5), Point(x: 5))) }"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run a composed-protocol generic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_generics_that_read_protocol_properties() {
    let source = SourceFile::new(
        r#"protocol Identifiable { var id: Int { get } }
protocol Named { var name: String { get } }
struct User: Identifiable, Named { id: Int, name: String }
fn describe<T: Identifiable & Named>(value: T) -> String {
    return "\(value.id): \(value.name)"
}
fn getName<T: Named>(value: T) -> String { return value.name }
fn main() {
    const user = User(id: 42, name: "Ashe")
    print(describe(user))
    print(getName(user))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run generic protocol-property program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42: Ashe\nAshe\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_generic_calls_between_generic_functions() {
    let source = SourceFile::new(
        r#"fn identity<T>(value: T) -> T { return value }
fn select<T>(value: T, fallback: T?, unused: Array<T>) -> T { return fallback otherwise value }
fn wrap<U>(value: U) -> U { return select(identity(value), nil, []) }
fn reset<T>(value: T, recurse: Bool) { if recurse { reset(0, false) } }
fn main() {
    reset("start", true)
    print(wrap(42))
    print(wrap("Ashe"))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested generic calls");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\nAshe\n");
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
