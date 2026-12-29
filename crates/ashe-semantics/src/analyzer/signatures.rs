use ashe_ast::TypeParameter;

use super::builtins::BuiltinProtocol;
use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn validate_entry_point(&mut self) {
        let entry_points = self
            .program
            .functions
            .iter()
            .filter(|function| function.name == "main")
            .collect::<Vec<_>>();
        match entry_points.as_slice() {
            [] => self.error(SemanticErrorKind::MissingEntryPoint, self.program.span),
            [main] => {
                if let Some(span) = main.async_span {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` must remain synchronous"),
                        span,
                    );
                }
                if !main.type_parameters.is_empty() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint(
                            "`main` must not declare generic type parameters",
                        ),
                        main.span,
                    );
                }
                if !main.parameters.is_empty() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` must not declare parameters"),
                        main.span,
                    );
                }
                if main.return_type.is_some() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint(
                            "`main` must not declare a return type",
                        ),
                        main.span,
                    );
                }
                if main.expression_body
                    && self
                        .signatures
                        .get("main")
                        .and_then(|signature| signature.return_type.as_ref())
                        .is_some_and(|return_type| *return_type != Type::Unit)
                {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` must not return a value"),
                        main.span,
                    );
                }
                if main.throws_type.is_some() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` cannot throw errors"),
                        main.span,
                    );
                }
            }
            // Duplicate function diagnostics are emitted while collecting signatures.
            _ => {}
        }
    }

    /// Reports duplicate and unsupported constraints of one type parameter and
    /// returns the supported ones, in source order. Shared by generic functions
    /// and generic structs.
    pub(super) fn supported_type_parameter_constraints(
        &mut self,
        parameter: &TypeParameter,
    ) -> Vec<String> {
        let mut seen_constraints = HashSet::new();
        let mut supported_constraints = Vec::new();
        for constraint in &parameter.constraints {
            if !seen_constraints.insert(constraint) {
                self.error(
                    SemanticErrorKind::DuplicateProtocolConstraint(constraint.clone()),
                    parameter.span,
                );
            } else if BuiltinProtocol::from_name(constraint).is_some()
                || self.protocol_names.contains(constraint)
            {
                supported_constraints.push(constraint.clone());
            } else {
                self.error(
                    SemanticErrorKind::UnsupportedTypeParameterConstraint(constraint.clone()),
                    parameter.span,
                );
            }
        }
        supported_constraints
    }

    pub(super) fn collect_signatures(&mut self) {
        for function in &self.program.functions {
            let mut type_parameters = Vec::new();
            let mut protocol_constraints = BTreeMap::new();
            self.current_type_parameters.clear();
            for parameter in &function.type_parameters {
                if !self.current_type_parameters.insert(parameter.name.clone()) {
                    self.error(
                        SemanticErrorKind::DuplicateTypeParameter(parameter.name.clone()),
                        parameter.span,
                    );
                } else {
                    type_parameters.push(parameter.name.clone());
                    let supported_constraints =
                        self.supported_type_parameter_constraints(parameter);
                    if !supported_constraints.is_empty() {
                        protocol_constraints.insert(parameter.name.clone(), supported_constraints);
                    }
                }
            }
            let parameter_types: Vec<Option<Type>> = function
                .parameters
                .iter()
                .map(|parameter| self.resolve_type(&parameter.type_name))
                .collect();
            self.current_protocol_constraints = protocol_constraints.clone();
            for (parameter, type_) in function.parameters.iter().zip(&parameter_types) {
                if function.async_span.is_some()
                    && matches!(
                        parameter.ownership,
                        ashe_ast::ParameterOwnership::Borrow
                            | ashe_ast::ParameterOwnership::BorrowMutable
                    )
                {
                    self.error(
                        SemanticErrorKind::AsyncFunctionRequiresOwnedParameters,
                        parameter.span,
                    );
                }
                if parameter.ownership == ashe_ast::ParameterOwnership::Copy
                    && type_.as_ref().is_some_and(|type_| {
                        !self.type_conforms_to_protocol(type_, BuiltinProtocol::Copyable.name())
                    })
                {
                    self.error(
                        SemanticErrorKind::TypeDoesNotConform {
                            type_: type_.clone().expect("checked parameter type is present"),
                            protocol: BuiltinProtocol::Copyable.name().to_owned(),
                        },
                        parameter.span,
                    );
                }
            }
            let return_type = function
                .return_type
                .as_ref()
                .and_then(|type_name| self.resolve_type(type_name));
            let throws_type = function
                .throws_type
                .as_ref()
                .and_then(|type_name| self.resolve_type(type_name));
            let throws_type = match throws_type {
                Some(Type::OverflowError) => Some(Type::OverflowError),
                Some(Type::DivisionError) => Some(Type::DivisionError),
                Some(Type::BoundsError) => Some(Type::BoundsError),
                Some(type_ @ Type::Enum(_)) => Some(type_),
                Some(type_) => {
                    self.error(
                        SemanticErrorKind::UnsupportedThrownType(type_),
                        function.span,
                    );
                    None
                }
                None => None,
            };
            let signature = Signature {
                is_async: function.async_span.is_some(),
                type_parameters,
                protocol_constraints,
                parameter_types,
                parameter_ownership: function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.ownership)
                    .collect(),
                argument_labels: function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.external_label.clone())
                    .collect(),
                has_return_annotation: function.return_type.is_some(),
                infer_return_type: function.expression_body,
                return_type,
                throws_type,
                foreign: false,
            };

            if self.signatures.contains_key(&function.name) {
                self.error(
                    SemanticErrorKind::DuplicateFunction(function.name.clone()),
                    function.span,
                );
            } else {
                self.signatures
                    .insert(function.name.clone(), signature.clone());
            }
            self.function_signatures.push(signature);
            self.current_protocol_constraints.clear();
        }
        self.current_type_parameters.clear();
        self.current_protocol_constraints.clear();
    }

    pub(super) fn infer_expression_body_returns(&mut self) {
        let functions = self
            .program
            .functions
            .iter()
            .filter(|function| function.expression_body)
            .collect::<Vec<_>>();
        let mut unresolved_without_other_errors = HashSet::new();

        // Revisit inferred bodies so a function can call a later declaration whose
        // inferred return type becomes available in an earlier pass.
        for _ in 0..=functions.len() {
            let mut inferred = Vec::new();
            for function in &functions {
                let Some(signature) = self.signatures.get(&function.name).cloned() else {
                    continue;
                };
                if signature.return_type.is_some() {
                    continue;
                }
                let Some(Statement::Return {
                    value: Some(expression),
                    ..
                }) = function.body.statements.first()
                else {
                    continue;
                };

                let mut probe = self.clone();
                probe.errors.clear();
                probe.expression_types.clear();
                probe.constant_integers.clear();
                probe.current_function_throws = signature.throws_type.clone();
                probe.current_function_is_generic = !signature.type_parameters.is_empty();
                probe.current_function_name.clone_from(&function.name);
                probe.current_type_parameters = signature.type_parameters.iter().cloned().collect();
                probe.current_equatable_parameters = signature
                    .protocol_constraints
                    .iter()
                    .filter_map(|(name, protocols)| {
                        protocols
                            .iter()
                            .any(|protocol| {
                                BuiltinProtocol::from_name(protocol)
                                    == Some(BuiltinProtocol::Equatable)
                            })
                            .then_some(name.clone())
                    })
                    .collect();
                probe.current_protocol_constraints = signature.protocol_constraints.clone();
                let symbols = function
                    .parameters
                    .iter()
                    .zip(&signature.parameter_types)
                    .map(|(parameter, type_)| {
                        (
                            parameter.name.clone(),
                            LocalBinding {
                                definition: 0,
                                type_: type_.clone(),
                                mutable: matches!(
                                    parameter.ownership,
                                    ashe_ast::ParameterOwnership::BorrowMutable
                                        | ashe_ast::ParameterOwnership::Copy
                                ),
                                constant_integer: None,
                            },
                        )
                    })
                    .collect();
                if let Some(return_type) = probe.expression_type(expression, &symbols) {
                    unresolved_without_other_errors.remove(&function.name);
                    inferred.push((function.name.clone(), return_type));
                } else if probe.errors.is_empty() {
                    unresolved_without_other_errors.insert(function.name.clone());
                } else {
                    unresolved_without_other_errors.remove(&function.name);
                }
            }

            if inferred.is_empty() {
                break;
            }
            for (name, return_type) in inferred {
                if self
                    .signatures
                    .get(&name)
                    .is_some_and(|signature| signature.return_type.is_none())
                {
                    if let Some(signature) = self.signatures.get_mut(&name) {
                        signature.return_type = Some(return_type.clone());
                    }
                    if let Some(signature) = self
                        .program
                        .functions
                        .iter()
                        .position(|function| function.name == name)
                        .and_then(|index| self.function_signatures.get_mut(index))
                    {
                        signature.return_type = Some(return_type);
                    }
                }
            }
        }

        for function in functions {
            if self
                .signatures
                .get(&function.name)
                .is_some_and(|signature| {
                    signature.infer_return_type && signature.return_type.is_none()
                })
                && unresolved_without_other_errors.contains(&function.name)
            {
                self.error(
                    SemanticErrorKind::CannotInferReturnType(function.name.clone()),
                    function.span,
                );
            }
        }
    }
}
