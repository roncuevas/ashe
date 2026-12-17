use std::collections::{HashMap, HashSet};

use ashe_ast::{Expression, ExpressionKind};

use super::{Type, is_assignable};

pub(super) fn infer_type_arguments(
    expected: &Type,
    actual: &Type,
    substitutions: &mut HashMap<String, Type>,
) -> bool {
    match (expected, actual) {
        (Type::TypeParameter(name), actual) => match substitutions.get(name) {
            Some(previous) => previous == actual,
            None => {
                substitutions.insert(name.clone(), actual.clone());
                true
            }
        },
        (Type::Array(expected), Type::Array(actual))
        | (Type::Optional(expected), Type::Optional(actual)) => {
            infer_type_arguments(expected, actual, substitutions)
        }
        (Type::Future(expected, expected_error), Type::Future(actual, actual_error)) => {
            let output_matches = infer_type_arguments(expected, actual, substitutions);
            let error_matches = match (expected_error, actual_error) {
                (Some(expected), Some(actual)) => {
                    infer_type_arguments(expected, actual, substitutions)
                }
                (None, None) => true,
                _ => false,
            };
            output_matches && error_matches
        }
        (Type::Optional(expected), actual) => infer_type_arguments(expected, actual, substitutions),
        (Type::Tuple(expected), Type::Tuple(actual)) if expected.len() == actual.len() => expected
            .iter()
            .zip(actual)
            .all(|(expected, actual)| infer_type_arguments(expected, actual, substitutions)),
        (expected, actual) => is_assignable(expected, actual),
    }
}

pub(super) fn substitute_type(type_: &Type, substitutions: &HashMap<String, Type>) -> Type {
    match type_ {
        Type::TypeParameter(name) => substitutions
            .get(name)
            .cloned()
            .unwrap_or_else(|| type_.clone()),
        Type::Array(inner) => Type::Array(Box::new(substitute_type(inner, substitutions))),
        Type::Optional(inner) => Type::Optional(Box::new(substitute_type(inner, substitutions))),
        Type::Future(output, error) => Type::Future(
            Box::new(substitute_type(output, substitutions)),
            error
                .as_ref()
                .map(|error| Box::new(substitute_type(error, substitutions))),
        ),
        Type::Tuple(elements) => Type::Tuple(
            elements
                .iter()
                .map(|element| substitute_type(element, substitutions))
                .collect(),
        ),
        _ => type_.clone(),
    }
}

pub(super) fn contains_type_parameter(type_: &Type) -> bool {
    match type_ {
        Type::TypeParameter(_) => true,
        Type::Array(inner) | Type::Optional(inner) => contains_type_parameter(inner),
        Type::Future(output, error) => {
            contains_type_parameter(output) || error.as_deref().is_some_and(contains_type_parameter)
        }
        Type::Tuple(elements) => elements.iter().any(contains_type_parameter),
        _ => false,
    }
}

pub(super) fn first_type_parameter_name(type_: &Type) -> Option<String> {
    match type_ {
        Type::TypeParameter(name) => Some(name.clone()),
        Type::Array(inner) | Type::Optional(inner) => first_type_parameter_name(inner),
        Type::Future(output, error) => first_type_parameter_name(output)
            .or_else(|| error.as_deref().and_then(first_type_parameter_name)),
        Type::Tuple(elements) => elements.iter().find_map(first_type_parameter_name),
        _ => None,
    }
}

pub(super) fn homeomorphically_embeds(older: &Type, newer: &Type) -> bool {
    if older == newer {
        return true;
    }

    let embeds_child = match newer {
        Type::Array(inner) | Type::Optional(inner) => homeomorphically_embeds(older, inner),
        Type::Future(output, error) => {
            homeomorphically_embeds(older, output)
                || error
                    .as_deref()
                    .is_some_and(|error| homeomorphically_embeds(older, error))
        }
        Type::Tuple(elements) => elements
            .iter()
            .any(|element| homeomorphically_embeds(older, element)),
        _ => false,
    };
    if embeds_child {
        return true;
    }

    match (older, newer) {
        (Type::Array(old), Type::Array(new)) | (Type::Optional(old), Type::Optional(new)) => {
            homeomorphically_embeds(old, new)
        }
        (Type::Future(old_output, old_error), Type::Future(new_output, new_error)) => {
            homeomorphically_embeds(old_output, new_output)
                && match (old_error, new_error) {
                    (Some(old), Some(new)) => homeomorphically_embeds(old, new),
                    (None, None) => true,
                    _ => false,
                }
        }
        (Type::Tuple(old), Type::Tuple(new)) if old.len() == new.len() => old
            .iter()
            .zip(new)
            .all(|(old, new)| homeomorphically_embeds(old, new)),
        _ => false,
    }
}

pub(super) fn type_arguments_embed(older: &[Type], newer: &[Type]) -> bool {
    fn assign(
        old_index: usize,
        older: &[Type],
        newer: &[Type],
        matched: &mut [Option<usize>],
        visited: &mut [bool],
    ) -> bool {
        for new_index in 0..newer.len() {
            if visited[new_index] || !homeomorphically_embeds(&older[old_index], &newer[new_index])
            {
                continue;
            }
            visited[new_index] = true;
            if matched[new_index].is_none()
                || assign(
                    matched[new_index].expect("matched index is present"),
                    older,
                    newer,
                    matched,
                    visited,
                )
            {
                matched[new_index] = Some(old_index);
                return true;
            }
        }
        false
    }

    if older.len() != newer.len() {
        return false;
    }
    let mut matched = vec![None; newer.len()];
    for old_index in 0..older.len() {
        let mut visited = vec![false; newer.len()];
        if !assign(old_index, older, newer, &mut matched, &mut visited) {
            return false;
        }
    }
    true
}

pub(super) fn contains_named_type_parameter(type_: &Type, names: &HashSet<String>) -> bool {
    match type_ {
        Type::TypeParameter(name) => names.contains(name),
        Type::Array(inner) | Type::Optional(inner) => contains_named_type_parameter(inner, names),
        Type::Future(output, error) => {
            contains_named_type_parameter(output, names)
                || error
                    .as_deref()
                    .is_some_and(|error| contains_named_type_parameter(error, names))
        }
        Type::Tuple(elements) => elements
            .iter()
            .any(|element| contains_named_type_parameter(element, names)),
        _ => false,
    }
}

pub(super) fn requires_generic_type_context(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::NilLiteral => true,
        ExpressionKind::ArrayLiteral(elements) => elements.is_empty(),
        _ => false,
    }
}
