use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn emit_taskgroup(&mut self, body: &[Statement]) {
        let children = body
            .iter()
            .filter_map(|statement| match statement {
                Statement::Binding {
                    name,
                    span,
                    async_child: true,
                    ..
                } => Some((name.clone(), *span)),
                _ => None,
            })
            .collect::<Vec<_>>();
        self.async_group_children.extend(children.iter().cloned());
        self.active_taskgroups.push(children.clone());
        let child_names = children
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<std::collections::HashSet<_>>();

        for statement in body {
            if matches!(statement, Statement::Drop { name, .. } if child_names.contains(name.as_str()))
            {
                continue;
            }
            self.statement(statement);
        }

        if self.terminated {
            self.active_taskgroups.pop();
            return;
        }

        let primary_error = self.emit_taskgroup_join(&children);
        self.active_taskgroups.pop();

        for statement in body {
            if matches!(statement, Statement::Drop { name, .. } if child_names.contains(name.as_str()))
            {
                self.statement(statement);
            }
        }

        if let Some(error_slot) = primary_error {
            let error = self.temp();
            let has_error = self.temp();
            let propagate_label = self.label("taskgroup.error.propagate");
            let continue_label = self.label("taskgroup.error.handled");
            let _ = writeln!(self.output, "  {error} = load ptr, ptr {error_slot}");
            let _ = writeln!(self.output, "  {has_error} = icmp ne ptr {error}, null");
            let _ = writeln!(
                self.output,
                "  br i1 {has_error}, label %{propagate_label}, label %{continue_label}"
            );
            self.terminated = true;
            self.start_block(&propagate_label);
            let async_function_throws =
                matches!(&self.function.return_type, Type::Future(_, Some(_)));
            if !self.catch_targets.is_empty()
                || self.function.throws_type.is_some()
                || async_function_throws
            {
                self.route_error(
                    &error,
                    body.first().map_or(Span { start: 0, end: 0 }, |s| match s {
                        Statement::Binding { span, .. } => *span,
                        _ => Span { start: 0, end: 0 },
                    }),
                );
            } else {
                self.output
                    .push_str("  call void @abort()\n  unreachable\n");
                self.terminated = true;
            }
            self.start_block(&continue_label);
        }
    }

    fn emit_taskgroup_join(&mut self, children: &[(String, Span)]) -> Option<String> {
        if children.is_empty() {
            return None;
        }

        let fallible_children = children
            .iter()
            .filter_map(|(name, span)| {
                self.binding_locals
                    .get(&(name.clone(), *span))
                    .and_then(|local| match &local.type_ {
                        Type::Future(output, Some(_)) => {
                            Some((name.clone(), *span, output.as_ref().clone()))
                        }
                        _ => None,
                    })
            })
            .collect::<Vec<_>>();
        if fallible_children.is_empty() {
            self.emit_taskgroup_success_join(children);
            return None;
        }

        let primary_error_slot = self.stack_slot("ptr");
        let _ = writeln!(self.output, "  store ptr null, ptr {primary_error_slot}");
        let pending_slot = self.stack_slot("i1");
        let poll_label = self.label("taskgroup.poll");
        let check_error_label = self.label("taskgroup.check.error");
        let poll_children_label = self.label("taskgroup.poll.children");
        let cancel_label = self.label("taskgroup.cancel.remaining");
        let normal_done_label = self.label("taskgroup.normal.done");
        let joined_label = self.label("taskgroup.joined");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;
        self.start_block(&poll_label);
        let _ = writeln!(self.output, "  br label %{check_error_label}");
        self.terminated = true;

        self.start_block(&check_error_label);
        for (name, span, output_type) in &fallible_children {
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                continue;
            };
            let frame = self.temp();
            let done = self.temp();
            let error_check_label = self.label("taskgroup.error.check");
            let next_error_label = self.label("taskgroup.error.next");
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  {done} = call i1 @llvm.coro.done(ptr {frame})"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {done}, label %{error_check_label}, label %{next_error_label}"
            );
            self.terminated = true;

            self.start_block(&error_check_label);
            let Some(alignment) = async_promise_alignment(output_type, self.module) else {
                self.report(
                    CodegenErrorKind::UnsupportedType(output_type.clone()),
                    *span,
                );
                let _ = writeln!(self.output, "  br label %{poll_children_label}");
                self.terminated = true;
                self.start_block(&next_error_label);
                continue;
            };
            let promise = self.temp();
            let promise_type = future_promise_type(output_type);
            let _ = writeln!(
                self.output,
                "  {promise} = call ptr @llvm.coro.promise(ptr {frame}, i32 {alignment}, i1 false)"
            );
            let failed_slot = self.temp();
            let failed = self.temp();
            let consumed_slot = self.temp();
            let consumed = self.temp();
            let unconsumed = self.temp();
            let unhandled = self.temp();
            let select_label = self.label("taskgroup.error.select");
            let _ = writeln!(
                self.output,
                "  {failed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 1"
            );
            let _ = writeln!(self.output, "  {failed} = load i1, ptr {failed_slot}");
            let _ = writeln!(
                self.output,
                "  {consumed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 6"
            );
            let _ = writeln!(self.output, "  {consumed} = load i1, ptr {consumed_slot}");
            let _ = writeln!(self.output, "  {unconsumed} = xor i1 {consumed}, true");
            let _ = writeln!(self.output, "  {unhandled} = and i1 {failed}, {unconsumed}");
            let _ = writeln!(
                self.output,
                "  br i1 {unhandled}, label %{select_label}, label %{next_error_label}"
            );
            self.terminated = true;

            self.start_block(&select_label);
            let error_slot = self.temp();
            let error = self.temp();
            let _ = writeln!(
                self.output,
                "  {error_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 4"
            );
            let _ = writeln!(self.output, "  {error} = load ptr, ptr {error_slot}");
            let _ = writeln!(self.output, "  call void @ashe_string_retain(ptr {error})");
            let _ = writeln!(self.output, "  store ptr {error}, ptr {primary_error_slot}");
            let _ = writeln!(self.output, "  br label %{cancel_label}");
            self.terminated = true;

            self.start_block(&next_error_label);
        }
        let _ = writeln!(self.output, "  br label %{poll_children_label}");
        self.terminated = true;

        self.start_block(&poll_children_label);
        let _ = writeln!(self.output, "  store i1 false, ptr {pending_slot}");

        for (name, span) in children {
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "taskgroup child has no registered Future storage",
                    ),
                    *span,
                );
                continue;
            };
            let frame = self.temp();
            let done = self.temp();
            let resume_label = self.label("taskgroup.resume");
            let next_label = self.label("taskgroup.next");
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  {done} = call i1 @llvm.coro.done(ptr {frame})"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {done}, label %{next_label}, label %{resume_label}"
            );
            self.terminated = true;

            self.start_block(&resume_label);
            let _ = writeln!(self.output, "  call void @llvm.coro.resume(ptr {frame})");
            let _ = writeln!(self.output, "  store i1 true, ptr {pending_slot}");
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;

            self.start_block(&next_label);
        }

        let pending = self.temp();
        let _ = writeln!(self.output, "  {pending} = load i1, ptr {pending_slot}");
        let _ = writeln!(
            self.output,
            "  br i1 {pending}, label %{poll_label}, label %{normal_done_label}"
        );
        self.terminated = true;
        self.start_block(&normal_done_label);
        let _ = writeln!(self.output, "  br label %{joined_label}");
        self.terminated = true;

        self.start_block(&cancel_label);
        for (name, span) in children {
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                continue;
            };
            let frame = self.temp();
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            self.emit_cancel_future_frame(&frame, &local.type_, *span);
        }
        let _ = writeln!(self.output, "  br label %{joined_label}");
        self.terminated = true;

        self.start_block(&joined_label);
        Some(primary_error_slot)
    }

    fn emit_taskgroup_success_join(&mut self, children: &[(String, Span)]) {
        let pending_slot = self.stack_slot("i1");
        let poll_label = self.label("taskgroup.poll");
        let joined_label = self.label("taskgroup.joined");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;
        self.start_block(&poll_label);
        let _ = writeln!(self.output, "  store i1 false, ptr {pending_slot}");
        for (name, span) in children {
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "taskgroup child has no registered Future storage",
                    ),
                    *span,
                );
                continue;
            };
            let frame = self.temp();
            let done = self.temp();
            let resume_label = self.label("taskgroup.resume");
            let next_label = self.label("taskgroup.next");
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  {done} = call i1 @llvm.coro.done(ptr {frame})"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {done}, label %{next_label}, label %{resume_label}"
            );
            self.terminated = true;
            self.start_block(&resume_label);
            let _ = writeln!(self.output, "  call void @llvm.coro.resume(ptr {frame})");
            let _ = writeln!(self.output, "  store i1 true, ptr {pending_slot}");
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
            self.start_block(&next_label);
        }
        let pending = self.temp();
        let _ = writeln!(self.output, "  {pending} = load i1, ptr {pending_slot}");
        let _ = writeln!(
            self.output,
            "  br i1 {pending}, label %{poll_label}, label %{joined_label}"
        );
        self.terminated = true;
        self.start_block(&joined_label);
    }

    pub(super) fn emit_cancel_future_frame(&mut self, frame: &str, future_type: &Type, span: Span) {
        let Type::Future(output_type, _) = future_type else {
            return;
        };
        let Some(alignment) = async_promise_alignment(output_type, self.module) else {
            self.report(CodegenErrorKind::UnsupportedType(future_type.clone()), span);
            return;
        };
        let promise_type = future_promise_type(output_type);
        let done = self.temp();
        let request_label = self.label("taskgroup.cancel.request");
        let poll_label = self.label("taskgroup.cancel.poll");
        let resume_label = self.label("taskgroup.cancel.resume");
        let done_label = self.label("taskgroup.cancel.done");
        let _ = writeln!(
            self.output,
            "  {done} = call i1 @llvm.coro.done(ptr {frame})"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {done}, label %{done_label}, label %{request_label}"
        );
        self.terminated = true;

        self.start_block(&request_label);
        let promise = self.temp();
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {frame}, i32 {alignment}, i1 false)"
        );
        let cancellation_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {cancellation_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 5"
        );
        let _ = writeln!(self.output, "  store i1 true, ptr {cancellation_slot}");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;

        self.start_block(&poll_label);
        let done = self.temp();
        let _ = writeln!(
            self.output,
            "  {done} = call i1 @llvm.coro.done(ptr {frame})"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {done}, label %{done_label}, label %{resume_label}"
        );
        self.terminated = true;

        self.start_block(&resume_label);
        let _ = writeln!(self.output, "  call void @llvm.coro.resume(ptr {frame})");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;

        self.start_block(&done_label);
    }

    pub(super) fn emit_taskgroup_exit_cleanup(&mut self, target_depth: usize) {
        let children = self
            .active_taskgroups
            .iter()
            .skip(target_depth)
            .rev()
            .flat_map(|group| group.iter().rev())
            .cloned()
            .collect::<Vec<_>>();
        for (name, span) in children {
            let Some(local) = self.binding_locals.get(&(name.clone(), span)).cloned() else {
                continue;
            };
            self.emit_drop_binding(&DropBinding {
                name,
                type_: local.type_,
                span,
                path: Vec::new(),
            });
        }
    }

    pub(super) fn emit_await(
        &mut self,
        expression: &Expression,
        future_expression: &Expression,
    ) -> Value {
        let Type::Future(output_type, failure_type) = &future_expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("await operand is not a Future"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if !self.is_async {
            self.report(CodegenErrorKind::UnsupportedAsyncSyntax, expression.span);
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }

        let output_type = output_type.as_ref().clone();
        let failure_type = failure_type.as_deref().cloned();
        let future = self.expression(future_expression);
        let temporary_owner = if future_expression.ownership == ValueOwnership::Owned {
            let name = format!("__ashe_await_temporary_{}", self.next_value);
            let slot = self.stack_slot("ptr");
            let _ = writeln!(self.output, "  store ptr {}, ptr {slot}", future.operand);
            let local = Local {
                type_: future.type_.clone(),
                pointer: slot,
            };
            self.binding_locals
                .insert((name.clone(), expression.span), local);
            self.register_owned_binding(&name, expression.span, &future.type_);
            Some((name, expression.span, future.type_.clone()))
        } else {
            None
        };

        let (Some(cleanup_label), Some(end_label)) = (
            self.coroutine_cleanup_label.clone(),
            self.coroutine_end_label.clone(),
        ) else {
            self.report(CodegenErrorKind::UnsupportedAsyncSyntax, expression.span);
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let (Some(coroutine_handle), Some(promise_type), Some(promise_alignment)) = (
            self.coroutine_handle.clone(),
            self.promise_type.clone(),
            self.promise_alignment,
        ) else {
            self.report(CodegenErrorKind::UnsupportedAsyncSyntax, expression.span);
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let cancellation_label = self.label("await.cancel");
        let poll_label = self.label("await.poll");
        let future_poll_label = self.label("await.future.poll");
        let resume_label = self.label("await.resume");
        let suspend_label = self.label("await.suspend");
        let complete_label = self.label("await.complete");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;

        self.start_block(&poll_label);
        let promise = self.temp();
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {coroutine_handle}, i32 {promise_alignment}, i1 false)"
        );
        let cancellation_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {cancellation_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 5"
        );
        let cancellation_requested = self.temp();
        let _ = writeln!(
            self.output,
            "  {cancellation_requested} = load i1, ptr {cancellation_slot}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {cancellation_requested}, label %{cancellation_label}, label %{future_poll_label}"
        );
        self.terminated = true;

        self.start_block(&cancellation_label);
        self.emit_cancel_future_frame(&future.operand, &future.type_, expression.span);
        self.emit_async_owned_cleanup();
        self.emit_async_final_suspend();

        self.start_block(&future_poll_label);
        let done = self.temp();
        let _ = writeln!(
            self.output,
            "  {done} = call i1 @llvm.coro.done(ptr {})",
            future.operand
        );
        let _ = writeln!(
            self.output,
            "  br i1 {done}, label %{complete_label}, label %{resume_label}"
        );
        self.terminated = true;

        self.start_block(&resume_label);
        let _ = writeln!(
            self.output,
            "  call void @llvm.coro.resume(ptr {})",
            future.operand
        );
        let completed = self.temp();
        let _ = writeln!(
            self.output,
            "  {completed} = call i1 @llvm.coro.done(ptr {})",
            future.operand
        );
        let _ = writeln!(
            self.output,
            "  br i1 {completed}, label %{complete_label}, label %{suspend_label}"
        );
        self.terminated = true;

        self.start_block(&suspend_label);
        let suspend_status = self.temp();
        let _ = writeln!(
            self.output,
            "  {suspend_status} = call i8 @llvm.coro.suspend(token none, i1 false)"
        );
        let _ = writeln!(
            self.output,
            "  switch i8 {suspend_status}, label %{end_label} [ i8 0, label %{poll_label} i8 1, label %{cleanup_label} ]"
        );
        self.terminated = true;

        self.start_block(&complete_label);
        let alignment = async_promise_alignment(&output_type, self.module).unwrap_or(8);
        let promise = self.temp();
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {}, i32 {alignment}, i1 false)",
            future.operand
        );
        let promise_type = future_promise_type(&output_type);
        let error_slot = self.temp();
        let error = self.temp();
        let failed_slot = self.temp();
        let failed = self.temp();
        let error_label = self.label("await.error");
        let success_label = self.label("await.success");
        let _ = writeln!(
            self.output,
            "  {failed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 1"
        );
        let _ = writeln!(self.output, "  {failed} = load i1, ptr {failed_slot}");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{error_label}, label %{success_label}"
        );
        self.terminated = true;

        self.start_block(&error_label);
        if failure_type.is_none() {
            self.output
                .push_str("  call void @abort()\n  unreachable\n");
            self.terminated = true;
        } else {
            let _ = writeln!(
                self.output,
                "  {error_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 4"
            );
            let _ = writeln!(self.output, "  {error} = load ptr, ptr {error_slot}");
            let _ = writeln!(self.output, "  call void @ashe_string_retain(ptr {error})");
            if !self.catch_targets.is_empty() {
                let consumed_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {consumed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 6"
                );
                let _ = writeln!(self.output, "  store i1 true, ptr {consumed_slot}");
            }
            if let Some((name, span, type_)) = &temporary_owner {
                self.emit_drop_binding(&DropBinding {
                    name: name.clone(),
                    type_: type_.clone(),
                    span: *span,
                    path: Vec::new(),
                });
            }
            self.route_error(&error, expression.span);
        }

        self.start_block(&success_label);
        if output_type == Type::Unit {
            if let Some((name, span, type_)) = temporary_owner {
                self.emit_drop_binding(&DropBinding {
                    name,
                    type_,
                    span,
                    path: Vec::new(),
                });
            }
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }
        let output_llvm_type = llvm_type(&output_type)
            .expect("an awaited result was validated during semantic analysis");
        let result_index = 3;
        let result_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {result_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 {result_index}"
        );
        let transfers_result = matches!(future_expression.kind, ExpressionKind::Move(_));
        if transfers_result {
            let consumed_slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {consumed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 2"
            );
            let _ = writeln!(self.output, "  store i1 true, ptr {consumed_slot}");
        } else if let Some(retainer) = self.module.retain_glue_for(&output_type) {
            let _ = writeln!(self.output, "  call void {retainer}(ptr {result_slot})");
        }
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = load {output_llvm_type}, ptr {result_slot}"
        );

        if let Some((name, span, type_)) = temporary_owner {
            self.emit_drop_binding(&DropBinding {
                name,
                type_,
                span,
                path: Vec::new(),
            });
        }
        Value {
            type_: output_type,
            operand: result,
        }
    }

    pub(super) fn emit_async_entry(&mut self) {
        let Type::Future(output_type, _) = &self.function.return_type else {
            return;
        };
        let output_type = output_type.as_ref().clone();
        let promise_type = future_promise_type(&output_type);
        let Some(alignment) = async_promise_alignment(&output_type, self.module) else {
            self.report(
                CodegenErrorKind::UnsupportedType(output_type),
                self.function.span,
            );
            return;
        };
        let promise = self.stack_slot(&promise_type);
        let _ = writeln!(
            self.output,
            "  store {promise_type} zeroinitializer, ptr {promise}"
        );

        let coroutine_id = self.temp();
        let _ = writeln!(
            self.output,
            "  {coroutine_id} = call token @llvm.coro.id(i32 {alignment}, ptr {promise}, ptr null, ptr null)"
        );
        let frame_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {frame_size} = call i64 @llvm.coro.size.i64()"
        );
        let frame_memory = self.temp();
        let _ = writeln!(
            self.output,
            "  {frame_memory} = call ptr @malloc(i64 {frame_size})"
        );
        let allocation_failed = self.temp();
        let allocation_failure_label = self.label("async.frame.allocation.failed");
        let allocation_success_label = self.label("async.frame.allocation.success");
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {frame_memory}, null"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{allocation_failure_label}, label %{allocation_success_label}"
        );
        self.terminated = true;

        self.start_block(&allocation_failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;

        self.start_block(&allocation_success_label);
        let coroutine_handle = self.temp();
        let _ = writeln!(
            self.output,
            "  {coroutine_handle} = call ptr @llvm.coro.begin(token {coroutine_id}, ptr {frame_memory})"
        );
        let initial_suspend = self.temp();
        let resume_label = self.label("async.initial.resume");
        let final_label = self.label("async.final");
        let cleanup_label = self.label("async.destroy");
        let end_label = self.label("async.end");
        let _ = writeln!(
            self.output,
            "  {initial_suspend} = call i8 @llvm.coro.suspend(token none, i1 false)"
        );
        let _ = writeln!(
            self.output,
            "  switch i8 {initial_suspend}, label %{end_label} [ i8 0, label %{resume_label} i8 1, label %{cleanup_label} ]"
        );
        self.terminated = true;
        self.coroutine_id = Some(coroutine_id);
        self.coroutine_handle = Some(coroutine_handle);
        self.coroutine_final_label = Some(final_label);
        self.coroutine_cleanup_label = Some(cleanup_label);
        self.coroutine_end_label = Some(end_label);
        self.promise_type = Some(promise_type);
        self.promise_alignment = Some(alignment);
        self.start_block(&resume_label);
    }

    pub(super) fn emit_async_final_suspend(&mut self) {
        let Some(final_label) = self.coroutine_final_label.clone() else {
            self.output.push_str("  unreachable\n");
            self.terminated = true;
            return;
        };
        let _ = writeln!(self.output, "  br label %{final_label}");
        self.terminated = true;
    }

    fn emit_async_final_suspend_block(
        &mut self,
        final_label: &str,
        cleanup_label: &str,
        end_label: &str,
    ) {
        self.start_block(final_label);
        let final_suspend = self.temp();
        let invalid_resume = self.label("async.final.resume.invalid");
        let _ = writeln!(
            self.output,
            "  {final_suspend} = call i8 @llvm.coro.suspend(token none, i1 true)"
        );
        let _ = writeln!(
            self.output,
            "  switch i8 {final_suspend}, label %{end_label} [ i8 0, label %{invalid_resume} i8 1, label %{cleanup_label} ]"
        );
        self.terminated = true;
        self.start_block(&invalid_resume);
        self.output.push_str("  unreachable\n");
        self.terminated = true;
    }

    pub(super) fn emit_async_epilogue(&mut self) {
        let (
            Some(coroutine_id),
            Some(coroutine_handle),
            Some(final_label),
            Some(cleanup_label),
            Some(end_label),
        ) = (
            self.coroutine_id.clone(),
            self.coroutine_handle.clone(),
            self.coroutine_final_label.clone(),
            self.coroutine_cleanup_label.clone(),
            self.coroutine_end_label.clone(),
        )
        else {
            return;
        };
        self.emit_async_final_suspend_block(&final_label, &cleanup_label, &end_label);
        self.start_block(&cleanup_label);
        self.emit_async_owned_cleanup();
        self.emit_async_promise_cleanup(&coroutine_handle);

        let frame_memory = self.temp();
        let _ = writeln!(
            self.output,
            "  {frame_memory} = call ptr @llvm.coro.free(token {coroutine_id}, ptr {coroutine_handle})"
        );
        let _ = writeln!(self.output, "  call void @free(ptr {frame_memory})");
        let _ = writeln!(self.output, "  br label %{end_label}");
        self.terminated = true;

        self.start_block(&end_label);
        self.output
            .push_str("  call void @llvm.coro.end(ptr null, i1 false, token none)\n");
        let _ = writeln!(self.output, "  ret ptr {coroutine_handle}");
        self.terminated = true;
    }

    fn emit_async_owned_cleanup(&mut self) {
        for (name, span) in self.owned_binding_order.clone().into_iter().rev() {
            let Some(local) = self.binding_locals.get(&(name.clone(), span)).cloned() else {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "async cleanup owner has no registered storage",
                    ),
                    span,
                );
                continue;
            };
            self.emit_drop_binding(&DropBinding {
                name,
                type_: local.type_,
                span,
                path: Vec::new(),
            });
        }
    }

    fn emit_async_promise_cleanup(&mut self, coroutine_handle: &str) {
        let Type::Future(output_type, _) = &self.function.return_type else {
            return;
        };
        let output_type = output_type.as_ref().clone();
        let Some(promise_type) = self.promise_type.clone() else {
            return;
        };
        let Some(alignment) = self.promise_alignment else {
            return;
        };
        let promise = self.temp();
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {coroutine_handle}, i32 {alignment}, i1 false)"
        );

        if let Some(dropper) = self.module.drop_glue_for(&output_type) {
            let complete_slot = self.temp();
            let failed_slot = self.temp();
            let consumed_slot = self.temp();
            let result_slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {complete_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 0"
            );
            let _ = writeln!(
                self.output,
                "  {failed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 1"
            );
            let _ = writeln!(
                self.output,
                "  {consumed_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 2"
            );
            let _ = writeln!(
                self.output,
                "  {result_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 3"
            );
            let complete = self.temp();
            let failed = self.temp();
            let consumed = self.temp();
            let not_failed = self.temp();
            let not_consumed = self.temp();
            let completed_successfully = self.temp();
            let should_drop = self.temp();
            let drop_label = self.label("async.result.drop");
            let end_label = self.label("async.result.drop.end");
            let _ = writeln!(self.output, "  {complete} = load i1, ptr {complete_slot}");
            let _ = writeln!(self.output, "  {failed} = load i1, ptr {failed_slot}");
            let _ = writeln!(self.output, "  {consumed} = load i1, ptr {consumed_slot}");
            let _ = writeln!(self.output, "  {not_failed} = xor i1 {failed}, true");
            let _ = writeln!(self.output, "  {not_consumed} = xor i1 {consumed}, true");
            let _ = writeln!(
                self.output,
                "  {completed_successfully} = and i1 {complete}, {not_failed}"
            );
            let _ = writeln!(
                self.output,
                "  {should_drop} = and i1 {completed_successfully}, {not_consumed}"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {should_drop}, label %{drop_label}, label %{end_label}"
            );
            self.terminated = true;
            self.start_block(&drop_label);
            let _ = writeln!(self.output, "  call void {dropper}(ptr {result_slot})");
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
            self.start_block(&end_label);
        }

        let error_slot = self.temp();
        let error = self.temp();
        let has_error = self.temp();
        let release_label = self.label("async.error.drop");
        let end_label = self.label("async.error.drop.end");
        let _ = writeln!(
            self.output,
            "  {error_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 4"
        );
        let _ = writeln!(self.output, "  {error} = load ptr, ptr {error_slot}");
        let _ = writeln!(self.output, "  {has_error} = icmp ne ptr {error}, null");
        let _ = writeln!(
            self.output,
            "  br i1 {has_error}, label %{release_label}, label %{end_label}"
        );
        self.terminated = true;
        self.start_block(&release_label);
        let _ = writeln!(self.output, "  call void @ashe_string_release(ptr {error})");
        let _ = writeln!(self.output, "  br label %{end_label}");
        self.terminated = true;
        self.start_block(&end_label);
    }

    pub(super) fn emit_async_success_return(&mut self, value: Option<&Value>) {
        let Type::Future(output_type, _) = &self.function.return_type else {
            return;
        };
        let output_type = output_type.as_ref().clone();
        let Some(promise_type) = self.promise_type.clone() else {
            return;
        };
        let (Some(coroutine_handle), Some(alignment)) =
            (self.coroutine_handle.clone(), self.promise_alignment)
        else {
            return;
        };
        let promise = self.temp();
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {coroutine_handle}, i32 {alignment}, i1 false)"
        );
        if output_type == Type::Unit {
            let result_slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {result_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 3"
            );
            let _ = writeln!(self.output, "  store i8 0, ptr {result_slot}");
        } else if let Some(value) = value {
            let value_llvm_type = llvm_type(&output_type)
                .expect("async return type was validated before code generation");
            let result_slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {result_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 3"
            );
            let _ = writeln!(
                self.output,
                "  store {value_llvm_type} {}, ptr {result_slot}",
                value.operand
            );
        } else {
            self.report(
                CodegenErrorKind::OwnershipInvariant("non-Void async return has no value"),
                self.function.span,
            );
        }
        self.set_async_promise_status(&promise_type, &promise, true, false, "null");
        self.emit_async_final_suspend();
    }

    pub(super) fn emit_async_failure_return(&mut self, error: &str) {
        let Some(promise_type) = self.promise_type.clone() else {
            return;
        };
        let (Some(coroutine_handle), Some(alignment)) =
            (self.coroutine_handle.clone(), self.promise_alignment)
        else {
            return;
        };
        let promise = self.temp();
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {coroutine_handle}, i32 {alignment}, i1 false)"
        );
        let error_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {error_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 4"
        );
        let _ = writeln!(self.output, "  store ptr {error}, ptr {error_slot}");
        self.set_async_promise_status(&promise_type, &promise, true, true, error);
        self.emit_async_final_suspend();
    }

    fn set_async_promise_status(
        &mut self,
        promise_type: &str,
        promise: &str,
        complete: bool,
        failed: bool,
        _error: &str,
    ) {
        for (index, value) in [(0, complete), (1, failed), (2, false)] {
            let slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 {index}"
            );
            let _ = writeln!(
                self.output,
                "  store i1 {}, ptr {slot}",
                if value { "true" } else { "false" }
            );
        }
    }
}
