//! Elements of temporary aggregates that cannot be retained (#207).
//!
//! A use that does not take ownership *borrows* the element: the aggregate
//! stays a pending temporary of the consumer, which drops it after the use.
//! Every other use *takes* the element: it gets a new owner, the other elements
//! are destroyed and the storage is released without it. In both cases the
//! existing temporary handling covers suspension, `try` failure and
//! cancellation.

use super::*;
use crate::function_core::holds_future;

/// A projection of a temporary whose value cannot be retained. A consumer that
/// does not take ownership passes it to [`FunctionEmitter::lend`]; evaluating it
/// as any other expression takes the element out of the temporary.
pub(super) fn is_temporary_element(expression: &Expression) -> bool {
    let target = match &expression.kind {
        ExpressionKind::Subscript { target, .. } => target,
        ExpressionKind::MemberAccess { target, .. } if matches!(target.type_, Type::Tuple(_)) => {
            target
        }
        _ => return false,
    };
    target.ownership == ValueOwnership::Owned && holds_future(&expression.type_)
}

/// Whether a statement would only discard an element of a temporary, which is
/// not supported.
pub(super) fn discards_temporary_element(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Try {
            expression: value, ..
        }
        | ExpressionKind::UnsafeBlock {
            value: Some(value), ..
        } => discards_temporary_element(value),
        _ => is_temporary_element(expression),
    }
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    /// Evaluates `expression` for a use that does not take ownership, and returns
    /// the temporary that has to be dropped after that use. The caller holds a
    /// temporary cleanup scope.
    pub(super) fn lend(&mut self, expression: &Expression) -> (Value, Option<TemporaryId>) {
        if is_temporary_element(expression) {
            match &expression.kind {
                ExpressionKind::Subscript { target, index } => {
                    let (array, aggregate) = self.lend(target);
                    let (element, _) = self.array_element(expression, &array, target.span, index);
                    return (element, aggregate);
                }
                ExpressionKind::MemberAccess { target, member } => {
                    let (base, aggregate) = self.lend(target);
                    return (self.tuple_element(expression, &base, member), aggregate);
                }
                _ => unreachable!("only projections are lendable"),
            }
        }
        self.temporary(expression)
    }

    /// Evaluates `expression` into a value that this use owns, tracking it as a
    /// temporary of the enclosing cleanup scope if it has anything to drop.
    pub(super) fn temporary(&mut self, expression: &Expression) -> (Value, Option<TemporaryId>) {
        let value = self.expression(expression);
        let temporary = self.track_owned_temporary(expression, &value);
        (value, temporary)
    }

    /// Dismantles a temporary array whose element at `taken` has a new owner. It
    /// holds a future, so nothing else can share its storage.
    pub(super) fn take_array_element(&mut self, array: &Value, taken: &str) {
        let Type::Array(element_type) = &array.type_ else {
            return;
        };
        let (Some(element_llvm), Some(dropper)) = (
            llvm_type(element_type),
            self.module.drop_glue_for(element_type),
        ) else {
            return;
        };
        let take = self.module.array_take_helper();
        let aggregate_type = llvm_type(&array.type_).expect("array has LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {aggregate_type} {}, 0",
            array.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {aggregate_type} {}, 1",
            array.operand
        );
        let end = self.temp();
        let _ = writeln!(
            self.output,
            "  {end} = getelementptr {element_llvm}, ptr null, i64 1"
        );
        let stride = self.temp();
        let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {end} to i64");
        let _ = writeln!(
            self.output,
            "  call void {take}(ptr {data}, i64 {length}, i64 {stride}, ptr {dropper}, i64 {taken})"
        );
    }

    /// Destroys every element of a temporary tuple but `member`, which has a new
    /// owner, in the order the whole tuple destroys them.
    pub(super) fn drop_other_elements(&mut self, base: &Value, member: &str) {
        let (Type::Tuple(elements), Ok(taken)) = (&base.type_, member.parse::<usize>()) else {
            return;
        };
        let aggregate_type = llvm_type(&base.type_).expect("tuple has an LLVM representation");
        for (index, type_) in elements.clone().into_iter().enumerate() {
            if index == taken || !self.module.contains_owned_storage(&type_) {
                continue;
            }
            let operand = self.temp();
            let _ = writeln!(
                self.output,
                "  {operand} = extractvalue {aggregate_type} {}, {index}",
                base.operand
            );
            self.emit_drop_value(&Value { type_, operand });
        }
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
