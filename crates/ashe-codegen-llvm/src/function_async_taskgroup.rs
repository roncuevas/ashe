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
}
