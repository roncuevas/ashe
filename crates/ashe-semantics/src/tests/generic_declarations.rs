use super::*;
use crate::InstantiationLimit;

/// Temporary CORE-3b boundary: generic structs and enums parse and resolve but
/// stop analysis with one localized diagnostic each, before any instantiation.
#[test]
fn generic_structs_and_enums_stop_analysis_with_a_localized_diagnostic() {
    let source =
        "struct Box<T> { value: T }\nenum Maybe<U> { case some(U) case none }\nfn main() {}";
    let errors = analyze_source(source).expect_err("generic declarations are not supported yet");
    let kinds: Vec<_> = errors.iter().map(|error| error.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            SemanticErrorKind::UnsupportedGenericDeclaration {
                kind: "struct",
                name: "Box".to_owned(),
            },
            SemanticErrorKind::UnsupportedGenericDeclaration {
                kind: "enum",
                name: "Maybe".to_owned(),
            },
        ]
    );
    // The diagnostic points at the declaration, not at its type parameter.
    assert_eq!(errors[0].line, 1);
    assert_eq!(errors[1].line, 2);
}

#[test]
fn duplicate_generic_declaration_parameters_are_reported_before_the_boundary() {
    let errors = analyze_source("struct Pair<T, T> { first: T, second: T } fn main() {}")
        .expect_err("generic declarations are not supported yet");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::DuplicateTypeParameter(ref name) if name == "T"
    )));
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnsupportedGenericDeclaration { kind: "struct", .. }
    )));
}

#[test]
fn non_generic_declarations_are_unaffected_by_the_boundary() {
    analyze_source(
        "struct Point { x: Int } enum Direction { case north } fn main() { const p = Point(x: 1) }",
    )
    .expect("non-generic declarations should keep analyzing");
}

/// Analyzes with the production limits and returns every diagnostic kind.
fn error_kinds(source: &str) -> Vec<SemanticErrorKind> {
    match analyze_source(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.kind).collect(),
    }
}

fn unsupported(kind: &'static str, name: &str) -> SemanticErrorKind {
    SemanticErrorKind::UnsupportedGenericDeclaration {
        kind,
        name: name.to_owned(),
    }
}

#[test]
fn generic_struct_bodies_are_validated_even_if_never_instantiated() {
    let kinds = error_kinds("struct Box<T> { value: Missing } fn main() {}");
    assert!(kinds.contains(&SemanticErrorKind::UnknownType("Missing".to_owned())));
    assert!(kinds.contains(&unsupported("struct", "Box")));
}

#[test]
fn undeclared_type_parameters_in_generic_struct_bodies_are_rejected() {
    let kinds = error_kinds("struct Box<T> { value: U } fn main() {}");
    assert!(kinds.contains(&SemanticErrorKind::UnknownType("U".to_owned())));
}

#[test]
fn generic_applications_must_match_the_declared_arity() {
    let kinds = error_kinds(
        "struct Pair<A, B> { first: A, second: B } struct Wrap<T> { pair: Pair<T> } fn main() {}",
    );
    assert!(kinds.contains(&SemanticErrorKind::GenericArgumentCount {
        declaration: "Pair".to_owned(),
        expected: 2,
        actual: 1,
    }));
}

#[test]
fn valid_generic_composition_stops_only_at_the_temporary_boundary() {
    let kinds = error_kinds(
        "struct Pair<A, B> { first: A, second: B } struct Wrap<T> { pair: Pair<T, Bool> } fn main() {}",
    );
    assert_eq!(
        kinds,
        [unsupported("struct", "Pair"), unsupported("struct", "Wrap")]
    );
}

#[test]
fn inline_self_instantiation_is_a_recursive_struct() {
    let kinds = error_kinds("struct Node<T> { next: Node<T> } fn main() {}");
    assert!(kinds.contains(&SemanticErrorKind::RecursiveStruct("Node".to_owned())));
}

#[test]
fn array_self_reference_is_indirect_and_does_not_expand() {
    let kinds = error_kinds("struct Node<T> { children: Array<Node<T>> } fn main() {}");
    assert_eq!(kinds, [unsupported("struct", "Node")]);
}

#[test]
fn unbounded_argument_nesting_hits_the_depth_limit() {
    let kinds = error_kinds(
        "struct Wrap<T> { value: T } struct Grow<T> { next: Grow<Wrap<T>> } fn main() {}",
    );
    assert!(
        kinds.contains(&SemanticErrorKind::InstantiationLimitExceeded {
            declaration: "Grow".to_owned(),
            limit: InstantiationLimit::ArgumentDepth(64),
        })
    );
}

#[test]
fn doubling_argument_growth_hits_the_substitution_budget_before_the_depth_limit() {
    // Each level doubles the argument, so the work budget ends the expansion long
    // before the nesting depth would.
    let kinds = error_kinds(
        "struct Pair<A, B> { first: A, second: B } struct Double<T> { next: Double<Pair<T, T>> } fn main() {}",
    );
    assert!(
        kinds.contains(&SemanticErrorKind::InstantiationLimitExceeded {
            declaration: "Pair".to_owned(),
            limit: InstantiationLimit::SubstitutionWork(250_000),
        })
    );
}

#[test]
fn shared_substructures_stop_at_one_work_diagnostic() {
    // Each level repeats the same argument twice. Without charging before walking
    // and cloning, the work grew without bound once the budget was spent, and each
    // visited application reported the same diagnostic.
    let mut source =
        String::from("struct Pair<A, B> { first: A, second: B } struct S0 { x: Int } ");
    let mut inner = "S0".to_owned();
    for _ in 0..16 {
        inner = format!("Pair<{inner}, {inner}>");
    }
    source.push_str(&format!(
        "struct Outer {{ a: {inner}, b: {inner} }} fn main() {{}}"
    ));
    let kinds = error_kinds(&source);
    let limits = kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
        .count();
    assert_eq!(limits, 1, "exceeded budget is reported once: {kinds:?}");
}

#[test]
fn unique_instance_limit_is_reported_once() {
    let mut source = String::from("protocol Marker {} struct Box<T: Marker> { value: T } ");
    for index in 0..1100 {
        source.push_str(&format!("struct S{index}: Marker {{ x: Int }} "));
    }
    let fields: Vec<String> = (0..1100)
        .map(|index| format!("f{index}: Box<S{index}>"))
        .collect();
    source.push_str(&format!(
        "struct Outer {{ {} }} fn main() {{}}",
        fields.join(", ")
    ));
    let kinds = error_kinds(&source);
    let limits = kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
        .count();
    assert_eq!(limits, 1, "limit is reported once per declaration");
}

#[test]
fn distinct_instances_are_limited_per_declaration() {
    let source = "struct Wrap<T> { value: T } struct Grow<T> { next: Grow<Wrap<T>> } fn main() {}";
    let program = parse(source).expect("test source should parse");
    let errors = crate::analyzer::analyze_with_unique_instance_limit(source, &program, 3)
        .expect_err("the instance limit is exceeded");
    assert!(errors.iter().any(|error| error.kind
        == SemanticErrorKind::InstantiationLimitExceeded {
            declaration: "Grow".to_owned(),
            limit: InstantiationLimit::UniqueInstances(3),
        }));
}

#[test]
fn constraints_are_checked_for_opaque_parameters() {
    let kinds = error_kinds(
        "struct Holder<T: Copyable> { value: T } struct Outer<U> { holder: Holder<U> } fn main() {}",
    );
    assert!(kinds.contains(&SemanticErrorKind::TypeDoesNotConform {
        type_: Type::TypeParameter("U".to_owned()),
        protocol: "Copyable".to_owned(),
    }));
}

#[test]
fn constraints_hold_through_substitution_when_the_parameter_is_copyable() {
    // `Array<U>` is Copyable exactly when `U` is, and `U` is Copyable here.
    let kinds = error_kinds(
        "struct Holder<T: Copyable> { value: T } struct Outer<U: Copyable> { holder: Holder<Array<U>> } fn main() {}",
    );
    assert_eq!(
        kinds,
        [
            unsupported("struct", "Holder"),
            unsupported("struct", "Outer")
        ]
    );
}

#[test]
fn constraints_fail_through_substitution_when_the_parameter_is_not_copyable() {
    let kinds = error_kinds(
        "struct Holder<T: Copyable> { value: T } struct Outer<U> { holder: Holder<Array<U>> } fn main() {}",
    );
    assert!(kinds.contains(&SemanticErrorKind::TypeDoesNotConform {
        type_: Type::Array(Box::new(Type::TypeParameter("U".to_owned()))),
        protocol: "Copyable".to_owned(),
    }));
}

#[test]
fn unsupported_conformance_of_a_generic_struct_is_reported() {
    let kinds = error_kinds("struct Box<T>: Missing { value: T } fn main() {}");
    assert!(kinds.contains(&SemanticErrorKind::UnsupportedProtocol(
        "Missing".to_owned()
    )));
}

#[test]
fn homonymous_generic_and_plain_structs_are_duplicates() {
    let kinds = error_kinds("struct Box<T> { value: T } struct Box { value: Int } fn main() {}");
    assert!(kinds.contains(&SemanticErrorKind::DuplicateStruct("Box".to_owned())));
}

#[test]
fn concrete_conformances_are_visible_to_generic_constraint_checks() {
    // The constraint sees `Plain`'s fields and `Tag`'s user conformance, which are
    // collected before generic declarations are validated.
    let kinds = error_kinds(
        "struct Plain { x: Int } protocol Marker {} struct Tag: Marker { x: Int } \
         struct Holder<T: Copyable> { value: T } struct Other<T: Marker> { value: T } \
         struct Outer { h: Holder<Plain>, o: Other<Tag> } fn main() {}",
    );
    // Only the generic declarations are reported at the boundary; no constraint fails.
    assert_eq!(
        kinds,
        [
            unsupported("struct", "Holder"),
            unsupported("struct", "Other")
        ]
    );
}

#[test]
fn generic_enums_do_not_produce_payload_diagnostics_before_the_boundary() {
    let kinds = error_kinds("enum Maybe<U> { case some(U) case none } fn main() {}");
    assert_eq!(kinds, [unsupported("enum", "Maybe")]);
}

#[test]
fn generic_applications_in_concrete_fields_are_constraint_checked() {
    let kinds = error_kinds(
        "protocol Marker {} struct Holder<T: Marker> { value: T } struct Outer { h: Holder<Int> } fn main() {}",
    );
    assert!(kinds.contains(&SemanticErrorKind::TypeDoesNotConform {
        type_: Type::Integer(crate::IntegerKind::INT),
        protocol: "Marker".to_owned(),
    }));
}

#[test]
fn generic_applications_in_enum_payloads_are_constraint_checked() {
    let kinds = error_kinds(
        "protocol Marker {} struct Holder<T: Marker> { value: T } enum Choice { case held(Holder<Int>) } fn main() {}",
    );
    assert!(kinds.contains(&SemanticErrorKind::TypeDoesNotConform {
        type_: Type::Integer(crate::IntegerKind::INT),
        protocol: "Marker".to_owned(),
    }));
}

#[test]
fn argument_depth_overflow_is_reported_once() {
    // Each level below the limit would otherwise report the same overflow again.
    let mut inner = "Int".to_owned();
    for _ in 0..100 {
        inner = format!("Box<{inner}>");
    }
    let source =
        format!("struct Box<T> {{ value: T }} struct Outer {{ f: {inner} }} fn main() {{}}");
    let kinds = error_kinds(&source);
    let limits = kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
        .count();
    assert_eq!(limits, 1, "depth overflow is reported once: {kinds:?}");
}

#[test]
fn very_deep_source_applications_report_the_limit_without_recursing() {
    // The depth is checked on the source tree before the resolver descends. The parser
    // recurses on nesting and overflows a 2 MB test thread near 2000 levels (a
    // pre-existing parser limit), so this uses 1000 levels, which parse and exceed the
    // argument depth.
    let mut inner = "Int".to_owned();
    for _ in 0..1000 {
        inner = format!("Box<{inner}>");
    }
    let source =
        format!("struct Box<T> {{ value: T }} struct Outer {{ f: {inner} }} fn main() {{}}");
    let kinds = error_kinds(&source);
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
            .count(),
        1,
        "{kinds:?}"
    );
    assert!(
        !kinds
            .iter()
            .any(|kind| matches!(kind, SemanticErrorKind::UnknownType(_))),
        "a limit must not cascade into unknown types: {kinds:?}"
    );
}

#[test]
fn exhausted_budget_stops_later_fields_of_the_same_declaration() {
    // Codex's example: the recursive field exhausts the budget, and the sibling field
    // must not substitute against the empty budget and report again.
    let kinds = error_kinds(
        "struct Pair<A, B> { first: A, second: B } struct Double<T> { next: Double<Pair<T, T>>, other: T } fn main() {}",
    );
    let limits = kinds
        .iter()
        .filter(|kind| matches!(kind, SemanticErrorKind::InstantiationLimitExceeded { .. }))
        .count();
    assert!(limits <= 2, "one report per declaration context: {kinds:?}");
}
