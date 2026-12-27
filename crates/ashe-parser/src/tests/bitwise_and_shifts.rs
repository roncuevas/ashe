//! Precedence and shape of `& | ^ ~ << >>`, and the `>>` split in generic closers.

use crate::parse;
use ashe_ast::*;

/// Parses `const result = <source>` and renders the initializer as an
/// s-expression, so precedence and associativity are visible in the assertion.
fn shape(source: &str) -> String {
    let program = parse(&format!("fn main() {{ const result = {source} }}"))
        .expect("expression should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding")
    };
    render(&binding.initializer)
}

fn render(expression: &Expression) -> String {
    match &expression.kind {
        ExpressionKind::Identifier(name) => name.clone(),
        ExpressionKind::IntegerLiteral(digits) => digits.clone(),
        ExpressionKind::Unary { operator, operand } => {
            let symbol = match operator {
                UnaryOperator::BitwiseNot => "~",
                UnaryOperator::Negative => "-",
                UnaryOperator::Positive => "+",
                UnaryOperator::Not => "!",
            };
            format!("({symbol} {})", render(operand))
        }
        ExpressionKind::Binary {
            left,
            operator,
            right,
        } => {
            let symbol = match operator {
                BinaryOperator::BitwiseOr => "|",
                BinaryOperator::BitwiseXor => "^",
                BinaryOperator::BitwiseAnd => "&",
                BinaryOperator::ShiftLeft => "<<",
                BinaryOperator::ShiftRight => ">>",
                BinaryOperator::Equal => "==",
                BinaryOperator::Add => "+",
                BinaryOperator::Subtract => "-",
                BinaryOperator::Multiply => "*",
                BinaryOperator::Divide => "/",
                BinaryOperator::Less => "<",
                BinaryOperator::LogicalOr => "||",
                BinaryOperator::LogicalAnd => "&&",
                other => panic!("unexpected operator in shape test: {other:?}"),
            };
            format!("({symbol} {} {})", render(left), render(right))
        }
        other => panic!("unexpected expression in shape test: {other:?}"),
    }
}

#[test]
fn bitwise_and_binds_tighter_than_equality_and_bitwise_or_loosest() {
    assert_eq!(shape("a & b == 0"), "(== (& a b) 0)");
    assert_eq!(shape("a | b & c"), "(| a (& b c))");
    assert_eq!(shape("a ^ b | c"), "(| (^ a b) c)");
    assert_eq!(shape("a | b ^ c & d"), "(| a (^ b (& c d)))");
}

#[test]
fn shifts_bind_tighter_than_bitwise_and_looser_than_addition() {
    assert_eq!(shape("a & b << 1"), "(& a (<< b 1))");
    assert_eq!(shape("a << 1 + 2"), "(<< a (+ 1 2))");
    assert_eq!(shape("a + b << c"), "(<< (+ a b) c)");
    assert_eq!(shape("a << b << c"), "(<< (<< a b) c)");
    assert_eq!(shape("a >> b >> c"), "(>> (>> a b) c)");
}

#[test]
fn bitwise_not_binds_tighter_than_multiplication() {
    assert_eq!(shape("~a * b"), "(* (~ a) b)");
    assert_eq!(shape("~a & b"), "(& (~ a) b)");
    assert_eq!(shape("~~a"), "(~ (~ a))");
}

#[test]
fn negation_keeps_its_existing_precedence_relative_to_shifts_and_bitwise() {
    // Prefix minus takes multiplicative operators, as before, and binds tighter than shifts.
    assert_eq!(shape("-a * b"), "(- (* a b))");
    assert_eq!(shape("-a << 1"), "(<< (- a) 1)");
}

#[test]
fn logical_operators_stay_loosest_around_bitwise_operators() {
    assert_eq!(shape("a & b == c && d | e"), "(&& (== (& a b) c) (| d e))");
}

#[test]
fn nested_generic_closers_split_a_shift_right_token() {
    let program = parse("fn main() { const values: Array<Array<Int>> = [] }")
        .expect("nested generic annotation should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding")
    };
    let annotation = binding.type_annotation.as_ref().expect("annotated");
    let TypeNameKind::Named { name, arguments } = &annotation.kind else {
        panic!("expected a named generic type")
    };
    assert_eq!(name, "Array");
    let [inner] = arguments.as_slice() else {
        panic!("expected one generic argument")
    };
    let TypeNameKind::Named { name, arguments } = &inner.kind else {
        panic!("expected a nested generic type")
    };
    assert_eq!(name, "Array");
    assert!(matches!(
        arguments.as_slice(),
        [TypeName { kind: TypeNameKind::Named { name, .. }, .. }] if name == "Int"
    ));
}

#[test]
fn shift_right_in_an_expression_still_shifts_after_a_generic_annotation() {
    let program = parse("fn main() { const values: Array<Int> = [] \n const result = 16 >> 2 }")
        .expect("program should parse");
    let Statement::Binding(binding) = &program.functions[0].body.statements[1] else {
        panic!("expected second binding")
    };
    assert_eq!(render(&binding.initializer), "(>> 16 2)");
}
