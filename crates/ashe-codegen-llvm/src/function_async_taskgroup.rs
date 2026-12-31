use super::*;

pub(super) fn contains_taskgroup(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::TaskGroup { .. } => true,
        Statement::Binding { value, .. }
        | Statement::TupleBinding { value, .. }
        | Statement::Expression(value) => expression_contains_taskgroup(value),
        Statement::Assignment { target, value, .. } => {
            expression_contains_taskgroup(value)
                || matches!(target, AssignmentTarget::ArrayElement { index, .. } if expression_contains_taskgroup(index))
        }
        Statement::Throw { value, .. } => expression_contains_taskgroup(value),
        Statement::Return { value, .. } => {
            value.as_ref().is_some_and(expression_contains_taskgroup)
        }
        Statement::If {
            condition,
            then_body,
            else_body,
            ..
        }
        | Statement::IfLet {
            optional: condition,
            then_body,
            else_body,
            ..
        } => {
            expression_contains_taskgroup(condition)
                || contains_taskgroup(then_body)
                || else_body.as_deref().is_some_and(contains_taskgroup)
        }
        Statement::While {
            condition, body, ..
        } => expression_contains_taskgroup(condition) || contains_taskgroup(body),
        Statement::DoWhile {
            body, condition, ..
        } => contains_taskgroup(body) || expression_contains_taskgroup(condition),
        Statement::ForInRange {
            start, end, body, ..
        } => {
            expression_contains_taskgroup(start)
                || expression_contains_taskgroup(end)
                || contains_taskgroup(body)
        }
        Statement::ForInCollection {
            collection, body, ..
        } => expression_contains_taskgroup(collection) || contains_taskgroup(body),
        Statement::DoCatch {
            body, catch_body, ..
        } => contains_taskgroup(body) || contains_taskgroup(catch_body),
        Statement::Switch { value, cases, .. } => {
            expression_contains_taskgroup(value)
                || cases.iter().any(|case| contains_taskgroup(&case.body))
        }
        _ => false,
    })
}

fn expression_contains_taskgroup(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Move(value)
        | ExpressionKind::OptionalSome(value)
        | ExpressionKind::Retain(value)
        | ExpressionKind::Try {
            expression: value, ..
        }
        | ExpressionKind::Await(value)
        | ExpressionKind::ArrayAppend { value, .. } => expression_contains_taskgroup(value),
        ExpressionKind::NilCoalescing { optional, fallback } => {
            expression_contains_taskgroup(optional) || expression_contains_taskgroup(fallback)
        }
        ExpressionKind::StructLiteral { fields, .. } => fields
            .iter()
            .any(|(_, value)| expression_contains_taskgroup(value)),
        ExpressionKind::Unary { operand, .. } => expression_contains_taskgroup(operand),
        ExpressionKind::Binary { left, right, .. }
        | ExpressionKind::Subscript {
            target: left,
            index: right,
        } => expression_contains_taskgroup(left) || expression_contains_taskgroup(right),
        ExpressionKind::Call { arguments, .. }
        | ExpressionKind::ArrayLiteral(arguments)
        | ExpressionKind::TupleLiteral(arguments) => {
            arguments.iter().any(expression_contains_taskgroup)
        }
        ExpressionKind::UnsafeBlock { body, value, .. } => {
            contains_taskgroup(body) || value.as_deref().is_some_and(expression_contains_taskgroup)
        }
        ExpressionKind::EnumCase { payloads, .. } => {
            payloads.iter().any(expression_contains_taskgroup)
        }
        ExpressionKind::StringInterpolation(parts) => parts.iter().any(|part| match part {
            StringPart::Text(_) => false,
            StringPart::Interpolation(value) => expression_contains_taskgroup(value),
        }),
        ExpressionKind::MemberAccess { target, .. } => expression_contains_taskgroup(target),
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral => false,
    }
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    /// A moved child handle keeps the task in the group: the new binding
    /// takes over its slot, so the join and every exit reach it there.
    pub(super) fn inherit_task_child(&mut self, value: &Expression, name: &str, span: Span) {
        let ExpressionKind::Move(source) = &value.kind else {
            return;
        };
        let ExpressionKind::Identifier(source) = &source.kind else {
            return;
        };
        let Some(source) = self.locals.get(source) else {
            return;
        };
        let Some(group) = self.active_taskgroups.last_mut() else {
            return;
        };
        let Some(child) = group.children.iter_mut().find(|child| {
            self.binding_locals
                .get(*child)
                .is_some_and(|local| local.pointer == source.pointer)
        }) else {
            return;
        };
        *child = (name.to_owned(), span);
        self.async_group_children.insert(child.clone());
    }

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
        let queue = if children.is_empty() && !statements_have_await(body) {
            None
        } else {
            let queue = self.temp();
            let _ = writeln!(
                self.output,
                "  {queue} = call ptr @ashe_io_queue_create(i32 {})",
                children.len() + 1
            );
            let Some(owner) = &self.coroutine_handle else {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "taskgroup I/O queue has no owning coroutine frame",
                    ),
                    body.first()
                        .map_or(Span { start: 0, end: 0 }, statement_span),
                );
                return;
            };
            let _ = writeln!(
                self.output,
                "  call void @ashe_io_queue_start(ptr {queue}, i32 0, ptr {owner})"
            );
            Some(queue)
        };
        self.async_group_children.extend(children.iter().cloned());
        self.await_cleanup = None;
        self.active_taskgroups.push(ActiveTaskGroup {
            children: children.clone(),
            queue: queue.clone(),
        });
        for statement in body {
            if !self.drops_task_child(statement) {
                self.statement(statement);
            }
        }

        if self.terminated {
            self.await_cleanup = None;
            self.active_taskgroups.pop();
            return;
        }

        // A group inside an expression can be cancelled while its join is suspended.
        let held_temporaries = if self.is_async {
            self.hold_temporaries_across_suspension()
        } else {
            Vec::new()
        };
        // Moves in the body may have changed which binding owns each child.
        let children = self
            .active_taskgroups
            .last()
            .map(|group| group.children.clone())
            .unwrap_or_default();
        let primary_error = self.emit_taskgroup_join(&children, queue.as_deref());
        self.release_held_temporaries(&held_temporaries);
        self.await_cleanup = None;
        self.active_taskgroups.pop();

        for statement in body {
            if self.drops_task_child(statement) {
                self.statement(statement);
            }
        }
        if let Some(queue) = &queue {
            let _ = writeln!(
                self.output,
                "  call void @ashe_io_queue_finish(ptr {queue}, i32 0, i32 1)"
            );
            let _ = writeln!(
                self.output,
                "  call void @ashe_io_queue_destroy(ptr {queue})"
            );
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

    fn drops_task_child(&self, statement: &Statement) -> bool {
        matches!(statement, Statement::Drop { name, span, .. }
            if self.async_group_children.contains(&(name.clone(), *span)))
    }

    /// A consuming `await` moves a child's handle out of its binding. That
    /// task has finished and the `await` owns its frame, so the join owes it
    /// nothing. The binding's ownership flag records this per path, as it does
    /// for the drops on every other exit.
    fn skip_moved_out_child(&mut self, child: &(String, Span), moved_out_label: &str) {
        if !self.moved_out_bindings.contains(child) {
            return;
        }
        let Some(flag) = self.owned_flags.get(child).cloned() else {
            return;
        };
        let owned = self.temp();
        let owned_label = self.label("taskgroup.child.owned");
        let _ = writeln!(self.output, "  {owned} = load i1, ptr {flag}");
        let _ = writeln!(
            self.output,
            "  br i1 {owned}, label %{owned_label}, label %{moved_out_label}"
        );
        self.terminated = true;
        self.start_block(&owned_label);
    }

    fn emit_taskgroup_join(
        &mut self,
        children: &[(String, Span)],
        queue: Option<&str>,
    ) -> Option<String> {
        if children.is_empty() {
            return None;
        }
        let Some(queue) = queue else {
            self.report(
                CodegenErrorKind::OwnershipInvariant("taskgroup with children has no I/O queue"),
                children[0].1,
            );
            return None;
        };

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
        let poll_label = self.label("taskgroup.poll");
        let check_error_label = self.label("taskgroup.check.error");
        let poll_children_label = self.label("taskgroup.poll.children");
        let cancel_label = self.label("taskgroup.cancel.remaining");
        let normal_done_label = self.label("taskgroup.normal.done");
        let joined_label = self.label("taskgroup.joined");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;
        self.start_block(&poll_label);
        let active_label = self.label("taskgroup.poll.active");
        self.emit_taskgroup_cancellation_check(&active_label);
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
            self.skip_moved_out_child(&(name.clone(), *span), &next_error_label);
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  {done} = call i1 {FUTURE_IS_COMPLETE}(ptr {frame})"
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
        let next_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {next_slot} = call i32 @ashe_io_queue_next(ptr {queue})"
        );
        let dispatch_label = self.label("taskgroup.dispatch");
        let result_label = self.label("taskgroup.result");
        let suspend_label = self.label("taskgroup.suspend");
        let has_ready = self.temp();
        let _ = writeln!(self.output, "  {has_ready} = icmp sge i32 {next_slot}, 0");
        let _ = writeln!(
            self.output,
            "  br i1 {has_ready}, label %{dispatch_label}, label %{result_label}"
        );
        self.terminated = true;
        self.start_block(&result_label);
        let complete = self.temp();
        let _ = writeln!(self.output, "  {complete} = icmp eq i32 {next_slot}, -1");
        let _ = writeln!(
            self.output,
            "  br i1 {complete}, label %{normal_done_label}, label %{suspend_label}"
        );
        self.terminated = true;
        self.start_block(&suspend_label);
        self.emit_taskgroup_suspend(&poll_label);
        self.start_block(&dispatch_label);
        let invalid_label = self.label("taskgroup.invalid_child");
        let mut cases = String::new();
        let mut poll_labels = Vec::new();
        for (index, (name, span)) in children.iter().enumerate() {
            let label = self.label("taskgroup.poll.child");
            let _ = write!(cases, " i32 {}, label %{label}", index + 1);
            poll_labels.push((label, name, span, index));
        }
        let _ = writeln!(
            self.output,
            "  switch i32 {next_slot}, label %{invalid_label} [{cases} ]"
        );
        self.terminated = true;
        for (label, name, span, index) in poll_labels {
            self.start_block(&label);
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "taskgroup child has no registered Future storage",
                    ),
                    *span,
                );
                let _ = writeln!(self.output, "  call void @abort()\n  unreachable");
                self.terminated = true;
                continue;
            };
            self.skip_moved_out_child(&(name.clone(), *span), &poll_label);
            let frame = self.temp();
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  call void {FUTURE_POLL_ONCE}(ptr {frame}, ptr {queue}, i32 {})",
                index + 1
            );
            let _ = writeln!(self.output, "  br label %{poll_label}");
            self.terminated = true;
        }
        self.start_block(&invalid_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&normal_done_label);
        let _ = writeln!(self.output, "  br label %{joined_label}");
        self.terminated = true;

        self.start_block(&cancel_label);
        for (index, (name, span)) in children.iter().enumerate() {
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                continue;
            };
            let child = (name.clone(), *span);
            let next_label = self
                .moved_out_bindings
                .contains(&child)
                .then(|| self.label("taskgroup.cancel.next"));
            if let Some(next_label) = &next_label {
                self.skip_moved_out_child(&child, next_label);
            }
            let frame = self.temp();
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  call void @ashe_io_queue_enter(ptr {queue}, i32 {})",
                index + 1
            );
            self.emit_cancel_future_frame(&frame, &local.type_, *span);
            if let Some(next_label) = next_label {
                let _ = writeln!(self.output, "  br label %{next_label}");
                self.terminated = true;
                self.start_block(&next_label);
            }
        }
        let _ = writeln!(self.output, "  br label %{joined_label}");
        self.terminated = true;

        self.start_block(&joined_label);
        Some(primary_error_slot)
    }

    fn emit_taskgroup_success_join(&mut self, children: &[(String, Span)]) {
        let poll_label = self.label("taskgroup.poll");
        let joined_label = self.label("taskgroup.joined");
        let _ = writeln!(self.output, "  br label %{poll_label}");
        self.terminated = true;
        self.start_block(&poll_label);
        let active_label = self.label("taskgroup.poll.active");
        self.emit_taskgroup_cancellation_check(&active_label);
        let queue = self
            .active_taskgroups
            .last()
            .and_then(|group| group.queue.clone())
            .expect("taskgroup with children has a wake queue");
        let next_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {next_slot} = call i32 @ashe_io_queue_next(ptr {queue})"
        );
        let dispatch_label = self.label("taskgroup.dispatch");
        let result_label = self.label("taskgroup.result");
        let suspend_label = self.label("taskgroup.suspend");
        let has_ready = self.temp();
        let _ = writeln!(self.output, "  {has_ready} = icmp sge i32 {next_slot}, 0");
        let _ = writeln!(
            self.output,
            "  br i1 {has_ready}, label %{dispatch_label}, label %{result_label}"
        );
        self.terminated = true;
        self.start_block(&result_label);
        let complete = self.temp();
        let _ = writeln!(self.output, "  {complete} = icmp eq i32 {next_slot}, -1");
        let _ = writeln!(
            self.output,
            "  br i1 {complete}, label %{joined_label}, label %{suspend_label}"
        );
        self.terminated = true;
        self.start_block(&suspend_label);
        self.emit_taskgroup_suspend(&poll_label);
        self.start_block(&dispatch_label);
        let invalid_label = self.label("taskgroup.invalid_child");
        let mut cases = String::new();
        let mut poll_labels = Vec::new();
        for (index, (name, span)) in children.iter().enumerate() {
            let label = self.label("taskgroup.poll.child");
            let _ = write!(cases, " i32 {}, label %{label}", index + 1);
            poll_labels.push((label, name, span, index));
        }
        let _ = writeln!(
            self.output,
            "  switch i32 {next_slot}, label %{invalid_label} [{cases} ]"
        );
        self.terminated = true;
        for (label, name, span, index) in poll_labels {
            self.start_block(&label);
            let Some(local) = self.binding_locals.get(&(name.clone(), *span)).cloned() else {
                self.report(
                    CodegenErrorKind::OwnershipInvariant(
                        "taskgroup child has no registered Future storage",
                    ),
                    *span,
                );
                let _ = writeln!(self.output, "  call void @abort()\n  unreachable");
                self.terminated = true;
                continue;
            };
            self.skip_moved_out_child(&(name.clone(), *span), &poll_label);
            let frame = self.temp();
            let _ = writeln!(self.output, "  {frame} = load ptr, ptr {}", local.pointer);
            let _ = writeln!(
                self.output,
                "  call void {FUTURE_POLL_ONCE}(ptr {frame}, ptr {queue}, i32 {})",
                index + 1
            );
            let _ = writeln!(self.output, "  br label %{poll_label}");
            self.terminated = true;
        }
        self.start_block(&invalid_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&joined_label);
    }

    fn emit_taskgroup_cancellation_check(&mut self, continue_label: &str) {
        let (Some(coroutine_handle), Some(promise_type), Some(promise_alignment)) = (
            self.coroutine_handle.clone(),
            self.promise_type.clone(),
            self.promise_alignment,
        ) else {
            let _ = writeln!(self.output, "  br label %{continue_label}");
            self.terminated = true;
            return;
        };
        let promise = self.temp();
        let cancellation_slot = self.temp();
        let cancellation_requested = self.temp();
        let cancellation_label = self.label("taskgroup.cancel.owner");
        let _ = writeln!(
            self.output,
            "  {promise} = call ptr @llvm.coro.promise(ptr {coroutine_handle}, i32 {promise_alignment}, i1 false)"
        );
        let _ = writeln!(
            self.output,
            "  {cancellation_slot} = getelementptr {promise_type}, ptr {promise}, i32 0, i32 5"
        );
        let _ = writeln!(
            self.output,
            "  {cancellation_requested} = load i1, ptr {cancellation_slot}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {cancellation_requested}, label %{cancellation_label}, label %{continue_label}"
        );
        self.terminated = true;
        self.start_block(&cancellation_label);
        self.emit_taskgroup_exit_cleanup(0);
        self.emit_async_owned_cleanup();
        self.emit_async_final_suspend();
        self.start_block(continue_label);
    }

    fn emit_taskgroup_suspend(&mut self, resume_label: &str) {
        let (Some(cleanup_label), Some(end_label)) = (
            self.coroutine_cleanup_label.clone(),
            self.coroutine_end_label.clone(),
        ) else {
            self.report(
                CodegenErrorKind::UnsupportedAsyncSyntax,
                Span { start: 0, end: 0 },
            );
            self.output.push_str("  unreachable\n");
            self.terminated = true;
            return;
        };
        let suspend_status = self.temp();
        let _ = writeln!(
            self.output,
            "  {suspend_status} = call i8 @llvm.coro.suspend(token none, i1 false)"
        );
        let _ = writeln!(
            self.output,
            "  switch i8 {suspend_status}, label %{end_label} [ i8 0, label %{resume_label} i8 1, label %{cleanup_label} ]"
        );
        self.terminated = true;
    }
}

fn statements_have_await(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::Binding { value, .. } | Statement::TupleBinding { value, .. } => {
            expression_has_await(value)
        }
        Statement::Assignment {
            target, value, ..
        } => expression_has_await(value)
            || matches!(target, AssignmentTarget::ArrayElement { index, .. } if expression_has_await(index)),
        Statement::Return { value, .. } => value.as_ref().is_some_and(expression_has_await),
        Statement::Throw { value, .. } | Statement::Expression(value) => {
            expression_has_await(value)
        }
        Statement::If {
            condition,
            then_body,
            else_body,
            ..
        } => {
            expression_has_await(condition)
                || statements_have_await(then_body)
                || else_body.as_ref().is_some_and(|body| statements_have_await(body))
        }
        Statement::IfLet {
            optional,
            then_body,
            else_body,
            ..
        } => {
            expression_has_await(optional)
                || statements_have_await(then_body)
                || else_body.as_ref().is_some_and(|body| statements_have_await(body))
        }
        Statement::While { condition, body, .. } => {
            expression_has_await(condition) || statements_have_await(body)
        }
        Statement::DoWhile { body, condition, .. } => {
            statements_have_await(body) || expression_has_await(condition)
        }
        Statement::ForInRange {
            start, end, body, ..
        } => {
            expression_has_await(start)
                || expression_has_await(end)
                || statements_have_await(body)
        }
        Statement::ForInCollection {
            collection, body, ..
        } => expression_has_await(collection) || statements_have_await(body),
        Statement::DoCatch {
            body, catch_body, ..
        } => statements_have_await(body) || statements_have_await(catch_body),
        Statement::TaskGroup { body, .. } => statements_have_await(body),
        Statement::Switch { value, cases, .. } => {
            expression_has_await(value)
                || cases.iter().any(|case| statements_have_await(&case.body))
        }
        Statement::Break { .. } | Statement::Continue { .. } | Statement::Drop { .. } => false,
    })
}

fn expression_has_await(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Await(_) => true,
        ExpressionKind::Move(value)
        | ExpressionKind::OptionalSome(value)
        | ExpressionKind::Retain(value)
        | ExpressionKind::Try {
            expression: value, ..
        }
        | ExpressionKind::Unary { operand: value, .. }
        | ExpressionKind::MemberAccess { target: value, .. } => expression_has_await(value),
        ExpressionKind::NilCoalescing { optional, fallback }
        | ExpressionKind::Binary {
            left: optional,
            right: fallback,
            ..
        } => expression_has_await(optional) || expression_has_await(fallback),
        ExpressionKind::StructLiteral { fields, .. } => {
            fields.iter().any(|(_, value)| expression_has_await(value))
        }
        ExpressionKind::Call { arguments, .. }
        | ExpressionKind::ArrayLiteral(arguments)
        | ExpressionKind::TupleLiteral(arguments)
        | ExpressionKind::EnumCase {
            payloads: arguments,
            ..
        } => arguments.iter().any(expression_has_await),
        ExpressionKind::ArrayAppend { value, .. } => expression_has_await(value),
        ExpressionKind::UnsafeBlock { body, value, .. } => {
            statements_have_await(body)
                || value
                    .as_ref()
                    .is_some_and(|value| expression_has_await(value))
        }
        ExpressionKind::Subscript { target, index } => {
            expression_has_await(target) || expression_has_await(index)
        }
        ExpressionKind::StringInterpolation(parts) => parts.iter().any(
            |part| matches!(part, StringPart::Interpolation(value) if expression_has_await(value)),
        ),
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral => false,
    }
}
