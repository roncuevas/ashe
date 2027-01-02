use super::*;
use crate::IntegerKind;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn check_statement(
        &mut self,
        statement: &Statement,
        symbols: &mut HashMap<String, LocalBinding>,
        signature: &Signature,
    ) {
        match statement {
            Statement::Binding(binding) => {
                let is_async_child = binding.async_span.is_some();
                if is_async_child && self.taskgroup_depth == 0 {
                    self.error(
                        SemanticErrorKind::AsyncConstOutsideTaskGroup,
                        binding.async_span.unwrap_or(binding.span),
                    );
                }
                let declared = binding
                    .type_annotation
                    .as_ref()
                    .and_then(|type_name| self.resolve_type(type_name));
                if let (Some(type_name), Some(declared)) = (&binding.type_annotation, &declared) {
                    self.check_applications(declared.clone(), type_name.span, true);
                }
                let inferred =
                    self.expression_type_expected(&binding.initializer, symbols, declared.as_ref());
                if self.current_function_is_async {
                    let instances: Vec<Type> = [declared.as_ref(), inferred.as_ref()]
                        .into_iter()
                        .flatten()
                        .filter(|type_| self.contains_generic_struct(type_))
                        .cloned()
                        .collect();
                    for type_ in instances {
                        self.block_generic_position(
                            crate::GenericPosition::AsyncOrTaskBody,
                            type_,
                            binding.initializer.span,
                        );
                    }
                }
                if is_async_child
                    && let Some(actual) = inferred.as_ref()
                    && !matches!(actual, Type::Future(..))
                {
                    self.error(
                        SemanticErrorKind::AsyncConstRequiresAsyncCall(actual.clone()),
                        binding.initializer.span,
                    );
                }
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
                    BindingPattern::Name { name, span } => {
                        if symbols.contains_key(name) {
                            self.error(
                                SemanticErrorKind::DuplicateName(name.clone()),
                                binding.span,
                            );
                        } else {
                            let constant_integer = match &binding_type {
                                Some(Type::Integer(kind)) => known_integer_in(
                                    &binding.initializer,
                                    symbols,
                                    &self.signatures,
                                    *kind,
                                ),
                                _ => None,
                            };
                            // Keep invalidly typed bindings in scope to avoid cascaded unknown-name errors.
                            let definition = self.define(name, false, *span);
                            symbols.insert(
                                name.clone(),
                                LocalBinding {
                                    definition,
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
                        && !self.record_task_error_type(error_type.clone(), value.span)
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
                value,
                then_block,
                else_block,
                target_span,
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
                // The unwrapped local is a binding like any other: blocked in async bodies.
                if self.current_function_is_async
                    && let Some(type_) = unwrapped.as_ref()
                    && self.contains_generic_struct(type_)
                {
                    self.block_generic_position(
                        crate::GenericPosition::AsyncOrTaskBody,
                        type_.clone(),
                        value.span,
                    );
                }
                let mut then_symbols = symbols.clone();
                let definition = self.define(name, false, *target_span);
                then_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        definition,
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
                // The body may reassign mutable bindings before any later iteration.
                clear_mutable_constants(symbols);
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
                span,
                ..
            } => {
                for endpoint in [start, end] {
                    let endpoint_type = self.expression_type(endpoint, symbols);
                    self.check_constant_overflows(endpoint, symbols);
                    if let Some(actual) = endpoint_type
                        && actual != Type::Integer(IntegerKind::INT)
                    {
                        self.error(
                            SemanticErrorKind::TypeMismatch {
                                expected: Type::Integer(IntegerKind::INT),
                                actual,
                            },
                            endpoint.span,
                        );
                    }
                }
                // The body may reassign mutable bindings before any later iteration.
                clear_mutable_constants(symbols);
                let mut body_symbols = symbols.clone();
                let definition = self.define(
                    name,
                    false,
                    Span {
                        start: span.start,
                        end: start.span.start,
                    },
                );
                body_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        definition,
                        type_: Some(Type::Integer(IntegerKind::INT)),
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
                span,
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
                // The body may reassign mutable bindings before any later iteration.
                clear_mutable_constants(symbols);
                let mut body_symbols = symbols.clone();
                let definition = self.define(
                    name,
                    false,
                    Span {
                        start: span.start,
                        end: collection.span.start,
                    },
                );
                body_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        definition,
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
                self.caught_errors.push(Type::BoundsError);
                self.caught_errors
                    .extend(self.enum_cases.keys().map(|name| Type::Enum(name.clone())));
                let mut do_symbols = symbols.clone();
                for statement in &body.statements {
                    self.check_statement(statement, &mut do_symbols, signature);
                }
                self.caught_errors.truncate(caught_depth);

                let mut catch_symbols = symbols.clone();
                let definition = self.define(
                    error_name,
                    false,
                    Span {
                        start: body.span.end,
                        end: catch_body.span.start,
                    },
                );
                catch_symbols.insert(
                    error_name.clone(),
                    LocalBinding {
                        definition,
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
            Statement::TaskGroup { body, .. } => {
                let mut group_symbols = symbols.clone();
                self.taskgroup_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut group_symbols, signature);
                }
                self.taskgroup_depth -= 1;
                for statement in &body.statements {
                    let (error_type, child_span, caught_locally) = match statement {
                        Statement::Binding(binding) if binding.async_span.is_some() => {
                            let Some(Type::Future(_, Some(error_type))) =
                                self.expression_types.get(&binding.initializer.span)
                            else {
                                continue;
                            };
                            let ashe_ast::BindingPattern::Name { name, .. } = &binding.pattern
                            else {
                                continue;
                            };
                            (
                                (**error_type).clone(),
                                binding.span,
                                directly_catches_async_child(&body.statements, name),
                            )
                        }
                        Statement::Task { span, .. } => {
                            let Some(error_type) = self.task_error_types.get(span).cloned() else {
                                continue;
                            };
                            (error_type, *span, false)
                        }
                        _ => continue,
                    };
                    if self.current_function_throws.as_ref() != Some(&error_type)
                        && !self.caught_errors.contains(&error_type)
                        && !caught_locally
                        && !self.record_task_error_type(error_type.clone(), child_span)
                    {
                        self.error(SemanticErrorKind::UnhandledError(error_type), child_span);
                    }
                }
                clear_mutable_constants(symbols);
            }
            Statement::Task { body, span } => {
                if self.taskgroup_depth == 0 {
                    self.error(SemanticErrorKind::TaskOutsideTaskGroup, *span);
                }
                let mut available = self
                    .task_capture_contexts
                    .last()
                    .map(|context| context.available.clone())
                    .unwrap_or_default();
                for (name, binding) in symbols.iter() {
                    available.insert(
                        name.clone(),
                        TaskCaptureBinding {
                            definition: binding.definition,
                            type_: binding.type_.clone(),
                            mutable: binding.mutable,
                            copyable: binding
                                .type_
                                .as_ref()
                                .is_some_and(|type_| self.is_copyable_type(type_)),
                        },
                    );
                }
                self.task_capture_contexts.push(TaskCaptureContext {
                    available,
                    used: BTreeMap::new(),
                });
                let previous_async = std::mem::replace(&mut self.current_function_is_async, true);
                let previous_group_depth = std::mem::replace(&mut self.taskgroup_depth, 0);
                let previous_throws = self.current_function_throws.take();
                let previous_try_depth = std::mem::replace(&mut self.try_depth, 0);
                let previous_caught_errors = std::mem::take(&mut self.caught_errors);
                let previous_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
                self.task_error_contexts.push(TaskErrorContext::default());
                let task_signature = Signature {
                    is_async: true,
                    type_parameters: Vec::new(),
                    protocol_constraints: BTreeMap::new(),
                    parameter_types: Vec::new(),
                    parameter_ownership: Vec::new(),
                    argument_labels: Vec::new(),
                    has_return_annotation: true,
                    infer_return_type: false,
                    return_type: Some(Type::Unit),
                    throws_type: None,
                    foreign: false,
                };
                let mut task_symbols = HashMap::new();
                for statement in &body.statements {
                    self.check_statement(statement, &mut task_symbols, &task_signature);
                }
                self.current_function_throws = previous_throws;
                self.taskgroup_depth = previous_group_depth;
                self.current_function_is_async = previous_async;
                self.try_depth = previous_try_depth;
                self.caught_errors = previous_caught_errors;
                self.loop_depth = previous_loop_depth;
                let task_errors = self
                    .task_error_contexts
                    .pop()
                    .expect("task analysis must leave its error context");
                if let Some(error_type) = task_errors.failure_types.first() {
                    self.task_error_types.insert(*span, error_type.clone());
                }
                let captures = self
                    .task_capture_contexts
                    .pop()
                    .expect("task analysis must leave its capture context")
                    .used
                    .into_values()
                    .collect::<Vec<_>>();
                if let Some(parent) = self.task_capture_contexts.last_mut() {
                    for capture in &captures {
                        if !symbols.contains_key(&capture.name) {
                            parent
                                .used
                                .entry(capture.name.clone())
                                .or_insert_with(|| capture.clone());
                        }
                    }
                }
                self.task_captures.insert(*span, captures);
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
                    if !wildcard {
                        let pattern = Span {
                            start: case.span.start,
                            end: case.body.span.start,
                        };
                        self.record_member(pattern, MemberKind::Case, &enum_name, case_name);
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
                if let Some(type_) = self.expression_type(expression, symbols)
                    && matches!(type_, Type::GenericStruct(_))
                {
                    self.block_generic_position(
                        crate::GenericPosition::ExpressionStatement,
                        type_,
                        expression.span,
                    );
                }
                self.check_constant_overflows(expression, symbols);
            }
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

fn directly_catches_async_child(statements: &[ashe_ast::Statement], child_name: &str) -> bool {
    fn catches(statement: &ashe_ast::Statement, child_name: &str) -> bool {
        let ashe_ast::Statement::DoCatch { body, .. } = statement else {
            return false;
        };
        let Some(first) = body.statements.first() else {
            return false;
        };
        let value = match first {
            ashe_ast::Statement::Binding(binding) => &binding.initializer,
            ashe_ast::Statement::Expression(value) => value,
            _ => return false,
        };
        let ashe_ast::ExpressionKind::Try(awaited) = &value.kind else {
            return false;
        };
        let ashe_ast::ExpressionKind::Await(future) = &awaited.kind else {
            return false;
        };
        matches!(&future.kind, ashe_ast::ExpressionKind::Identifier(name) if name == child_name)
    }

    statements
        .iter()
        .any(|statement| catches(statement, child_name))
}
