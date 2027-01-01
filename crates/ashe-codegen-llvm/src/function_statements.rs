use super::*;
use crate::function_lending::discards_temporary_element;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn statement(&mut self, statement: &Statement) {
        if self.terminated {
            return;
        }
        let output_start = self.output.len();
        let debug_location = self.debug_info.and_then(|debug| {
            debug
                .statement_locations
                .get(&(self.function.name.clone(), statement_span(statement)))
                .copied()
        });
        match statement {
            Statement::Binding {
                name,
                type_,
                value,
                span,
                async_child,
                ..
            } => {
                let Some(ty) = llvm_type(type_) else {
                    self.report(CodegenErrorKind::UnsupportedType(type_.clone()), *span);
                    return;
                };
                self.inherit_task_child(value, name, *span);
                let value = self.expression(value);
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} {}, ptr {slot}", value.operand);
                let local = Local {
                    type_: type_.clone(),
                    pointer: slot,
                };
                self.binding_locals
                    .insert((name.clone(), *span), local.clone());
                self.locals.insert(name.clone(), local);
                self.register_owned_binding(name, *span, type_);
                if *async_child {
                    if let Some(group) = self.active_taskgroups.last()
                        && let Some(queue) = &group.queue
                        && let Some(slot) = group
                            .children
                            .iter()
                            .position(|child| child == &(name.clone(), *span))
                    {
                        let slot = slot + 1;
                        let _ = writeln!(
                            self.output,
                            "  call void @ashe_io_queue_start(ptr {queue}, i32 {slot}, ptr {})",
                            value.operand
                        );
                        let _ = writeln!(
                            self.output,
                            "  call void {FUTURE_POLL_ONCE}(ptr {}, ptr {queue}, i32 {slot})",
                            value.operand
                        );
                    } else {
                        let _ = writeln!(
                            self.output,
                            "  call void {FUTURE_RESUME}(ptr {})",
                            value.operand
                        );
                    }
                }
            }
            Statement::TupleBinding {
                pattern,
                value,
                span,
                ..
            } => {
                let ownership = value.ownership;
                let value = self.expression(value);
                self.bind_tuple_pattern(pattern, value, ownership, *span);
            }
            Statement::Assignment {
                target,
                value,
                drops,
                error_drops,
                is_try,
                span,
            } => {
                let previous_error_drops = if *is_try {
                    Some(std::mem::replace(
                        &mut self.current_error_drops,
                        error_drops.clone(),
                    ))
                } else {
                    None
                };
                match target {
                    AssignmentTarget::Binding(name) => {
                        let Some(local) = self.locals.get(name).cloned() else {
                            self.report(
                                CodegenErrorKind::UnsupportedStatement(
                                    "assignment target is unavailable",
                                ),
                                *span,
                            );
                            return;
                        };
                        let value = self.expression(value);
                        let value = match self.coerce(value, &local.type_, *span) {
                            Some(value) => value,
                            None => return,
                        };
                        if value.type_ != local.type_ {
                            self.report(CodegenErrorKind::UnsupportedType(value.type_), *span);
                            return;
                        }
                        for drop in drops {
                            self.emit_drop_binding(drop);
                        }
                        let ty =
                            llvm_type(&local.type_).expect("local type was checked on declaration");
                        let _ = writeln!(
                            self.output,
                            "  store {ty} {}, ptr {}",
                            value.operand, local.pointer
                        );
                        self.set_binding_live(name, true);
                    }
                    AssignmentTarget::AggregateMembers { binding, path } => {
                        let value = self.expression(value);
                        self.assign_aggregate_member(binding, path, value, drops, *span);
                    }
                    AssignmentTarget::ArrayElement { binding, index } => {
                        self.assign_array_element(binding, index, value, *span);
                    }
                }
                if let Some(previous_error_drops) = previous_error_drops {
                    self.current_error_drops = previous_error_drops;
                }
            }
            Statement::Return { value, drops, span } => {
                if let Some(value) = value {
                    let value = self.expression(value);
                    let return_type = self.source_return_type();
                    let value = match self.coerce(value, &return_type, *span) {
                        Some(value) => value,
                        None => return,
                    };
                    self.emit_return_cleanup(drops);
                    self.emit_success_return(Some(&value));
                } else {
                    self.emit_return_cleanup(drops);
                    self.emit_success_return(None);
                }
                self.terminated = true;
            }
            Statement::Throw {
                value,
                error_drops,
                span,
            } => {
                let previous_error_drops =
                    std::mem::replace(&mut self.current_error_drops, error_drops.clone());
                let thrown_value = self.expression(value);
                if !self.terminated
                    && let Some(description) = self.string_value(thrown_value.clone(), *span)
                {
                    // The error ABI transfers the owned String descriptor to the caller or catch.
                    let error = description.operand;
                    self.drop_owned_expression_value(value, &thrown_value);
                    self.route_error(&error, *span);
                }
                self.current_error_drops = previous_error_drops;
            }
            Statement::Expression(expression) if discards_temporary_element(expression) => {
                self.report(
                    CodegenErrorKind::UnsupportedStatement(
                        "an element of a temporary cannot be discarded as a statement",
                    ),
                    expression.span,
                );
            }
            Statement::Expression(expression) => {
                let value = self.expression(expression);
                if expression.ownership == ashe_ir::ValueOwnership::Owned {
                    self.emit_drop_value(&value);
                }
            }
            Statement::Drop { name, type_, span } => self.emit_drop_binding(&DropBinding {
                name: name.clone(),
                type_: type_.clone(),
                span: *span,
                path: Vec::new(),
            }),
            Statement::If {
                condition,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if(condition, then_body, else_body.as_deref(), *span);
            }
            Statement::IfLet {
                name,
                optional,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if_let(name, optional, then_body, else_body.as_deref(), *span);
            }
            Statement::While {
                condition,
                body,
                span,
            } => self.emit_while(condition, body, *span),
            Statement::DoWhile {
                body,
                condition,
                span,
            } => self.emit_do_while(body, condition, *span),
            Statement::ForInRange {
                name,
                start,
                end,
                inclusive,
                body,
                span,
            } => self.emit_for_in_range(name, start, end, *inclusive, body, *span),
            Statement::ForInCollection {
                name,
                collection,
                snapshot_binding,
                body,
                span,
            } => self.emit_for_in_collection(name, collection, snapshot_binding, body, *span),
            Statement::Break { drops, span } => match self.loop_targets.last().cloned() {
                Some(target) => self.emit_loop_exit(&target, &target.break_label, drops),
                None => self.report(
                    CodegenErrorKind::UnsupportedStatement("`break` is outside a loop"),
                    *span,
                ),
            },
            Statement::Continue { drops, span } => match self.loop_targets.last().cloned() {
                Some(target) => self.emit_loop_exit(&target, &target.continue_label, drops),
                None => self.report(
                    CodegenErrorKind::UnsupportedStatement("`continue` is outside a loop"),
                    *span,
                ),
            },
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => self.emit_do_catch(body, error_name, catch_body, *span),
            Statement::TaskGroup { body, .. } => self.emit_taskgroup(body),
            Statement::Switch { value, cases, span } => self.emit_switch(value, cases, *span),
        }
        if let Some(location_id) = debug_location {
            self.attach_debug_locations(output_start, location_id);
        }
    }

    /// What a `return` releases, in the order error propagation uses:
    /// taskgroup children, pending temporaries, then bindings.
    fn emit_return_cleanup(&mut self, drops: &[DropBinding]) {
        self.emit_taskgroup_exit_cleanup(0);
        self.emit_pending_temporary_drops(TemporaryMark::default());
        for drop in drops {
            self.emit_drop_binding(drop);
        }
    }

    /// `break` and `continue`, in the order of `return`: taskgroup children,
    /// pending temporaries, then bindings.
    fn emit_loop_exit(&mut self, target: &LoopTarget, label: &str, drops: &[DropBinding]) {
        self.emit_taskgroup_exit_cleanup(target.taskgroup_depth);
        self.emit_pending_temporary_drops(target.temporaries);
        for drop in drops {
            self.emit_drop_binding(drop);
        }
        let _ = writeln!(self.output, "  br label %{label}");
        self.terminated = true;
    }
}
