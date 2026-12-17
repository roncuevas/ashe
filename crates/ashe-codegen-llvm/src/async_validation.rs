use super::*;

pub(super) fn unsupported_unjoined_async_error(function: &Function) -> Option<Span> {
    fn catches_direct_await(statement: &Statement, child_name: &str) -> bool {
        let Statement::DoCatch { body, .. } = statement else {
            return false;
        };
        let Some(first) = body.first() else {
            return false;
        };
        let value = match first {
            Statement::Binding { value, .. } | Statement::Expression(value) => value,
            _ => return false,
        };
        let ExpressionKind::Try { expression, .. } = &value.kind else {
            return false;
        };
        let ExpressionKind::Await(future) = &expression.kind else {
            return false;
        };
        matches!(&future.kind, ExpressionKind::Identifier(name) if name == child_name)
    }

    fn unhandled_group_child(statements: &[Statement]) -> Option<Span> {
        for statement in statements {
            match statement {
                Statement::TaskGroup { body, .. } => {
                    for (index, statement) in body.iter().enumerate() {
                        let Statement::Binding {
                            name,
                            type_: Type::Future(_, Some(_)),
                            async_child: true,
                            span,
                            ..
                        } = statement
                        else {
                            continue;
                        };
                        if !body[index + 1..]
                            .iter()
                            .any(|statement| catches_direct_await(statement, name))
                        {
                            return Some(*span);
                        }
                    }
                    if let Some(span) = unhandled_group_child(body) {
                        return Some(span);
                    }
                }
                Statement::If {
                    then_body,
                    else_body,
                    ..
                }
                | Statement::IfLet {
                    then_body,
                    else_body,
                    ..
                } => {
                    if let Some(span) = unhandled_group_child(then_body)
                        .or_else(|| else_body.as_deref().and_then(unhandled_group_child))
                    {
                        return Some(span);
                    }
                }
                Statement::While { body, .. }
                | Statement::DoWhile { body, .. }
                | Statement::ForInRange { body, .. }
                | Statement::ForInCollection { body, .. } => {
                    if let Some(span) = unhandled_group_child(body) {
                        return Some(span);
                    }
                }
                Statement::DoCatch {
                    body, catch_body, ..
                } => {
                    if let Some(span) =
                        unhandled_group_child(body).or_else(|| unhandled_group_child(catch_body))
                    {
                        return Some(span);
                    }
                }
                Statement::Switch { cases, .. } => {
                    for case in cases {
                        if let Some(span) = unhandled_group_child(&case.body) {
                            return Some(span);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    unhandled_group_child(&function.body)
}
