//! Using an element of a temporary aggregate without extracting it (#207).
//!
//! The element keeps its one owner, the aggregate, which stays a pending
//! temporary of the consumer. The consumer drops it after the use, and the
//! existing temporary handling covers suspension, `try` failure and
//! cancellation.

use super::*;
use crate::function_core::holds_future;

/// A projection of a temporary whose value cannot be retained. Only a consumer
/// that does not take ownership may pass it to [`FunctionEmitter::lend`]; every
/// other use still tries to retain the element and is refused.
pub(super) fn is_lendable_element(expression: &Expression) -> bool {
    let target = match &expression.kind {
        ExpressionKind::Subscript { target, .. } => target,
        ExpressionKind::MemberAccess { target, .. } if matches!(target.type_, Type::Tuple(_)) => {
            target
        }
        _ => return false,
    };
    target.ownership == ValueOwnership::Owned && holds_future(&expression.type_)
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    /// Evaluates `expression` for a use that does not take ownership, and returns
    /// the temporary that has to be dropped after that use. The caller holds a
    /// temporary cleanup scope.
    pub(super) fn lend(&mut self, expression: &Expression) -> (Value, Option<TemporaryId>) {
        if is_lendable_element(expression) {
            match &expression.kind {
                ExpressionKind::Subscript { target, index } => {
                    return self.array_element(expression, target, index);
                }
                ExpressionKind::MemberAccess { target, member } => {
                    let (base, aggregate) = self.lend(target);
                    return (self.tuple_element(expression, &base, member), aggregate);
                }
                _ => unreachable!("only projections are lendable"),
            }
        }
        let value = self.expression(expression);
        let temporary = self.track_owned_temporary(expression, &value);
        (value, temporary)
    }

    /// Closes the scope opened around [`Self::lend`], after the use.
    pub(super) fn finish_loan(&mut self, aggregate: Option<TemporaryId>) {
        self.drop_temporary(aggregate);
        self.finish_temporary_cleanup_scope();
    }

    pub(super) fn tuple_element(
        &mut self,
        expression: &Expression,
        base: &Value,
        member: &str,
    ) -> Value {
        let element = match &base.type_ {
            Type::Tuple(elements) => member
                .parse::<usize>()
                .ok()
                .filter(|index| *index < elements.len())
                .map(|index| (index, elements[index].clone())),
            _ => None,
        };
        let Some((index, type_)) = element else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid tuple element index"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let aggregate_type = llvm_type(&base.type_).expect("tuple has an LLVM representation");
        let operand = self.temp();
        let _ = writeln!(
            self.output,
            "  {operand} = extractvalue {aggregate_type} {}, {index}",
            base.operand
        );
        Value { type_, operand }
    }
}
