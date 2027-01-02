use super::builtins::BuiltinProtocol;
use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn check_function(&mut self, function: &FunctionDecl, signature: &Signature) {
        self.current_function_throws = signature.throws_type.clone();
        self.current_function_is_async = signature.is_async;
        self.current_function_is_generic = !signature.type_parameters.is_empty();
        self.current_function_name.clone_from(&function.name);
        self.current_type_parameters = signature.type_parameters.iter().cloned().collect();
        self.current_equatable_parameters = signature
            .protocol_constraints
            .iter()
            .filter_map(|(name, protocols)| {
                protocols
                    .iter()
                    .any(|protocol| {
                        BuiltinProtocol::from_name(protocol) == Some(BuiltinProtocol::Equatable)
                    })
                    .then_some(name.clone())
            })
            .collect();
        self.current_protocol_constraints = signature.protocol_constraints.clone();
        let mut symbols = HashMap::new();
        for (parameter, parameter_type) in
            function.parameters.iter().zip(&signature.parameter_types)
        {
            if symbols.contains_key(&parameter.name) {
                self.error(
                    SemanticErrorKind::DuplicateName(parameter.name.clone()),
                    parameter.span,
                );
            } else {
                let definition = self.define(&parameter.name, true, parameter.span);
                symbols.insert(
                    parameter.name.clone(),
                    LocalBinding {
                        definition,
                        type_: parameter_type.clone(),
                        mutable: matches!(
                            parameter.ownership,
                            ashe_ast::ParameterOwnership::BorrowMutable
                                | ashe_ast::ParameterOwnership::Copy
                        ),
                        constant_integer: None,
                    },
                );
            }
        }

        for statement in &function.body.statements {
            self.check_statement(statement, &mut symbols, signature);
        }

        if signature.has_return_annotation
            && signature.return_type.is_some()
            && !block_definitely_returns(&function.body, false)
            // Noise when a returning value block already got its own report.
            && !(block_definitely_returns(&function.body, true)
                && self.has_error_within(function.body.span))
        {
            self.error(SemanticErrorKind::MissingReturn, function.body.span);
        }
        self.current_type_parameters.clear();
        self.current_equatable_parameters.clear();
        self.current_protocol_constraints.clear();
        self.current_function_is_generic = false;
        self.current_function_is_async = false;
        self.current_function_name.clear();
    }

    pub(super) fn check_assignment(
        &mut self,
        assignment: &ashe_ast::Assignment,
        symbols: &mut HashMap<String, LocalBinding>,
    ) {
        if assignment.is_try {
            self.try_depth += 1;
        }
        let target_type = self.expression_type(&assignment.target, symbols);
        let supported_target = match &assignment.target.kind {
            ExpressionKind::Identifier(_) => true,
            ExpressionKind::Subscript { target, .. } => {
                matches!(
                    self.expression_types.get(&target.span),
                    Some(Type::Array(_))
                ) && matches!(target.kind, ExpressionKind::Identifier(_))
            }
            ExpressionKind::MemberAccess { .. } => {
                assignment_root_name(&assignment.target).is_some()
                    && self.is_aggregate_member_assignment_target(&assignment.target)
            }
            _ => false,
        };
        if !supported_target && target_type.is_some() {
            self.error(
                SemanticErrorKind::InvalidAssignmentTarget,
                assignment.target.span,
            );
        }

        // Type the value first: the constant check reads the recorded kinds.
        let actual_type =
            self.expression_type_expected(&assignment.value, symbols, target_type.as_ref());
        self.check_constant_overflows(&assignment.value, symbols);
        if assignment.is_try
            && self.error_type_of_expression(&assignment.target).is_none()
            && self.error_type_of_expression(&assignment.value).is_none()
        {
            self.error(SemanticErrorKind::UnnecessaryTry, assignment.span);
        }
        if assignment.is_try {
            self.try_depth -= 1;
        }
        if let (Some(expected), Some(actual)) = (target_type.as_ref(), actual_type)
            && !is_assignable(expected, &actual)
        {
            self.error(
                SemanticErrorKind::TypeMismatch {
                    expected: expected.clone(),
                    actual,
                },
                assignment.value.span,
            );
        }

        let Some(root_name) = assignment_root_name(&assignment.target) else {
            return;
        };
        let Some(binding) = symbols.get(root_name).cloned() else {
            // Name resolution already reports the unknown root.
            return;
        };
        if target_type.is_some() && supported_target && !binding.mutable {
            self.error(
                SemanticErrorKind::ImmutableAssignment(root_name.to_owned()),
                assignment.target.span,
            );
        }
        if matches!(&assignment.target.kind, ExpressionKind::Identifier(_))
            && binding.mutable
            && let Some(Type::Integer(kind)) = binding.type_
        {
            let constant_integer =
                known_integer_in(&assignment.value, symbols, &self.signatures, kind);
            if let Some(updated) = symbols.get_mut(root_name) {
                updated.constant_integer = constant_integer;
            }
        }
    }

    pub(super) fn is_aggregate_member_assignment_target(&self, target: &Expression) -> bool {
        let ExpressionKind::MemberAccess { target: parent, .. } = &target.kind else {
            return false;
        };
        matches!(
            self.expression_types.get(&parent.span),
            Some(Type::Struct(_) | Type::Tuple(_))
        ) && match &parent.kind {
            ExpressionKind::MemberAccess { .. } => {
                self.is_aggregate_member_assignment_target(parent)
            }
            ExpressionKind::Identifier(_) => true,
            _ => false,
        }
    }

    pub(super) fn bind_pattern(
        &mut self,
        pattern: &BindingPattern,
        type_: Option<&Type>,
        mutable: bool,
        symbols: &mut HashMap<String, LocalBinding>,
    ) {
        match pattern {
            BindingPattern::Discard { .. } => {}
            BindingPattern::Name { name, span } => {
                if symbols.contains_key(name) {
                    self.error(SemanticErrorKind::DuplicateName(name.clone()), *span);
                } else {
                    let definition = self.define(name, false, *span);
                    symbols.insert(
                        name.clone(),
                        LocalBinding {
                            definition,
                            type_: type_.cloned(),
                            mutable,
                            constant_integer: None,
                        },
                    );
                }
            }
            BindingPattern::Tuple { elements, span } => match type_ {
                Some(Type::Tuple(types)) if elements.len() == types.len() => {
                    for (element, element_type) in elements.iter().zip(types) {
                        self.bind_pattern(element, Some(element_type), mutable, symbols);
                    }
                }
                Some(Type::Tuple(types)) => self.error(
                    SemanticErrorKind::TuplePatternArity {
                        expected: elements.len(),
                        actual: types.len(),
                    },
                    *span,
                ),
                Some(actual) => self.error(
                    SemanticErrorKind::TuplePatternRequiresTuple(actual.clone()),
                    *span,
                ),
                None => {
                    for element in elements {
                        self.bind_pattern(element, None, mutable, symbols);
                    }
                }
            },
        }
    }
}
