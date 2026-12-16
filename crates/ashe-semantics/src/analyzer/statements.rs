use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn check_function(&mut self, function: &FunctionDecl, signature: &Signature) {
        self.current_function_throws = signature.throws_type.clone();
        self.current_function_is_generic = !signature.type_parameters.is_empty();
        self.current_function_name.clone_from(&function.name);
        self.current_type_parameters = signature.type_parameters.iter().cloned().collect();
        self.current_equatable_parameters = signature
            .protocol_constraints
            .iter()
            .filter_map(|(name, protocols)| {
                protocols
                    .iter()
                    .any(|protocol| protocol == "Equatable")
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
                symbols.insert(
                    parameter.name.clone(),
                    LocalBinding {
                        type_: parameter_type.clone(),
                        mutable: false,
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
            && !block_definitely_returns(&function.body)
        {
            self.error(SemanticErrorKind::MissingReturn, function.body.span);
        }
        self.current_type_parameters.clear();
        self.current_equatable_parameters.clear();
        self.current_protocol_constraints.clear();
        self.current_function_is_generic = false;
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

        self.check_constant_overflows(&assignment.value, symbols);
        let actual_type =
            self.expression_type_expected(&assignment.value, symbols, target_type.as_ref());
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
            && binding.type_ == Some(Type::Int)
        {
            let constant_integer = const_integer_value(&assignment.value, symbols)
                .ok()
                .flatten();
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

    pub(super) fn check_statement(
        &mut self,
        statement: &Statement,
        symbols: &mut HashMap<String, LocalBinding>,
        signature: &Signature,
    ) {
        match statement {
            Statement::Binding(binding) => {
                let declared = binding
                    .type_annotation
                    .as_ref()
                    .and_then(|type_name| self.resolve_type(type_name));
                let inferred =
                    self.expression_type_expected(&binding.initializer, symbols, declared.as_ref());
                self.check_constant_overflows(&binding.initializer, symbols);
                let binding_type = match (declared, inferred) {
                    (Some(expected), Some(actual)) => {
                        if !is_assignable(&expected, &actual) {
                            self.error(
                                SemanticErrorKind::TypeMismatch {
                                    expected: expected.clone(),
                                    actual,
                                },
                                binding.initializer.span,
                            );
                        }
                        Some(expected)
                    }
                    (Some(expected), None) => Some(expected),
                    (None, Some(actual)) if binding.type_annotation.is_none() => Some(actual),
                    (None, _) => None,
                };

                match &binding.pattern {
                    BindingPattern::Tuple { .. } => {
                        self.bind_pattern(
                            &binding.pattern,
                            binding_type.as_ref(),
                            binding.mutable,
                            symbols,
                        );
                    }
                    BindingPattern::Name { name, .. } => {
                        if symbols.contains_key(name) {
                            self.error(
                                SemanticErrorKind::DuplicateName(name.clone()),
                                binding.span,
                            );
                        } else {
                            let constant_integer = if binding_type == Some(Type::Int) {
                                const_integer_value(&binding.initializer, symbols)
                                    .ok()
                                    .flatten()
                            } else {
                                None
                            };
                            // Keep invalidly typed bindings in scope to avoid cascaded unknown-name errors.
                            symbols.insert(
                                name.clone(),
                                LocalBinding {
                                    type_: binding_type,
                                    mutable: binding.mutable,
                                    constant_integer,
                                },
                            );
                        }
                    }
                    BindingPattern::Discard { .. } => {}
                }
            }
            Statement::Assignment(assignment) => {
                self.check_assignment(assignment, symbols);
            }
            Statement::Return { value, span } => match value {
                Some(expression) => {
                    let actual = self.expression_type_expected(
                        expression,
                        symbols,
                        signature.return_type.as_ref(),
                    );
                    self.check_constant_overflows(expression, symbols);
                    if !signature.has_return_annotation && !signature.infer_return_type {
                        self.error(SemanticErrorKind::ReturnTypeRequired, expression.span);
                    } else if let (Some(expected), Some(actual)) =
                        (signature.return_type.clone(), actual)
                        && !is_assignable(&expected, &actual)
                    {
                        self.error(
                            SemanticErrorKind::TypeMismatch { expected, actual },
                            expression.span,
                        );
                    }
                }
                None if signature.return_type.is_some() => {
                    self.error(SemanticErrorKind::MissingReturnValue, *span);
                }
                None => {}
            },
            Statement::Throw { value, .. } => {
                if let Some(error_type) = self.expression_type(value, symbols) {
                    if !matches!(error_type, Type::Enum(_)) {
                        self.error(
                            SemanticErrorKind::UnsupportedThrownType(error_type),
                            value.span,
                        );
                    } else if self.current_function_throws.as_ref() != Some(&error_type)
                        && !self.caught_errors.contains(&error_type)
                    {
                        self.error(SemanticErrorKind::UnhandledError(error_type), value.span);
                    }
                }
            }
            Statement::If {
                condition,
                then_block,
                else_block,
                ..
            } => {
                self.check_condition(condition, symbols);
                let mut then_symbols = symbols.clone();
                for statement in &then_block.statements {
                    self.check_statement(statement, &mut then_symbols, signature);
                }
                if let Some(block) = else_block {
                    let mut else_symbols = symbols.clone();
                    for statement in &block.statements {
                        self.check_statement(statement, &mut else_symbols, signature);
                    }
                }
                clear_mutable_constants(symbols);
            }
            Statement::IfLet {
                name,
                target_span: _,
                value,
                then_block,
                else_block,
                ..
            } => {
                let value_type = self.expression_type(value, symbols);
                self.check_constant_overflows(value, symbols);
                let unwrapped = match value_type {
                    Some(Type::Optional(inner)) => Some(*inner),
                    Some(actual) => {
                        self.error(SemanticErrorKind::ExpectedOptional, value.span);
                        let _ = actual;
                        None
                    }
                    None => None,
                };
                let mut then_symbols = symbols.clone();
                then_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        type_: unwrapped,
                        mutable: false,
                        constant_integer: None,
                    },
                );
                for statement in &then_block.statements {
                    self.check_statement(statement, &mut then_symbols, signature);
                }
                if let Some(block) = else_block {
                    let mut else_symbols = symbols.clone();
                    for statement in &block.statements {
                        self.check_statement(statement, &mut else_symbols, signature);
                    }
                }
                clear_mutable_constants(symbols);
            }
            Statement::While {
                condition, body, ..
            } => {
                // A loop condition may be re-evaluated after any mutable value changes.
                clear_mutable_constants(symbols);
                self.check_condition(condition, symbols);
                let mut body_symbols = symbols.clone();
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                let mut body_symbols = symbols.clone();
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
                self.check_condition(condition, symbols);
                clear_mutable_constants(symbols);
            }
            Statement::ForInRange {
                name,
                start,
                end,
                body,
                ..
            } => {
                for endpoint in [start, end] {
                    let endpoint_type = self.expression_type(endpoint, symbols);
                    self.check_constant_overflows(endpoint, symbols);
                    if let Some(actual) = endpoint_type
                        && actual != Type::Int
                    {
                        self.error(
                            SemanticErrorKind::TypeMismatch {
                                expected: Type::Int,
                                actual,
                            },
                            endpoint.span,
                        );
                    }
                }
                let mut body_symbols = symbols.clone();
                body_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        type_: Some(Type::Int),
                        mutable: false,
                        constant_integer: None,
                    },
                );
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
            }
            Statement::ForInCollection {
                name,
                collection,
                body,
                ..
            } => {
                let collection_type = self.expression_type(collection, symbols);
                let Some(collection_type) = collection_type else {
                    return;
                };
                let element_type = match collection_type {
                    Type::Array(element_type) => *element_type,
                    Type::String => Type::Char,
                    other => {
                        self.error(
                            SemanticErrorKind::ForInRequiresIterable(other),
                            collection.span,
                        );
                        return;
                    }
                };
                let mut body_symbols = symbols.clone();
                body_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        type_: Some(element_type),
                        mutable: false,
                        constant_integer: None,
                    },
                );
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
            }
            Statement::Break { span } | Statement::Continue { span } => {
                if self.loop_depth == 0 {
                    let keyword = if matches!(statement, Statement::Break { .. }) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        SemanticErrorKind::LoopControlOutsideLoop(keyword.to_owned()),
                        *span,
                    );
                }
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                ..
            } => {
                let caught_depth = self.caught_errors.len();
                self.caught_errors.push(Type::OverflowError);
                self.caught_errors.push(Type::DivisionError);
                self.caught_errors.push(Type::ConversionError);
                self.caught_errors.push(Type::BoundsError);
                self.caught_errors
                    .extend(self.enum_cases.keys().map(|name| Type::Enum(name.clone())));
                let mut do_symbols = symbols.clone();
                for statement in &body.statements {
                    self.check_statement(statement, &mut do_symbols, signature);
                }
                self.caught_errors.truncate(caught_depth);

                let mut catch_symbols = symbols.clone();
                catch_symbols.insert(
                    error_name.clone(),
                    LocalBinding {
                        type_: Some(Type::Error),
                        mutable: false,
                        constant_integer: None,
                    },
                );
                for statement in &catch_body.statements {
                    self.check_statement(statement, &mut catch_symbols, signature);
                }
                clear_mutable_constants(symbols);
            }
            Statement::Switch { value, cases, .. } => {
                let value_type = self.expression_type(value, symbols);
                let Some(Type::Enum(enum_name)) = value_type else {
                    if let Some(actual) = value_type {
                        self.error(SemanticErrorKind::SwitchRequiresEnum(actual), value.span);
                    }
                    return;
                };
                let declared_cases = self.enum_cases.get(&enum_name).cloned().unwrap_or_default();
                let mut seen = Vec::new();
                let mut has_wildcard = false;
                for (index, case) in cases.iter().enumerate() {
                    let wildcard = case.case_name.is_none();
                    let case_name = case.case_name.as_deref().unwrap_or("_");
                    if wildcard && has_wildcard {
                        self.error(
                            SemanticErrorKind::DuplicateSwitchCase("_".to_owned()),
                            case.span,
                        );
                    } else if wildcard {
                        has_wildcard = true;
                    } else if seen.iter().any(|name| name == case_name) {
                        self.error(
                            SemanticErrorKind::DuplicateSwitchCase(case_name.to_owned()),
                            case.span,
                        );
                    } else {
                        seen.push(case_name.to_owned());
                    }
                    if wildcard && index + 1 != cases.len() {
                        self.error(SemanticErrorKind::WildcardSwitchCaseMustBeLast, case.span);
                    }
                    if !wildcard && !declared_cases.iter().any(|name| name == case_name) {
                        self.error(
                            SemanticErrorKind::UnknownEnumCase {
                                enum_name: enum_name.clone(),
                                case_name: case_name.to_owned(),
                            },
                            case.span,
                        );
                    }
                    let mut branch_symbols = symbols.clone();
                    let payload_types = self
                        .enum_payloads
                        .get(&(enum_name.clone(), case_name.to_owned()))
                        .cloned()
                        .unwrap_or_default();
                    if payload_types.len() != case.payload_bindings.len() {
                        self.error(
                            SemanticErrorKind::EnumPayloadArity {
                                enum_name: enum_name.clone(),
                                case_name: case_name.to_owned(),
                                expected: payload_types.len(),
                                actual: case.payload_bindings.len(),
                            },
                            case.span,
                        );
                    }
                    for (pattern, type_) in case.payload_bindings.iter().zip(payload_types) {
                        self.bind_pattern(pattern, Some(&type_), false, &mut branch_symbols);
                    }
                    for statement in &case.body.statements {
                        self.check_statement(statement, &mut branch_symbols, signature);
                    }
                }
                let missing = if has_wildcard {
                    Vec::new()
                } else {
                    declared_cases
                        .into_iter()
                        .filter(|name| !seen.contains(name))
                        .collect::<Vec<_>>()
                };
                if !missing.is_empty() {
                    self.error(SemanticErrorKind::MissingSwitchCases(missing), value.span);
                }
                clear_mutable_constants(symbols);
            }
            Statement::Expression(expression) => {
                self.expression_type(expression, symbols);
                self.check_constant_overflows(expression, symbols);
            }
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
                    symbols.insert(
                        name.clone(),
                        LocalBinding {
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

    pub(super) fn check_condition(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) {
        let actual = self.expression_type(expression, symbols);
        self.check_constant_overflows(expression, symbols);
        if let Some(actual) = actual
            && actual != Type::Bool
        {
            self.error(
                SemanticErrorKind::TypeMismatch {
                    expected: Type::Bool,
                    actual,
                },
                expression.span,
            );
        }
    }
}
