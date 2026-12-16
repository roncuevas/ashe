use ashe_ast::{
    BinaryOperator, BindingPattern, ExpressionKind, Statement, StringPart, TypeNameKind,
};

use super::{FrontendError, ParseErrorKind, parse};

#[test]
fn parses_file_level_type_aliases_for_composed_types() {
    let program = parse(
            "typealias UserId = Int typealias UserIds = Array<UserId>? typealias UserLabel = (String, UserId) fn main() {}",
        )
        .expect("type aliases should parse before other declarations");
    assert_eq!(program.type_aliases.len(), 3);
    assert_eq!(program.type_aliases[0].name, "UserId");
    let TypeNameKind::Named { name, arguments } = &program.type_aliases[1].type_name.kind else {
        panic!("expected a named generic alias target");
    };
    assert_eq!(name, "Array");
    assert!(program.type_aliases[1].type_name.optional);
    assert_eq!(arguments.len(), 1);
    assert!(matches!(
        program.type_aliases[2].type_name.kind,
        TypeNameKind::Tuple(_)
    ));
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
fn parses_the_initial_program_shape() {
    let program = parse(
            "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\(language)!\")\n    print(version)\n}",
        )
        .expect("sample program should parse");
    assert_eq!(program.functions.len(), 1);
    let main = &program.functions[0];
    assert_eq!(main.name, "main");
    assert_eq!(main.body.statements.len(), 4);
    let Statement::Binding(version) = &main.body.statements[1] else {
        panic!("expected version binding");
    };
    assert!(matches!(
        &version.type_annotation.as_ref().unwrap().kind,
        TypeNameKind::Named { name, .. } if name == "Float64"
    ));
}

#[test]
fn parses_precedence_and_calls() {
    let program = parse("fn calculate(x: Int) -> Int { return 1 + 2 * square(x) }")
        .expect("function should parse");
    let Statement::Return {
        value: Some(expression),
        ..
    } = &program.functions[0].body.statements[0]
    else {
        panic!("expected return expression");
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::Add,
        right,
        ..
    } = &expression.kind
    else {
        panic!("expected addition at the expression root");
    };
    assert!(matches!(
        right.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::Multiply,
            ..
        }
    ));
}

#[test]
fn parses_mixed_external_and_positional_argument_labels() {
    let program = parse(
            "fn combine(first left: Int, _ middle: Int, last: Int) {} fn main() { combine(first: 1, 2, last: 3) }",
        )
        .expect("argument labels should parse");
    let parameters = &program.functions[0].parameters;
    assert_eq!(parameters[0].external_label.as_deref(), Some("first"));
    assert_eq!(parameters[1].external_label, None);
    assert_eq!(parameters[2].external_label, None);
    let Statement::Expression(call) = &program.functions[1].body.statements[0] else {
        panic!("expected a function call");
    };
    let ExpressionKind::LabeledCall { arguments, .. } = &call.kind else {
        panic!("expected labeled call syntax");
    };
    assert_eq!(
        arguments
            .iter()
            .map(|arg| arg.label.as_deref())
            .collect::<Vec<_>>(),
        [Some("first"), None, Some("last")]
    );
}

#[test]
fn comparisons_bind_below_arithmetic() {
    let program = parse("fn main() { const result = 1 + 2 * 3 >= 7 }")
        .expect("comparison expression should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding")
    };
    let ExpressionKind::Binary { left, operator, .. } = &binding.initializer.kind else {
        panic!("expected comparison")
    };
    assert_eq!(*operator, BinaryOperator::GreaterEqual);
    let ExpressionKind::Binary { operator, .. } = &left.kind else {
        panic!("expected addition on comparison left side")
    };
    assert_eq!(*operator, BinaryOperator::Add);
}

#[test]
fn symbolic_and_word_logical_or_follow_boolean_precedence() {
    let program =
        parse("fn main() { const result = first or second && !third == fourth + fifth * sixth }")
            .expect("logical expression should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::LogicalOr,
        right,
        ..
    } = &binding.initializer.kind
    else {
        panic!("OR should bind less tightly than AND");
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::LogicalAnd,
        right: and_right,
        ..
    } = &right.kind
    else {
        panic!("AND should bind more tightly than OR");
    };
    assert!(matches!(
        and_right.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::Equal,
            ..
        }
    ));
    let ExpressionKind::Binary { left, .. } = &and_right.kind else {
        panic!("expected equality after unary negation");
    };
    assert!(matches!(
        left.kind,
        ExpressionKind::Unary {
            operator: ashe_ast::UnaryOperator::Not,
            ..
        }
    ));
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
fn parses_expression_bodied_functions() {
    let program = parse("fn triple(value: Int) = value * 3 fn main() { print(triple(4)) }")
        .expect("expression-bodied function should parse");
    let function = &program.functions[0];
    assert!(function.expression_body);
    assert!(function.return_type.is_none());
    let Statement::Return {
        value: Some(expression),
        ..
    } = &function.body.statements[0]
    else {
        panic!("expression body should lower to a return statement");
    };
    assert!(matches!(expression.kind, ExpressionKind::Binary { .. }));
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
fn coalescing_spellings_share_precedence_and_right_associativity() {
    let program = parse(
            "fn main() { const chained = first ?? second otherwise third const mixed = 1 + 2 otherwise 3 }",
        )
        .expect("both coalescing spellings should compose");
    let Statement::Binding(chained) = &program.functions[0].body.statements[0] else {
        panic!("expected chained coalescing binding");
    };
    let ExpressionKind::NilCoalescing { fallback, .. } = &chained.initializer.kind else {
        panic!("expected coalescing expression");
    };
    assert!(matches!(
        fallback.kind,
        ExpressionKind::NilCoalescing { .. }
    ));

    let Statement::Binding(mixed) = &program.functions[0].body.statements[1] else {
        panic!("expected mixed-precedence binding");
    };
    let ExpressionKind::NilCoalescing { optional, .. } = &mixed.initializer.kind else {
        panic!("expected coalescing expression");
    };
    assert!(matches!(optional.kind, ExpressionKind::Binary { .. }));
}

#[test]
fn nil_coalescing_binds_less_tightly_than_logical_or() {
    let program = parse(
            "fn main() { const first = maybe ?? enabled or fallback const second = enabled or maybe otherwise fallback }",
        )
        .expect("coalescing and logical OR should compose");
    let Statement::Binding(first) = &program.functions[0].body.statements[0] else {
        panic!("expected first binding");
    };
    let ExpressionKind::NilCoalescing { fallback, .. } = &first.initializer.kind else {
        panic!("coalescing should be the outer expression");
    };
    assert!(matches!(
        fallback.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::LogicalOr,
            ..
        }
    ));

    let Statement::Binding(second) = &program.functions[0].body.statements[1] else {
        panic!("expected second binding");
    };
    let ExpressionKind::NilCoalescing { optional, .. } = &second.initializer.kind else {
        panic!("coalescing should be the outer expression");
    };
    assert!(matches!(
        optional.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::LogicalOr,
            ..
        }
    ));
}

#[test]
fn parses_interpolated_strings_and_decodes_escapes() {
    let program = parse(r#"fn main() { print("Hello, \(uppercase("Ashe"))!\n") }"#)
        .expect("interpolation expression should parse");
    let Statement::Expression(call) = &program.functions[0].body.statements[0] else {
        panic!("expected print call");
    };
    let ExpressionKind::Call { arguments, .. } = &call.kind else {
        panic!("expected call expression");
    };
    let ExpressionKind::StringInterpolation(parts) = &arguments[0].kind else {
        panic!("expected interpolated string");
    };
    assert!(matches!(&parts[0], StringPart::Text(text) if text == "Hello, "));
    let StringPart::Interpolation(expression) = &parts[1] else {
        panic!("expected interpolation expression");
    };
    assert!(matches!(expression.kind, ExpressionKind::Call { .. }));
    assert!(matches!(&parts[2], StringPart::Text(text) if text == "!\n"));
}

#[test]
fn parses_multiline_strings_and_preserves_content() {
    let program = parse("fn main() { print(\"\"\"first\n  second\\n\\(1)\"\"\") }")
        .expect("triple-quoted string should parse");
    let Statement::Expression(call) = &program.functions[0].body.statements[0] else {
        panic!("expected print call");
    };
    let ExpressionKind::Call { arguments, .. } = &call.kind else {
        panic!("expected call expression");
    };
    let ExpressionKind::StringInterpolation(parts) = &arguments[0].kind else {
        panic!("expected interpolation");
    };
    assert!(matches!(&parts[0], StringPart::Text(text) if text == "first\n  second\n"));
    assert!(matches!(parts[1], StringPart::Interpolation(_)));
}

#[test]
fn parses_single_scalar_character_literals_and_escapes() {
    let program =
        parse(r"fn main() { print('ñ') print('\n') }").expect("character literals should parse");
    let Statement::Expression(first) = &program.functions[0].body.statements[0] else {
        panic!("expected print expression");
    };
    let ExpressionKind::Call { arguments, .. } = &first.kind else {
        panic!("expected call");
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::CharacterLiteral('ñ')
    ));

    let Statement::Expression(second) = &program.functions[0].body.statements[1] else {
        panic!("expected print expression");
    };
    let ExpressionKind::Call { arguments, .. } = &second.kind else {
        panic!("expected call");
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::CharacterLiteral('\n')
    ));
}

#[test]
fn rejects_character_literals_with_invalid_scalar_count_or_escape() {
    for source in [
        "fn main() { print('') }",
        "fn main() { print('ab') }",
        r"fn main() { print('\q') }",
    ] {
        assert!(matches!(
            parse(source),
            Err(FrontendError::Syntax(super::ParseError {
                kind: ParseErrorKind::InvalidCharacterLiteral,
                ..
            }))
        ));
    }
}

#[test]
fn rejects_unknown_escapes_and_nested_interpolation() {
    let unknown = parse(r#"fn main() { print("bad\q") }"#).expect_err("unknown escape should fail");
    assert!(matches!(
        unknown,
        FrontendError::Syntax(super::ParseError {
            kind: ParseErrorKind::InvalidStringEscape('q'),
            ..
        })
    ));

    let nested = parse(r#"fn main() { print("\(wrap("nested \(value)"))") }"#)
        .expect_err("nested interpolation is unsupported");
    assert!(matches!(
        nested,
        FrontendError::Syntax(super::ParseError {
            kind: ParseErrorKind::NestedInterpolation,
            ..
        })
    ));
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
fn parses_unconstrained_generic_function_parameters() {
    let program = parse(
            "fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn main() {}",
        )
        .expect("generic function syntax should parse");
    assert_eq!(program.functions[0].type_parameters[0].name, "T");
    assert_eq!(program.functions[1].type_parameters.len(), 2);
    assert_eq!(program.functions[1].type_parameters[0].name, "A");
    assert_eq!(program.functions[1].type_parameters[1].name, "B");
}

#[test]
fn parses_empty_user_protocol_declarations() {
    let program =
        parse("protocol Sendable {} struct Message: Sendable { text: String } fn main() {}")
            .expect("empty protocol declaration should parse");
    assert_eq!(program.protocols.len(), 1);
    assert_eq!(program.protocols[0].name, "Sendable");
    assert_eq!(program.structs[0].conformances, ["Sendable"]);
}

#[test]
fn parses_get_only_protocol_property_requirements() {
    let program = parse(
            "protocol Identifiable { var id: Int { get } } struct User: Identifiable { id: Int } fn main() {}",
        )
        .expect("get-only protocol property should parse");
    assert_eq!(program.protocols[0].properties.len(), 1);
    assert_eq!(program.protocols[0].properties[0].name, "id");

    assert!(parse("protocol Identifiable { var id: Int { get set } } fn main() {}").is_err());
}

#[test]
fn parses_protocol_constrained_generic_parameters() {
    let program = parse(
        "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() {}",
    )
    .expect("protocol constraints should parse");
    assert_eq!(program.functions[0].type_parameters[0].name, "T");
    assert_eq!(
        program.functions[0].type_parameters[0].constraints,
        ["Equatable"]
    );
}

#[test]
fn parses_composed_generic_protocol_constraints() {
    let program = parse(
            "protocol Marker {} fn equal<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn main() {}",
        )
        .expect("composed protocol constraints should parse");
    assert_eq!(
        program.functions[0].type_parameters[0].constraints,
        ["Equatable", "Marker"]
    );
}

#[test]
fn parses_explicit_builtin_protocol_conformances() {
    let program = parse(
            "struct Point: Equatable { x: Int } enum Direction: Equatable { case north case south } fn main() {}",
        )
        .expect("explicit protocol conformances should parse");
    assert_eq!(program.structs[0].conformances, ["Equatable"]);
    assert_eq!(program.enums[0].conformances, ["Equatable"]);
}

#[test]
fn parses_generic_array_types_literals_members_and_subscripts() {
    let program = parse(
        "fn main() { const values: Array<Int> = [1, 2] print(values.count) print(values[0]) }",
    )
    .expect("array syntax should parse");
    assert_eq!(program.functions[0].body.statements.len(), 3);
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected array binding")
    };
    let ty = binding.type_annotation.as_ref().expect("annotated type");
    let TypeNameKind::Named { name, arguments } = &ty.kind else {
        panic!("expected named generic type")
    };
    assert_eq!(name, "Array");
    assert_eq!(arguments.len(), 1);
    assert!(matches!(
        &arguments[0].kind,
        TypeNameKind::Named { name, .. } if name == "Int"
    ));
    assert!(matches!(
        binding.initializer.kind,
        ExpressionKind::ArrayLiteral(_)
    ));
    let Statement::Expression(call) = &program.functions[0].body.statements[2] else {
        panic!("expected print call")
    };
    let ExpressionKind::Call { arguments, .. } = &call.kind else {
        panic!("expected call")
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::Subscript { .. }
    ));
}

#[test]
fn parses_nested_tuple_binding_patterns_and_annotations() {
    let program =
        parse("fn main() { const (status, (payload, code)): (Int, (String, Int)) = result }")
            .expect("nested tuple binding should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    let BindingPattern::Tuple { elements, .. } = &binding.pattern else {
        panic!("expected a tuple binding pattern");
    };
    assert_eq!(elements.len(), 2);
    assert!(matches!(
        &elements[1],
        BindingPattern::Tuple { elements, .. }
            if elements.len() == 2
                && matches!(&elements[0], BindingPattern::Name { name, .. } if name == "payload")
    ));
    assert!(binding.type_annotation.is_some());
}

#[test]
fn parses_positional_tuple_types_literals_and_member_access() {
    let program = parse(
            "fn echo(pair: (Int, String)) -> (Int, String) { return pair } fn main() { const pair: (Int, String) = (42, \"Ashe\",) print(pair.0) print(pair.1) }",
        )
        .expect("tuple syntax should parse");
    let function = &program.functions[0];
    assert!(matches!(
        &function.parameters[0].type_name.kind,
        TypeNameKind::Tuple(elements) if elements.len() == 2
    ));
    let Statement::Binding(binding) = &program.functions[1].body.statements[0] else {
        panic!("expected tuple binding")
    };
    assert!(matches!(
        binding.initializer.kind,
        ExpressionKind::TupleLiteral(_)
    ));
    for statement in &program.functions[1].body.statements[1..] {
        let Statement::Expression(call) = statement else {
            panic!("expected print call")
        };
        let ExpressionKind::Call { arguments, .. } = &call.kind else {
            panic!("expected call expression")
        };
        assert!(matches!(
            arguments[0].kind,
            ExpressionKind::MemberAccess { ref member, .. } if member == "0" || member == "1"
        ));
    }
}

#[test]
fn parses_stored_struct_fields_named_initializers_and_access() {
    let program = parse(
            "struct Point { x: Int, y: Int, } fn main() { var point = Point(y: 2, x: 1) point.x = 3 print(point.x) }",
        )
        .expect("struct syntax should parse");
    assert_eq!(program.structs.len(), 1);
    assert_eq!(program.structs[0].name, "Point");
    assert_eq!(program.structs[0].fields.len(), 2);
    let Statement::Binding(point) = &program.functions[0].body.statements[0] else {
        panic!("expected struct value binding");
    };
    let ExpressionKind::StructLiteral { name, fields } = &point.initializer.kind else {
        panic!("expected named struct initializer");
    };
    assert_eq!(name, "Point");
    assert_eq!(
        fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["y", "x"]
    );
    let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
        panic!("expected field assignment");
    };
    assert!(matches!(
        &assignment.target.kind,
        ExpressionKind::MemberAccess { .. }
    ));
    let Statement::Expression(print) = &program.functions[0].body.statements[2] else {
        panic!("expected member access expression");
    };
    let ExpressionKind::Call { arguments, .. } = &print.kind else {
        panic!("expected print call");
    };
    assert!(matches!(
        arguments[0].kind,
        ExpressionKind::MemberAccess { .. }
    ));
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

#[test]
fn parses_payload_free_enums_and_exhaustive_switch_branches() {
    let program = parse("enum Direction { case north case south } fn main() { const direction = Direction.north switch direction { case .north { print(1) } case .south { print(2) } } }")
            .expect("enum and switch syntax should parse");
    assert_eq!(program.enums[0].name, "Direction");
    assert_eq!(
        program.enums[0]
            .cases
            .iter()
            .map(|case| case.name.as_str())
            .collect::<Vec<_>>(),
        ["north", "south"]
    );
    let Statement::Switch { value, cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert!(matches!(value.kind, ExpressionKind::Identifier(ref name) if name == "direction"));
    assert_eq!(
        cases
            .iter()
            .map(|case| case.case_name.as_deref())
            .collect::<Vec<_>>(),
        [Some("north"), Some("south")]
    );
}

#[test]
fn parses_associated_enum_values_and_case_bindings() {
    let program = parse(
            "enum Outcome { case success(String,) case failure(Int) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case .failure(code) { print(code) } } }",
        )
        .expect("associated enum payloads should parse");
    assert_eq!(program.enums[0].cases[0].payload_types.len(), 1);
    assert_eq!(program.enums[0].cases[1].payload_types.len(), 1);
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert!(matches!(
        &cases[0].payload_bindings[0],
        BindingPattern::Name { name, .. } if name == "value"
    ));
    assert!(matches!(
        &cases[1].payload_bindings[0],
        BindingPattern::Name { name, .. } if name == "code"
    ));
}

#[test]
fn parses_provisional_wildcard_switch_branch() {
    let program = parse(
            "enum Outcome { case success(String) case failure(Int) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case _ { print(\"other\") } } }",
        )
        .expect("wildcard switch branch should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert_eq!(cases[0].case_name.as_deref(), Some("success"));
    assert_eq!(cases[1].case_name, None);
    assert!(cases[1].payload_bindings.is_empty());
}

#[test]
fn parses_discarded_enum_payloads() {
    let program = parse(
            "enum Response { case value(String, Int) } fn main() { const result = Response.value(\"ok\", 201) switch result { case .value(_, status) { print(status) } } }",
        )
        .expect("discarded enum payload should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    assert!(matches!(
        cases[0].payload_bindings[0],
        BindingPattern::Discard { .. }
    ));
    assert!(matches!(
        &cases[0].payload_bindings[1],
        BindingPattern::Name { name, .. } if name == "status"
    ));
}

#[test]
fn parses_nested_tuple_patterns_in_enum_payloads() {
    let program = parse(
            "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))) { print(name) print(count) } case .empty {} } }",
        )
        .expect("nested tuple payload patterns should parse");
    let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected switch statement");
    };
    let BindingPattern::Tuple { elements, .. } = &cases[0].payload_bindings[0] else {
        panic!("expected outer tuple pattern");
    };
    assert!(matches!(
        &elements[0],
        BindingPattern::Name { name, .. } if name == "name"
    ));
    let BindingPattern::Tuple { elements, .. } = &elements[1] else {
        panic!("expected nested tuple pattern");
    };
    assert!(matches!(
        &elements[0],
        BindingPattern::Name { name, .. } if name == "count"
    ));
    assert!(matches!(elements[1], BindingPattern::Discard { .. }));
}

#[test]
fn rejects_empty_enums_and_switches() {
    assert!(parse("enum Empty {} fn main() {}").is_err());
    assert!(parse("fn main() { switch value {} }").is_err());
}
