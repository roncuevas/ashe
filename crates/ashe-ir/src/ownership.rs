use crate::{
    AssignmentTarget, BindingPattern, DropBinding, Enum, Expression, ExpressionKind, Program, Span,
    Statement, StringPart, Struct, SwitchCase, Type, ValueOwnership, type_contains_owned_storage,
};

pub(super) fn insert_array_retains(program: &mut Program) {
    let Program {
        enums,
        structs,
        functions,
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
        ExpressionKind::Unary { operand, .. }
        | ExpressionKind::Try {
            expression: operand,
            ..
        } => insert_expression_retains(operand, enums, structs),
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

#[derive(Clone)]
struct OwnedBinding {
    name: String,
    type_: Type,
    span: Span,
}

#[derive(Clone, Default)]
struct DropContext {
    loop_depths: Vec<(usize, usize)>,
    catch_depths: Vec<usize>,
}

pub(super) fn insert_owned_value_drops(program: &mut Program) {
    let Program {
        enums,
        structs,
        functions,
    } = program;
    for function in functions {
        let body = std::mem::take(&mut function.body);
        function.body =
            rewrite_owned_scope(body, Vec::new(), 0, &DropContext::default(), enums, structs);
    }
}

fn rewrite_owned_scope(
    statements: Vec<Statement>,
    mut active: Vec<OwnedBinding>,
    scope_start: usize,
    context: &DropContext,
    enums: &[Enum],
    structs: &[Struct],
) -> Vec<Statement> {
    let mut rewritten = Vec::with_capacity(statements.len() + active.len());
    let error_cleanup_depth = context.catch_depths.last().copied().unwrap_or(0);
    for statement in statements {
        match statement {
            Statement::Binding {
                name,
                mutable,
                type_,
                mut value,
                span,
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                if type_contains_owned_storage(
                    &type_,
                    enums,
                    structs,
                    &mut std::collections::HashSet::new(),
                ) {
                    active.push(OwnedBinding {
                        name: name.clone(),
                        type_: type_.clone(),
                        span,
                    });
                }
                rewritten.push(Statement::Binding {
                    name,
                    mutable,
                    type_,
                    value,
                    span,
                });
            }
            Statement::TupleBinding {
                pattern,
                mutable,
                mut value,
                span,
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                add_pattern_owners(&pattern, &value.type_, span, &mut active, enums, structs);
                rewritten.push(Statement::TupleBinding {
                    pattern,
                    mutable,
                    value,
                    span,
                });
            }
            Statement::Assignment {
                mut target,
                mut value,
                is_try,
                span,
                ..
            } => {
                if let AssignmentTarget::ArrayElement { index, .. } = &mut target {
                    annotate_error_drops(index, &active, error_cleanup_depth);
                }
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                let drops = assignment_drop_targets(&target, &active, enums, structs);
                let error_drops = if is_try {
                    drop_binding_targets(&active, error_cleanup_depth)
                } else {
                    Vec::new()
                };
                rewritten.push(Statement::Assignment {
                    target,
                    value,
                    drops,
                    error_drops,
                    is_try,
                    span,
                });
            }
            Statement::Return {
                mut value, span, ..
            } => {
                let drops = drop_binding_targets(&active, 0);
                if let Some(value) = &mut value {
                    annotate_error_drops(value, &active, error_cleanup_depth);
                }
                rewritten.push(Statement::Return { value, drops, span });
            }
            Statement::Throw {
                mut value, span, ..
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                let error_drops = drop_binding_targets(&active, error_cleanup_depth);
                rewritten.push(Statement::Throw {
                    value,
                    error_drops,
                    span,
                });
            }
            Statement::If {
                mut condition,
                then_body,
                else_body,
                span,
            } => {
                annotate_error_drops(&mut condition, &active, error_cleanup_depth);
                let branch_start = active.len();
                let then_body = rewrite_owned_scope(
                    then_body,
                    active.clone(),
                    branch_start,
                    context,
                    enums,
                    structs,
                );
                let else_body = else_body.map(|body| {
                    rewrite_owned_scope(body, active.clone(), branch_start, context, enums, structs)
                });
                rewritten.push(Statement::If {
                    condition,
                    then_body,
                    else_body,
                    span,
                });
            }
            Statement::IfLet {
                name,
                mut optional,
                then_body,
                else_body,
                span,
            } => {
                annotate_error_drops(&mut optional, &active, error_cleanup_depth);
                let branch_start = active.len();
                let mut then_active = active.clone();
                if let Type::Optional(inner) = &optional.type_
                    && type_contains_owned_storage(inner, enums, structs, &mut Default::default())
                {
                    then_active.push(OwnedBinding {
                        name: name.clone(),
                        type_: *inner.clone(),
                        span,
                    });
                }
                let then_body = rewrite_owned_scope(
                    then_body,
                    then_active,
                    branch_start,
                    context,
                    enums,
                    structs,
                );
                let else_body = else_body.map(|body| {
                    rewrite_owned_scope(body, active.clone(), branch_start, context, enums, structs)
                });
                rewritten.push(Statement::IfLet {
                    name,
                    optional,
                    then_body,
                    else_body,
                    span,
                });
            }
            Statement::While {
                mut condition,
                body,
                span,
            } => {
                annotate_error_drops(&mut condition, &active, error_cleanup_depth);
                let mut loop_context = context.clone();
                loop_context.loop_depths.push((active.len(), active.len()));
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::While {
                    condition,
                    body,
                    span,
                });
            }
            Statement::DoWhile {
                body,
                mut condition,
                span,
            } => {
                annotate_error_drops(&mut condition, &active, error_cleanup_depth);
                let mut loop_context = context.clone();
                loop_context.loop_depths.push((active.len(), active.len()));
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::DoWhile {
                    body,
                    condition,
                    span,
                });
            }
            Statement::ForInRange {
                name,
                mut start,
                mut end,
                inclusive,
                body,
                span,
            } => {
                annotate_error_drops(&mut start, &active, error_cleanup_depth);
                annotate_error_drops(&mut end, &active, error_cleanup_depth);
                let mut loop_context = context.clone();
                loop_context.loop_depths.push((active.len(), active.len()));
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::ForInRange {
                    name,
                    start,
                    end,
                    inclusive,
                    body,
                    span,
                });
            }
            Statement::ForInCollection {
                name,
                mut collection,
                snapshot_binding,
                body,
                span,
            } => {
                annotate_error_drops(&mut collection, &active, error_cleanup_depth);
                let mut loop_active = active.clone();
                loop_active.push(OwnedBinding {
                    name: snapshot_binding.clone(),
                    type_: collection.type_.clone(),
                    span,
                });
                let loop_scope_start = loop_active.len();
                let mut loop_context = context.clone();
                loop_context
                    .loop_depths
                    .push((loop_scope_start, loop_scope_start));
                let body = rewrite_owned_scope(
                    body,
                    loop_active,
                    loop_scope_start,
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::ForInCollection {
                    name,
                    collection,
                    snapshot_binding,
                    body,
                    span,
                });
            }
            Statement::Break { span } => {
                if let Some((break_depth, _)) = context.loop_depths.last() {
                    rewritten.extend(drop_bindings(&active, *break_depth));
                }
                rewritten.push(Statement::Break { span });
            }
            Statement::Continue { span } => {
                if let Some((_, continue_depth)) = context.loop_depths.last() {
                    rewritten.extend(drop_bindings(&active, *continue_depth));
                }
                rewritten.push(Statement::Continue { span });
            }
            Statement::Drop { name, type_, span } => {
                rewritten.push(Statement::Drop { name, type_, span });
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => {
                let mut body_context = context.clone();
                body_context.catch_depths.push(active.len());
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &body_context,
                    enums,
                    structs,
                );
                let mut catch_active = active.clone();
                catch_active.push(OwnedBinding {
                    name: error_name.clone(),
                    type_: Type::Error,
                    span,
                });
                let catch_body = rewrite_owned_scope(
                    catch_body,
                    catch_active,
                    active.len(),
                    context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::DoCatch {
                    body,
                    error_name,
                    catch_body,
                    span,
                });
            }
            Statement::Expression(mut expression) => {
                annotate_error_drops(&mut expression, &active, error_cleanup_depth);
                rewritten.push(Statement::Expression(expression));
            }
            Statement::Switch {
                mut value,
                cases,
                span,
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                let cases = cases
                    .into_iter()
                    .map(|mut case| {
                        let mut case_active = active.clone();
                        add_switch_case_owners(
                            &case,
                            &value.type_,
                            span,
                            &mut case_active,
                            enums,
                            structs,
                        );
                        let body = std::mem::take(&mut case.body);
                        case.body = rewrite_owned_scope(
                            body,
                            case_active,
                            active.len(),
                            context,
                            enums,
                            structs,
                        );
                        case
                    })
                    .collect();
                rewritten.push(Statement::Switch { value, cases, span });
            }
        }
    }
    rewritten.extend(drop_bindings(&active, scope_start));
    rewritten
}

fn add_switch_case_owners(
    case: &SwitchCase,
    switch_type: &Type,
    span: Span,
    active: &mut Vec<OwnedBinding>,
    enums: &[Enum],
    structs: &[Struct],
) {
    let (Type::Enum(name), Some(tag)) = (switch_type, case.tag) else {
        return;
    };
    let Some(payload_types) = enums
        .iter()
        .find(|enum_| enum_.name == *name)
        .and_then(|enum_| enum_.cases.get(tag as usize))
        .map(|case| case.payload_types.as_slice())
    else {
        return;
    };
    for (pattern, type_) in case.payload_bindings.iter().zip(payload_types) {
        add_pattern_owners(pattern, type_, span, active, enums, structs);
    }
}

fn add_pattern_owners(
    pattern: &BindingPattern,
    type_: &Type,
    span: Span,
    active: &mut Vec<OwnedBinding>,
    enums: &[Enum],
    structs: &[Struct],
) {
    match (pattern, type_) {
        (BindingPattern::Name(name), type_)
            if type_contains_owned_storage(type_, enums, structs, &mut Default::default()) =>
        {
            active.push(OwnedBinding {
                name: name.clone(),
                type_: type_.clone(),
                span,
            });
        }
        (BindingPattern::Tuple(patterns), Type::Tuple(types)) => {
            for (pattern, type_) in patterns.iter().zip(types) {
                add_pattern_owners(pattern, type_, span, active, enums, structs);
            }
        }
        _ => {}
    }
}

fn drop_bindings(active: &[OwnedBinding], depth: usize) -> Vec<Statement> {
    drop_binding_targets(active, depth)
        .into_iter()
        .map(|binding| Statement::Drop {
            name: binding.name,
            type_: binding.type_,
            span: binding.span,
        })
        .collect()
}

fn drop_binding_targets(active: &[OwnedBinding], depth: usize) -> Vec<DropBinding> {
    active[depth.min(active.len())..]
        .iter()
        .rev()
        .map(|binding| DropBinding {
            name: binding.name.clone(),
            type_: binding.type_.clone(),
            span: binding.span,
            path: Vec::new(),
        })
        .collect()
}

fn assignment_drop_targets(
    target: &AssignmentTarget,
    active: &[OwnedBinding],
    enums: &[Enum],
    structs: &[Struct],
) -> Vec<DropBinding> {
    let (name, path) = match target {
        AssignmentTarget::Binding(name) => (name, &[][..]),
        AssignmentTarget::AggregateMembers { binding, path } => (binding, path.as_slice()),
        AssignmentTarget::ArrayElement { .. } => return Vec::new(),
    };
    let Some(owner) = active.iter().rev().find(|owner| owner.name == *name) else {
        return Vec::new();
    };
    let Some(type_) = aggregate_member_path_type(&owner.type_, path, structs) else {
        return Vec::new();
    };
    if !type_contains_owned_storage(
        &type_,
        enums,
        structs,
        &mut std::collections::HashSet::new(),
    ) {
        return Vec::new();
    }
    vec![DropBinding {
        name: owner.name.clone(),
        type_,
        span: owner.span,
        path: path.to_vec(),
    }]
}

fn aggregate_member_path_type(
    root_type: &Type,
    path: &[String],
    structs: &[Struct],
) -> Option<Type> {
    let mut current = root_type.clone();
    for member in path {
        current = match &current {
            Type::Struct(name) => structs
                .iter()
                .find(|structure| structure.name == *name)?
                .fields
                .iter()
                .find(|field| field.name == *member)?
                .type_
                .clone(),
            Type::Tuple(elements) => elements.get(member.parse::<usize>().ok()?)?.clone(),
            _ => return None,
        };
    }
    Some(current)
}

fn annotate_error_drops(
    expression: &mut Expression,
    active: &[OwnedBinding],
    cleanup_depth: usize,
) {
    match &mut expression.kind {
        ExpressionKind::Try {
            expression: inner,
            error_drops,
        } => {
            *error_drops = drop_binding_targets(active, cleanup_depth);
            annotate_error_drops(inner, active, cleanup_depth);
        }
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let StringPart::Interpolation(value) = part {
                    annotate_error_drops(value, active, cleanup_depth);
                }
            }
        }
        ExpressionKind::OptionalSome(value)
        | ExpressionKind::Retain(value)
        | ExpressionKind::Unary { operand: value, .. }
        | ExpressionKind::MemberAccess { target: value, .. } => {
            annotate_error_drops(value, active, cleanup_depth)
        }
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
            annotate_error_drops(optional, active, cleanup_depth);
            annotate_error_drops(fallback, active, cleanup_depth);
        }
        ExpressionKind::StructLiteral { fields, .. } => {
            for (_, value) in fields {
                annotate_error_drops(value, active, cleanup_depth);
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
                annotate_error_drops(argument, active, cleanup_depth);
            }
        }
        ExpressionKind::ArrayAppend { value, .. } => {
            annotate_error_drops(value, active, cleanup_depth);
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
