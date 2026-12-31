//! CORE-3c-3.1: literals and empty collections in generic function calls take their type
//! from the parameter they feed, and the call's expected type is a hint for pending
//! arguments only. These tests use the production analyzer and check accepted programs as
//! well as the diagnostics of rejected ones. No implicit conversion is introduced.

use super::*;

fn error_kinds(source: &str) -> Vec<SemanticErrorKind> {
    match analyze_source(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.kind).collect(),
    }
}

fn accepts(source: &str) {
    let kinds = error_kinds(source);
    assert!(
        kinds.is_empty(),
        "expected no diagnostics, got {kinds:?}\n{source}"
    );
}

fn identity_program(body: &str) -> String {
    format!("fn identity<T>(value: T) -> T {{\n    return value\n}}\nfn main() {{\n{body}\n}}\n")
}

fn has(kinds: &[SemanticErrorKind], predicate: impl Fn(&SemanticErrorKind) -> bool) -> bool {
    kinds.iter().any(predicate)
}

// Every integer width, at its limits, takes a literal from the expected type.
#[test]
fn literals_take_each_integer_width_from_the_expected_type() {
    let cases = [
        ("Int8", "-128", "127"),
        ("Int16", "-32768", "32767"),
        ("Int32", "-2147483648", "2147483647"),
        ("Int64", "-9223372036854775808", "9223372036854775807"),
        ("UInt8", "0", "255"),
        ("UInt16", "0", "65535"),
        ("UInt32", "0", "4294967295"),
        ("UInt64", "0", "18446744073709551615"),
    ];
    for (type_name, minimum, maximum) in cases {
        accepts(&identity_program(&format!(
            "    const low: {type_name} = identity({minimum})\n    const high: {type_name} = identity({maximum})"
        )));
    }
}

#[test]
fn literals_outside_the_expected_width_are_range_errors() {
    for (type_name, outside) in [
        ("Int8", "128"),
        ("Int8", "-129"),
        ("UInt8", "256"),
        ("UInt8", "-1"),
    ] {
        let kinds = error_kinds(&identity_program(&format!(
            "    const value: {type_name} = identity({outside})"
        )));
        assert!(
            has(&kinds, |kind| matches!(
                kind,
                SemanticErrorKind::IntegerLiteralOutOfRange { .. }
            )),
            "{type_name} {outside}: {kinds:?}"
        );
    }
}

#[test]
fn float_literals_take_float32_and_float64_from_the_expected_type() {
    accepts(&identity_program(
        "    const single: Float32 = identity(3.14)\n    const double: Float64 = identity(3.14)",
    ));
}

#[test]
fn float32_overflow_is_a_located_error_not_rounding_through_float64() {
    let kinds = error_kinds(&identity_program(
        "    const single: Float32 = identity(1000000000000000000000000000000000000000.0)",
    ));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::FloatLiteralOutOfRange { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn an_integer_literal_never_becomes_a_float_and_a_float_never_becomes_an_integer() {
    let kinds = error_kinds(&identity_program("    const value: Float64 = identity(1)"));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        "{kinds:?}"
    );
    let kinds = error_kinds(&identity_program("    const value: Int8 = identity(3.0)"));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn without_any_context_literals_keep_their_defaults() {
    accepts(&identity_program(
        "    const integer = identity(1)\n    const real = identity(3.5)\n    const whole: Int = integer",
    ));
    let kinds = error_kinds(&identity_program(
        "    const integer = identity(1)\n    const narrow: Int8 = integer",
    ));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn an_established_argument_type_is_never_overridden_by_the_expected_type() {
    let kinds = error_kinds(&identity_program(
        "    const x: Int = 3\n    const value: Int8 = identity(x)",
    ));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn negative_literal_limits_are_checked_after_the_sign() {
    accepts(&identity_program("    const low: Int8 = identity(-128)"));
    let kinds = error_kinds(&identity_program("    const low: Int8 = identity(-129)"));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::IntegerLiteralOutOfRange { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn nested_generic_calls_pass_the_context_down() {
    accepts(&identity_program(
        "    const value: Int8 = identity(identity(42))",
    ));
    accepts(&identity_program(
        "    const value: Float32 = identity(identity(3.14))",
    ));
    let kinds = error_kinds(&identity_program(
        "    const value: Int8 = identity(identity(300))",
    ));
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::IntegerLiteralOutOfRange { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn the_return_context_of_a_function_supplies_the_expected_type() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn narrow() -> Int8 {\n    return identity(1)\n}\nfn main() {}\n",
    );
}

#[test]
fn a_parameter_context_of_a_non_generic_call_supplies_the_expected_type() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn take(value: Int8) -> Int8 {\n    return value\n}\nfn main() {\n    const value = take(identity(1))\n}\n",
    );
}

#[test]
fn an_optional_context_types_the_literal_by_its_wrapped_type() {
    accepts(&identity_program("    const value: Int8? = identity(1)"));
    accepts(&identity_program(
        "    const value: Int8? = identity(identity(1))",
    ));
}

#[test]
fn a_repeated_parameter_takes_the_established_argument_type() {
    accepts(
        "fn pair<T>(first: T, second: T) -> T {\n    return first\n}\nfn main() {\n    const x: Int8 = 1\n    const left = pair(1, x)\n    const right = pair(x, 1)\n}\n",
    );
}

#[test]
fn a_repeated_parameter_with_conflicting_established_types_is_an_error() {
    let kinds = error_kinds(
        "fn pair<T>(first: T, second: T) -> T {\n    return first\n}\nfn main() {\n    const x: Int = 1\n    const y: Int8 = 2\n    const value = pair(x, y)\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        "{kinds:?}"
    );
}

#[test]
fn a_repeated_parameter_without_context_defaults_each_literal() {
    accepts(
        "fn pair<T>(first: T, second: T) -> T {\n    return first\n}\nfn main() {\n    const value = pair(1, 2)\n}\n",
    );
}

#[test]
fn empty_array_takes_its_element_type_from_a_sufficient_context() {
    accepts(
        "fn wrap<T>(values: Array<T>) -> Array<T> {\n    return values\n}\nfn main() {\n    const values: Array<Int8> = wrap([])\n}\n",
    );
}

#[test]
fn nil_takes_its_type_from_an_optional_context() {
    accepts(
        "fn keep<T>(value: T?) -> T? {\n    return value\n}\nfn main() {\n    const value: Int8? = keep(nil)\n}\n",
    );
}

#[test]
fn nil_and_empty_arrays_without_context_still_report_the_uninferable_parameter() {
    let kinds = error_kinds(
        "fn keep<T>(value: T?) -> T? {\n    return value\n}\nfn main() {\n    const value = keep(nil)\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferTypeParameter(_)
        )),
        "{kinds:?}"
    );
}

#[test]
fn an_argument_failure_does_not_cascade_into_uninferable_or_mismatch_reports() {
    let kinds = error_kinds(&identity_program("    const value: Int8 = identity(128)"));
    assert_eq!(kinds.len(), 1, "{kinds:?}");
}

// Declaration order decides the order of diagnostics, not the order of the source.
#[test]
fn diagnostics_are_deterministic_across_repeated_runs() {
    let source = identity_program("    const value: Int8 = identity(128)");
    let first = error_kinds(&source);
    for _ in 0..20 {
        assert_eq!(error_kinds(&source), first);
    }
}

#[test]
fn nested_contextual_calls_are_checked_once_each_in_a_large_expression() {
    let mut expression = String::from("1");
    for _ in 0..60 {
        expression = format!("identity({expression})");
    }
    let started = std::time::Instant::now();
    accepts(&identity_program(&format!(
        "    const value: Int8 = {expression}"
    )));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "nested contextual calls took {:?}",
        started.elapsed()
    );
}

#[test]
fn contextual_arguments_keep_move_diagnostics_of_the_surrounding_program() {
    let kinds = error_kinds(
        "fn wrap<T>(value: own T) -> T {\n    return value\n}\nfn main() {\n    const text = \"ashe\"\n    const moved = wrap(text)\n    const again = wrap(text)\n    const value: Int8 = identity(1)\n}\nfn identity<T>(value: T) -> T {\n    return value\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::UseAfterMove(_)
        )),
        "{kinds:?}"
    );
}

// Parameter declaration order decides nothing: the same two calls with the parameters declared
// in either order produce the same accepted instance.
#[test]
fn a_contextual_empty_array_and_a_literal_do_not_depend_on_declaration_order() {
    accepts(
        "fn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn main() {\n    const a = first([], 1)\n}\n",
    );
    accepts(
        "fn second<T>(value: T, values: Array<T>) -> T {\n    return value\n}\nfn main() {\n    const a = second(1, [])\n}\n",
    );
    let left = error_kinds(
        "fn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn main() {\n    const a = first([], nil)\n}\n",
    );
    let right = error_kinds(
        "fn second<T>(value: T, values: Array<T>) -> T {\n    return value\n}\nfn main() {\n    const a = second(nil, [])\n}\n",
    );
    assert_eq!(left.len(), right.len(), "{left:?} vs {right:?}");
    assert_eq!(
        std::mem::discriminant(&left[0]),
        std::mem::discriminant(&right[0]),
        "{left:?} vs {right:?}"
    );
}

#[test]
fn an_empty_array_with_no_other_evidence_is_uninferable_in_any_declaration_order() {
    let kinds = error_kinds(
        "fn first<T>(values: Array<T>, other: Array<T>) -> T {\n    return nil\n}\nfn main() {\n    const a = first([], [])\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferTypeParameter(_)
        )),
        "{kinds:?}"
    );
}

// The inferred type is observable through an annotation: a wrong type is a mismatch.
#[test]
fn literal_defaults_apply_only_without_any_other_evidence() {
    // No annotation: the literal takes its default, Int.
    accepts(
        "fn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn main() {\n    const r: Int = first([], 1)\n}\n",
    );
    // With an annotation, the expected type is a hint that contextualizes the literal (D-G3).
    accepts(
        "fn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn main() {\n    const r: Int8 = first([], 1)\n}\n",
    );
    // An established argument is never overridden by the expected type.
    let kinds = error_kinds(
        "fn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn main() {\n    const x: Int = 1\n    const r: Int8 = first([], x)\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::TypeMismatch { .. }
        )),
        "{kinds:?}"
    );
}

// A pending argument supplies the type another pending argument needs.
#[test]
fn a_nested_generic_call_gets_its_type_from_a_sibling_argument() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn join<T>(left: Array<T>, right: Array<T>) -> Array<T> {\n    return left\n}\nfn main() {\n    const r: Array<Int> = join(identity([]), [1, 2])\n}\n",
    );
}

#[test]
fn a_sibling_that_gives_no_evidence_leaves_the_nested_call_uninferable() {
    let kinds = error_kinds(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn join<T>(left: Array<T>, right: Array<T>) -> Array<T> {\n    return left\n}\nfn main() {\n    const r = join(identity([]), [])\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferTypeParameter(_) | SemanticErrorKind::CannotInferArray
        )),
        "{kinds:?}"
    );
}

// Several parameters depend on each other through one nested call.
#[test]
fn chained_dependencies_between_parameters_resolve_to_one_type() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn pair<T, U>(first: T, second: Array<U>, third: U) -> T {\n    return first\n}\nfn main() {\n    const r: Int8 = pair(identity(1), [], 2)\n}\n",
    );
}

// A literal inside a nested call takes its type only from an established context.
#[test]
fn a_literal_inside_a_nested_call_does_not_fix_the_default_early() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn keep<T>(first: T, second: T) -> T {\n    return first\n}\nfn main() {\n    const r: Int8 = keep(identity(1), 2)\n}\n",
    );
}

// Each specialization of a generic body keeps its own argument contexts.
#[test]
fn specializations_of_one_template_do_not_share_literal_contexts() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn wrap<T>(value: T) -> T {\n    return identity(value)\n}\nfn main() {\n    const narrow: Int8 = wrap(1)\n    const wide: Int16 = wrap(1)\n    const float: Float32 = wrap(2.5)\n}\n",
    );
}

// A failed analysis of one call does not leak an expected type into a later identical call.
#[test]
fn a_failed_call_does_not_change_a_later_call_with_the_same_shape() {
    let kinds = error_kinds(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn main() {\n    const bad: Int8 = identity(128)\n    const good: Int16 = identity(128)\n}\n",
    );
    assert_eq!(kinds.len(), 1, "{kinds:?}");
    assert!(has(&kinds, |kind| matches!(
        kind,
        SemanticErrorKind::IntegerLiteralOutOfRange { .. }
    )));
}

// Independent calls with identical text but different spans are analyzed separately.
#[test]
fn identical_calls_at_different_spans_get_their_own_contexts() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn main() {\n    const a: Int8 = identity(1)\n    const b: Int16 = identity(1)\n    const c: Float32 = identity(1.5)\n}\n",
    );
}

// A generic call with its own type is typed before a literal default fixes the parameter.
// With no annotation, the only evidence is the argument, so the type must be Int8.
#[test]
fn an_argument_with_its_own_type_is_typed_before_a_literal_default() {
    let identity = "fn identity<T>(value: T) -> T {\n    return value\n}\n";
    accepts(&format!(
        "{identity}fn pair<T>(first: T, second: T) -> T {{\n    return first\n}}\nfn main() {{\n    const xs: Int8 = 2\n    const r = pair(1, identity(xs))\n    const check: Int8 = r\n}}\n"
    ));
}

// The reversed order yields the same type.
#[test]
fn reversed_literal_and_own_type_arguments_infer_the_same_type() {
    let identity = "fn identity<T>(value: T) -> T {\n    return value\n}\n";
    accepts(&format!(
        "{identity}fn pair<T>(first: T, second: T) -> T {{\n    return first\n}}\nfn main() {{\n    const xs: Int8 = 2\n    const left = pair(identity(xs), 1)\n    const right = pair(1, identity(xs))\n    const a: Int8 = left\n    const b: Int8 = right\n}}\n"
    ));
}

// Codex P2 (PR #202): a nested call whose own arguments resolve its parameters supplies evidence
// to the outer call, even when one of its arguments is an empty array.
#[test]
fn a_nested_call_with_a_resolvable_inner_call_supplies_evidence() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn main() {\n    const r = identity(first([], 1))\n    const s: Int = r\n}\n",
    );
}

// Codex P2 (PR #202): optional wrappers nested in the expected type are part of the parameter's
// type and are not removed by the return-context hint.
#[test]
fn optional_elements_in_the_expected_type_are_kept_for_a_parameter_inside_an_array() {
    accepts(
        "fn wrap<T>(values: Array<T>) -> Array<T> {\n    return values\n}\nfn main() {\n    const values: Array<Int8?> = wrap([])\n}\n",
    );
}

// Codex P2 (PR #202): a bare `nil` waits for evidence that a sibling nested call supplies.
#[test]
fn a_bare_nil_waits_for_evidence_from_a_nested_call() {
    accepts(
        "fn first<T>(values: Array<T>, value: T) -> T {\n    return value\n}\nfn keep<T>(optional: T?, value: T) -> T {\n    return value\n}\nfn main() {\n    const r = keep(nil, first([], 1))\n    const s: Int = r\n}\n",
    );
}

// Codex P2 (PR #202): an expected optional binding lifts a non-optional result, and the
// element type of the expected array still supplies the parameter.
#[test]
fn an_expected_optional_array_supplies_the_element_type_through_lifting() {
    accepts(
        "fn wrap<T>(values: Array<T>) -> Array<T> {\n    return values\n}\nfn main() {\n    const values: Array<Int8>? = wrap([])\n}\n",
    );
}

// Codex P2 (PR #202, and the approved use of the expected type): a parameter that only the return
// type determines takes its value from the annotation.
#[test]
fn a_parameter_only_in_the_return_type_is_completed_from_the_annotation() {
    accepts(
        "fn make<T>(n: Int) -> Array<T> {\n    return []\n}\nfn main() {\n    const values: Array<Int8> = make(1)\n}\n",
    );
    let kinds = error_kinds(
        "fn make<T>(n: Int) -> Array<T> {\n    return []\n}\nfn main() {\n    const values = make(1)\n}\n",
    );
    assert!(
        has(&kinds, |kind| matches!(
            kind,
            SemanticErrorKind::CannotInferTypeParameter(_) | SemanticErrorKind::CannotInferArray
        )),
        "{kinds:?}"
    );
}

// Codex P2 (PR #202): a bare parameter keeps an optional expected type, so `nil` takes it.
#[test]
fn nil_into_an_optional_binding_through_a_bare_parameter_keeps_the_optional() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn main() {\n    const value: Int8? = identity(nil)\n}\n",
    );
}

// Codex P2 (PR #202): an empty array argument of a generic call takes the element type of an
// optional context. The non-generic form stays rejected, which is recorded as a language decision.
#[test]
fn an_empty_array_argument_takes_the_element_of_an_optional_context() {
    accepts(
        "fn identity<T>(value: T) -> T {\n    return value\n}\nfn main() {\n    const values: Array<Int8>? = identity([])\n}\n",
    );
}
