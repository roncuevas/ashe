use super::*;
use ashe_semantics::IntegerKind;

impl Lowerer<'_> {
    pub(super) fn expression(&mut self, expression: &AstExpression) -> Expression {
        let semantic_type = self.analysis.type_of(expression);
        let type_ = match semantic_type.clone() {
            Some(type_) => substitute_ir_type(from_semantic_type(type_), &self.substitutions),
            None => {
                self.errors.push(LoweringError {
                    kind: LoweringErrorKind::MissingExpressionType,
                    span: expression.span,
                });
                Type::Unit
            }
        };
        let transfers_ownership = self.analysis.ownership_transfers.contains(&expression.span);
        let kind = if !transfers_ownership
            && matches!(semantic_type, Some(SemanticType::Integer(_)))
            && let Some(value) = self.analysis.constant_integers.get(&expression.span)
        {
            ExpressionKind::IntegerLiteral(value.to_string())
        } else {
            self.expression_kind(&expression.kind, expression.span, &type_)
        };
        let value = Expression {
            kind,
            type_,
            ownership: self.expression_ownership(expression),
            span: expression.span,
        };
        if transfers_ownership {
            Expression {
                kind: ExpressionKind::Move(Box::new(value.clone())),
                type_: value.type_.clone(),
                ownership: ValueOwnership::Owned,
                span: value.span,
            }
        } else {
            value
        }
    }

    fn expression_ownership(&self, expression: &AstExpression) -> ValueOwnership {
        match &expression.kind {
            AstExpressionKind::Identifier(_) => ValueOwnership::Borrowed,
            AstExpressionKind::Subscript { target, .. }
                if self.expression_ownership(target) == ValueOwnership::Owned =>
            {
                ValueOwnership::Owned
            }
            AstExpressionKind::Subscript { .. } => ValueOwnership::Borrowed,
            AstExpressionKind::Try(value) => self.expression_ownership(value),
            AstExpressionKind::Await(_) => ValueOwnership::Owned,
            AstExpressionKind::MemberAccess { target, member }
                if matches!(&target.kind, AstExpressionKind::Identifier(enum_name)
                    if self.enums.iter().any(|enum_| enum_.name == *enum_name
                        && enum_.cases.iter().any(|case| case.name == *member))) =>
            {
                ValueOwnership::Owned
            }
            AstExpressionKind::MemberAccess { target, .. }
                if self.expression_ownership(target) == ValueOwnership::Owned =>
            {
                ValueOwnership::Owned
            }
            AstExpressionKind::MemberAccess { .. } => ValueOwnership::Borrowed,
            _ => ValueOwnership::Owned,
        }
    }

    fn expression_kind(
        &mut self,
        kind: &AstExpressionKind,
        span: Span,
        type_: &Type,
    ) -> ExpressionKind {
        match kind {
            AstExpressionKind::Identifier(name) => ExpressionKind::Identifier(name.clone()),
            AstExpressionKind::IntegerLiteral(value) => {
                ExpressionKind::IntegerLiteral(value.clone())
            }
            AstExpressionKind::FloatLiteral(value) => ExpressionKind::FloatLiteral(value.clone()),
            AstExpressionKind::CharacterLiteral(value) => ExpressionKind::CharacterLiteral(*value),
            AstExpressionKind::StringLiteral(value) => ExpressionKind::StringLiteral(value.clone()),
            AstExpressionKind::StringInterpolation(parts) => ExpressionKind::StringInterpolation(
                parts
                    .iter()
                    .map(|part| match part {
                        AstStringPart::Text(text) => StringPart::Text(text.clone()),
                        AstStringPart::Interpolation(expression) => {
                            StringPart::Interpolation(self.expression(expression))
                        }
                    })
                    .collect(),
            ),
            AstExpressionKind::BooleanLiteral(value) => ExpressionKind::BooleanLiteral(*value),
            AstExpressionKind::NilLiteral => ExpressionKind::NilLiteral,
            AstExpressionKind::Await(operation) => {
                ExpressionKind::Await(Box::new(self.expression(operation)))
            }
            AstExpressionKind::UnsafeBlock(block) => {
                let mut statements = block.statements.iter().collect::<Vec<_>>();
                let value = match statements.last() {
                    Some(AstStatement::Expression(value)) => {
                        let value = Box::new(self.expression(value));
                        statements.pop();
                        Some(value)
                    }
                    _ => None,
                };
                ExpressionKind::UnsafeBlock {
                    body: statements
                        .into_iter()
                        .map(|statement| self.statement(statement))
                        .collect(),
                    value,
                    cleanup: Vec::new(),
                }
            }
            AstExpressionKind::NilCoalescing { optional, fallback } => {
                ExpressionKind::NilCoalescing {
                    optional: Box::new(self.expression(optional)),
                    fallback: Box::new(self.expression(fallback)),
                }
            }
            AstExpressionKind::StructLiteral { name, fields } => ExpressionKind::StructLiteral {
                name: name.clone(),
                fields: fields
                    .iter()
                    .map(|field| (field.name.clone(), self.expression(&field.value)))
                    .collect(),
            },
            AstExpressionKind::Unary { operator, operand } => ExpressionKind::Unary {
                operator: match operator {
                    AstUnaryOperator::Positive => UnaryOperator::Positive,
                    AstUnaryOperator::Negative => UnaryOperator::Negative,
                    AstUnaryOperator::Not => UnaryOperator::Not,
                    AstUnaryOperator::BitwiseNot => UnaryOperator::BitwiseNot,
                },
                operand: Box::new(self.expression(operand)),
            },
            AstExpressionKind::Binary {
                left,
                operator,
                right,
            } => ExpressionKind::Binary {
                left: Box::new(self.expression(left)),
                operator: match operator {
                    AstBinaryOperator::LogicalOr => BinaryOperator::LogicalOr,
                    AstBinaryOperator::LogicalAnd => BinaryOperator::LogicalAnd,
                    AstBinaryOperator::Equal => BinaryOperator::Equal,
                    AstBinaryOperator::NotEqual => BinaryOperator::NotEqual,
                    AstBinaryOperator::Less => BinaryOperator::Less,
                    AstBinaryOperator::LessEqual => BinaryOperator::LessEqual,
                    AstBinaryOperator::Greater => BinaryOperator::Greater,
                    AstBinaryOperator::GreaterEqual => BinaryOperator::GreaterEqual,
                    AstBinaryOperator::BitwiseOr => BinaryOperator::BitwiseOr,
                    AstBinaryOperator::BitwiseXor => BinaryOperator::BitwiseXor,
                    AstBinaryOperator::BitwiseAnd => BinaryOperator::BitwiseAnd,
                    AstBinaryOperator::ShiftLeft => BinaryOperator::ShiftLeft,
                    AstBinaryOperator::ShiftRight => BinaryOperator::ShiftRight,
                    AstBinaryOperator::Add => BinaryOperator::Add,
                    AstBinaryOperator::Subtract => BinaryOperator::Subtract,
                    AstBinaryOperator::Multiply => BinaryOperator::Multiply,
                    AstBinaryOperator::Divide => BinaryOperator::Divide,
                    AstBinaryOperator::Remainder => BinaryOperator::Remainder,
                },
                right: Box::new(self.expression(right)),
            },
            AstExpressionKind::LabeledCall { callee, arguments } => {
                // Accepted `T(exactly: value)` calls lower to a dedicated builtin.
                // The analyzer decides by span, so a user function of the same
                // name is still an ordinary labeled call.
                if self.analysis.exact_integer_conversions.contains(&span)
                    && let AstExpressionKind::Identifier(name) = &callee.kind
                    && let Some(target) = IntegerKind::from_type_name(name)
                    && let [argument] = arguments.as_slice()
                {
                    // The name contains `:`, which no identifier can contain, so a
                    // user function can never be mistaken for this builtin.
                    return ExpressionKind::Call {
                        function: format!("exactly:{}", target.name()),
                        arguments: vec![self.expression(&argument.value)],
                    };
                }
                let positional = AstExpression {
                    kind: AstExpressionKind::Call {
                        callee: callee.clone(),
                        arguments: arguments
                            .iter()
                            .map(|argument| argument.value.clone())
                            .collect(),
                    },
                    span,
                };
                self.expression(&positional).kind
            }
            AstExpressionKind::Call { callee, arguments } => {
                if let AstExpressionKind::MemberAccess { target, member } = &callee.kind
                    && let AstExpressionKind::Identifier(enum_name) = &target.kind
                    && let Type::Enum(checked_enum_name) = type_
                    && checked_enum_name == enum_name
                    && let Some(tag) = self
                        .enums
                        .iter()
                        .find(|enum_| enum_.name == *enum_name)
                        .and_then(|enum_| enum_.cases.iter().position(|case| case.name == *member))
                {
                    return ExpressionKind::EnumCase {
                        tag: tag as u32,
                        payloads: arguments
                            .iter()
                            .map(|argument| self.expression(argument))
                            .collect(),
                    };
                }
                if let AstExpressionKind::MemberAccess { target, member } = &callee.kind
                    && member == "append"
                    && let AstExpressionKind::Identifier(binding) = &target.kind
                    && let Some(SemanticType::Array(element_type)) = self.analysis.type_of(target)
                    && arguments.len() == 1
                {
                    let element_type =
                        substitute_ir_type(from_semantic_type(*element_type), &self.substitutions);
                    let value =
                        Self::coerce_optional(self.expression(&arguments[0]), &element_type);
                    return ExpressionKind::ArrayAppend {
                        binding: binding.clone(),
                        value: Box::new(value),
                    };
                }
                let specialized_target = self
                    .analysis
                    .specialized_generic_call_targets
                    .get(&(self.current_specialized_name.clone(), span))
                    .cloned();
                let function = specialized_target
                    .or_else(|| self.analysis.generic_call_targets.get(&span).cloned())
                    .unwrap_or_else(|| match &callee.kind {
                        AstExpressionKind::Identifier(function) => function.clone(),
                        AstExpressionKind::MemberAccess { target, member }
                            if matches!(
                                member.as_str(),
                                "wrappingAdd"
                                    | "wrappingSubtract"
                                    | "wrappingMultiply"
                                    | "saturatingAdd"
                                    | "saturatingSubtract"
                                    | "saturatingMultiply"
                                    | "checkedAdd"
                                    | "checkedSubtract"
                                    | "checkedMultiply"
                                    | "checkedDivide"
                                    | "checkedRemainder"
                                    | "checkedAt"
                            ) =>
                        {
                            if member == "checkedAt" {
                                "__ashe_array_checkedAt".to_owned()
                            } else {
                                format!("__ashe_int_{member}")
                            }
                        }
                        _ => {
                            self.errors.push(LoweringError {
                                kind: LoweringErrorKind::UnsupportedCallee,
                                span: callee.span,
                            });
                            String::new()
                        }
                    });
                ExpressionKind::Call {
                    function,
                    arguments: match &callee.kind {
                        AstExpressionKind::MemberAccess { target, member }
                            if matches!(
                                member.as_str(),
                                "wrappingAdd"
                                    | "wrappingSubtract"
                                    | "wrappingMultiply"
                                    | "saturatingAdd"
                                    | "saturatingSubtract"
                                    | "saturatingMultiply"
                                    | "checkedAdd"
                                    | "checkedSubtract"
                                    | "checkedMultiply"
                                    | "checkedDivide"
                                    | "checkedRemainder"
                                    | "checkedAt"
                            ) =>
                        {
                            std::iter::once(self.expression(target))
                                .chain(arguments.iter().map(|argument| self.expression(argument)))
                                .collect()
                        }
                        _ => arguments
                            .iter()
                            .map(|argument| self.expression(argument))
                            .collect(),
                    },
                }
            }
            AstExpressionKind::Try(expression) => ExpressionKind::Try {
                expression: Box::new(self.expression(expression)),
                error_drops: Vec::new(),
            },
            AstExpressionKind::ArrayLiteral(elements) => self.array_literal(elements, type_),
            AstExpressionKind::TupleLiteral(elements) => self.tuple_literal(elements, type_),
            AstExpressionKind::Subscript { target, index } => ExpressionKind::Subscript {
                target: Box::new(self.expression(target)),
                index: Box::new(self.expression(index)),
            },
            AstExpressionKind::MemberAccess { target, member } => {
                if let (Type::Enum(enum_name), AstExpressionKind::Identifier(target_name)) =
                    (type_, &target.kind)
                    && enum_name == target_name
                {
                    let tag = self
                        .enums
                        .iter()
                        .find(|enum_| enum_.name == *enum_name)
                        .and_then(|enum_| enum_.cases.iter().position(|case| case.name == *member))
                        .unwrap_or(0) as u32;
                    ExpressionKind::EnumCase {
                        tag,
                        payloads: Vec::new(),
                    }
                } else {
                    ExpressionKind::MemberAccess {
                        target: Box::new(self.expression(target)),
                        member: member.clone(),
                    }
                }
            }
        }
    }

    fn array_literal(&mut self, elements: &[AstExpression], type_: &Type) -> ExpressionKind {
        let Type::Array(element_type) = type_ else {
            return ExpressionKind::ArrayLiteral(
                elements.iter().map(|e| self.expression(e)).collect(),
            );
        };
        ExpressionKind::ArrayLiteral(
            elements
                .iter()
                .map(|element| {
                    let value = self.expression(element);
                    Self::coerce_optional(value, element_type)
                })
                .collect(),
        )
    }

    fn tuple_literal(&mut self, elements: &[AstExpression], type_: &Type) -> ExpressionKind {
        let Type::Tuple(element_types) = type_ else {
            return ExpressionKind::TupleLiteral(
                elements.iter().map(|e| self.expression(e)).collect(),
            );
        };
        ExpressionKind::TupleLiteral(
            elements
                .iter()
                .zip(element_types)
                .map(|(element, expected)| {
                    let value = self.expression(element);
                    Self::coerce_optional(value, expected)
                })
                .collect(),
        )
    }

    fn coerce_optional(value: Expression, expected: &Type) -> Expression {
        if let Type::Optional(inner) = expected
            && inner.as_ref() == &value.type_
        {
            return Expression {
                kind: ExpressionKind::OptionalSome(Box::new(value.clone())),
                type_: expected.clone(),
                ownership: ValueOwnership::Owned,
                span: value.span,
            };
        }
        value
    }
}
