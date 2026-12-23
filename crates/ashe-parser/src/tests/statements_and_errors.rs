use crate::{FrontendError, ParseErrorKind, parse};
use ashe_ast::*;

#[test]
fn parses_colon_switch_branches_and_contextual_default() {
    let program = parse(
        "fn main() { switch result { case .success(value): if value > 0 { print(value) } else { print(\"Empty\") } case .failure(error): switch other { case _: print(error) } default: print(\"fallback\") } const default = 1 print(default) }",
    )
    .expect("colon switch branches, nested switches, and ordinary `default` identifier should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[0] else {
        panic!("expected switch");
    };
    assert_eq!(cases.len(), 3);
    assert_eq!(cases[0].case_name.as_deref(), Some("success"));
    assert!(matches!(cases[0].body.statements[0], Statement::If { .. }));
    let Statement::Switch {
        cases: nested_cases,
        ..
    } = &cases[1].body.statements[0]
    else {
        panic!("expected nested switch");
    };
    assert_eq!(nested_cases.len(), 1);
    assert_eq!(cases[2].case_name, None);
    assert!(matches!(
        program.functions[0].body.statements[1],
        Statement::Binding(_)
    ));
}

#[test]
fn recognizes_return_and_default_named_calls_inside_switch_branches() {
    let program = parse(
        "fn main() { switch result { case .success: return case .failure: default() default: return } } fn default() {}",
    )
    .expect("branch delimiters should not consume a return or a call named `default`");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[0] else {
        panic!("expected switch");
    };
    assert!(matches!(
        cases[0].body.statements.as_slice(),
        [Statement::Return { value: None, .. }]
    ));
    assert!(matches!(
        cases[1].body.statements.as_slice(),
        [Statement::Expression(Expression {
            kind: ExpressionKind::Call { .. },
            ..
        })]
    ));
    assert!(matches!(
        cases[2].body.statements.as_slice(),
        [Statement::Return { value: None, .. }]
    ));
    assert_eq!(cases[0].body.span.start, cases[0].span.end);
    assert!(cases[0].body.span.end <= cases[1].span.start);
}

#[test]
fn rejects_legacy_switch_branch_braces_with_colon_migration_hint() {
    let error = parse("fn main() { switch value { case .ready { print(1) } } }")
        .expect_err("legacy branch braces must not remain supported");
    let FrontendError::Syntax(error) = error else {
        panic!("expected syntax error");
    };
    assert!(matches!(
        error.kind,
        ParseErrorKind::UnexpectedToken {
            expected: "`:` after switch case pattern (switch branches use `case PATTERN:` without braces)",
            ..
        }
    ));
}

#[test]
fn parses_structured_tasks_and_normalizes_concurrent_alias() {
    let taskgroup = parse("fn main() { taskgroup { task { await work() } } }")
        .expect("taskgroup and task syntax should parse");
    let concurrent = parse("fn main() { concurrent { task { await work() } } }")
        .expect("concurrent alias should parse");
    let Statement::TaskGroup { body, .. } = &taskgroup.functions[0].body.statements[0] else {
        panic!("expected taskgroup node");
    };
    let Statement::TaskGroup {
        body: concurrent_body,
        ..
    } = &concurrent.functions[0].body.statements[0]
    else {
        panic!("expected concurrent to use the taskgroup node");
    };
    assert!(matches!(body.statements[0], Statement::Task { .. }));
    assert!(matches!(
        concurrent_body.statements[0],
        Statement::Task { .. }
    ));
}

#[test]
fn parses_async_const_only_with_a_call_initializer() {
    let program = parse("fn main() { taskgroup { async const result = work() } }")
        .expect("async const call should parse");
    let Statement::TaskGroup { body, .. } = &program.functions[0].body.statements[0] else {
        panic!("expected taskgroup");
    };
    let Statement::Binding(binding) = &body.statements[0] else {
        panic!("expected async child binding");
    };
    assert!(binding.async_span.is_some());
    assert!(matches!(
        binding.initializer.kind,
        ExpressionKind::Call { .. }
    ));

    let error = parse("fn main() { taskgroup { async const result = 42 } }")
        .expect_err("async const needs a call initializer");
    let FrontendError::Syntax(error) = error else {
        panic!("expected a syntax error");
    };
    assert_eq!(error.kind, ParseErrorKind::ExpectedAsyncCall);
}

#[test]
fn parses_throw_statements_with_enum_values() {
    let program = parse(
            "enum Failure { case invalid(Int) } fn work() throws Failure { throw Failure.invalid(4) } fn main() {}",
        )
        .expect("throw statement should parse");
    let Statement::Throw { value, span } = &program.functions[0].body.statements[0] else {
        panic!("expected throw statement");
    };
    assert!(span.start < span.end);
    assert_eq!(span.end, value.span.end);
}
#[test]
fn parses_typed_throwing_functions_try_and_do_catch() {
    let program = parse(
            "fn add(left: Int, right: Int) throws OverflowError -> Int { return try left + right } fn main() { do { const value = try add(1, 2) } catch error { print(error) } }",
        )
        .expect("typed error-handling syntax should parse");
    assert!(matches!(
        &program.functions[0].throws_type.as_ref().unwrap().kind,
        TypeNameKind::Named { name, .. } if name == "OverflowError"
    ));
    let Statement::Return {
        value: Some(value), ..
    } = &program.functions[0].body.statements[0]
    else {
        panic!("expected return expression");
    };
    assert!(matches!(value.kind, ExpressionKind::Try(_)));
    let Statement::DoCatch { error_name, .. } = &program.functions[1].body.statements[0] else {
        panic!("expected do/catch statement");
    };
    assert_eq!(error_name, "error");
}
#[test]
fn parses_simple_variable_reassignment() {
    let program = parse("fn main() { var attempts = 0 attempts = attempts + 1 }")
        .expect("assignment should parse");
    let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
        panic!("expected assignment statement");
    };
    assert!(matches!(
        &assignment.target.kind,
        ExpressionKind::Identifier(name) if name == "attempts"
    ));
}
#[test]
fn parses_try_array_element_assignment() {
    let program = parse("fn main() { var values = [1] try values[0] = 2 }")
        .expect("try array element assignment should parse");
    let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
        panic!("expected array element assignment");
    };
    assert!(assignment.is_try);
    assert!(matches!(
        assignment.target.kind,
        ExpressionKind::Subscript { .. }
    ));
}
#[test]
fn parses_optional_types_coalescing_logical_or_and_control_flow() {
    let program = parse("fn main() { const label: String? = nil const name = label ?? \"guest\" const wordName = label otherwise \"guest\" const logical = true or false if const value = label { print(value) } else { while false { print(name) } } }").expect("new v0.1 syntax should parse");
    let Statement::Binding(optional) = &program.functions[0].body.statements[0] else {
        panic!("expected optional binding");
    };
    assert!(optional.type_annotation.as_ref().expect("type").optional);
    assert!(matches!(
        optional.initializer.kind,
        ExpressionKind::NilLiteral
    ));
    let Statement::Binding(coalesced) = &program.functions[0].body.statements[1] else {
        panic!("expected binding");
    };
    assert!(matches!(
        coalesced.initializer.kind,
        ExpressionKind::NilCoalescing { .. }
    ));
    let Statement::Binding(word_coalesced) = &program.functions[0].body.statements[2] else {
        panic!("expected word-form coalescing binding");
    };
    assert!(matches!(
        word_coalesced.initializer.kind,
        ExpressionKind::NilCoalescing { .. }
    ));
    let Statement::Binding(logical) = &program.functions[0].body.statements[3] else {
        panic!("expected word-form logical OR binding");
    };
    assert!(matches!(
        logical.initializer.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::LogicalOr,
            ..
        }
    ));
    assert!(matches!(
        program.functions[0].body.statements[4],
        Statement::IfLet { .. }
    ));
}
#[test]
fn optional_binding_uses_const_and_does_not_accept_let_alias() {
    parse("fn main() { const maybe: Int? = 1 if const value = maybe { print(value) } }")
        .expect("optional binding should use `if const`");
    assert!(
        parse("fn main() { const maybe: Int? = 1 if let value = maybe { print(value) } }").is_err(),
        "`if let` is not a supported alias"
    );
}
#[test]
fn reports_syntax_errors_with_a_source_location() {
    let error = parse("fn main() {\n  const value = }\n").expect_err("missing expression");
    let FrontendError::Syntax(error) = error else {
        panic!("expected syntax error");
    };
    assert_eq!((error.line, error.column), (2, 17));
    assert!(matches!(
        error.kind,
        ParseErrorKind::ExpectedExpression { .. }
    ));
}
#[test]
fn preserves_lexer_errors_as_frontend_errors() {
    let error = parse("fn main() { § }").expect_err("invalid character");
    assert!(matches!(error, FrontendError::Lexical(_)));
}
#[test]
fn parses_half_open_and_inclusive_range_loops() {
    let program = parse(
        "fn main() { for index in 0..<3 { print(index) } for index in 3...5 { print(index) } }",
    )
    .expect("range loops should parse");
    let Statement::ForInRange {
        name,
        start,
        end,
        inclusive,
        ..
    } = &program.functions[0].body.statements[0]
    else {
        panic!("expected half-open range loop")
    };
    assert_eq!(name, "index");
    assert!(matches!(start.kind, ExpressionKind::IntegerLiteral(ref value) if value == "0"));
    assert!(matches!(end.kind, ExpressionKind::IntegerLiteral(ref value) if value == "3"));
    assert!(!inclusive);
    let Statement::ForInRange { inclusive, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected inclusive range loop")
    };
    assert!(inclusive);
}
#[test]
fn parses_array_iteration_alongside_range_loops() {
    let program = parse(
        "fn main() { for value in values { print(value) } for index in 0..<2 { print(index) } }",
    )
    .expect("collection and range loops should parse");
    let Statement::ForInCollection {
        name, collection, ..
    } = &program.functions[0].body.statements[0]
    else {
        panic!("expected array iteration")
    };
    assert_eq!(name, "value");
    assert!(matches!(collection.kind, ExpressionKind::Identifier(ref value) if value == "values"));
    assert!(matches!(
        program.functions[0].body.statements[1],
        Statement::ForInRange { .. }
    ));
}
#[test]
fn parses_break_and_continue_statements() {
    let program = parse("fn main() { while true { continue } for i in 0..<2 { break } }")
        .expect("loop control statements should parse");
    let Statement::While { body, .. } = &program.functions[0].body.statements[0] else {
        panic!("expected while loop");
    };
    assert!(matches!(body.statements[0], Statement::Continue { .. }));
    let Statement::ForInRange { body, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected range loop");
    };
    assert!(matches!(body.statements[0], Statement::Break { .. }));
}
#[test]
fn parses_do_while_separately_from_do_catch() {
    let program = parse(
        "fn main() { do { continue } while true do { print(1) } catch error { print(error) } }",
    )
    .expect("both do-while and do-catch should parse");
    assert!(matches!(
        program.functions[0].body.statements[0],
        Statement::DoWhile { .. }
    ));
    assert!(matches!(
        program.functions[0].body.statements[1],
        Statement::DoCatch { .. }
    ));
}
