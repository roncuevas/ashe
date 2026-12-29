use super::*;
use crate::IntegerKind;

#[test]
fn infers_expression_body_return_types_through_forward_and_generic_calls() {
    let source = "fn forward(value: Int) = later(value) fn later(value: Int) = value fn identity<T>(value: T) = value fn wrapped<U>(value: U) = identity(value) fn main() { const number: Int = forward(4) const text: String = wrapped(\"Ashe\") print(number) print(text) }";
    let analysis = analyze_source(source).expect("expression body types should infer");
    assert_eq!(
        analysis.inferred_function_returns.get("forward"),
        Some(&Type::Integer(IntegerKind::INT))
    );
    assert_eq!(
        analysis.inferred_function_returns.get("identity"),
        Some(&Type::TypeParameter("T".into()))
    );
    assert_eq!(
        analysis.inferred_function_returns.get("wrapped"),
        Some(&Type::TypeParameter("U".into()))
    );
    assert_eq!(analysis.generic_instances.len(), 2);
}

#[test]
fn infers_and_records_concrete_generic_function_instances() {
    let source = "fn identity<T>(value: T) -> T { return value } fn main() { const first: Int = identity(42) const second: Int = identity(7) const text: String = identity(\"Ashe\") print(first) print(second) print(text) }";
    let analysis = analyze_source(source).expect("generic calls should type check");
    assert_eq!(analysis.generic_instances.len(), 2);
    assert_eq!(
        analysis.generic_instances[0].type_arguments,
        vec![Type::Integer(IntegerKind::INT)]
    );
    assert_eq!(
        analysis.generic_instances[1].type_arguments,
        vec![Type::String]
    );
    assert!(
        analysis
            .generic_call_targets
            .values()
            .any(|name| { name == &analysis.generic_instances[0].specialized_name })
    );
}

#[test]
fn checks_equatable_constraints_in_generic_bodies_and_calls() {
    let source = "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn alsoSame<U: Equatable>(left: U, right: U) -> Bool { return same(left, right) } fn main() { const scalar = alsoSame(1, 2) const text = same(\"a\", \"b\") }";
    let analysis =
        analyze_source(source).expect("Equatable-constrained generic functions should specialize");
    assert_eq!(analysis.generic_instances.len(), 3);

    let errors = analyze_source(
        "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() { const result = same([1], [1]) }",
    )
    .expect_err("arrays do not currently support equality");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
            if protocol == "Equatable"
    )));

    let errors = analyze_source(
        "fn same<T: Printable>(left: T, right: T) -> Bool { return true } fn main() {}",
    )
    .expect_err("unknown protocol constraints must not be silently accepted");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnsupportedTypeParameterConstraint(ref name)
            if name == "Printable"
    )));
}

#[test]
fn requires_explicit_equatable_conformance_for_user_types_in_generics() {
    analyze_source(
        "struct Point: Equatable { x: Int } fn same<T: Equatable>(a: T, b: T) -> Bool { return a == b } fn main() { const result = same(Point(x: 1), Point(x: 1)) }",
    )
    .expect("an explicitly Equatable struct should satisfy a generic constraint");

    let errors = analyze_source(
        "struct Point { x: Int } fn same<T: Equatable>(a: T, b: T) -> Bool { return a == b } fn main() { const result = same(Point(x: 1), Point(x: 1)) }",
    )
    .expect_err("structural equality alone must not imply protocol conformance");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeDoesNotConform {
            type_: Type::Struct(ref name),
            ref protocol,
        } if name == "Point" && protocol == "Equatable"
    )));

    let errors = analyze_source("struct Box: Equatable { value: Array<Int> } fn main() {}")
        .expect_err("a type with a non-comparable field cannot conform to Equatable");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeDoesNotConform {
            type_: Type::Struct(ref name),
            ref protocol,
        } if name == "Box" && protocol == "Equatable"
    )));
}

#[test]
fn checks_user_defined_marker_protocol_conformance_and_generic_constraints() {
    analyze_source(
        "protocol PacketMarker {} struct Message: PacketMarker { text: String } fn forward<T: PacketMarker>(value: T) -> T { return value } fn nested<U: PacketMarker>(value: U) -> U { return forward(value) } fn main() { const message = nested(Message(text: \"ok\")) }",
    )
    .expect("declared marker protocol should constrain generic functions");

    let errors = analyze_source(
        "protocol PacketMarker {} struct Message { text: String } fn forward<T: PacketMarker>(value: T) -> T { return value } fn main() { const message = forward(Message(text: \"ok\")) }",
    )
    .expect_err("nominal types must explicitly conform to marker protocols");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
            if protocol == "PacketMarker"
    )));

    let errors = analyze_source("protocol PacketMarker {} protocol PacketMarker {} fn main() {}")
        .expect_err("protocol declarations must be unique");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::DuplicateProtocolDeclaration(ref name) if name == "PacketMarker"
    )));
}

#[test]
fn checks_every_constraint_in_a_protocol_composition() {
    analyze_source(
        "protocol Marker {} struct Point: Equatable, Marker { x: Int } fn same<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn forward<U: Equatable & Marker>(left: U, right: U) -> Bool { return same(left, right) } fn main() { const result = forward(Point(x: 1), Point(x: 1)) }",
    )
    .expect("a type satisfying every composed constraint should be accepted");

    let errors = analyze_source(
        "protocol Marker {} struct Point: Equatable { x: Int } fn accept<T: Equatable & Marker>(value: T) -> T { return value } fn main() { const value = accept(Point(x: 1)) }",
    )
    .expect_err("missing one composed conformance must be rejected");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
            if protocol == "Marker"
    )));

    let errors = analyze_source(
        "protocol Marker {} fn same<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn onlyEquatable<U: Equatable>(value: U) -> Bool { return same(value, value) } fn main() {}",
    )
    .expect_err("a generic caller must carry every callee constraint");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
            if protocol == "Marker"
    )));

    let errors = analyze_source(
        "protocol Marker {} fn accept<T: Marker & Marker>(value: T) -> T { return value } fn main() {}",
    )
    .expect_err("duplicate constraints must be rejected");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::DuplicateProtocolConstraint(ref name) if name == "Marker"
    )));
}

#[test]
fn checks_protocol_property_requirements_and_generic_reads() {
    analyze_source(
        "protocol Identifiable { var id: Int { get } } struct User: Identifiable { id: Int } fn getID<T: Identifiable>(value: T) -> Int { return value.id } fn main() { const id = getID(User(id: 7)) }",
    )
    .expect("matching stored fields should satisfy get-only protocol requirements");

    for source in [
        "protocol Identifiable { var id: Int { get } } struct User: Identifiable { name: String } fn main() {}",
        "protocol Identifiable { var id: Int { get } } enum User: Identifiable { case empty } fn main() {}",
    ] {
        let errors = analyze_source(source)
            .expect_err("missing protocol properties must reject conformance");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
                if protocol == "Identifiable"
        )));
    }

    let errors = analyze_source(
        "protocol Identifiable { var id: Int { get } } fn getID<T: Identifiable>(value: T) -> String { return value.id } fn main() {}",
    )
    .expect_err("generic property reads must preserve the required type");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::String,
            actual: Type::Integer(IntegerKind::INT)
        }
    )));

    let errors = analyze_source(
        "protocol Identifiable { var id: Int { get } } fn read<T: Identifiable>(value: T) -> Int { return value.name } fn main() {}",
    )
    .expect_err("generic code cannot read an undeclared protocol property");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnknownProtocolProperty { ref property, .. }
            if property == "name"
    )));

    let errors = analyze_source(
        "protocol Left { var value: Int { get } } protocol Right { var value: String { get } } fn read<T: Left & Right>(item: T) -> Int { return item.value } fn main() {}",
    )
    .expect_err("composed protocols cannot require conflicting property types");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::ConflictingProtocolProperty(ref property) if property == "value"
    )));

    let errors = analyze_source(
        "protocol Identifiable { var id: Int { get } var id: Int { get } } fn main() {}",
    )
    .expect_err("a protocol cannot repeat a property requirement");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::DuplicateProtocolProperty(ref property) if property == "id"
    )));
}

#[test]
fn rejects_ambiguous_or_incompatible_generic_arguments() {
    let ambiguous =
        analyze_source("fn make<T>() -> T { return nil } fn main() { const value = make() }")
            .expect_err("unused generic type parameter cannot be inferred");
    assert!(
        ambiguous
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::CannotInferTypeParameter("T".into()) })
    );

    let incompatible = analyze_source(
        "fn same<T>(left: T, right: T) -> T { return left } fn main() { const value = same(1, \"two\") }",
    )
    .expect_err("one type parameter cannot infer two different types");
    assert!(
        incompatible
            .iter()
            .any(|error| { matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }) })
    );

    let nested = analyze_source(
        "fn identity<T>(value: T) -> T { return value } fn wrap<U>(value: U) -> U { return identity(value) } fn main() { const value = wrap(42) }",
    )
    .expect("generic calls should expand through concrete instantiations");
    assert_eq!(nested.generic_instances.len(), 2);
    let wrapper = nested
        .generic_instances
        .iter()
        .find(|instance| instance.function_name == "wrap")
        .expect("wrapper specialization exists");
    let identity = nested
        .generic_instances
        .iter()
        .find(|instance| instance.function_name == "identity")
        .expect("nested identity specialization exists");
    assert_eq!(
        nested.specialized_generic_call_targets.values().next(),
        Some(&identity.specialized_name)
    );
    assert_ne!(wrapper.specialized_name, identity.specialized_name);

    let repeated =
        analyze_source("fn repeat<T>(value: T) { repeat(value) } fn main() { repeat(1) }")
            .expect("same-type recursive specialization is finite");
    assert_eq!(repeated.generic_instances.len(), 1);
    assert_eq!(
        repeated.specialized_generic_call_targets.values().next(),
        Some(&repeated.generic_instances[0].specialized_name)
    );

    let finite_change =
        analyze_source("fn reset<T>(value: T) { reset(0) } fn main() { reset(\"start\") }")
            .expect("a type-changing recursion that reaches a fixed type is finite");
    assert_eq!(finite_change.generic_instances.len(), 2);
    assert_eq!(
        finite_change
            .generic_instances
            .iter()
            .map(|instance| instance.type_arguments.clone())
            .collect::<Vec<_>>(),
        [vec![Type::String], vec![Type::Integer(IntegerKind::INT)]]
    );

    let finite_aggregate_change =
        analyze_source("fn fixed<T>(value: T) { fixed([0]) } fn main() { fixed(1) }")
            .expect("constant aggregate recursion reaches a finite specialization");
    assert_eq!(finite_aggregate_change.generic_instances.len(), 2);

    let changing =
        analyze_source(
            "fn grow<T>(value: T) { advance(value) } fn advance<U>(value: U) { grow((value, 0)) } fn main() { grow(1) }",
        )
        .expect_err("mutual type-growing recursion cannot be monomorphized finitely");
    assert!(changing.iter().any(|error| {
        error.kind == SemanticErrorKind::RecursiveGenericInstantiation("grow".into())
    }));
}

#[test]
fn expands_nested_generic_calls_deterministically_in_source_order() {
    let source = "fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn wrap<U>(value: U) -> U { const first = identity(value) const second = pair(first, 0) return identity(second.0) } fn main() { print(wrap(\"Ashe\")) }";
    let first = analyze_source(source).expect("generic call graph should specialize");
    let second = analyze_source(source).expect("repeated analysis should specialize");

    assert_eq!(first.generic_instances, second.generic_instances);
    assert_eq!(first.generic_instances.len(), 3);
    assert_eq!(
        first
            .generic_instances
            .iter()
            .map(|instance| instance.function_name.as_str())
            .collect::<Vec<_>>(),
        ["wrap", "identity", "pair"]
    );
}

#[test]
fn generic_index_promotion_preserves_order_and_reuses_existing_specializations() {
    use std::fmt::Write as _;

    let mut source = String::new();
    for index in 0..65 {
        writeln!(source, "struct Value_{index} {{ value: Int }}").unwrap();
    }
    source.push_str("fn identity<T>(value: T) -> T { return value }\nfn main() {\n");
    for index in 0..65 {
        writeln!(
            source,
            "const result_{index} = identity(Value_{index}(value: {index}))"
        )
        .unwrap();
    }
    source.push_str("const repeated = identity(Value_0(value: 0))\n}\n");

    let analysis = analyze_source(&source).expect("generic specializations should analyze");
    assert_eq!(analysis.generic_instances.len(), 65);
    let mut names = std::collections::HashSet::new();
    for instance in &analysis.generic_instances {
        assert_eq!(instance.function_name, "identity");
        let digest = instance
            .specialized_name
            .strip_prefix("identity$ashe$")
            .expect("specialized name is the function name and a digest");
        assert_eq!(
            digest.len(),
            32,
            "digest names do not depend on discovery order"
        );
        assert!(
            names.insert(instance.specialized_name.clone()),
            "names are unique"
        );
    }
}

#[test]
fn checks_mixed_argument_labels_before_generic_type_inference() {
    let valid = "fn same<T: Equatable>(lhs left: T, _ right: T) -> Bool { return left == right } fn main() { print(same(lhs: 1, 1)) }";
    analyze_source(valid).expect("labeled generic calls should infer types");

    let invalid = "fn same<T: Equatable>(lhs left: T, rhs right: T) -> Bool { return left == right } fn main() { print(same(1, rhs: 1)) }";
    let errors = analyze_source(invalid).expect_err("required label should be diagnosed");
    let label_error = errors
        .iter()
        .find(|error| matches!(error.kind, SemanticErrorKind::ArgumentLabel { .. }))
        .expect("missing argument label diagnostic");
    assert!(matches!(
        label_error.kind,
        SemanticErrorKind::ArgumentLabel {
            index: 0,
            expected: Some(ref expected),
            actual: None,
            ..
        } if expected == "lhs"
    ));
    assert_eq!(label_error.column, invalid.find("same(1").unwrap() + 6);

    let out_of_order =
        "fn place(from source: Int, to destination: Int) {} fn main() { place(to: 1, from: 2) }";
    let errors = analyze_source(out_of_order).expect_err("labels must follow declaration order");
    assert_eq!(
        errors
            .iter()
            .filter(|error| matches!(error.kind, SemanticErrorKind::ArgumentLabel { .. }))
            .count(),
        2
    );

    let unexpected = analyze_source("fn show(value: Int) {} fn main() { show(named: 1) }")
        .expect_err("unlabeled parameters reject external labels");
    assert!(unexpected.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::ArgumentLabel {
            expected: None,
            actual: Some(ref actual),
            ..
        } if actual == "named"
    )));
}
