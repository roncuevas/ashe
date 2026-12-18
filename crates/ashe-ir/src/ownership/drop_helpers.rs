use super::*;

pub(super) fn add_switch_case_owners(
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

pub(super) fn add_pattern_owners(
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

pub(super) fn drop_bindings(active: &[OwnedBinding], depth: usize) -> Vec<Statement> {
    drop_binding_targets(active, depth)
        .into_iter()
        .map(|binding| Statement::Drop {
            name: binding.name,
            type_: binding.type_,
            span: binding.span,
        })
        .collect()
}

pub(super) fn drop_binding_targets(active: &[OwnedBinding], depth: usize) -> Vec<DropBinding> {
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

pub(super) fn assignment_drop_targets(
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

pub(super) fn aggregate_member_path_type(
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

pub(super) fn annotate_error_drops(
    expression: &mut Expression,
    active: &[OwnedBinding],
    context: &DropContext,
    enums: &[Enum],
    structs: &[Struct],
) {
    let cleanup_depth = context.catch_depths.last().copied().unwrap_or(0);
    match &mut expression.kind {
        ExpressionKind::Try {
            expression: inner,
            error_drops,
        } => {
            *error_drops = drop_binding_targets(active, cleanup_depth);
            annotate_error_drops(inner, active, context, enums, structs);
        }
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let StringPart::Interpolation(value) = part {
                    annotate_error_drops(value, active, context, enums, structs);
                }
            }
        }
        ExpressionKind::Move(value)
        | ExpressionKind::Await(value)
        | ExpressionKind::OptionalSome(value)
        | ExpressionKind::Retain(value)
        | ExpressionKind::Unary { operand: value, .. }
        | ExpressionKind::MemberAccess { target: value, .. } => {
            annotate_error_drops(value, active, context, enums, structs)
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
            annotate_error_drops(optional, active, context, enums, structs);
            annotate_error_drops(fallback, active, context, enums, structs);
        }
        ExpressionKind::StructLiteral { fields, .. } => {
            for (_, value) in fields {
                annotate_error_drops(value, active, context, enums, structs);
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
                annotate_error_drops(argument, active, context, enums, structs);
            }
        }
        ExpressionKind::ArrayAppend { value, .. } => {
            annotate_error_drops(value, active, context, enums, structs);
        }
        ExpressionKind::UnsafeBlock {
            body,
            value,
            cleanup,
        } => {
            let mut statements = std::mem::take(body);
            if let Some(value) = value.take() {
                statements.push(Statement::Expression(*value));
            }
            let mut rewritten = super::rewrite_owned_scope(
                statements,
                active.to_vec(),
                active.len(),
                context,
                enums,
                structs,
            );
            let mut drops = Vec::new();
            while matches!(rewritten.last(), Some(Statement::Drop { .. })) {
                if let Some(Statement::Drop { name, type_, span }) = rewritten.pop() {
                    drops.push(DropBinding {
                        name,
                        type_,
                        span,
                        path: Vec::new(),
                    });
                }
            }
            drops.reverse();
            let result = match rewritten.last() {
                Some(Statement::Expression(_)) => match rewritten.pop() {
                    Some(Statement::Expression(value)) => Some(Box::new(value)),
                    _ => unreachable!("matched expression statement"),
                },
                _ => None,
            };
            *body = rewritten;
            *value = result;
            *cleanup = drops;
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
