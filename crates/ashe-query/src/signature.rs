//! Signature rendering from the AST, never from source text, so comments and
//! formatting cannot change a signature (contract section 7).

use ashe_ast::{Parameter, ParameterOwnership, TypeName, TypeNameKind, TypeParameter};

/// The parts of a function declaration that appear in its signature.
pub(crate) struct Callable<'a> {
    pub name: &'a str,
    pub is_async: bool,
    pub type_parameters: &'a [TypeParameter],
    pub parameters: &'a [Parameter],
    pub throws_type: Option<&'a TypeName>,
    pub return_type: Option<&'a TypeName>,
}

/// Renders `[async ]fn NAME[<GENERICS>](PARAMS)[ throws E][ -> T]`.
pub(crate) fn callable(callable: &Callable<'_>) -> String {
    let mut output = String::new();
    if callable.is_async {
        output.push_str("async ");
    }
    output.push_str("fn ");
    output.push_str(callable.name);
    if !callable.type_parameters.is_empty() {
        output.push('<');
        output.push_str(&join(callable.type_parameters.iter().map(generic)));
        output.push('>');
    }
    output.push('(');
    output.push_str(&join(callable.parameters.iter().map(parameter)));
    output.push(')');
    if let Some(throws) = callable.throws_type {
        output.push_str(" throws ");
        output.push_str(&type_name(throws));
    }
    if let Some(return_type) = callable.return_type {
        output.push_str(" -> ");
        output.push_str(&type_name(return_type));
    }
    output
}

fn generic(parameter: &TypeParameter) -> String {
    if parameter.constraints.is_empty() {
        parameter.name.clone()
    } else {
        format!("{}: {}", parameter.name, parameter.constraints.join(" & "))
    }
}

/// `LABEL NAME: MODE TYPE`; the label is `_` when the AST has none. The mode
/// is always written, because the AST cannot tell an omitted `borrow` from one.
fn parameter(parameter: &Parameter) -> String {
    format!(
        "{} {}: {} {}",
        parameter.external_label.as_deref().unwrap_or("_"),
        parameter.name,
        mode(parameter.ownership),
        type_name(&parameter.type_name)
    )
}

fn mode(ownership: ParameterOwnership) -> &'static str {
    match ownership {
        ParameterOwnership::Borrow => "borrow",
        ParameterOwnership::BorrowMutable => "borrow mutable",
        ParameterOwnership::Own => "own",
        ParameterOwnership::Copy => "copy",
    }
}

/// `Name`, `Name<Arg, ...>`, `(A, B)`, with a `?` suffix when optional.
pub(crate) fn type_name(value: &TypeName) -> String {
    let base = match &value.kind {
        TypeNameKind::Named { name, arguments } if arguments.is_empty() => name.clone(),
        TypeNameKind::Named { name, arguments } => {
            format!("{name}<{}>", join(arguments.iter().map(type_name)))
        }
        TypeNameKind::Tuple(elements) => {
            format!("({})", join(elements.iter().map(type_name)))
        }
    };
    if value.optional {
        format!("{base}?")
    } else {
        base
    }
}

fn join(parts: impl Iterator<Item = String>) -> String {
    parts.collect::<Vec<_>>().join(", ")
}
