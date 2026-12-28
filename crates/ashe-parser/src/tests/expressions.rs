use crate::parse;
use ashe_ast::*;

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
fn parses_unsafe_block_as_an_expression() {
    let program = parse("fn main() { const result = unsafe { 20 + 22 } }")
        .expect("unsafe block expression parses");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding");
    };
    let ExpressionKind::UnsafeBlock(block) = &binding.initializer.kind else {
        panic!("expected unsafe block expression");
    };
    assert!(matches!(block.statements[0], Statement::Expression(_)));
}

#[test]
fn await_binds_to_the_async_call_before_binary_operators() {
    let program = parse("async fn load() { await read() + 1 } fn main() {}")
        .expect("await prefix expression should parse");
    let Statement::Expression(expression) = &program.functions[0].body.statements[0] else {
        panic!("expected expression statement");
    };
    let ExpressionKind::Binary { left, .. } = &expression.kind else {
        panic!("expected binary expression");
    };
    let ExpressionKind::Await(operation) = &left.kind else {
        panic!("await should bind to the left operand");
    };
    assert!(matches!(operation.kind, ExpressionKind::Call { .. }));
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
fn remainder_binds_at_multiplicative_level_and_associates_left() {
    let program = parse("fn main() { const result = 1 + a * b % c }")
        .expect("remainder expression should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding")
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::Add,
        right,
        ..
    } = &binding.initializer.kind
    else {
        panic!("expected addition at the root");
    };
    // `a * b % c` is `(a * b) % c`: same level, left-associative.
    let ExpressionKind::Binary {
        operator: BinaryOperator::Remainder,
        left,
        ..
    } = &right.kind
    else {
        panic!("expected remainder under addition");
    };
    assert!(matches!(
        left.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::Multiply,
            ..
        }
    ));
}
