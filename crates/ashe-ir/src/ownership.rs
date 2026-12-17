use crate::{
    AssignmentTarget, BindingPattern, DropBinding, Enum, Expression, ExpressionKind, Program, Span,
    Statement, StringPart, Struct, SwitchCase, Type, ValueOwnership, type_contains_owned_storage,
};

mod drop_helpers;
mod retains;
use drop_helpers::*;
pub(super) use retains::insert_array_retains;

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
    mutable_borrow_places: Vec<OwnedBinding>,
}

pub(super) fn insert_owned_value_drops(program: &mut Program) {
    let Program {
        enums,
        structs,
        functions,
    } = program;
    for function in functions {
        let body = std::mem::take(&mut function.body);
        let active = function
            .parameters
            .iter()
            .filter(|parameter| {
                matches!(
                    parameter.ownership,
                    crate::ParameterOwnership::Own | crate::ParameterOwnership::Copy
                )
            })
            .filter(|parameter| {
                type_contains_owned_storage(
                    &parameter.type_,
                    enums,
                    structs,
                    &mut std::collections::HashSet::new(),
                )
            })
            .map(|parameter| OwnedBinding {
                name: parameter.name.clone(),
                type_: parameter.type_.clone(),
                span: parameter.span,
            })
            .collect();
        let mutable_borrow_places = function
            .parameters
            .iter()
            .filter(|parameter| {
                parameter.ownership == crate::ParameterOwnership::BorrowMutable
                    && type_contains_owned_storage(
                        &parameter.type_,
                        enums,
                        structs,
                        &mut std::collections::HashSet::new(),
                    )
            })
            .map(|parameter| OwnedBinding {
                name: parameter.name.clone(),
                type_: parameter.type_.clone(),
                span: parameter.span,
            })
            .collect();
        let context = DropContext {
            mutable_borrow_places,
            ..DropContext::default()
        };
        function.body = rewrite_owned_scope(body, active, 0, &context, enums, structs);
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
                async_child,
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
                    async_child,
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
                let mut assignment_owners = context.mutable_borrow_places.clone();
                assignment_owners.extend(active.iter().cloned());
                let drops = assignment_drop_targets(&target, &assignment_owners, enums, structs);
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
            Statement::TaskGroup { body, span } => {
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::TaskGroup { body, span });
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
