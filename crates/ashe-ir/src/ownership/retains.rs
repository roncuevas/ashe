use super::*;

pub(crate) fn insert_array_retains(program: &mut Program) {
    let Program {
        enums,
        structs,
        functions,
        ..
    } = program;
    for function in functions {
        insert_statement_retains(&mut function.body, enums, structs);
    }
}

fn insert_statement_retains(statements: &mut [Statement], enums: &[Enum], structs: &[Struct]) {
    for statement in statements {
        match statement {
            Statement::Binding { value, .. } | Statement::TupleBinding { value, .. } => {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
            Statement::Assignment { target, value, .. } => {
                if let AssignmentTarget::ArrayElement { index, .. } = target {
                    insert_expression_retains(index, enums, structs);
                }
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    insert_expression_retains(value, enums, structs);
                    retain_if_borrowed(value, enums, structs);
                }
            }
            Statement::Throw { value, .. } => {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                insert_expression_retains(condition, enums, structs);
                insert_statement_retains(then_body, enums, structs);
                if let Some(else_body) = else_body {
                    insert_statement_retains(else_body, enums, structs);
                }
            }
            Statement::IfLet {
                optional,
                then_body,
                else_body,
                ..
            } => {
                insert_expression_retains(optional, enums, structs);
                retain_if_borrowed(optional, enums, structs);
                insert_statement_retains(then_body, enums, structs);
                if let Some(else_body) = else_body {
                    insert_statement_retains(else_body, enums, structs);
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                insert_expression_retains(condition, enums, structs);
                insert_statement_retains(body, enums, structs);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                insert_statement_retains(body, enums, structs);
                insert_expression_retains(condition, enums, structs);
            }
            Statement::ForInRange {
                start, end, body, ..
            } => {
                insert_expression_retains(start, enums, structs);
                insert_expression_retains(end, enums, structs);
                insert_statement_retains(body, enums, structs);
            }
            Statement::ForInCollection {
                collection, body, ..
            } => {
                insert_expression_retains(collection, enums, structs);
                retain_if_borrowed(collection, enums, structs);
                insert_statement_retains(body, enums, structs);
            }
            Statement::DoCatch {
                body, catch_body, ..
            } => {
                insert_statement_retains(body, enums, structs);
                insert_statement_retains(catch_body, enums, structs);
            }
            Statement::TaskGroup { body, .. } => insert_statement_retains(body, enums, structs),
            Statement::Expression(expression) => {
                insert_expression_retains(expression, enums, structs)
            }
            Statement::Switch { value, cases, .. } => {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
                for case in cases {
                    insert_statement_retains(&mut case.body, enums, structs);
                }
            }
            Statement::Break { .. } | Statement::Continue { .. } | Statement::Drop { .. } => {}
        }
    }
}

fn insert_expression_retains(expression: &mut Expression, enums: &[Enum], structs: &[Struct]) {
    match &mut expression.kind {
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let StringPart::Interpolation(value) = part {
                    insert_expression_retains(value, enums, structs);
                }
            }
        }
        ExpressionKind::OptionalSome(value) => {
            insert_expression_retains(value, enums, structs);
            retain_if_borrowed(value, enums, structs);
        }
        ExpressionKind::Retain(value) => {
            insert_expression_retains(value, enums, structs);
        }
        ExpressionKind::NilCoalescing { optional, fallback } => {
            insert_expression_retains(optional, enums, structs);
            insert_expression_retains(fallback, enums, structs);
            retain_if_borrowed(optional, enums, structs);
            retain_if_borrowed(fallback, enums, structs);
        }
        ExpressionKind::StructLiteral { fields, .. } => {
            for (_, value) in fields {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
        }
        ExpressionKind::Move(operand)
        | ExpressionKind::Unary { operand, .. }
        | ExpressionKind::Try {
            expression: operand,
            ..
        }
        | ExpressionKind::Await(operand) => insert_expression_retains(operand, enums, structs),
        ExpressionKind::UnsafeBlock {
            body,
            value,
            cleanup: _,
        } => {
            insert_statement_retains(body, enums, structs);
            if let Some(value) = value {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
        }
        ExpressionKind::Binary { left, right, .. } => {
            insert_expression_retains(left, enums, structs);
            insert_expression_retains(right, enums, structs);
        }
        ExpressionKind::Call { arguments, .. } => {
            for argument in arguments {
                insert_expression_retains(argument, enums, structs);
            }
        }
        ExpressionKind::ArrayAppend { value, .. } => {
            insert_expression_retains(value, enums, structs);
            retain_if_borrowed(value, enums, structs);
        }
        ExpressionKind::ArrayLiteral(values)
        | ExpressionKind::TupleLiteral(values)
        | ExpressionKind::EnumCase {
            payloads: values, ..
        } => {
            for value in values {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
        }
        ExpressionKind::Subscript { target, index } => {
            insert_expression_retains(target, enums, structs);
            insert_expression_retains(index, enums, structs);
        }
        ExpressionKind::MemberAccess { target, .. } => {
            insert_expression_retains(target, enums, structs)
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

fn retain_if_borrowed(expression: &mut Expression, enums: &[Enum], structs: &[Struct]) {
    if expression.ownership != ValueOwnership::Borrowed
        || !type_contains_owned_storage(
            &expression.type_,
            enums,
            structs,
            &mut std::collections::HashSet::new(),
        )
    {
        return;
    }
    let value = Box::new(expression.clone());
    expression.kind = ExpressionKind::Retain(value);
    expression.ownership = ValueOwnership::Owned;
}
