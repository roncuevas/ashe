use super::*;

#[derive(Eq, PartialEq)]
pub(super) struct ErrorCleanupKey {
    taskgroup_depth: usize,
    catch_target: Option<ErrorCleanupCatchTarget>,
    groups: Vec<ErrorCleanupGroup>,
    error_drops: Vec<ErrorCleanupDrop>,
    pending_temporaries: Vec<ErrorCleanupTemporary>,
}

#[derive(Eq, PartialEq)]
struct ErrorCleanupCatchTarget {
    label: String,
    error_slot: String,
    taskgroup_depth: usize,
}

#[derive(Eq, PartialEq)]
struct ErrorCleanupGroup {
    children: Vec<ErrorCleanupBinding>,
    queue: Option<String>,
}

#[derive(Eq, PartialEq)]
struct ErrorCleanupBinding {
    name: String,
    span: Span,
    storage: Option<String>,
    type_: Option<Type>,
    ownership_flag: Option<String>,
    async_child: bool,
}

#[derive(Eq, PartialEq)]
struct ErrorCleanupDrop {
    binding: ErrorCleanupBinding,
    drop: DropBinding,
}

#[derive(Eq, PartialEq)]
struct ErrorCleanupTemporary {
    type_: Type,
    operand: String,
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn bind_tuple_pattern(
        &mut self,
        pattern: &BindingPattern,
        value: Value,
        ownership: ValueOwnership,
        span: Span,
    ) {
        match pattern {
            BindingPattern::Discard => {
                if ownership == ValueOwnership::Owned {
                    self.emit_drop_value(&value);
                }
            }
            BindingPattern::Name(name) => {
                let Some(ty) = llvm_type(&value.type_) else {
                    self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
                    return;
                };
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} {}, ptr {slot}", value.operand);
                let value_type = value.type_.clone();
                let local = Local {
                    type_: value.type_,
                    pointer: slot,
                };
                self.binding_locals
                    .insert((name.clone(), span), local.clone());
                self.locals.insert(name.clone(), local);
                self.register_owned_binding(name, span, &value_type);
            }
            BindingPattern::Tuple(patterns) => {
                let Type::Tuple(types) = &value.type_ else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "tuple binding pattern has a non-tuple value",
                        ),
                        span,
                    );
                    return;
                };
                if patterns.len() != types.len() {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "tuple binding pattern has an invalid arity",
                        ),
                        span,
                    );
                    return;
                }
                let aggregate_type = llvm_type(&value.type_).expect("tuple has LLVM type");
                for (index, (pattern, type_)) in patterns.iter().zip(types).enumerate() {
                    let element = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {element} = extractvalue {aggregate_type} {}, {index}",
                        value.operand
                    );
                    self.bind_tuple_pattern(
                        pattern,
                        Value {
                            type_: type_.clone(),
                            operand: element,
                        },
                        ownership,
                        span,
                    );
                }
            }
        }
    }

    pub(super) fn emit_success_return(&mut self, value: Option<&Value>) {
        if self.is_async {
            self.emit_async_success_return(value);
            return;
        }
        if self.function.throws_type.is_none() {
            if let Some(value) = value {
                let ty = llvm_type(&value.type_).expect("return type was semantically checked");
                let _ = writeln!(self.output, "  ret {ty} {}", value.operand);
            } else {
                self.output.push_str("  ret void\n");
            }
            return;
        }

        let result_type = function_return_type(self.function);
        let value_type = abi_value_type(&self.function.return_type);
        let value_operand = value.map_or("0", |value| value.operand.as_str());
        let first = self.temp();
        let _ = writeln!(
            self.output,
            "  {first} = insertvalue {result_type} poison, i1 true, 0"
        );
        let second = self.temp();
        let _ = writeln!(
            self.output,
            "  {second} = insertvalue {result_type} {first}, ptr null, 1"
        );
        let third = self.temp();
        let _ = writeln!(
            self.output,
            "  {third} = insertvalue {result_type} {second}, {value_type} {value_operand}, 2"
        );
        let _ = writeln!(self.output, "  ret {result_type} {third}");
    }

    pub(super) fn emit_failure_return(&mut self, error: &str) {
        if self.is_async {
            self.emit_async_failure_return(error);
            self.terminated = true;
            return;
        }
        let result_type = function_return_type(self.function);
        let value_type = abi_value_type(&self.function.return_type);
        let first = self.temp();
        let _ = writeln!(
            self.output,
            "  {first} = insertvalue {result_type} poison, i1 false, 0"
        );
        let second = self.temp();
        let _ = writeln!(
            self.output,
            "  {second} = insertvalue {result_type} {first}, ptr {error}, 1"
        );
        let third = self.temp();
        let _ = writeln!(
            self.output,
            "  {third} = insertvalue {result_type} {second}, {value_type} zeroinitializer, 2"
        );
        let _ = writeln!(self.output, "  ret {result_type} {third}");
        self.terminated = true;
    }

    pub(super) fn route_error(&mut self, error: &str, span: Span) {
        let taskgroup_depth = self
            .catch_targets
            .last()
            .map_or(0, |target| target.taskgroup_depth);
        let target = self.catch_targets.last().cloned();
        if self.debug_info.is_some() {
            self.emit_taskgroup_exit_cleanup(taskgroup_depth);
            self.emit_error_drops();
            self.emit_error_destination(error, target, span);
            return;
        }
        let pending_temporaries = self
            .temporary_cleanup_scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.entries.iter().rev())
            .filter(|temporary| temporary.disposition == TemporaryDisposition::Pending)
            .map(|temporary| ErrorCleanupTemporary {
                type_: temporary.value.type_.clone(),
                operand: temporary.value.operand.clone(),
            })
            .collect::<Vec<_>>();
        let binding_state = |name: &str, span: Span| {
            let key = (name.to_owned(), span);
            let local = self.binding_locals.get(&key);
            ErrorCleanupBinding {
                name: name.to_owned(),
                span,
                storage: local.map(|local| local.pointer.clone()),
                type_: local.map(|local| local.type_.clone()),
                ownership_flag: self.owned_flags.get(&key).cloned(),
                async_child: self.async_group_children.contains(&key),
            }
        };
        let groups = self
            .active_taskgroups
            .iter()
            .map(|group| ErrorCleanupGroup {
                children: group
                    .children
                    .iter()
                    .map(|(name, span)| binding_state(name, *span))
                    .collect(),
                queue: group.queue.clone(),
            })
            .collect::<Vec<_>>();
        let error_drops = self
            .current_error_drops
            .iter()
            .map(|drop| ErrorCleanupDrop {
                binding: binding_state(&drop.name, drop.span),
                drop: drop.clone(),
            })
            .collect::<Vec<_>>();
        let key = ErrorCleanupKey {
            taskgroup_depth,
            catch_target: target.as_ref().map(|target| ErrorCleanupCatchTarget {
                label: target.label.clone(),
                error_slot: target.error_slot.clone(),
                taskgroup_depth: target.taskgroup_depth,
            }),
            groups,
            error_drops,
            pending_temporaries,
        };
        if let Some((cached_key, cleanup_label, error_slot)) = &self.error_cleanup_tail
            && cached_key == &key
        {
            let _ = writeln!(self.output, "  store ptr {error}, ptr {error_slot}");
            let _ = writeln!(self.output, "  br label %{cleanup_label}");
            self.terminated = true;
            return;
        }

        let error_slot = self.stack_slot("ptr");
        let cleanup_label = self.label("error.cleanup");
        let _ = writeln!(self.output, "  store ptr {error}, ptr {error_slot}");
        let _ = writeln!(self.output, "  br label %{cleanup_label}");
        self.terminated = true;
        self.start_block(&cleanup_label);
        let routed_error = self.temp();
        let _ = writeln!(self.output, "  {routed_error} = load ptr, ptr {error_slot}");
        self.emit_taskgroup_exit_cleanup(taskgroup_depth);
        self.emit_error_drops();
        self.emit_error_destination(&routed_error, target, span);
        self.error_cleanup_tail = Some((key, cleanup_label, error_slot));
    }

    fn emit_error_destination(&mut self, error: &str, target: Option<CatchTarget>, span: Span) {
        if let Some(target) = target {
            let _ = writeln!(
                self.output,
                "  store ptr {error}, ptr {}",
                target.error_slot
            );
            let _ = writeln!(self.output, "  br label %{}", target.label);
            self.terminated = true;
        } else if self.function.throws_type.is_some() {
            self.emit_failure_return(error);
        } else {
            self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "throwing operation has no propagation or catch target",
                ),
                span,
            );
            self.output.push_str("  unreachable\n");
            self.terminated = true;
        }
    }

    /// The legacy text of every `ConversionError`, whatever its case. Typed
    /// case values are observable through `Result`, not through this channel.
    pub(super) const CONVERSION_ERROR_TEXT: &str = "conversion error";

    pub(super) fn wrap_error_text(&mut self, c_string: &str) -> String {
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_wrap_c_string(ptr {c_string})"
        );
        descriptor
    }

    pub(super) fn emit_do_catch(
        &mut self,
        body: &[Statement],
        error_name: &str,
        catch_body: &[Statement],
        span: Span,
    ) {
        let error_slot = self.stack_slot("ptr");
        let catch_label = self.label("catch.error");
        let end_label = self.label("catch.end");
        let outer_locals = self.locals.clone();

        self.catch_targets.push(CatchTarget {
            label: catch_label.clone(),
            error_slot: error_slot.clone(),
            taskgroup_depth: self.active_taskgroups.len(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.catch_targets.pop();
        let body_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&catch_label);
        let error_local = Local {
            type_: Type::Error,
            pointer: error_slot,
        };
        self.binding_locals
            .insert((error_name.to_owned(), span), error_local.clone());
        self.locals.insert(error_name.to_owned(), error_local);
        self.register_owned_binding(error_name, span, &Type::Error);
        for statement in catch_body {
            self.statement(statement);
        }
        let catch_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if body_terminated && catch_terminated {
            self.terminated = true;
        } else {
            self.start_block(&end_label);
        }
    }

    pub(super) fn emit_switch(
        &mut self,
        value: &Expression,
        cases: &[ashe_ir::SwitchCase],
        span: Span,
    ) {
        let enum_value = self.expression(value);
        let enum_ownership = value.ownership;
        let Type::Enum(enum_name) = &enum_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedStatement("switch value must be an enum"),
                span,
            );
            return;
        };
        let enum_type = llvm_type(&enum_value.type_).expect("enum has an LLVM representation");
        let tag = self.temp();
        let _ = writeln!(
            self.output,
            "  {tag} = extractvalue {enum_type} {}, 0",
            enum_value.operand
        );
        let case_labels = cases
            .iter()
            .map(|_| self.label("switch.case"))
            .collect::<Vec<_>>();
        let wildcard_index = cases.iter().position(|case| case.tag.is_none());
        let invalid_label = self.label("switch.invalid");
        let default_label = wildcard_index
            .map(|index| case_labels[index].clone())
            .unwrap_or(invalid_label);
        let end_label = self.label("switch.end");
        let _ = write!(self.output, "  switch i32 {tag}, label %{default_label} [");
        for (case, label) in cases.iter().zip(&case_labels) {
            if let Some(case_tag) = case.tag {
                let _ = write!(self.output, " i32 {case_tag}, label %{label}");
            }
        }
        self.output.push_str(" ]\n");
        self.terminated = true;

        let outer_locals = self.locals.clone();
        if wildcard_index.is_none() {
            self.start_block(&default_label);
            self.output.push_str("  unreachable\n");
            self.terminated = true;
        }

        let mut any_fallthrough = false;
        for (case, label) in cases.iter().zip(case_labels) {
            self.locals = outer_locals.clone();
            self.start_block(&label);
            let case_info = case.tag.and_then(|case_tag| {
                self.module
                    .enums
                    .get(enum_name)
                    .and_then(|enum_| enum_.cases.get(case_tag as usize))
                    .cloned()
            });
            if case.tag.is_none() && enum_ownership == ValueOwnership::Owned {
                self.emit_drop_value(&enum_value);
            }
            if let Some(case_info) = case_info {
                if case_info.payload_types.len() != case.payload_bindings.len() {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement(
                            "enum payload binding count does not match its case",
                        ),
                        span,
                    );
                }
                for (index, (pattern, type_)) in case
                    .payload_bindings
                    .iter()
                    .zip(&case_info.payload_types)
                    .enumerate()
                {
                    let value = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {value} = extractvalue {enum_type} {}, 1, {}, {index}",
                        enum_value.operand,
                        case.tag.expect("payload case has a tag")
                    );
                    if llvm_type(type_).is_some() {
                        self.bind_tuple_pattern(
                            pattern,
                            Value {
                                type_: type_.clone(),
                                operand: value,
                            },
                            enum_ownership,
                            span,
                        );
                    } else {
                        self.report(CodegenErrorKind::UnsupportedType(type_.clone()), span);
                    }
                }
            }
            for statement in &case.body {
                self.statement(statement);
            }
            if !self.terminated {
                let _ = writeln!(self.output, "  br label %{end_label}");
                self.terminated = true;
                any_fallthrough = true;
            }
        }
        self.locals = outer_locals;
        if any_fallthrough {
            self.start_block(&end_label);
        } else {
            self.terminated = true;
        }
    }
}
