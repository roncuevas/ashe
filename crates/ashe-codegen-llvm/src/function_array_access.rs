use super::*;
use crate::function_lending::is_temporary_element;
use ashe_ir::IntegerKind;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn checked_array_access(
        &mut self,
        expression: &Expression,
        arguments: &[Expression],
    ) -> Value {
        if arguments.len() != 2 {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "checkedAt requires an array and an Int index",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let array_expression = &arguments[0];
        let index_expression = &arguments[1];
        let Type::Array(element_type) = &array_expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("checkedAt receiver is not an array"),
                array_expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if index_expression.type_ != Type::Integer(IntegerKind::INT) {
            self.report(
                CodegenErrorKind::UnsupportedExpression("checkedAt index must be Int"),
                index_expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }

        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let array = self.expression(array_expression);
        let array_temporary = self.track_owned_temporary(array_expression, &array);
        let index = self.expression(index_expression);
        let array_llvm_type = llvm_type(&array.type_).expect("array has LLVM type");
        let data = self.temp();
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {array_llvm_type} {}, 0\n  {length} = extractvalue {array_llvm_type} {}, 1",
            array.operand, array.operand
        );
        let nonnegative = self.temp();
        let below_end = self.temp();
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0\n  {below_end} = icmp slt i64 {}, {length}\n  {in_bounds} = and i1 {nonnegative}, {below_end}",
            index.operand, index.operand
        );
        let failure_label = self.label("checked.array.failure");
        let success_label = self.label("checked.array.success");
        let merge_label = self.label("checked.array.end");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{failure_label}"
        );
        self.terminated = true;

        self.start_block(&failure_label);
        let error_text = self.module.c_string_pointer("array index out of bounds");
        let error = self.wrap_error_text(&error_text);
        let result_llvm_type = llvm_type(&expression.type_).expect("Result type has LLVM type");
        let failure_value = self.build_enum_aggregate(
            &expression.type_,
            "1",
            Some((1, &Type::BoundsError, &error)),
            &result_llvm_type,
            expression.span,
        );
        if array_expression.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&array);
        }
        let failure_block = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&success_label);
        let element_llvm_type = llvm_type(element_type).expect("checkedAt element has LLVM type");
        let slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {slot} = getelementptr {element_llvm_type}, ptr {data}, i64 {}",
            index.operand
        );
        let element = self.temp();
        let _ = writeln!(
            self.output,
            "  {element} = load {element_llvm_type}, ptr {slot}"
        );
        if self.module.contains_owned_storage(element_type) {
            self.retain_owned_value(element_type, &element);
        }
        let success_value = self.build_enum_aggregate(
            &expression.type_,
            "0",
            Some((0, element_type, &element)),
            &result_llvm_type,
            expression.span,
        );
        if array_expression.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&array);
        }
        let success_block = self.current_label.clone();
        if array_expression.ownership == ValueOwnership::Owned {
            self.mark_temporary_dropped(array_temporary);
        }
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
        self.finish_temporary_cleanup_scope();
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi {result_llvm_type} [ {failure_value}, %{failure_block} ], [ {success_value}, %{success_block} ]"
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    pub(super) fn assign_array_element(
        &mut self,
        binding: &str,
        index: &Expression,
        replacement: &Expression,
        span: Span,
    ) {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedStatement("array assignment binding is unavailable"),
                span,
            );
            return;
        };
        let Type::Array(element_type) = &local.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("assignment target is not an array"),
                span,
            );
            return;
        };
        let element_type = (**element_type).clone();
        if let Err(error) = self.module.validate_array_element_layout(&element_type) {
            self.report(error, span);
            return;
        }

        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let index_value = self.expression(index);
        let replacement_value = self.expression(replacement);
        let replacement_temporary = self.track_owned_temporary(replacement, &replacement_value);
        let Some(replacement_value) = self.coerce(replacement_value, &element_type, span) else {
            self.finish_temporary_cleanup_scope();
            return;
        };
        if replacement_value.type_ != element_type {
            self.report(
                CodegenErrorKind::UnsupportedType(replacement_value.type_),
                span,
            );
            self.finish_temporary_cleanup_scope();
            return;
        }

        let array_llvm = llvm_type(&local.type_).expect("array local has LLVM type");
        let old_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_array} = load {array_llvm}, ptr {}",
            local.pointer
        );
        let old_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_data} = extractvalue {array_llvm} {old_array}, 0"
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {array_llvm} {old_array}, 1"
        );
        let nonnegative = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0",
            index_value.operand
        );
        let below_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_end} = icmp slt i64 {}, {length}",
            index_value.operand
        );
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_bounds} = and i1 {nonnegative}, {below_end}"
        );
        let error_label = self.label("array.write.bounds.error");
        let success_label = self.label("array.write.bounds.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{error_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        self.emit_integer_trap();
        self.start_block(&success_label);

        let header = self.temp();
        let _ = writeln!(
            self.output,
            "  {header} = getelementptr i8, ptr {old_data}, i64 -16"
        );
        let references = self.temp();
        let _ = writeln!(self.output, "  {references} = load i64, ptr {header}");
        let is_unique = self.temp();
        let _ = writeln!(self.output, "  {is_unique} = icmp eq i64 {references}, 1");
        let unique_label = self.label("array.write.unique");
        let detach_label = self.label("array.write.detach");
        let write_label = self.label("array.write.mutate");
        let _ = writeln!(
            self.output,
            "  br i1 {is_unique}, label %{unique_label}, label %{detach_label}"
        );
        self.terminated = true;

        self.start_block(&unique_label);
        let unique_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{write_label}");
        self.terminated = true;

        self.start_block(&detach_label);
        let element_llvm = llvm_type(&element_type).expect("array element has LLVM type");
        let end = self.temp();
        let _ = writeln!(
            self.output,
            "  {end} = getelementptr {element_llvm}, ptr null, i64 1"
        );
        let stride = self.temp();
        let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {end} to i64");
        let allocation_bytes = self.checked_allocation_size(&length, &stride, "array.write");
        let new_header = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_header} = call ptr @malloc(i64 {allocation_bytes})"
        );
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {new_header}, null"
        );
        let allocation_failure_label = self.label("array.write.allocation.failed");
        let allocation_success_label = self.label("array.write.allocation.ok");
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
        let _ = writeln!(self.output, "  store i64 1, ptr {new_header}");
        let new_capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_capacity_slot} = getelementptr i8, ptr {new_header}, i64 8"
        );
        let _ = writeln!(self.output, "  store i64 {length}, ptr {new_capacity_slot}");
        let new_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_data} = getelementptr i8, ptr {new_header}, i64 16"
        );
        if self.module.track_allocations {
            let _ = writeln!(
                self.output,
                "  call void @ashe_track_allocation(ptr {new_header})"
            );
        }

        let copy_loop = self.label("array.write.copy.loop");
        let copy_body = self.label("array.write.copy.element");
        let copy_backedge = self.label("array.write.copy.backedge");
        let copy_done = self.label("array.write.copy.done");
        let next = self.temp();
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_loop);
        let copied = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied} = phi i64 [ 0, %{allocation_success_label} ], [ {next}, %{copy_backedge} ]"
        );
        let finished = self.temp();
        let _ = writeln!(
            self.output,
            "  {finished} = icmp uge i64 {copied}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {finished}, label %{copy_done}, label %{copy_body}"
        );
        self.terminated = true;
        self.start_block(&copy_body);
        let source_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {source_slot} = getelementptr {element_llvm}, ptr {old_data}, i64 {copied}"
        );
        let copied_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied_value} = load {element_llvm}, ptr {source_slot}"
        );
        let destination_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {destination_slot} = getelementptr {element_llvm}, ptr {new_data}, i64 {copied}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {copied_value}, ptr {destination_slot}"
        );
        if let Some(retain) = self.module.copied_element_retain(&element_type) {
            let _ = writeln!(self.output, "  call void {retain}(ptr {destination_slot})");
        }
        let _ = writeln!(self.output, "  {next} = add i64 {copied}, 1");
        let _ = writeln!(self.output, "  br label %{copy_backedge}");
        self.terminated = true;
        self.start_block(&copy_backedge);
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_done);
        let old_value = Value {
            type_: local.type_.clone(),
            operand: old_array.clone(),
        };
        self.emit_drop_value(&old_value);
        let clone_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{write_label}");
        self.terminated = true;

        self.start_block(&write_label);
        let mutable_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {mutable_data} = phi ptr [ {old_data}, %{unique_predecessor} ], [ {new_data}, %{clone_predecessor} ]"
        );
        let updated_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {updated_array} = insertvalue {array_llvm} {old_array}, ptr {mutable_data}, 0"
        );
        let _ = writeln!(
            self.output,
            "  store {array_llvm} {updated_array}, ptr {}",
            local.pointer
        );
        let element_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_slot} = getelementptr {element_llvm}, ptr {mutable_data}, i64 {}",
            index_value.operand
        );
        let old_element = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_element} = load {element_llvm}, ptr {element_slot}"
        );
        if let Some(dropper) = self.module.drop_glue_for(&element_type) {
            let old_element_slot = self.stack_slot(&element_llvm);
            let _ = writeln!(
                self.output,
                "  store {element_llvm} {old_element}, ptr {old_element_slot}\n  call void {dropper}(ptr {old_element_slot})"
            );
        }
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {}, ptr {element_slot}",
            replacement_value.operand
        );
        self.transfer_temporary(replacement_temporary);
        self.finish_temporary_cleanup_scope();
    }

    pub(super) fn subscript(
        &mut self,
        expression: &Expression,
        target: &Expression,
        index: &Expression,
    ) -> Value {
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        // An element that cannot be retained changes owner instead. Its array
        // has to be owned here, not borrowed from an outer temporary.
        let taken = is_temporary_element(expression);
        let (array, array_temporary) = if taken {
            self.temporary(target)
        } else {
            self.lend(target)
        };
        let (element, position) = self.array_element(expression, &array, target.span, index);
        if taken {
            self.take_array_element(&array, &position);
            self.mark_temporary_dropped(array_temporary);
        } else {
            if target.ownership == ValueOwnership::Owned
                && self.module.contains_owned_storage(&element.type_)
            {
                self.retain_owned_value(&element.type_, &element.operand);
            }
            self.drop_temporary(array_temporary);
        }
        self.finish_temporary_cleanup_scope();
        element
    }

    /// Reads an element of `array` without retaining it, after checking the
    /// index. Also returns the evaluated index.
    pub(super) fn array_element(
        &mut self,
        expression: &Expression,
        array: &Value,
        target_span: Span,
        index: &Expression,
    ) -> (Value, String) {
        let subscript = self.expression(index);
        let Type::Array(element_type) = &array.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("subscript target is not an array"),
                target_span,
            );
            let value = Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
            return (value, subscript.operand);
        };
        let aggregate_type = llvm_type(&array.type_).expect("array has LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {aggregate_type} {}, 0",
            array.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {aggregate_type} {}, 1",
            array.operand
        );
        let nonnegative = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0",
            subscript.operand
        );
        let below_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_end} = icmp slt i64 {}, {length}",
            subscript.operand
        );
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_bounds} = and i1 {nonnegative}, {below_end}"
        );
        let error_label = self.label("bounds.error");
        let success_label = self.label("bounds.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{error_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        self.emit_integer_trap();
        self.start_block(&success_label);
        let element_llvm = llvm_type(element_type).expect("array element has LLVM representation");
        let slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {slot} = getelementptr {element_llvm}, ptr {data}, i64 {}",
            subscript.operand
        );
        let value = self.temp();
        let _ = writeln!(self.output, "  {value} = load {element_llvm}, ptr {slot}");
        let element = Value {
            type_: (**element_type).clone(),
            operand: value,
        };
        (element, subscript.operand)
    }
}
