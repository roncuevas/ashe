use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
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
        } else if argument_labels.is_some() {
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
                && actual != Type::Int
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Int,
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
            )
        {
            let receiver_type = self.expression_type(target, symbols);
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: format!("Int.{member}"),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(Type::Int);
            }
            let argument_type = self.expression_type(&arguments[0], symbols);
            if receiver_type
                .as_ref()
                .is_some_and(|type_| *type_ != Type::Int)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Int,
                        actual: receiver_type.expect("checked receiver type exists"),
                    },
                    target.span,
                );
            }
            if argument_type
                .as_ref()
                .is_some_and(|type_| *type_ != Type::Int)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Int,
                        actual: argument_type.expect("checked argument type exists"),
                    },
                    arguments[0].span,
                );
            }
            return if member.starts_with("checked") {
                Some(self.result_enum_type(Type::Int, Type::Enum("ArithmeticError".to_owned())))
            } else {
                Some(Type::Int)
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

        if matches!(name.as_str(), "Int" | "Float" | "Float64")
            && !self.signatures.contains_key(name)
        {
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

            let argument_type = self.expression_type(&arguments[0], symbols)?;
            let result = match (name.as_str(), argument_type) {
                ("Int", Type::Float64) => {
                    if self.try_depth == 0 {
                        self.error(SemanticErrorKind::MissingTry, call_span);
                    }
                    Type::Int
                }
                ("Float" | "Float64", Type::Int) => Type::Float64,
                ("Int", Type::Int) => Type::Int,
                ("Float" | "Float64", Type::Float64) => Type::Float64,
                (_, actual) => {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: if name == "Int" {
                                Type::Float64
                            } else {
                                Type::Int
                            },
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

        if !signature.type_parameters.is_empty() {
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
            let mut actual_types = Vec::with_capacity(arguments.len());
            for argument in arguments {
                actual_types.push(if requires_generic_type_context(argument) {
                    None
                } else {
                    self.expression_type(argument, symbols)
                });
            }
            let mut substitutions = HashMap::new();
            for ((argument, expected), actual) in arguments
                .iter()
                .zip(&signature.parameter_types)
                .zip(actual_types.iter().cloned())
            {
                let (Some(expected), Some(actual)) = (expected, actual) else {
                    continue;
                };
                if !infer_type_arguments(expected, &actual, &mut substitutions) {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: substitute_type(expected, &substitutions),
                            actual,
                        },
                        argument.span,
                    );
                }
            }
            for parameter in &signature.type_parameters {
                if !substitutions.contains_key(parameter) {
                    self.error(
                        SemanticErrorKind::CannotInferTypeParameter(parameter.clone()),
                        call_span,
                    );
                }
            }
            for (index, (argument, expected)) in
                arguments.iter().zip(&signature.parameter_types).enumerate()
            {
                let Some(expected) = expected else {
                    continue;
                };
                let expected = substitute_type(expected, &substitutions);
                if actual_types[index].is_none() && requires_generic_type_context(argument) {
                    actual_types[index] =
                        self.expression_type_expected(argument, symbols, Some(&expected));
                }
                if let Some(actual) = &actual_types[index]
                    && !is_assignable(&expected, actual)
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected,
                            actual: actual.clone(),
                        },
                        argument.span,
                    );
                }
            }

            for (parameter, protocols) in &signature.protocol_constraints {
                if let Some(actual) = substitutions.get(parameter) {
                    for protocol in protocols {
                        if !self.type_conforms_to_protocol(actual, protocol) {
                            self.error(
                                SemanticErrorKind::TypeDoesNotConform {
                                    type_: actual.clone(),
                                    protocol: protocol.clone(),
                                },
                                call_span,
                            );
                        }
                    }
                }
            }

            let type_arguments = signature
                .type_parameters
                .iter()
                .filter_map(|parameter| substitutions.get(parameter).cloned())
                .collect::<Vec<_>>();
            if self.current_function_is_generic {
                self.generic_call_templates.insert(
                    (self.current_function_name.clone(), call_span),
                    GenericCallTarget {
                        function_name: name.clone(),
                        type_arguments,
                    },
                );
            } else if type_arguments.iter().any(contains_type_parameter) {
                self.error(
                    SemanticErrorKind::CannotInferTypeParameter(
                        signature
                            .type_parameters
                            .iter()
                            .find(|parameter| {
                                substitutions
                                    .get(*parameter)
                                    .is_some_and(contains_type_parameter)
                            })
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    call_span,
                );
            } else {
                let specialized_name = self.register_generic_instance(name, type_arguments);
                self.generic_call_targets
                    .insert(call_span, specialized_name);
            }

            let return_type = signature
                .return_type
                .as_ref()
                .map(|type_| substitute_type(type_, &substitutions));
            if signature.throws_type.is_some() && self.try_depth == 0 {
                self.error(SemanticErrorKind::MissingTry, call_span);
            }
            return if (signature.has_return_annotation || signature.infer_return_type)
                && return_type.is_none()
            {
                None
            } else {
                Some(return_type.unwrap_or(Type::Unit))
            };
        }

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

        if signature.throws_type.is_some() && self.try_depth == 0 {
            self.error(SemanticErrorKind::MissingTry, call_span);
        }

        if (signature.has_return_annotation || signature.infer_return_type)
            && signature.return_type.is_none()
        {
            None
        } else {
            Some(signature.return_type.unwrap_or(Type::Unit))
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
}
