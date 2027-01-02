//! Generic struct instances in the positions that CORE-3c-3.4 blocks temporarily, and the
//! validation of function signatures (design `docs/CORE_3C3_DESIGN.md` §16).
//!
//! A signature is validated after `check_function` fixes its constraints and its budget
//! context, and before its body. One budget context therefore covers the signature and the
//! body of a function (P4). The blocks are temporary: each one is retired when the blocked
//! operation is supported by analysis and lowering.

use super::*;
use crate::GenericPosition;

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Whether `type_` is, or contains, a generic struct instance. A synthetic `Result` is
    /// looked through its components, so an instance inside it is not hidden.
    pub(super) fn contains_generic_struct(&self, type_: &Type) -> bool {
        match type_ {
            Type::GenericStruct(_) => true,
            Type::Array(inner) | Type::Optional(inner) => self.contains_generic_struct(inner),
            Type::Future(inner, error) => {
                self.contains_generic_struct(inner)
                    || error
                        .as_deref()
                        .is_some_and(|error| self.contains_generic_struct(error))
            }
            Type::Tuple(elements) => elements
                .iter()
                .any(|element| self.contains_generic_struct(element)),
            Type::Enum(name) => {
                self.synthetic_result_components(name)
                    .is_some_and(|(success, failure)| {
                        self.contains_generic_struct(&success)
                            || self.contains_generic_struct(&failure)
                    })
            }
            _ => false,
        }
    }

    /// Reports a blocked position once per span. Two checks can reach the same use (a
    /// construction is both a local and an expression statement), and only one report is
    /// useful to the reader.
    pub(super) fn block_generic_position(
        &mut self,
        position: GenericPosition,
        type_: Type,
        span: Span,
    ) {
        if self.generic_position_spans.insert((span.start, span.end)) {
            self.error(
                SemanticErrorKind::GenericPositionUnsupported { position, type_ },
                span,
            );
        }
    }

    /// Blocks a local of an instance type introduced in an `async` function or a task body.
    /// Every binding site calls this, so the rule does not depend on the syntax that binds it.
    pub(super) fn block_instance_local(&mut self, type_: Option<&Type>, span: Span) {
        if self.current_function_is_async
            && let Some(type_) = type_
            && self.contains_generic_struct(type_)
        {
            self.block_generic_position(GenericPosition::AsyncOrTaskBody, type_.clone(), span);
        }
    }

    /// Validates the generic applications of a signature in the current budget context and
    /// blocks instances in an `async` signature. Runs after the constraints of `check_function`
    /// are set, so a constraint on a type parameter is checked against the function's own bounds.
    pub(super) fn check_signature_positions(
        &mut self,
        function: &FunctionDecl,
        signature: &Signature,
    ) {
        for (parameter, type_) in function.parameters.iter().zip(&signature.parameter_types) {
            let Some(type_) = type_ else {
                continue;
            };
            self.check_applications(type_.clone(), parameter.type_name.span, true);
            if signature.is_async && self.contains_generic_struct(type_) {
                self.block_generic_position(
                    GenericPosition::AsyncSignature,
                    type_.clone(),
                    parameter.type_name.span,
                );
            }
        }
        if let Some(return_type) = &signature.return_type {
            let span = function
                .return_type
                .as_ref()
                .map_or(function.span, |type_name| type_name.span);
            self.check_applications(return_type.clone(), span, true);
            if signature.is_async && self.contains_generic_struct(return_type) {
                self.block_generic_position(
                    GenericPosition::AsyncSignature,
                    return_type.clone(),
                    span,
                );
            }
        }
    }
}
