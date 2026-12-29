use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn generic_call_type(
        &mut self,
        name: &str,
        signature: &Signature,
        arguments: &[Expression],
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        self.check_call_borrows(signature, arguments, symbols);
        if arguments.len() != signature.parameter_types.len() {
            self.error(
                SemanticErrorKind::ArgumentCount {
                    function: name.to_owned(),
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
            let inference_started = self.profile.start();
            let inferred = infer_type_arguments(expected, &actual, &mut substitutions);
            self.profile
                .record("generic_type_inference", inference_started);
            if !inferred {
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
                    function_name: name.to_owned(),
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
            match self.register_generic_instance(name, type_arguments) {
                Ok(specialized_name) => {
                    self.generic_call_targets
                        .insert(call_span, specialized_name);
                }
                Err(kind) => self.error(kind, call_span),
            }
        }

        let return_type = signature
            .return_type
            .as_ref()
            .map(|type_| substitute_type(type_, &substitutions));
        if signature.throws_type.is_some() && !signature.is_async && self.try_depth == 0 {
            self.error(SemanticErrorKind::MissingTry, call_span);
        }
        if (signature.has_return_annotation || signature.infer_return_type) && return_type.is_none()
        {
            None
        } else {
            let result = return_type.unwrap_or(Type::Unit);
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
}
