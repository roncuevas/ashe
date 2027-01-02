use std::collections::{HashMap, HashSet};

use super::{GenericStructApplication, Type, is_assignable};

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
        (Type::GenericStruct(expected), Type::GenericStruct(actual))
            if expected.declaration == actual.declaration
                && expected.arguments.len() == actual.arguments.len() =>
        {
            expected
                .arguments
                .iter()
                .zip(&actual.arguments)
                .all(|(expected, actual)| infer_type_arguments(expected, actual, substitutions))
        }
        (Type::Tuple(expected), Type::Tuple(actual)) if expected.len() == actual.len() => expected
            .iter()
            .zip(actual)
            .all(|(expected, actual)| infer_type_arguments(expected, actual, substitutions)),
        (expected, actual) => is_assignable(expected, actual),
    }
}

/// The synthetic `Result` enums that a substitution may have to rebuild. A `Result` is
/// named, not structural, so its payloads are reached through its components.
pub(super) trait SyntheticResults {
    /// The components of a synthetic `Result` that has something to substitute, or `None`.
    fn result_components(&self, name: &str) -> Option<(Type, Type)>;
    /// The synthetic `Result` for these components, registered if new.
    fn result_of(&mut self, success: Type, failure: Type) -> Type;
}

/// Leaves synthetic `Result` enums as they are, for substitutions whose callers do not
/// rebuild them (generic call signatures).
struct OpaqueResults;

impl SyntheticResults for OpaqueResults {
    fn result_components(&self, _name: &str) -> Option<(Type, Type)> {
        None
    }

    fn result_of(&mut self, _success: Type, _failure: Type) -> Type {
        unreachable!("opaque results never rebuild a synthetic Result")
    }
}

/// Substitutes type parameters with no budget. Use [`substitute_type_within`]
/// for input whose size is not bounded by the program's own declarations.
pub(super) fn substitute_type(type_: &Type, substitutions: &HashMap<String, Type>) -> Type {
    let mut unlimited = usize::MAX;
    substitute_type_within(type_, substitutions, &mut unlimited, &mut OpaqueResults)
        .expect("an unlimited budget cannot be exhausted")
}

/// Substitutes type parameters while charging `budget` one unit per node built.
/// A replacement is charged for every node it clones, before the clone. Returns
/// `None` when the budget runs out, so the work stops before it allocates more
/// than the budget (CORE-3c-2, `semantic.instantiation_limit_exceeded`).
pub(super) fn substitute_type_within(
    type_: &Type,
    substitutions: &HashMap<String, Type>,
    budget: &mut usize,
    results: &mut impl SyntheticResults,
) -> Option<Type> {
    Some(match type_ {
        Type::TypeParameter(name) => match substitutions.get(name) {
            Some(replacement) => {
                charge_type_nodes(replacement, budget)?;
                replacement.clone()
            }
            None => {
                charge(budget, 1)?;
                type_.clone()
            }
        },
        Type::Array(inner) => {
            charge(budget, 1)?;
            Type::Array(Box::new(substitute_type_within(
                inner,
                substitutions,
                budget,
                results,
            )?))
        }
        Type::Optional(inner) => {
            charge(budget, 1)?;
            Type::Optional(Box::new(substitute_type_within(
                inner,
                substitutions,
                budget,
                results,
            )?))
        }
        Type::Future(output, error) => {
            charge(budget, 1)?;
            let output = substitute_type_within(output, substitutions, budget, results)?;
            let error = match error {
                Some(error) => Some(Box::new(substitute_type_within(
                    error,
                    substitutions,
                    budget,
                    results,
                )?)),
                None => None,
            };
            Type::Future(Box::new(output), error)
        }
        Type::Tuple(elements) => {
            charge(budget, 1)?;
            Type::Tuple(
                elements
                    .iter()
                    .map(|element| substitute_type_within(element, substitutions, budget, results))
                    .collect::<Option<Vec<_>>>()?,
            )
        }
        Type::GenericStruct(application) => {
            charge(budget, 1)?;
            let arguments = application
                .arguments
                .iter()
                .map(|argument| substitute_type_within(argument, substitutions, budget, results))
                .collect::<Option<Vec<_>>>()?;
            Type::GenericStruct(Box::new(GenericStructApplication {
                declaration: application.declaration.clone(),
                arguments,
            }))
        }
        // A synthetic `Result` keeps its payloads in its components. Its rebuild lives in a
        // helper: the recursion below must keep a small native frame (reduced-stack tests).
        Type::Enum(name) => substitute_result_within(name, type_, substitutions, budget, results)?,
        _ => {
            charge(budget, 1)?;
            type_.clone()
        }
    })
}

/// Substitutes the components of a synthetic `Result` and interns the result. A `Result`
/// without components (generic calls) is kept as it is.
fn substitute_result_within(
    name: &str,
    type_: &Type,
    substitutions: &HashMap<String, Type>,
    budget: &mut usize,
    results: &mut impl SyntheticResults,
) -> Option<Type> {
    charge(budget, 1)?;
    let Some((success, failure)) = results.result_components(name) else {
        return Some(type_.clone());
    };
    let success = substitute_type_within(&success, substitutions, budget, results)?;
    let failure = substitute_type_within(&failure, substitutions, budget, results)?;
    Some(results.result_of(success, failure))
}

fn charge(budget: &mut usize, cost: usize) -> Option<()> {
    *budget = budget.checked_sub(cost)?;
    Some(())
}

/// Charges every node of `type_` against `budget`. Stops as soon as the budget is
/// spent, so counting a large type costs at most the budget.
pub(super) fn charge_type_nodes(type_: &Type, budget: &mut usize) -> Option<()> {
    charge(budget, 1)?;
    match type_ {
        Type::Array(inner) | Type::Optional(inner) => charge_type_nodes(inner, budget),
        Type::Future(output, error) => {
            charge_type_nodes(output, budget)?;
            match error {
                Some(error) => charge_type_nodes(error, budget),
                None => Some(()),
            }
        }
        Type::Tuple(elements) => elements
            .iter()
            .try_for_each(|element| charge_type_nodes(element, budget)),
        Type::GenericStruct(application) => application
            .arguments
            .iter()
            .try_for_each(|argument| charge_type_nodes(argument, budget)),
        _ => Some(()),
    }
}

/// Whether the nesting of `type_` is at most `levels`. Its recursion is bounded
/// by `levels`, not by the size of the type.
/// Whether `type_` nests at most `levels` deep. A synthetic `Result` counts as a level, with the
/// depth recorded for it (`results`), so a chain of rebuilt `Result`s cannot pass the limit.
pub(super) fn nesting_within(
    type_: &Type,
    levels: usize,
    results: &dyn Fn(&str) -> Option<usize>,
) -> bool {
    let children: Vec<&Type> = match type_ {
        Type::Array(inner) | Type::Optional(inner) => vec![inner],
        Type::Future(output, error) => std::iter::once(output.as_ref())
            .chain(error.as_deref())
            .collect(),
        Type::Tuple(elements) => elements.iter().collect(),
        Type::GenericStruct(application) => application.arguments.iter().collect(),
        Type::Enum(name) => return results(name).is_none_or(|depth| depth <= levels),
        _ => return true,
    };
    if levels == 0 {
        return false;
    }
    children
        .into_iter()
        .all(|child| nesting_within(child, levels - 1, results))
}

/// The nesting depth of `type_`, counting each container and synthetic `Result` as a level.
/// Walks the tree of `type_` once; a `Result` contributes its recorded depth.
pub(super) fn nesting_depth(type_: &Type, results: &dyn Fn(&str) -> Option<usize>) -> usize {
    let deepest = |types: &mut dyn Iterator<Item = &Type>| {
        types
            .map(|child| nesting_depth(child, results))
            .max()
            .unwrap_or(0)
    };
    match type_ {
        Type::Array(inner) | Type::Optional(inner) => 1 + nesting_depth(inner, results),
        Type::Future(output, error) => {
            1 + deepest(&mut std::iter::once(output.as_ref()).chain(error.as_deref()))
        }
        Type::Tuple(elements) => 1 + deepest(&mut elements.iter()),
        Type::GenericStruct(application) => 1 + deepest(&mut application.arguments.iter()),
        Type::Enum(name) => results(name).unwrap_or(0),
        _ => 0,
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
        Type::GenericStruct(application) => {
            application.arguments.iter().any(contains_type_parameter)
        }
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
        Type::GenericStruct(application) => application
            .arguments
            .iter()
            .find_map(first_type_parameter_name),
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
        Type::GenericStruct(application) => application
            .arguments
            .iter()
            .any(|argument| homeomorphically_embeds(older, argument)),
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
        (Type::GenericStruct(old), Type::GenericStruct(new))
            if old.declaration == new.declaration && old.arguments.len() == new.arguments.len() =>
        {
            old.arguments
                .iter()
                .zip(&new.arguments)
                .all(|(old, new)| homeomorphically_embeds(old, new))
        }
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
        Type::GenericStruct(application) => application
            .arguments
            .iter()
            .any(|argument| contains_named_type_parameter(argument, names)),
        _ => false,
    }
}

/// Records what an expected type says about the parameters in the return type. These are
/// hints for pending arguments and never evidence. An expected optional wrapping is
/// ignored because assignment to an optional type wraps the value.
pub(super) fn bind_expected_shape(
    return_type: &Type,
    expected: &Type,
    parameters: &[String],
    hints: &mut HashMap<String, Type>,
) {
    // Assignment lifts a non-optional structural result into an optional binding (`Array<Int8>`
    // into `Array<Int8>?`). Only that outer wrapper is removed here; optionals nested in the
    // expected type belong to the parameters and are kept.
    // A bare parameter keeps the whole expected type: an optional there may be the parameter itself
    // (`identity(nil)` into `Int8?` gives `T = Int8?`).
    let expected = match (return_type, expected) {
        (Type::Optional(_) | Type::TypeParameter(_), _) => expected,
        (_, Type::Optional(wrapped)) => wrapped.as_ref(),
        _ => expected,
    };
    bind_shape(return_type, expected, parameters, hints);
}

fn bind_shape(
    return_type: &Type,
    expected: &Type,
    parameters: &[String],
    hints: &mut HashMap<String, Type>,
) {
    match return_type {
        Type::TypeParameter(name) if parameters.contains(name) => {
            hints
                .entry(name.clone())
                .or_insert_with(|| expected.clone());
        }
        // `U?` accepts a value of `U` or of `U?`; only this wrapper is removed. Optionals nested
        // inside the expected type belong to the parameter's type and are kept.
        Type::Optional(inner) => {
            let inner_expected = match expected {
                Type::Optional(wrapped) => wrapped.as_ref(),
                other => other,
            };
            bind_shape(inner, inner_expected, parameters, hints);
        }
        Type::Array(inner) => {
            if let Type::Array(expected) = expected {
                bind_shape(inner, expected, parameters, hints);
            }
        }
        Type::Tuple(elements) => {
            if let Type::Tuple(expected) = expected
                && elements.len() == expected.len()
            {
                for (element, expected) in elements.iter().zip(expected) {
                    bind_shape(element, expected, parameters, hints);
                }
            }
        }
        // A generic struct matches an expected application of the same declaration, argument by
        // argument. The identity of the declaration is part of the match (CORE-3c-3.2).
        Type::GenericStruct(application) => {
            if let Type::GenericStruct(expected) = expected
                && application.declaration == expected.declaration
                && application.arguments.len() == expected.arguments.len()
            {
                for (argument, expected) in application.arguments.iter().zip(&expected.arguments) {
                    bind_shape(argument, expected, parameters, hints);
                }
            }
        }
        _ => {}
    }
}
