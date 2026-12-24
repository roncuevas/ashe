use super::*;
use crate::IntegerKind;

#[test]
fn checks_struct_fields_initialization_and_member_types() {
    let source = "struct Point { x: Int, y: Int } struct Box { point: Point } fn echo(point: Point) -> Point { return point } fn main() { const point = Point(y: 2, x: 1) const copied = echo(point) const x: Int = copied.x var mutablePoint = Point(x: 3, y: 4) mutablePoint.x = 5 var box = Box(point: mutablePoint) box.point.y = 6 }";
    let program = parse(source).expect("struct program should parse");
    let analysis = analyze(source, &program).expect("struct program should type check");
    let Statement::Binding(point) = &program.functions[1].body.statements[0] else {
        panic!("expected point binding");
    };
    assert_eq!(
        analysis.type_of(&point.initializer),
        Some(Type::Struct("Point".into()))
    );
    let Statement::Binding(copied) = &program.functions[1].body.statements[1] else {
        panic!("expected returned struct binding");
    };
    let Statement::Binding(x) = &program.functions[1].body.statements[2] else {
        panic!("expected field binding");
    };
    assert_eq!(
        analysis.type_of(&copied.initializer),
        Some(Type::Struct("Point".into()))
    );
    assert_eq!(
        analysis.type_of(&x.initializer),
        Some(Type::Integer(IntegerKind::INT))
    );
}

#[test]
fn compares_structs_when_all_fields_are_comparable() {
    analyze_source(
        "enum Direction { case north case south } struct Point { x: Int, label: String } struct Place { point: Point, direction: Direction } fn main() { const a = Place(point: Point(x: 1, label: \"home\"), direction: Direction.north) const b = a == a }",
    )
    .expect("comparable fields and nested structs should support equality");

    let errors = analyze_source(
        "struct Box { values: Array<Int> } fn main() { const a = Box(values: [1]) const same = a == a }",
    )
    .expect_err("a struct with a non-comparable field must remain non-comparable");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
    );

    analyze_source(
        "enum Outcome { case success(String, Int) case failure(Int) } fn main() { const first = Outcome.success(\"ok\", 1) const second = Outcome.failure(1) const same = first == first const different = first != second }",
    )
    .expect("enums with comparable payloads should support equality");

    let errors = analyze_source(
        "enum Batch { case values(Array<Int>) case empty } fn main() { const first = Batch.values([1]) const same = first == first }",
    )
    .expect_err("enum payloads must all be comparable before equality is allowed");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
    );

    analyze_source(
        "fn main() { const first: Int? = nil const second: Int? = 1 const same: Int? = 1 const equal = first == first const samePayload = second == same }",
    )
    .expect("optionals of comparable values should support equality");

    let errors = analyze_source(
        "fn main() { const first: Array<Int>? = nil const second: Array<Int>? = nil const equal = first == second }",
    )
    .expect_err("optionals of non-comparable values must remain non-comparable");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
    );
}

#[test]
fn enforces_mutable_roots_for_aggregate_member_assignments() {
    let cases = [
        (
            "struct Point { x: Int } fn main() { const point = Point(x: 1) point.x = 2 }",
            SemanticErrorKind::ImmutableAssignment("point".into()),
        ),
        (
            "struct Point { x: Int } fn change(point: Point) { point.x = 2 } fn main() {}",
            SemanticErrorKind::ImmutableAssignment("point".into()),
        ),
        (
            "struct Point { x: Int } fn main() { var point = Point(x: 1) point.x = true }",
            SemanticErrorKind::TypeMismatch {
                expected: Type::Integer(IntegerKind::INT),
                actual: Type::Bool,
            },
        ),
        (
            "fn main() { var values = [1] values.count = 2 }",
            SemanticErrorKind::InvalidAssignmentTarget,
        ),
        (
            "fn main() { const pair = (1, 2) pair.0 = 3 }",
            SemanticErrorKind::ImmutableAssignment("pair".into()),
        ),
        (
            "fn change(pair: (Int, Int)) { pair.0 = 3 } fn main() {}",
            SemanticErrorKind::ImmutableAssignment("pair".into()),
        ),
        (
            "fn main() { var pair = (1, 2) pair.0 = true }",
            SemanticErrorKind::TypeMismatch {
                expected: Type::Integer(IntegerKind::INT),
                actual: Type::Bool,
            },
        ),
        (
            "struct Point { x: Int } fn main() { Point(x: 1).x = 2 }",
            SemanticErrorKind::InvalidAssignmentTarget,
        ),
    ];
    for (source, expected) in cases {
        let errors = analyze_source(source).expect_err("invalid assignment should fail");
        assert!(
            errors.iter().any(|error| error.kind == expected),
            "{source}"
        );
    }
}

#[test]
fn checks_tuple_member_assignment_types_and_nested_aggregate_paths() {
    analyze_source(
        "struct Point { x: Int } struct Box { point: Point, pair: (Int, Int) } fn main() { var pair = ((1, 2), 3) pair.0.1 = 4 var box = Box(point: Point(x: 5), pair: (6, 7)) box.pair.0 = 8 var values = (box, Point(x: 9)) values.0.point.x = 10 values.1.x = 11 }",
    )
    .expect("tuple and struct paths rooted in mutable bindings should type check");
}

#[test]
fn tuple_patterns_bind_mutability_and_suppress_cascading_inference_errors() {
    analyze_source(
        "fn main() { var (left, (middle, right)) = (1, (2, 3)) left = 4 middle = 5 right = 6 print((left, (middle, right))) }",
    )
    .expect("all names in a mutable tuple pattern should be mutable");

    let errors = analyze_source("fn main() { const (left, right) = nil print(left) }")
        .expect_err("nil needs an explicit optional type");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].kind, SemanticErrorKind::CannotInferNil);
}

#[test]
fn rejects_invalid_struct_definitions_and_initializers() {
    let cases = [
        (
            "struct Point { x: Int, x: Int } fn main() {}",
            SemanticErrorKind::DuplicateStructField("x".into()),
        ),
        (
            "struct Point { x: Int } fn main() { const p = Point(x: 1, x: 2) }",
            SemanticErrorKind::DuplicateStructInitializerField("x".into()),
        ),
        (
            "struct Point { x: Int, y: Int } fn main() { const p = Point(x: 1) }",
            SemanticErrorKind::MissingStructFields(vec!["y".into()]),
        ),
        (
            "struct Point { x: Int } fn main() { const p = Point(z: 1) }",
            SemanticErrorKind::UnknownStructField {
                struct_name: "Point".into(),
                field_name: "z".into(),
            },
        ),
        (
            "struct Point { x: Int } fn main() { const p = Point(x: true) }",
            SemanticErrorKind::TypeMismatch {
                expected: Type::Integer(IntegerKind::INT),
                actual: Type::Bool,
            },
        ),
        (
            "struct Node { next: Node? } fn main() {}",
            SemanticErrorKind::RecursiveStruct("Node".into()),
        ),
        (
            "struct Point { x: Int } struct Point { y: Int } fn main() {}",
            SemanticErrorKind::DuplicateStruct("Point".into()),
        ),
    ];
    for (source, expected) in cases {
        let errors = analyze_source(source).expect_err("invalid struct should fail");
        assert!(
            errors.iter().any(|error| error.kind == expected),
            "{source}"
        );
    }
}

#[test]
fn checks_user_enum_errors_for_throw_propagation_and_catch() {
    analyze_source(
        "enum Failure { case invalid(Int) } fn fail() throws Failure -> Int { throw Failure.invalid(42) } fn relay() throws Failure -> Int { return try fail() } fn main() { do { const value = try relay() print(value) } catch error { print(error) } }",
    )
    .expect("enum errors should be thrown, propagated, and caught by type");

    let mismatch = analyze_source(
        "enum First { case failed } enum Second { case failed } fn fail() throws First { throw Second.failed } fn main() {}",
    )
    .expect_err("a function cannot throw an undeclared error type");
    assert!(mismatch.iter().any(|error| {
        error.kind == SemanticErrorKind::UnhandledError(Type::Enum("Second".into()))
    }));

    let non_enum =
        analyze_source("fn fail() throws BoundsError { throw \"not an error enum\" } fn main() {}")
            .expect_err("only enum values are valid user-thrown errors");
    assert!(
        non_enum
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::UnsupportedThrownType(Type::String) })
    );

    let leaked_catch = analyze_source(
        "fn fail() throws DivisionError -> Int { return try (1 / 0) } fn main() { do { const value = try fail() } catch error {} const value = try fail() }",
    )
    .expect_err("a catch must not handle errors outside its block");
    assert!(
        leaked_catch
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::UnhandledError(Type::DivisionError) })
    );
}

#[test]
fn checks_enum_construction_and_switch_exhaustiveness() {
    analyze_source("enum Direction { case north case south } fn direction() -> Direction { switch Direction.north { case .north: return Direction.south  case .south: return Direction.north  } } fn main() { const selected: Direction = Direction.north switch selected { case .north: case .south: } }")
        .expect("valid exhaustive enum switches should type check");

    let missing = analyze_source("enum Direction { case north case south } fn main() { switch Direction.north { case .north: } }")
        .expect_err("switch must cover each enum case");
    assert!(missing.iter().any(|error| matches!(error.kind, SemanticErrorKind::MissingSwitchCases(ref cases) if cases == &["south"])), "{missing:?}");

    let duplicate = analyze_source("enum Direction { case north case south } fn main() { switch Direction.north { case .north: case .north: case .south: } }")
        .expect_err("duplicate branches should be rejected");
    assert!(duplicate.iter().any(|error| matches!(error.kind, SemanticErrorKind::DuplicateSwitchCase(ref name) if name == "north")));

    let wrong_type = analyze_source("fn main() { switch 1 { case .north: } }")
        .expect_err("switch should require enum values");
    assert!(wrong_type.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::SwitchRequiresEnum(Type::Integer(IntegerKind::INT))
    )));

    let unknown_case = analyze_source(
        "enum Direction { case north } fn main() { const direction = Direction.west }",
    )
    .expect_err("enum construction should reject unknown cases");
    assert!(unknown_case.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnknownEnumCase { ref enum_name, ref case_name }
            if enum_name == "Direction" && case_name == "west"
    )));

    let duplicate_declaration =
        analyze_source("enum Direction { case north case north } fn main() {}")
            .expect_err("duplicate enum cases should be rejected");
    assert!(duplicate_declaration.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::DuplicateEnumCase(ref name) if name == "north"
    )));
}

#[test]
fn checks_associated_enum_payload_types_bindings_and_layout() {
    analyze_source(
        "enum Outcome { case success(String) case failed(Int) case idle } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value): print(value)  case .failed(code): print(code)  case .idle: } }",
    )
    .expect("payload values and switch bindings should type check");

    let wrong_type = analyze_source(
        "enum Outcome { case success(String) } fn main() { const result = Outcome.success(1) }",
    )
    .expect_err("payload types should be checked");
    assert!(
        wrong_type
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }))
    );

    let wrong_arity = analyze_source(
        "enum Outcome { case success(String, Int) } fn main() { const result = Outcome.success(\"ok\") }",
    )
    .expect_err("constructor payload arity should be checked");
    assert!(
        wrong_arity
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::EnumPayloadArity { .. }))
    );

    let missing_binding = analyze_source(
        "enum Outcome { case success(String) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success: } }",
    )
    .expect_err("payload patterns should bind each associated value");
    assert!(
        missing_binding
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::EnumPayloadArity { .. }))
    );

    analyze_source(
        "enum Outcome { case success(String, Int) } fn main() { const result = Outcome.success(\"ok\", 200) switch result { case .success(_, status): print(status)  } }",
    )
    .expect("wildcard payload pattern should discard exactly one value");

    analyze_source(
        "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))): print(name) print(count)  case .empty: } }",
    )
    .expect("nested tuple payload patterns should bind immutable values");

    let wrong_tuple_arity = analyze_source(
        "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, flag, other))): case .empty: } }",
    )
    .expect_err("nested tuple patterns must match their payload type");
    assert!(
        wrong_tuple_arity
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::TuplePatternArity { .. }))
    );

    analyze_source("fn main() { const (_, retained) = (false, 7) print(retained) }")
        .expect("tuple binding wildcards should discard a value without binding a name");

    let immutable_binding = analyze_source(
        "enum Outcome { case success(Int) } fn main() { const result = Outcome.success(1) switch result { case .success(value): value = 2  } }",
    )
    .expect_err("enum payload bindings should be immutable");
    assert!(
        immutable_binding
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ImmutableAssignment(_)))
    );

    let immutable_nested_binding = analyze_source(
        "enum Event { case record((String, (Int, Bool))) } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))): count = 4  } }",
    )
    .expect_err("nested tuple payload bindings should be immutable");
    assert!(immutable_nested_binding.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::ImmutableAssignment(ref name) if name == "count"
    )));

    let recursive_enum = analyze_source("enum Node { case end case next(Node) } fn main() {}")
        .expect_err("inline recursive enums should be rejected");
    assert!(recursive_enum.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::RecursiveValueType(ref name) if name == "Node"
    )));

    let recursive_struct_enum =
        analyze_source("struct Box { item: Maybe } enum Maybe { case value(Box) } fn main() {}")
            .expect_err("indirect enum and struct recursion should be rejected");
    assert!(recursive_struct_enum.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::RecursiveStruct(ref name) if name == "Box"
    )));

    analyze_source(
        "enum Container { case values(Array<Int>) } fn make() -> Container { return Container.values([1]) } fn main() {}",
    )
    .expect("heap-backed array payloads may escape in enum values");
}
