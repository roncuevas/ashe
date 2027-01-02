//! Positions that need a value. A `Unit` expression there would leave code
//! generation with nothing to store or pass, so it is rejected here.

use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Checks the operands of an expression that consumes each of them as a value.
    /// Operators, conditions and annotated positions already reject `Unit`
    /// through their own type checks.
    pub(super) fn check_value_operands(&mut self, expression: &Expression) {
        let operands: Vec<&Expression> = match &expression.kind {
            ExpressionKind::Call { arguments, .. } => arguments.iter().collect(),
            ExpressionKind::LabeledCall { arguments, .. } => {
                arguments.iter().map(|argument| &argument.value).collect()
            }
            ExpressionKind::ArrayLiteral(elements) => elements.iter().collect(),
            ExpressionKind::StringInterpolation(parts) => parts
                .iter()
                .filter_map(|part| match part {
                    StringPart::Interpolation(value) => Some(value),
                    _ => None,
                })
                .collect(),
            _ => return,
        };
        // A wrong arity, an unknown callee and the like already explain the
        // expression. An error inside one operand says nothing about the others.
        let about_the_expression = self.errors.iter().any(|error| {
            let within = |span: Span| error.span.start >= span.start && error.span.end <= span.end;
            within(expression.span) && !operands.iter().any(|operand| within(operand.span))
        });
        if about_the_expression {
            return;
        }
        for operand in operands {
            self.require_value(operand, SemanticErrorKind::UnitValueUse);
        }
    }

    pub(super) fn has_error_within(&self, span: Span) -> bool {
        self.errors
            .iter()
            .any(|error| error.span.start >= span.start && error.span.end <= span.end)
    }

    /// Reports `operand` when it has no value, unless an error inside it, or on
    /// it, already did.
    pub(super) fn require_value(&mut self, operand: &Expression, kind: SemanticErrorKind) {
        if self.expression_types.get(&operand.span) != Some(&Type::Unit) {
            return;
        }
        // `[u(), u()]` is two independent mistakes, so operands are only checked
        // against errors of their own.
        if self.has_error_within(operand.span) {
            return;
        }
        let kind = if never_completes(operand) {
            SemanticErrorKind::CannotInferBlockType
        } else {
            kind
        };
        self.error(kind, operand.span);
    }
}

/// Whether a value block always leaves before producing its value.
fn never_completes(expression: &Expression) -> bool {
    let ExpressionKind::UnsafeBlock(block) = &expression.kind else {
        return false;
    };
    block.statements.iter().any(|statement| match statement {
        Statement::Break { .. } | Statement::Continue { .. } => true,
        Statement::Expression(value) => never_completes(value),
        _ => crate::statement_definitely_returns(statement, &|_| true),
    })
}
