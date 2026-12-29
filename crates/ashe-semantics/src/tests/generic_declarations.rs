use super::*;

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
