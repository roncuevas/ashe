use super::common::*;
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
