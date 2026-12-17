use super::*;

#[test]
fn rejects_async_functions_until_stackless_lowering_is_implemented() {
    let source = "async fn load() {} fn main() {}";
    let errors = analyze_source(source).expect_err("async must not be emitted as synchronous code");
    let error = errors
        .iter()
        .find(|error| {
            matches!(
                error.kind,
                SemanticErrorKind::AsyncFunctionNotImplemented(_)
            )
        })
        .expect("unsupported async functions need a dedicated diagnostic");
    assert_eq!(&source[error.span.start..error.span.end], "async");
}

#[test]
fn rejects_await_until_suspension_lowering_is_implemented() {
    let source = "fn main() { await read() }";
    let errors = analyze_source(source).expect_err("await must not be emitted synchronously");
    let error = errors
        .iter()
        .find(|error| matches!(error.kind, SemanticErrorKind::AwaitNotImplemented))
        .expect("await needs a specific unsupported-feature diagnostic");
    assert_eq!(&source[error.span.start..error.span.end], "await read()");
}

#[test]
fn rejects_task_groups_and_async_child_bindings_until_runtime_support_exists() {
    for source in [
        "fn main() { taskgroup { task {} } }",
        "fn main() { concurrent {} }",
        "fn main() { taskgroup { async const result = work() } }",
    ] {
        let errors = analyze_source(source).expect_err("child tasks must not run synchronously");
        assert!(
            errors.iter().any(|error| matches!(
                error.kind,
                SemanticErrorKind::StructuredTasksNotImplemented
            ))
        );
    }
}

#[test]
fn requires_annotations_when_expression_return_type_cannot_be_inferred() {
    let errors = analyze_source("fn unresolved() = unresolved() fn main() {}")
        .expect_err("recursive inference must be diagnosed");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::CannotInferReturnType(name) if name == "unresolved"
    )));

    let errors = analyze_source("fn value() = missing fn main() {}")
        .expect_err("unknown names should retain their direct diagnostic");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
    );
    assert!(
        !errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::CannotInferReturnType(_)))
    );

    let errors =
        analyze_source("fn main() = 1").expect_err("the entry point cannot return a value");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        SemanticErrorKind::InvalidEntryPoint(reason) if *reason == "`main` must not return a value"
    )));

    let errors = analyze_source("fn value() { return 1 } fn main() {}")
        .expect_err("block bodies retain explicit return annotation requirements");
    assert!(
        errors
            .iter()
            .any(|error| error.kind == SemanticErrorKind::ReturnTypeRequired)
    );
}

#[test]
fn checks_function_arguments_and_return_types() {
    let source = "fn add(left: Int, right: Int) -> Int { return left + right }\nfn main() { const sum = add(1, 2) print(sum) }";
    let program = parse(source).expect("program should parse");
    let analysis = analyze(source, &program).expect("program should type check");
    let Statement::Binding(sum) = &program.functions[1].body.statements[0] else {
        panic!("expected sum binding in do block");
    };
    assert_eq!(analysis.type_of(&sum.initializer), Some(Type::Int));
}

#[test]
fn diagnoses_constant_integer_overflow_and_tracks_const_values() {
    let source = format!(
        "fn main() {{ const limit = {} const overflow = limit + 1 }}",
        i64::MAX
    );
    let errors = analyze_source(&source).expect_err("constant addition should overflow");
    assert_eq!(
        errors
            .iter()
            .filter(|error| error.kind == SemanticErrorKind::IntegerOverflow)
            .count(),
        1
    );
}

#[test]
fn checks_literal_and_operation_overflow_but_accepts_int_min() {
    let literal = format!("fn main() {{ const tooLarge = {} }}", i64::MAX as i128 + 1);
    let errors = analyze_source(&literal).expect_err("literal does not fit Int");
    assert!(
        errors
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::IntegerOverflow })
    );

    let multiplication = format!("fn main() {{ const product = {} * 2 }}", i64::MAX);
    let errors = analyze_source(&multiplication).expect_err("constant product should overflow");
    assert!(
        errors
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::IntegerOverflow })
    );

    for (source, operation) in [
        (
            "fn main() { const minimum = -9223372036854775808 const underflow = minimum - 1 }",
            "constant subtraction",
        ),
        (
            "fn main() { const minimum = -9223372036854775808 const overflow = -minimum }",
            "constant unary negation",
        ),
    ] {
        let errors = analyze_source(source).expect_err(operation);
        assert!(
            errors
                .iter()
                .any(|error| error.kind == SemanticErrorKind::IntegerOverflow),
            "{operation} should report integer overflow: {errors:?}"
        );
    }

    let minimum = format!(
        "fn main() {{ const minimum: Int = -{} }}",
        i64::MAX as i128 + 1
    );
    analyze_source(&minimum).expect("the minimum signed Int value is valid");
}

#[test]
fn invalidates_mutable_constant_facts_after_assignments_and_branches() {
    let assigned = format!(
        "fn main() {{ var value = {} value = 0 const next = value + 1 }}",
        i64::MAX
    );
    analyze_source(&assigned).expect("assignment updates the tracked value");

    let branched = format!(
        "fn main() {{ var value = {} if true {{ value = 0 }} const next = value + 1 }}",
        i64::MAX
    );
    analyze_source(&branched).expect("branch mutation invalidates the old value");
}

#[test]
fn ordinary_dynamic_integer_arithmetic_needs_no_error_annotation() {
    analyze_source("fn increment(value: Int) -> Int { return value + 1 } fn main() {}")
        .expect("ordinary arithmetic traps safely without `try` or `throws`");

    let unhandled = analyze_source(
        "fn increment(value: Int) throws OverflowError -> Int { return try value + 1 } fn main() {}",
    )
    .expect_err("ordinary arithmetic cannot be made throwing with `try`");
    assert!(
        unhandled
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );
}

#[test]
fn rejects_unnecessary_try_and_errors_in_the_entry_point_signature() {
    let unnecessary = analyze_source("fn main() { const value = try 1 }")
        .expect_err("try should mark a fallible expression");
    assert!(
        unnecessary
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );

    let throwing_main = analyze_source("fn main() throws OverflowError {}")
        .expect_err("main cannot propagate errors");
    assert!(throwing_main.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` cannot throw errors")
    )));

    let unsupported = analyze_source("fn operation() throws String {} fn main() {}")
        .expect_err("the first runtime slice supports only its built-in errors");
    assert!(
        unsupported
            .iter()
            .any(|error| { error.kind == SemanticErrorKind::UnsupportedThrownType(Type::String) })
    );
}

#[test]
fn numeric_conversions_require_try_for_float_to_int() {
    let missing_try = analyze_source(
        "fn toInt(value: Float64) throws ConversionError -> Int { return Int(value) } fn main() {}",
    )
    .expect_err("Float64-to-Int conversion can fail");
    assert!(
        missing_try
            .iter()
            .any(|error| error.kind == SemanticErrorKind::MissingTry)
    );

    analyze_source(
        "fn toInt(value: Float64) throws ConversionError -> Int { return try Int(value) } fn main() { do { const result = try toInt(2.0) } catch error { print(error) } }",
    )
    .expect("conversion errors can be declared, propagated, and caught");

    analyze_source(
        "fn asFloat(value: Int) -> Float { return Float(value) } fn main() { const value: Float64 = Float(0.5) }",
    )
    .expect("Float is a constructor alias for Float64");
}

#[test]
fn integer_division_traps_by_default_and_reports_constant_failures() {
    let division_try = analyze_source(
        "fn divide(left: Int, right: Int) throws DivisionError -> Int { return try left / right } fn main() {}",
    )
    .expect_err("ordinary division cannot be made throwing with `try`");
    assert!(
        division_try
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );

    analyze_source("fn divide(left: Int, right: Int) -> Int { return left / right } fn main() {}")
        .expect("ordinary division traps safely without `try` or `throws`");

    let wrong_error = analyze_source(
        "fn divide(left: Int, right: Int) throws OverflowError -> Int { return try left / right } fn main() {}",
    )
    .expect_err("division error cannot be propagated as overflow error");
    assert!(
        wrong_error
            .iter()
            .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
    );

    let zero = analyze_source("fn main() { const result = 1 / 0 }")
        .expect_err("constant division by zero is a compile-time error");
    assert!(
        zero.iter()
            .any(|error| { error.kind == SemanticErrorKind::IntegerDivisionByZero })
    );

    let overflow = analyze_source("fn main() { const result = -9223372036854775808 / -1 }")
        .expect_err("constant division overflow is a compile-time error");
    assert!(
        overflow
            .iter()
            .any(|error| error.kind == SemanticErrorKind::IntegerOverflow)
    );
}

#[test]
fn requires_the_confirmed_main_entry_point_shape() {
    let missing = analyze_source("fn helper() {}").expect_err("main is required");
    assert!(
        missing
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::MissingEntryPoint))
    );

    let parameterized =
        analyze_source("fn main(value: Int) {}").expect_err("main cannot take parameters");
    assert!(parameterized.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` must not declare parameters")
    )));

    let returning =
        analyze_source("fn main() -> Int { return 0 }").expect_err("main cannot return a value");
    assert!(returning.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::InvalidEntryPoint("`main` must not declare a return type")
    )));
}

#[test]
fn locates_a_missing_return_value_at_the_return_statement() {
    let source = "fn value() -> Int {\n  return\n}\nfn main() {}";
    let errors = analyze_source(source).expect_err("return requires a value");
    let error = errors
        .iter()
        .find(|error| matches!(error.kind, SemanticErrorKind::MissingReturnValue))
        .expect("missing value diagnostic");
    assert_eq!((error.line, error.column), (2, 3));
}

#[test]
fn accepts_functions_that_return_from_every_if_branch() {
    analyze_source(
        "fn describe(value: Int) -> String { if value > 0 { return \"positive\" } else { return \"zero or negative\" } } fn main() {}",
    )
    .expect("both if branches return a value");

    analyze_source(
        "fn unwrap(value: String?) -> String { if const text = value { return text } else { return \"missing\" } } fn main() {}",
    )
    .expect("both optional binding branches return a value");
}

#[test]
fn avoids_cascading_unknown_name_errors_after_an_unknown_type() {
    let errors = analyze_source("fn main() { const value: Custom = 1 print(value) }")
        .expect_err("unknown type should fail");
    assert_eq!(errors.len(), 1);
    assert!(matches!(errors[0].kind, SemanticErrorKind::UnknownType(_)));
}

#[test]
fn diagnoses_calls_on_local_values_as_not_callable() {
    let errors = analyze_source("fn main() { const value = 1 value() }")
        .expect_err("integer value is not callable");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::NotCallable))
    );
    assert!(
        !errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownFunction(_)))
    );
}

#[test]
fn checks_call_arity_and_argument_types() {
    let errors = analyze_source(
        "fn take(value: Int) -> Int { return value }\nfn main() { take() take(\"wrong\") }",
    )
    .expect_err("wrong calls should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ArgumentCount { .. }))
    );
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Int,
            actual: Type::String
        }
    )));
}

#[test]
fn requires_value_return_for_annotated_functions() {
    let errors = analyze_source("fn value() -> Int { const result = 1 }\nfn main() {}")
        .expect_err("annotated function has no return");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::MissingReturn))
    );
}

#[test]
fn validates_assignment_mutability_and_type() {
    let source = "fn main() { const fixed = 1 var attempts = 0 attempts = attempts + 1 fixed = 2 attempts = \"bad\" missing = 3 }";
    let errors = analyze_source(source).expect_err("invalid assignments should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ImmutableAssignment(_)))
    );
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch {
            expected: Type::Int,
            actual: Type::String
        }
    )));
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
    );
}

#[test]
fn reports_unknown_names_and_type_mismatches() {
    let source = "fn main() { const value: Int = \"no\" print(missing) }";
    let errors = analyze_source(source).expect_err("invalid program should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }))
    );
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
    );
    assert!(errors.iter().all(|error| error.line == 1));
}

#[test]
fn enforces_numeric_operand_types_and_return_annotations() {
    let errors = analyze_source("fn bad() { return 1 }\nfn main() { const value = true + 2 }")
        .expect_err("invalid returns and operands should fail");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::ReturnTypeRequired))
    );
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
    );
}

#[test]
fn does_not_confuse_literal_values_with_expression_nodes() {
    let source = "fn main() { const value = 7 }";
    let program = parse(source).expect("program should parse");
    let analysis = analyze(source, &program).expect("program should type check");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    assert!(matches!(
        binding.initializer.kind,
        ExpressionKind::IntegerLiteral(_)
    ));
    assert_eq!(analysis.type_of(&binding.initializer), Some(Type::Int));
}
