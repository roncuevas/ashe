use super::common::*;
use std::process::Command;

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
