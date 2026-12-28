use super::*;
use crate::IntegerKind;

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Types the explicit floating-point conversions `Float(...)`,
    /// `Float64(...)`, and `Float32(...)`. `Int` converts to either width,
    /// rounding to nearest with ties to even; `Float32` widens exactly to
    /// `Float64`. Narrowing `Float64` to `Float32` is not decided yet and is
    /// rejected with a diagnostic.
    fn float_conversion(
        &mut self,
        name: &str,
        target: Type,
        arguments: &[Expression],
        argument_labels: Option<&[Option<String>]>,
        symbols: &HashMap<String, LocalBinding>,
        call_span: Span,
    ) -> Option<Type> {
        if let Some(label) = argument_labels
            .and_then(|labels| labels.first())
            .and_then(|label| label.as_deref())
        {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(
                SemanticErrorKind::UnsupportedFloatConversion(format!(
                    "the `{label}:` form of `{name}(...)` is not available"
                )),
                call_span,
            );
            return None;
        }
        if arguments.len() != 1 {
            self.error(
                SemanticErrorKind::ArgumentCount {
                    function: name.to_owned(),
                    expected: 1,
                    actual: arguments.len(),
                },
                call_span,
            );
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            return None;
        }
        let argument_type = self.expression_type_expected(&arguments[0], symbols, Some(&target))?;
        match (&target, argument_type) {
            (Type::Float32, Type::Float64) => {
                self.error(
                    SemanticErrorKind::UnsupportedFloatConversion(
                        "narrowing from Float64 to Float32 is not available yet".to_owned(),
                    ),
                    call_span,
                );
                None
            }
            (_, Type::Integer(IntegerKind::INT))
            | (Type::Float64, Type::Float32)
            | (_, Type::Float32 | Type::Float64) => Some(target),
            (_, actual) => {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Integer(IntegerKind::INT),
                        actual,
                    },
                    arguments[0].span,
                );
                None
            }
        }
    }

    pub(super) fn call_type(
        &mut self,
        callee: &Expression,
        arguments: &[Expression],
        argument_labels: Option<&[Option<String>]>,
        argument_label_spans: Option<&[Span]>,
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        let name = match &callee.kind {
            ExpressionKind::Identifier(name) => Some(name.as_str()),
            _ => None,
        };
        let signature = name.and_then(|name| self.signatures.get(name)).cloned();
        let actual_labels = argument_labels
            .map(<[Option<String>]>::to_vec)
            .unwrap_or_else(|| vec![None; arguments.len()]);
        if let Some(signature) = &signature {
            for (index, argument) in arguments.iter().enumerate() {
                let expected = signature.argument_labels.get(index).cloned().flatten();
                let actual = actual_labels.get(index).cloned().flatten();
                if expected != actual {
                    self.error(
                        SemanticErrorKind::ArgumentLabel {
                            function: name.unwrap_or_default().to_owned(),
                            index,
                            expected,
                            actual,
                        },
                        argument_label_spans
                            .and_then(|spans| spans.get(index).copied())
                            .unwrap_or(argument.span),
                    );
                }
            }
        } else if argument_labels.is_some()
            && !name.is_some_and(|name| IntegerKind::from_type_name(name).is_some())
        {
            // Integer conversions report their own label diagnostics below.
            for (index, actual) in actual_labels.iter().enumerate() {
                if let Some(actual) = actual {
                    self.error(
                        SemanticErrorKind::ArgumentLabel {
                            function: name.unwrap_or("call target").to_owned(),
                            index,
                            expected: None,
                            actual: Some(actual.clone()),
                        },
                        argument_label_spans
                            .and_then(|spans| spans.get(index).copied())
                            .unwrap_or(call_span),
                    );
                }
            }
        }
        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && let ExpressionKind::Identifier(enum_name) = &target.kind
            && self.enum_cases.contains_key(enum_name)
        {
            let name_span = super::expressions::member_name_span(target, callee);
            self.record_member(name_span, MemberKind::Case, enum_name, member);
            return self
                .enum_case_constructor_type(enum_name, member, arguments, call_span, symbols);
        }

        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && member == "checkedAt"
            && let Some(Type::Array(element_type)) = self.expression_type(target, symbols)
        {
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: "Array.checkedAt".to_owned(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(self.result_enum_type(*element_type, Type::BoundsError));
            }
            if let Some(actual) = self.expression_type(&arguments[0], symbols)
                && actual != Type::Integer(IntegerKind::INT)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Integer(IntegerKind::INT),
                        actual,
                    },
                    arguments[0].span,
                );
            }
            return Some(self.result_enum_type(*element_type, Type::BoundsError));
        }

        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && member == "append"
            && let Some(Type::Array(element_type)) = self.expression_type(target, symbols)
        {
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: "Array.append".to_owned(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(Type::Unit);
            }

            let actual =
                self.expression_type_expected(&arguments[0], symbols, Some(element_type.as_ref()));
            if let Some(actual) = actual
                && !is_assignable(element_type.as_ref(), &actual)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: *element_type,
                        actual,
                    },
                    arguments[0].span,
                );
            }

            let ExpressionKind::Identifier(root_name) = &target.kind else {
                self.error(SemanticErrorKind::InvalidAssignmentTarget, target.span);
                return Some(Type::Unit);
            };
            if symbols
                .get(root_name)
                .is_some_and(|binding| !binding.mutable)
            {
                self.error(
                    SemanticErrorKind::ImmutableAssignment(root_name.clone()),
                    target.span,
                );
            }
            return Some(Type::Unit);
        }

        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && matches!(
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
            )
        {
            let receiver_type = self.expression_type(target, symbols);
            let kind = match &receiver_type {
                Some(Type::Integer(kind)) => *kind,
                Some(actual) => {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: Type::Integer(IntegerKind::INT),
                            actual: actual.clone(),
                        },
                        target.span,
                    );
                    IntegerKind::INT
                }
                None => IntegerKind::INT,
            };
            let result_type = Type::Integer(kind);
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: format!("{}.{member}", kind.name()),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(result_type);
            }
            if let Some(actual) =
                self.expression_type_expected(&arguments[0], symbols, Some(&result_type))
                && actual != result_type
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: result_type.clone(),
                        actual,
                    },
                    arguments[0].span,
                );
            }
            return if member.starts_with("checked") {
                Some(self.result_enum_type(result_type, Type::Enum("ArithmeticError".to_owned())))
            } else {
                Some(result_type)
            };
        }

        let ExpressionKind::Identifier(name) = &callee.kind else {
            self.expression_type(callee, symbols);
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(SemanticErrorKind::NotCallable, callee.span);
            return None;
        };

        if symbols.contains_key(name) {
            if symbols
                .get(name)
                .is_some_and(|binding| binding.type_.is_some())
            {
                self.error(SemanticErrorKind::NotCallable, callee.span);
            }
            return None;
        }

        if name == "print" && !self.signatures.contains_key(name) {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            if arguments.len() != 1 {
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: name.clone(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
            }
            return Some(Type::Unit);
        }

        if let Some(target) = float_conversion_target(name)
            && !self.signatures.contains_key(name)
        {
            return self.float_conversion(
                name,
                target,
                arguments,
                argument_labels,
                symbols,
                call_span,
            );
        }

        let integer_target = IntegerKind::from_type_name(name);
        if integer_target.is_some() && !self.signatures.contains_key(name) {
            if arguments.len() != 1 {
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: name.clone(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                return None;
            }

            // Labels are checked before the argument so that every integer
            // conversion, including `Int(Float64)`, reports the same error.
            if let Some(target) = integer_target
                && let Some(label) = argument_labels
                    .and_then(|labels| labels.first())
                    .and_then(|label| label.as_deref())
            {
                if label == "exactly" {
                    return self.exact_integer_conversion(
                        name,
                        target,
                        &arguments[0],
                        symbols,
                        call_span,
                    );
                }
                self.expression_type(&arguments[0], symbols);
                self.error(
                    SemanticErrorKind::UnsupportedIntegerConversion(format!(
                        "the `{label}:` form of `{name}(...)` is not available yet"
                    )),
                    call_span,
                );
                return Some(Type::Integer(target));
            }

            let argument_type = match integer_target {
                Some(target) => {
                    self.conversion_argument_type(&arguments[0], symbols, target, false)?
                }
                None => self.expression_type(&arguments[0], symbols)?,
            };
            if let Some(target) = integer_target
                && !(target == IntegerKind::INT
                    && matches!(argument_type, Type::Float32 | Type::Float64))
            {
                let Type::Integer(_) = argument_type else {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: Type::Integer(target),
                            actual: argument_type,
                        },
                        arguments[0].span,
                    );
                    return None;
                };
                // Out-of-range constants are reported by the constant evaluator
                // at the conversion node (see `const_integer_value`).
                return Some(Type::Integer(target));
            }

            let result = match (integer_target, argument_type) {
                (Some(_), Type::Float32 | Type::Float64) => {
                    if self.try_depth == 0 {
                        self.error(SemanticErrorKind::MissingTry, call_span);
                    }
                    Type::Integer(IntegerKind::INT)
                }
                (_, actual) => {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: Type::Integer(IntegerKind::INT),
                            actual,
                        },
                        arguments[0].span,
                    );
                    return None;
                }
            };
            return Some(result);
        }

        let Some(signature) = self.signatures.get(name).cloned() else {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(
                SemanticErrorKind::UnknownFunction(name.clone()),
                callee.span,
            );
            return None;
        };

        if signature.foreign && self.unsafe_depth == 0 {
            self.error(
                SemanticErrorKind::UnsafeCallRequired(name.clone()),
                call_span,
            );
        }

        if !signature.type_parameters.is_empty() {
            return self.generic_call_type(name, &signature, arguments, call_span, symbols);
        }

        self.check_call_borrows(&signature, arguments, symbols);

        if arguments.len() != signature.parameter_types.len() {
            self.error(
                SemanticErrorKind::ArgumentCount {
                    function: name.clone(),
                    expected: signature.parameter_types.len(),
                    actual: arguments.len(),
                },
                call_span,
            );
        }

        for (argument, expected) in arguments.iter().zip(&signature.parameter_types) {
            let actual = self.expression_type_expected(argument, symbols, expected.as_ref());
            if let (Some(expected), Some(actual)) = (expected, actual)
                && !is_assignable(expected, &actual)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: expected.clone(),
                        actual,
                    },
                    argument.span,
                );
            }
        }

        if signature.throws_type.is_some() && !signature.is_async && self.try_depth == 0 {
            self.error(SemanticErrorKind::MissingTry, call_span);
        }

        if (signature.has_return_annotation || signature.infer_return_type)
            && signature.return_type.is_none()
        {
            None
        } else {
            let result = signature.return_type.unwrap_or(Type::Unit);
            Some(if signature.is_async {
                Type::Future(
                    Box::new(result),
                    signature.throws_type.clone().map(Box::new),
                )
            } else {
                result
            })
        }
    }

    pub(super) fn check_call_borrows(
        &mut self,
        signature: &Signature,
        arguments: &[Expression],
        symbols: &HashMap<String, LocalBinding>,
    ) {
        for (index, argument) in arguments.iter().enumerate() {
            if signature.parameter_ownership.get(index)
                != Some(&ashe_ast::ParameterOwnership::BorrowMutable)
            {
                continue;
            }
            let ExpressionKind::Identifier(name) = &argument.kind else {
                self.error(
                    SemanticErrorKind::MutableBorrowRequiresWholeBinding,
                    argument.span,
                );
                continue;
            };
            if symbols.get(name).is_some_and(|binding| !binding.mutable) {
                self.error(
                    SemanticErrorKind::MutableBorrowRequiresMutableBinding,
                    argument.span,
                );
            }
        }

        for left in 0..arguments.len() {
            for right in left + 1..arguments.len() {
                let left_mode = signature.parameter_ownership.get(left);
                let right_mode = signature.parameter_ownership.get(right);
                if left_mode == Some(&ashe_ast::ParameterOwnership::Copy)
                    || right_mode == Some(&ashe_ast::ParameterOwnership::Copy)
                {
                    continue;
                }
                if left_mode != Some(&ashe_ast::ParameterOwnership::BorrowMutable)
                    && right_mode != Some(&ashe_ast::ParameterOwnership::BorrowMutable)
                {
                    continue;
                }
                let Some(left_root) = assignment_root_name(&arguments[left]) else {
                    continue;
                };
                if assignment_root_name(&arguments[right]) == Some(left_root) {
                    self.error(
                        SemanticErrorKind::OverlappingMutableBorrow(left_root.to_owned()),
                        arguments[right].span,
                    );
                }
            }
        }
    }

    pub(super) fn enum_case_constructor_type(
        &mut self,
        enum_name: &str,
        case_name: &str,
        arguments: &[Expression],
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        let cases = self.enum_cases.get(enum_name)?;
        if !cases.iter().any(|declared| declared == case_name) {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(
                SemanticErrorKind::UnknownEnumCase {
                    enum_name: enum_name.to_owned(),
                    case_name: case_name.to_owned(),
                },
                call_span,
            );
            return None;
        }
        let payload_types = self
            .enum_payloads
            .get(&(enum_name.to_owned(), case_name.to_owned()))
            .cloned()
            .unwrap_or_default();
        if payload_types.len() != arguments.len() {
            self.error(
                SemanticErrorKind::EnumPayloadArity {
                    enum_name: enum_name.to_owned(),
                    case_name: case_name.to_owned(),
                    expected: payload_types.len(),
                    actual: arguments.len(),
                },
                call_span,
            );
        }
        for (index, argument) in arguments.iter().enumerate() {
            if let Some(expected) = payload_types.get(index) {
                if let Some(actual) =
                    self.expression_type_expected(argument, symbols, Some(expected))
                    && !is_assignable(expected, &actual)
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: expected.clone(),
                            actual,
                        },
                        argument.span,
                    );
                }
            } else {
                self.expression_type(argument, symbols);
            }
        }
        Some(Type::Enum(enum_name.to_owned()))
    }
    /// Types `T(exactly: value)`: the value must be an integer or `Float64`,
    /// and the call returns `Result<T, ConversionError>`. The call never throws
    /// and never traps.
    /// Types the argument of an integer conversion. A single integer literal,
    /// optionally under unary sign, takes the target kind when that kind holds
    /// its value. An `exactly:` conversion also tries `Int` and then `UInt64`,
    /// so a literal outside the target yields `failure` rather than an error.
    /// Any other argument, and a literal that no candidate holds, keeps its
    /// ordinary type. Literal arithmetic is never retyped, so compound
    /// constants keep the `Int` evaluation they had before.
    fn conversion_argument_type(
        &mut self,
        argument: &Expression,
        symbols: &HashMap<String, LocalBinding>,
        target: IntegerKind,
        exact: bool,
    ) -> Option<Type> {
        if is_direct_integer_literal(argument, target)
            && let Ok(Some(value)) = crate::const_integer_value(argument, symbols, &self.signatures)
        {
            let mut candidates = vec![target];
            if exact {
                candidates.push(IntegerKind::INT);
                candidates.push(IntegerKind {
                    signed: false,
                    bits: 64,
                });
            }
            if let Some(kind) = candidates.into_iter().find(|kind| kind.contains(value)) {
                return self.expression_type_expected(
                    argument,
                    symbols,
                    Some(&Type::Integer(kind)),
                );
            }
        }
        self.expression_type(argument, symbols)
    }

    fn exact_integer_conversion(
        &mut self,
        name: &str,
        target: IntegerKind,
        argument: &Expression,
        symbols: &HashMap<String, LocalBinding>,
        call_span: Span,
    ) -> Option<Type> {
        let result_type = self.result_enum_type(
            Type::Integer(target),
            Type::Enum("ConversionError".to_owned()),
        );
        let argument_type = self.conversion_argument_type(argument, symbols, target, true);
        match argument_type {
            Some(Type::Integer(_) | Type::Float64) => {
                self.exact_integer_conversions.insert(call_span);
            }
            Some(_) => self.error(
                SemanticErrorKind::UnsupportedIntegerConversion(format!(
                    "`{name}(exactly:)` takes an integer or Float64 value"
                )),
                argument.span,
            ),
            None => {}
        }
        Some(result_type)
    }
}

/// An integer literal, `+literal`, or `-literal` for a signed target. A unary sign under an
/// unsigned target stays with the ordinary `Int` typing (`UInt8(-0)` is not a
/// negation of an unsigned value), and a sign nested in another expression is
/// never retyped (`Int8(-(+128))` keeps its `Int` evaluation).
fn is_direct_integer_literal(expression: &Expression, target: IntegerKind) -> bool {
    match &expression.kind {
        ExpressionKind::IntegerLiteral(_) => true,
        ExpressionKind::Unary {
            operator: UnaryOperator::Positive,
            operand,
        } => matches!(operand.kind, ExpressionKind::IntegerLiteral(_)),
        ExpressionKind::Unary {
            operator: UnaryOperator::Negative,
            operand,
        } => target.signed && matches!(operand.kind, ExpressionKind::IntegerLiteral(_)),
        _ => false,
    }
}

/// The floating-point type named by an explicit conversion call, if any.
fn float_conversion_target(name: &str) -> Option<Type> {
    match name {
        "Float" | "Float64" => Some(Type::Float64),
        "Float32" => Some(Type::Float32),
        _ => None,
    }
}
