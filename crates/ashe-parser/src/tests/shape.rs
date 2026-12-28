//! Renders an initializer as an s-expression, so precedence and associativity
//! are visible in assertions.

use crate::parse;
use ashe_ast::*;

/// Parses `const result = <source>` and renders the initializer.
pub(super) fn shape(source: &str) -> String {
    render(&initializer(source))
}

/// Parses `const result = <source>` and returns the initializer.
pub(super) fn initializer(source: &str) -> Expression {
    let program = parse(&format!("fn main() {{ const result = {source} }}"))
        .unwrap_or_else(|error| panic!("`{source}` should parse: {error}"));
    let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
        panic!("expected binding")
    };
    binding.initializer.clone()
}

pub(super) fn render(expression: &Expression) -> String {
    match &expression.kind {
        ExpressionKind::Identifier(name) => name.clone(),
        ExpressionKind::IntegerLiteral(digits) | ExpressionKind::FloatLiteral(digits) => {
            digits.clone()
        }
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
                BinaryOperator::Remainder => "%",
                BinaryOperator::Less => "<",
                BinaryOperator::LogicalOr => "||",
                BinaryOperator::LogicalAnd => "&&",
                other => panic!("unexpected operator in shape test: {other:?}"),
            };
            format!("({symbol} {} {})", render(left), render(right))
        }
        ExpressionKind::NilCoalescing { optional, fallback } => {
            format!("(?? {} {})", render(optional), render(fallback))
        }
        ExpressionKind::Await(operand) => format!("(await {})", render(operand)),
        ExpressionKind::Try(operand) => format!("(try {})", render(operand)),
        ExpressionKind::Call { callee, arguments } => {
            let mut parts = vec![render(callee)];
            parts.extend(arguments.iter().map(render));
            format!("(call {})", parts.join(" "))
        }
        ExpressionKind::MemberAccess { target, member } => {
            format!("(. {} {member})", render(target))
        }
        ExpressionKind::Subscript { target, index } => {
            format!("(index {} {})", render(target), render(index))
        }
        other => panic!("unexpected expression in shape test: {other:?}"),
    }
}
