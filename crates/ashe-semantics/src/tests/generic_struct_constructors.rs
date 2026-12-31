//! CORE-3c-3.2: constructors of generic structs. These tests run the production analyzer. A program
//! that uses a generic struct still reports the temporary boundary, so an accepted constructor
//! is observed as "only the boundary", and every other diagnostic is a real semantic error.

use super::*;

const BOX: &str = "struct Box<T> { value: T }\n";
const PAIR: &str = "struct Pair<T, U> { first: T, second: U }\n";
const SAME: &str = "struct Same<T> { a: T, b: T }\n";
const PHANTOM: &str = "struct Phantom<T> { n: Int }\n";

fn kinds(source: &str) -> Vec<SemanticErrorKind> {
    match analyze_source(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.kind).collect(),
    }
}

/// The errors other than the temporary generic boundary.
fn real_kinds(source: &str) -> Vec<SemanticErrorKind> {
    kinds(source)
        .into_iter()
        .filter(|kind| {
            !matches!(
                kind,
                SemanticErrorKind::UnsupportedGenericDeclaration { .. }
            )
        })
        .collect()
}

fn program(declarations: &str, body: &str) -> String {
    format!("{declarations}fn main() {{\n{body}\n}}\n")
}

fn has(kinds: &[SemanticErrorKind], predicate: impl Fn(&SemanticErrorKind) -> bool) -> usize {
    kinds.iter().filter(|kind| predicate(kind)).count()
}

fn decls() -> String {
    format!(
        "{BOX}{PAIR}{SAME}{PHANTOM}protocol Marker {{}}\nstruct Plain {{ n: Int }}\nstruct Keep<T: Marker> {{ value: T }}\n"
    )
}

// Valid constructions are accepted: only the temporary boundary is reported.
#[test]
fn valid_constructions_report_only_the_boundary() {
    let source = program(
        &decls(),
        "    const a = Box(value: 42)\n    const b: Box<Int8> = Box(value: 42)\n    const c: Box<String> = Box(value: \"Ashe\")\n    const pair = Pair(first: 42, second: \"Ashe\")\n    const phantom: Phantom<Int> = Phantom(n: 1)",
    );
    assert_eq!(real_kinds(&source), Vec::new());
}

// Labels may be given in any order; the inferred type does not depend on it.
#[test]
fn field_label_order_does_not_change_the_result() {
    let forward = program(&decls(), "    const p = Pair(first: 42, second: \"Ashe\")");
    let reversed = program(&decls(), "    const p = Pair(second: \"Ashe\", first: 42)");
    assert_eq!(real_kinds(&forward), real_kinds(&reversed));
    assert!(real_kinds(&reversed).is_empty());
}

// The expected type contextualizes literals of a constructor, and of its nested constructors.
#[test]
fn annotations_contextualize_literals_and_nested_constructors() {
    assert!(
        real_kinds(&program(
            &decls(),
            "    const b: Box<Int8> = Box(value: 127)"
        ))
        .is_empty()
    );
    let out_of_range = real_kinds(&program(
        &decls(),
        "    const b: Box<Int8> = Box(value: 300)",
    ));
    assert_eq!(
        has(&out_of_range, |kind| matches!(
            kind,
            SemanticErrorKind::IntegerLiteralOutOfRange { .. }
        )),
        1
    );
    assert!(
        real_kinds(&program(
            &decls(),
            "    const n: Box<Box<Int8>> = Box(value: Box(value: 42))"
        ))
        .is_empty()
    );
    let nested = real_kinds(&program(
        &decls(),
        "    const n: Box<Box<Int8>> = Box(value: Box(value: 300))",
    ));
    assert_eq!(
        has(&nested, |kind| matches!(
            kind,
            SemanticErrorKind::IntegerLiteralOutOfRange { .. }
        )),
        1
    );
}

// An established argument conflicts with the annotation: a mismatch of the whole constructor, not
// an invented conversion.
#[test]
fn an_argument_that_conflicts_with_the_annotation_is_a_mismatch() {
    let found = real_kinds(&program(
        &decls(),
        "    const x: Int = 1\n    const d: Box<Int8> = Box(value: x)",
    ));
    assert_eq!(
        has(&found, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        1
    );
    assert_eq!(found.len(), 1, "{found:?}");
}

// Two fields that bind one parameter differently: exactly one specific diagnostic, the same for
// either order of the labels.
#[test]
fn conflicting_field_evidence_is_one_specific_diagnostic_in_either_order() {
    let body_a = "    const x: Int = 1\n    const y: Int8 = 2\n    const s = Same(a: x, b: y)";
    let body_b = "    const x: Int = 1\n    const y: Int8 = 2\n    const s = Same(b: y, a: x)";
    let a = real_kinds(&program(&decls(), body_a));
    let b = real_kinds(&program(&decls(), body_b));
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(
        has(&a, |kind| matches!(
            kind,
            SemanticErrorKind::ConflictingTypeEvidence { .. }
        )),
        1
    );
    assert_eq!(a.len(), b.len());
    assert_eq!(
        has(&b, |kind| matches!(
            kind,
            SemanticErrorKind::ConflictingTypeEvidence { .. }
        )),
        1
    );
}

// A parameter that no field determines is reported; the same struct is valid when the annotation
// determines it.
#[test]
fn a_parameter_only_the_annotation_determines_is_valid_and_otherwise_uninferable() {
    let unannotated = real_kinds(&program(&decls(), "    const p = Phantom(n: 1)"));
    assert_eq!(
        has(&unannotated, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferTypeParameter(_)
        )),
        1
    );
    assert!(
        real_kinds(&program(
            &decls(),
            "    const p: Phantom<Int> = Phantom(n: 1)"
        ))
        .is_empty()
    );
}

// An empty array or `nil` with no context has no type of its own; the diagnostic is the existing one.
#[test]
fn nil_and_empty_array_without_context_are_uninferable() {
    let nil = real_kinds(&program(&decls(), "    const e = Box(value: nil)"));
    assert_eq!(
        has(&nil, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferNil
        )),
        1
    );
    let empty = real_kinds(&program(&decls(), "    const e = Box(value: [])"));
    assert_eq!(
        has(&empty, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferArray
        )),
        1
    );
}

// Field labels are checked as for concrete structs: each name declared, each field once, all given.
#[test]
fn unknown_duplicate_and_missing_fields_are_reported_once() {
    let unknown = real_kinds(&program(&decls(), "    const a = Box(value: 1, other: 2)"));
    assert_eq!(
        has(&unknown, |kind| matches!(
            kind,
            SemanticErrorKind::UnknownStructField { .. }
        )),
        1
    );
    assert_eq!(unknown.len(), 1, "{unknown:?}");
    let duplicate = real_kinds(&program(&decls(), "    const a = Box(value: 1, value: 2)"));
    assert_eq!(
        has(&duplicate, |kind| matches!(
            kind,
            SemanticErrorKind::DuplicateStructInitializerField(_)
        )),
        1
    );
    assert_eq!(duplicate.len(), 1, "{duplicate:?}");
    let missing = real_kinds(&program(&decls(), "    const p = Pair(first: 1)"));
    assert_eq!(
        has(&missing, |kind| matches!(
            kind,
            SemanticErrorKind::MissingStructFields(_)
        )),
        1
    );
    assert_eq!(missing.len(), 1, "{missing:?}");
}

// Protocol constraints of the declaration are checked for the constructed arguments.
#[test]
fn constraints_are_checked_for_constructed_arguments() {
    let ok = real_kinds(&program(
        &decls(),
        "    const k = Keep(value: Plain(n: 1))\n    const m = Keep(value: 1)",
    ));
    assert_eq!(
        has(&ok, |kind| matches!(
            kind,
            SemanticErrorKind::TypeDoesNotConform { .. }
        )),
        2
    );
    let conforming = format!(
        "protocol Marker {{}}\nstruct Ok: Marker {{ n: Int }}\nstruct Keep<T: Marker> {{ value: T }}\n{}",
        "fn main() {\n    const k = Keep(value: Ok(n: 1))\n}\n"
    );
    assert!(real_kinds(&conforming).is_empty());
}

// Nested constructions are inferred from the inside out, with the same inference as calls.
#[test]
fn nested_constructions_infer_their_inner_types() {
    assert!(
        real_kinds(&program(
            &decls(),
            "    const n = Box(value: Box(value: Box(value: 1)))"
        ))
        .is_empty()
    );
}

// A repeated instance does not count against the limit: deduplication happens before the limit.
#[test]
fn repeated_identical_constructions_do_not_exceed_the_instance_limit() {
    let mut body = String::new();
    for index in 0..1100 {
        body.push_str(&format!("    const v{index} = Box(value: {index})\n"));
    }
    let found = real_kinds(&program(BOX, &body));
    assert!(
        found.is_empty(),
        "1100 constructions of one instance reported {found:?}"
    );
}

// A semantic error in a body is reported next to the boundary, not hidden by it.
#[test]
fn body_errors_are_reported_next_to_the_boundary() {
    let source = format!(
        "{BOX}fn identity<T>(value: T) -> T {{\n    return value\n}}\nfn main() {{\n    const a: Int8 = identity(128)\n}}\n"
    );
    let found = kinds(&source);
    assert_eq!(
        has(&found, |kind| matches!(
            kind,
            SemanticErrorKind::UnsupportedGenericDeclaration { .. }
        )),
        1
    );
    assert_eq!(
        has(&found, |kind| matches!(
            kind,
            SemanticErrorKind::IntegerLiteralOutOfRange { .. }
        )),
        1
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

// Codex P2 (PR #216): the conflict names the parameter that disagrees, not an earlier parameter of
// the same field type that matched. Here `U` is the only parameter that conflicts.
#[test]
fn a_conflict_names_the_parameter_that_disagrees() {
    let source = program(
        "struct Mixed<T, U> { a: T, b: U, c: (T, U) }\n",
        "    const i: Int = 1\n    const s = Mixed(a: i, b: true, c: (i, \"Ashe\"))",
    );
    let found = real_kinds(&source);
    assert_eq!(found.len(), 1, "{found:?}");
    match &found[0] {
        SemanticErrorKind::ConflictingTypeEvidence {
            parameter, field, ..
        } => {
            assert_eq!(parameter, "U");
            assert_eq!(field, "c");
        }
        other => panic!("expected a conflict, got {other:?}"),
    }
}
