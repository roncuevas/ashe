use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn emit_if(
        &mut self,
        condition: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let condition_value = self.expression(condition);
        if condition_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if condition must be Bool"),
                span,
            );
            return;
        }
        let then_label = self.label("if.then");
        let else_label = self.label("if.else");
        let merge_label = self.label("if.end");
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{then_label}, label %{else_label}",
            condition_value.operand
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    pub(super) fn emit_if_let(
        &mut self,
        name: &str,
        optional: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if let source is not optional"),
                span,
            );
            return;
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );

        let then_label = self.label("iflet.then");
        let else_label = self.label("iflet.else");
        let merge_label = self.label("iflet.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{then_label}, label %{else_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        if optional.ownership == ValueOwnership::Owned {
            if self.module.contains_owned_storage(inner_type) {
                self.retain_owned_value(inner_type, &payload);
            }
            self.emit_drop_value(&optional_value);
        }
        let slot = self.stack_slot(&inner_llvm_type);
        let _ = writeln!(
            self.output,
            "  store {inner_llvm_type} {payload}, ptr {slot}"
        );
        let local = Local {
            type_: *inner_type.clone(),
            pointer: slot,
        };
        self.binding_locals
            .insert((name.to_owned(), span), local.clone());
        self.locals.insert(name.to_owned(), local);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if optional.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&optional_value);
        }
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    pub(super) fn nil_coalescing(
        &mut self,
        expression: &Expression,
        optional: &Expression,
        fallback: &Expression,
    ) -> Value {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("nil coalescing source is not optional"),
                optional.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );

        let some_label = self.label("coalesce.some");
        let none_label = self.label("coalesce.none");
        let merge_label = self.label("coalesce.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;

        self.start_block(&some_label);
        let some_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {some_value} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );
        if optional.ownership == ValueOwnership::Owned {
            if self.module.contains_owned_storage(inner_type) {
                self.retain_owned_value(inner_type, &some_value);
            }
            self.emit_drop_value(&optional_value);
        }
        let some_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&none_label);
        if optional.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&optional_value);
        }
        let fallback_value = self.expression(fallback);
        let fallback_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi {inner_llvm_type} [ {some_value}, %{some_predecessor} ], [ {}, %{fallback_predecessor} ]",
            fallback_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    pub(super) fn emit_while(&mut self, condition: &Expression, body: &[Statement], _span: Span) {
        let condition_label = self.label("while.cond");
        let body_label = self.label("while.body");
        let end_label = self.label("while.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;
        self.start_block(&condition_label);
        let condition_value = self.expression(condition);
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{body_label}, label %{end_label}",
            condition_value.operand
        );
        self.terminated = true;
        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: condition_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{condition_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        self.start_block(&end_label);
    }

    pub(super) fn emit_do_while(
        &mut self,
        body: &[Statement],
        condition: &Expression,
        _span: Span,
    ) {
        let body_label = self.label("do.body");
        let condition_label = self.label("do.cond");
        let end_label = self.label("do.end");
        let _ = writeln!(self.output, "  br label %{body_label}");
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: condition_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{condition_label}");
            self.terminated = true;
        }

        self.locals = outer_locals;
        self.start_block(&condition_label);
        let condition_value = self.expression(condition);
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{body_label}, label %{end_label}",
            condition_value.operand
        );
        self.terminated = true;
        self.start_block(&end_label);
    }

    pub(super) fn emit_for_in_range(
        &mut self,
        name: &str,
        start: &Expression,
        end: &Expression,
        inclusive: bool,
        body: &[Statement],
        span: Span,
    ) {
        let start_value = self.expression(start);
        let end_value = self.expression(end);
        if start_value.type_ != Type::Int || end_value.type_ != Type::Int {
            self.report(
                CodegenErrorKind::UnsupportedExpression("range endpoints must be Int"),
                span,
            );
            return;
        }

        let induction_slot = self.stack_slot("i64");
        let _ = writeln!(
            self.output,
            "  store i64 {}, ptr {induction_slot}",
            start_value.operand
        );
        let condition_label = self.label("for.cond");
        let body_label = self.label("for.body");
        let next_label = self.label("for.next");
        let increment_label = self.label("for.increment");
        let end_label = self.label("for.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let current = self.temp();
        let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
        let in_range = self.temp();
        let predicate = if inclusive { "sle" } else { "slt" };
        let _ = writeln!(
            self.output,
            "  {in_range} = icmp {predicate} i64 {current}, {}",
            end_value.operand
        );
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: next_label.clone(),
        });
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: Type::Int,
                pointer: induction_slot.clone(),
            },
        );
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        if inclusive {
            let current = self.temp();
            let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
            let reached_end = self.temp();
            let _ = writeln!(
                self.output,
                "  {reached_end} = icmp eq i64 {current}, {}",
                end_value.operand
            );
            let _ = writeln!(
                self.output,
                "  br i1 {reached_end}, label %{end_label}, label %{increment_label}"
            );
            self.terminated = true;
        } else {
            let _ = writeln!(self.output, "  br label %{increment_label}");
            self.terminated = true;
        }

        self.start_block(&increment_label);
        let current = self.temp();
        let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
        let next = self.temp();
        let _ = writeln!(self.output, "  {next} = add i64 {current}, 1");
        let _ = writeln!(self.output, "  store i64 {next}, ptr {induction_slot}");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.locals = outer_locals;
        self.start_block(&end_label);
    }

    pub(super) fn emit_for_in_collection(
        &mut self,
        name: &str,
        collection: &Expression,
        snapshot_binding: &str,
        body: &[Statement],
        span: Span,
    ) {
        let snapshot = self.expression(collection);
        match &snapshot.type_ {
            Type::Array(_) => {
                self.emit_for_in_array_snapshot(name, snapshot_binding, body, span, snapshot)
            }
            Type::String => {
                self.emit_for_in_string_snapshot(name, snapshot_binding, body, span, snapshot)
            }
            _ => self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "for-in source is not an iterable collection",
                ),
                span,
            ),
        }
    }

    pub(super) fn emit_for_in_array_snapshot(
        &mut self,
        name: &str,
        snapshot_binding: &str,
        body: &[Statement],
        span: Span,
        snapshot: Value,
    ) {
        let Type::Array(element_type) = &snapshot.type_ else {
            unreachable!("array snapshot helper receives an array")
        };
        let element_type = (**element_type).clone();
        let array_type = llvm_type(&snapshot.type_).expect("array has an LLVM representation");
        let snapshot_slot = self.stack_slot(&array_type);
        let _ = writeln!(
            self.output,
            "  store {array_type} {}, ptr {snapshot_slot}",
            snapshot.operand
        );
        let outer_locals = self.locals.clone();
        let snapshot_local = Local {
            type_: snapshot.type_.clone(),
            pointer: snapshot_slot,
        };
        self.locals
            .insert(snapshot_binding.to_owned(), snapshot_local.clone());
        self.binding_locals
            .insert((snapshot_binding.to_owned(), span), snapshot_local);

        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {array_type} {}, 0",
            snapshot.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {array_type} {}, 1",
            snapshot.operand
        );
        let index_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store i64 0, ptr {index_slot}");
        let condition_label = self.label("for.array.cond");
        let body_label = self.label("for.array.body");
        let next_label = self.label("for.array.next");
        let end_label = self.label("for.array.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let index = self.temp();
        let _ = writeln!(self.output, "  {index} = load i64, ptr {index_slot}");
        let in_range = self.temp();
        let _ = writeln!(self.output, "  {in_range} = icmp ult i64 {index}, {length}");
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let element_pointer = self.temp();
        let element_llvm = llvm_type(&element_type).expect("array element has an LLVM type");
        let _ = writeln!(
            self.output,
            "  {element_pointer} = getelementptr {element_llvm}, ptr {data}, i64 {index}"
        );
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: element_type,
                pointer: element_pointer,
            },
        );
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: next_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        let current_index = self.temp();
        let _ = writeln!(
            self.output,
            "  {current_index} = load i64, ptr {index_slot}"
        );
        let next_index = self.temp();
        let _ = writeln!(self.output, "  {next_index} = add i64 {current_index}, 1");
        let _ = writeln!(self.output, "  store i64 {next_index}, ptr {index_slot}");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&end_label);
        self.emit_drop_binding(&DropBinding {
            name: snapshot_binding.to_owned(),
            type_: snapshot.type_.clone(),
            span,
            path: Vec::new(),
        });
        self.locals = outer_locals;
    }

    pub(super) fn emit_for_in_string_snapshot(
        &mut self,
        name: &str,
        snapshot_binding: &str,
        body: &[Statement],
        span: Span,
        snapshot: Value,
    ) {
        debug_assert_eq!(snapshot.type_, Type::String);
        self.module.uses_string_iteration = true;
        let snapshot_slot = self.stack_slot("ptr");
        let _ = writeln!(
            self.output,
            "  store ptr {}, ptr {snapshot_slot}",
            snapshot.operand
        );
        let outer_locals = self.locals.clone();
        let snapshot_local = Local {
            type_: Type::String,
            pointer: snapshot_slot.clone(),
        };
        self.locals
            .insert(snapshot_binding.to_owned(), snapshot_local.clone());
        self.binding_locals
            .insert((snapshot_binding.to_owned(), span), snapshot_local);

        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = call ptr @ashe_string_data(ptr {})",
            snapshot.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = call i64 @ashe_string_length(ptr {})",
            snapshot.operand
        );

        let cursor_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store i64 0, ptr {cursor_slot}");
        let character_slot = self.stack_slot("i32");
        let condition_label = self.label("for.string.cond");
        let body_label = self.label("for.string.body");
        let next_label = self.label("for.string.next");
        let end_label = self.label("for.string.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let cursor = self.temp();
        let _ = writeln!(self.output, "  {cursor} = load i64, ptr {cursor_slot}");
        let has_character = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_character} = icmp ult i64 {cursor}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {has_character}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let character = self.temp();
        let _ = writeln!(
            self.output,
            "  {character} = call i32 @ashe_utf8_next(ptr {data}, ptr {cursor_slot})"
        );
        let _ = writeln!(self.output, "  store i32 {character}, ptr {character_slot}");
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: Type::Char,
                pointer: character_slot,
            },
        );
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: next_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;
        self.start_block(&end_label);
        self.emit_drop_binding(&DropBinding {
            name: snapshot_binding.to_owned(),
            type_: Type::String,
            span,
            path: Vec::new(),
        });
        self.locals = outer_locals;
    }
}
