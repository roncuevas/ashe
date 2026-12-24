use super::*;
use crate::IntegerKind;

#[test]
fn type_checks_interpolation_expressions() {
    let errors = analyze_source(r#"fn main() { print("Hello, \(missing)!") }"#)
        .expect_err("unknown names inside interpolation must be checked");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnknownName(ref name) if name == "missing"
    )));
}

#[test]
fn checks_optional_binding_coalescing_and_control_flow_scopes() {
    let source = "fn main() { const maybe: String? = nil const label = maybe ?? \"guest\" const wordLabel = maybe otherwise \"guest\" if const name = maybe { print(name) } else { print(label) } while false { const local = 1 } }";
    let program = parse(source).expect("program parses");
    analyze(source, &program).expect("optionals and control flow type check");
}

#[test]
fn allows_safe_wrapping_from_a_value_to_its_optional_type() {
    let source = "fn accept(value: Int?) -> Int? { var current: Int? = 1 current = 2 return 3 } fn main() { const maybe: Int? = accept(4) }";
    let program = parse(source).expect("program parses");
    analyze(source, &program).expect("safe optional injection is accepted");
}

#[test]
fn rejects_non_bool_conditions_and_non_optional_if_let_values() {
    let errors = analyze_source("fn main() { if 1 { } if const name = true { } }")
        .expect_err("invalid conditions");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Bool,
            ..
        }
    )));
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ExpectedOptional))
    );
}

#[test]
fn limits_optional_binding_name_to_true_branch() {
    let errors = analyze_source("fn main() { const maybe: String? = nil if const value = maybe { print(value) } print(value) }").expect_err("binding should be scoped to branch");
    assert!(errors.iter().any(
        |error| matches!(error.kind, SemanticErrorKind::UnknownName(ref name) if name == "value")
    ));
}

#[test]
fn requires_returns_on_every_path_and_does_not_assume_loops_run() {
    for source in [
        "fn value(flag: Bool) -> Int { if flag { return 1 } } fn main() {}",
        "fn value() -> Int { while true { return 1 } } fn main() {}",
    ] {
        let errors = analyze_source(source).expect_err("a path can fall through");
        assert!(
            errors
                .iter()
                .any(|error| { error.kind == SemanticErrorKind::MissingReturn })
        );
    }
}

#[test]
fn checks_array_elements_access_without_catchable_bounds_errors() {
    let source = "fn read(values: Array<Int>, index: Int) -> Int { return values[index] } fn main() { const values: Array<Int> = [10, 20] print(values.count) print(read(values, 1)) }";
    analyze_source(source).expect("ordinary array access should type check without `try`");

    analyze_source("fn main() { const values = [10] const result = values.checkedAt(4) }")
        .expect("checked access returns Result without throws or try");

    for source in [
        "fn main() { const values = [1, true] }",
        "fn main() { const values = [] }",
        "fn main() { const values = [1] print(values[true]) }",
    ] {
        let errors = analyze_source(source).expect_err("invalid array use should fail");
        assert!(!errors.is_empty());
    }
    analyze_source("fn main() { const values = [1] print(values[0]) }")
        .expect("ordinary array access must not require try");

    let unnecessary_try =
        analyze_source("fn main() { const values = [1] const result = try values[0] }")
            .expect_err("ordinary subscripting cannot be made recoverable with `try`");
    assert!(
        unnecessary_try
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );
}

#[test]
fn checks_array_append_types_and_mutable_roots() {
    analyze_source("fn main() { var values: Array<Int> = [] values.append(1) values.append(2) }")
        .expect("append should accept matching values on a mutable array root");

    for (source, expected) in [
        (
            "fn main() { const values = [1] values.append(2) }",
            SemanticErrorKind::ImmutableAssignment("values".into()),
        ),
        (
            "fn main() { var values = [1] values.append(true) }",
            SemanticErrorKind::TypeMismatch {
                expected: Type::Integer(IntegerKind::INT),
                actual: Type::Bool,
            },
        ),
        (
            "fn change(values: Array<Int>) { values.append(2) } fn main() {}",
            SemanticErrorKind::ImmutableAssignment("values".into()),
        ),
        (
            "fn main() { var values = [1] values.append() }",
            SemanticErrorKind::ArgumentCount {
                function: "Array.append".into(),
                expected: 1,
                actual: 0,
            },
        ),
    ] {
        let errors = analyze_source(source).expect_err("invalid append should be rejected");
        assert!(
            errors.iter().any(|error| error.kind == expected),
            "expected {expected:?} in {errors:?}"
        );
    }
}

#[test]
fn allows_array_values_to_escape_stack_frames_in_return_types() {
    analyze_source(
        "enum Packet { case values(Array<Int>) } fn values() -> Array<Int> { return [1] } fn forward() -> Array<Int> { return values() } fn grouped() -> (String, Array<Int>, Packet) { return (\"ok\", forward(), Packet.values(values())) } fn identity<T>(value: T) -> T { return value } fn generic() -> Array<Int> { return identity(values()) } fn main() { const direct = values() const tuple = grouped() const genericValue = generic() }",
    )
    .expect("heap-backed arrays may be returned directly or in compound types");
}

#[test]
fn comparisons_are_bool_and_reject_incompatible_operands() {
    analyze_source(
        "fn main() { if 1 + 2 * 3 >= 7 { print(\"ok\") } if \"same\" == \"same\" { print(true) } if 'a' != 'b' { print(true) } }",
    )
    .expect("supported comparisons should type check");
    let errors = analyze_source("fn main() { const invalid = true < false }")
        .expect_err("ordering bools should be rejected");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
    );
}

#[test]
fn logical_operators_require_bool_operands() {
    analyze_source("fn main() { const result = true && !false || 1 < 2 const wordResult = true && !false or 1 < 2 }")
        .expect("logical operators should compose Bool expressions");

    for source in [
        "fn main() { const result = true && 1 }",
        "fn main() { const result = true or 1 }",
        "fn main() { const result = !1 }",
        "fn main() { const maybe: Bool? = nil const result = maybe or false }",
    ] {
        let errors = analyze_source(source).expect_err("logical operators require Bool");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );
    }
}

#[test]
fn nil_coalescing_accepts_otherwise_and_requires_an_optional_left_operand() {
    analyze_source(
        "fn main() { const maybe: Int? = nil const value = maybe otherwise 1 const alsoValue = maybe ?? 2 }",
    )
    .expect("both nil-coalescing spellings should type check");

    for source in [
        "fn main() { const value = 1 otherwise 2 }",
        "fn main() { const maybe: Int? = nil const value = maybe otherwise false }",
    ] {
        let errors = analyze_source(source).expect_err("invalid coalescing operands");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );
    }
}

#[test]
fn types_parenthesized_comparison_operands_in_logical_expressions() {
    let source = "fn main() { const result = (1 < 2) && (2 < 3) || false }";
    let program = parse(source).expect("logical expression should parse");
    let analysis = analyze(source, &program).expect("logical expression should type check");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    let ExpressionKind::Binary { left, .. } = &binding.initializer.kind else {
        panic!("expected top-level logical expression");
    };
    let ExpressionKind::Binary { left, .. } = &left.kind else {
        panic!("expected conjunction");
    };
    assert_eq!(analysis.type_of(left), Some(Type::Bool));
}

#[test]
fn range_loop_variables_are_immutable_and_scoped() {
    analyze_source("fn main() { for index in 0..<3 { print(index) } }")
        .expect("Int range loop should type check");
    let reassigned = analyze_source("fn main() { for index in 0..<3 { index = 4 } }")
        .expect_err("range loop variable should be immutable");
    assert!(reassigned.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::ImmutableAssignment(ref name) if name == "index"
    )));
    let escaped = analyze_source("fn main() { for index in 0..<1 {} print(index) }")
        .expect_err("loop variable must not escape its body");
    assert!(escaped.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::UnknownName(ref name) if name == "index"
    )));
    let invalid = analyze_source("fn main() { for index in 0.0..<2 {} }")
        .expect_err("range endpoints must be Int");
    assert!(invalid.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Integer(IntegerKind::INT),
            ..
        }
    )));
}

#[test]
fn collection_loop_variables_are_typed_immutable_and_scoped() {
    analyze_source("fn main() { const values = [1, 2] for value in values { print(value) } }")
        .expect("array elements should be available in the loop body");
    analyze_source("fn main() { for character in \"é🙂\" { print(character) } }")
        .expect("string iteration should expose Char values in the loop body");

    for (source, expected) in [
        (
            "fn main() { const values = [1] for value in values { value = 2 } }",
            SemanticErrorKind::ImmutableAssignment("value".into()),
        ),
        (
            "fn main() { for character in \"A\" { character = 'B' } }",
            SemanticErrorKind::ImmutableAssignment("character".into()),
        ),
        (
            "fn main() { for value in 1 { print(value) } }",
            SemanticErrorKind::ForInRequiresIterable(Type::Integer(IntegerKind::INT)),
        ),
        (
            "fn main() { const values = [1] for value in values { print(value) } print(value) }",
            SemanticErrorKind::UnknownName("value".into()),
        ),
        (
            "fn main() { for character in \"A\" { print(character) } print(character) }",
            SemanticErrorKind::UnknownName("character".into()),
        ),
    ] {
        let errors = analyze_source(source).expect_err("invalid collection iteration should fail");
        assert!(
            errors.iter().any(|error| error.kind == expected),
            "expected {expected:?} in {errors:?}"
        );
    }
}

#[test]
fn loop_control_is_scoped_to_enclosing_loops() {
    analyze_source(
        "fn main() { while true { for index in 0..<3 { if index == 1 { continue } break } } }",
    )
    .expect("break and continue should be allowed inside loops");
    let errors = analyze_source("fn main() { break continue }")
        .expect_err("loop control outside a loop should fail");
    assert_eq!(
        errors
            .iter()
            .filter(|error| matches!(error.kind, SemanticErrorKind::LoopControlOutsideLoop(_)))
            .count(),
        2
    );
}

#[test]
fn do_while_checks_its_condition_after_the_body() {
    analyze_source("fn main() { do { continue } while true }")
        .expect("do-while should accept a Bool condition and loop control");
    let errors =
        analyze_source("fn main() { do {} while 1 }").expect_err("do-while condition must be Bool");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Bool,
            actual: Type::Integer(IntegerKind::INT)
        }
    )));
}
