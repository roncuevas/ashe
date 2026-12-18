use super::*;

pub(super) fn move_sources(body: &[Statement]) -> HashSet<String> {
    fn expression(value: &Expression, names: &mut HashSet<String>) {
        match &value.kind {
            ExpressionKind::Move(inner) => {
                if let ExpressionKind::Identifier(name) = &inner.kind {
                    names.insert(name.clone());
                }
                expression(inner, names);
            }
            ExpressionKind::StringInterpolation(parts) => {
                for part in parts {
                    if let StringPart::Interpolation(value) = part {
                        expression(value, names);
                    }
                }
            }
            ExpressionKind::OptionalSome(value)
            | ExpressionKind::Retain(value)
            | ExpressionKind::Unary { operand: value, .. }
            | ExpressionKind::Try {
                expression: value, ..
            }
            | ExpressionKind::Await(value)
            | ExpressionKind::MemberAccess { target: value, .. } => expression(value, names),
            ExpressionKind::NilCoalescing { optional, fallback }
            | ExpressionKind::Binary {
                left: optional,
                right: fallback,
                ..
            }
            | ExpressionKind::Subscript {
                target: optional,
                index: fallback,
            } => {
                expression(optional, names);
                expression(fallback, names);
            }
            ExpressionKind::StructLiteral { fields, .. } => {
                for (_, value) in fields {
                    expression(value, names);
                }
            }
            ExpressionKind::Call { arguments, .. }
            | ExpressionKind::ArrayLiteral(arguments)
            | ExpressionKind::TupleLiteral(arguments)
            | ExpressionKind::EnumCase {
                payloads: arguments,
                ..
            } => {
                for argument in arguments {
                    expression(argument, names);
                }
            }
            ExpressionKind::ArrayAppend { value, .. } => expression(value, names),
            ExpressionKind::UnsafeBlock { body, value, .. } => {
                statements(body, names);
                if let Some(value) = value {
                    expression(value, names);
                }
            }
            ExpressionKind::Identifier(_)
            | ExpressionKind::IntegerLiteral(_)
            | ExpressionKind::FloatLiteral(_)
            | ExpressionKind::CharacterLiteral(_)
            | ExpressionKind::StringLiteral(_)
            | ExpressionKind::BooleanLiteral(_)
            | ExpressionKind::NilLiteral => {}
        }
    }

    fn statements(body: &[Statement], names: &mut HashSet<String>) {
        for statement in body {
            match statement {
                Statement::Binding { value, .. }
                | Statement::TupleBinding { value, .. }
                | Statement::Expression(value)
                | Statement::Throw { value, .. } => expression(value, names),
                Statement::Assignment { value, .. } => expression(value, names),
                Statement::Return { value, .. } => {
                    if let Some(value) = value {
                        expression(value, names);
                    }
                }
                Statement::If {
                    condition,
                    then_body,
                    else_body,
                    ..
                } => {
                    expression(condition, names);
                    statements(then_body, names);
                    if let Some(body) = else_body {
                        statements(body, names);
                    }
                }
                Statement::IfLet {
                    optional,
                    then_body,
                    else_body,
                    ..
                } => {
                    expression(optional, names);
                    statements(then_body, names);
                    if let Some(body) = else_body {
                        statements(body, names);
                    }
                }
                Statement::While {
                    condition, body, ..
                } => {
                    expression(condition, names);
                    statements(body, names);
                }
                Statement::DoWhile {
                    body, condition, ..
                } => {
                    statements(body, names);
                    expression(condition, names);
                }
                Statement::ForInRange {
                    start, end, body, ..
                } => {
                    expression(start, names);
                    expression(end, names);
                    statements(body, names);
                }
                Statement::ForInCollection {
                    collection, body, ..
                } => {
                    expression(collection, names);
                    statements(body, names);
                }
                Statement::DoCatch {
                    body, catch_body, ..
                } => {
                    statements(body, names);
                    statements(catch_body, names);
                }
                Statement::TaskGroup { body, .. } => statements(body, names),
                Statement::Switch { value, cases, .. } => {
                    expression(value, names);
                    for case in cases {
                        statements(&case.body, names);
                    }
                }
                Statement::Break { .. } | Statement::Continue { .. } | Statement::Drop { .. } => {}
            }
        }
    }

    let mut names = HashSet::new();
    statements(body, &mut names);
    names
}
