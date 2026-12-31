use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn array_append(
        &mut self,
        expression: &Expression,
        binding: &str,
        value_expression: &Expression,
    ) -> Value {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("array append root is unavailable"),
                expression.span,
            );
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
        let Type::Array(element_type) = &local.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("append target is not an array"),
                expression.span,
            );
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
        let element_type = (**element_type).clone();
        if let Err(error) = self.module.validate_array_element_layout(&element_type) {
            self.report(error, expression.span);
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }
        let element_llvm = llvm_type(&element_type).expect("array element has LLVM type");
        let array_llvm = llvm_type(&local.type_).expect("array local has LLVM type");

        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let value = self.expression(value_expression);
        let Some(value) = self.coerce(value, &element_type, expression.span) else {
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
        let value_temporary = self.track_owned_temporary(value_expression, &value);
        if value.type_ != element_type {
            self.report(
                CodegenErrorKind::UnsupportedType(value.type_),
                expression.span,
            );
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }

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
        let references_header = self.temp();
        let _ = writeln!(
            self.output,
            "  {references_header} = getelementptr i8, ptr {old_data}, i64 -16"
        );
        let references = self.temp();
        let _ = writeln!(
            self.output,
            "  {references} = load i64, ptr {references_header}"
        );
        let is_unique = self.temp();
        let _ = writeln!(self.output, "  {is_unique} = icmp eq i64 {references}, 1");
        let capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_slot} = getelementptr i8, ptr {old_data}, i64 -8"
        );
        let capacity = self.temp();
        let _ = writeln!(self.output, "  {capacity} = load i64, ptr {capacity_slot}");
        let stride_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {stride_end} = getelementptr {element_llvm}, ptr null, i64 1"
        );
        let stride = self.temp();
        let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {stride_end} to i64");
        let max_bytes = 9_223_372_036_854_775_791_i64;
        let max_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {max_capacity} = udiv i64 {max_bytes}, {stride}"
        );
        let length_fits = self.temp();
        let _ = writeln!(
            self.output,
            "  {length_fits} = icmp ult i64 {length}, {max_capacity}"
        );
        let length_error = self.label("array.append.capacity.error");
        let length_ok = self.label("array.append.capacity.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {length_fits}, label %{length_ok}, label %{length_error}"
        );
        self.terminated = true;
        self.start_block(&length_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&length_ok);

        let new_length = self.temp();
        let _ = writeln!(self.output, "  {new_length} = add i64 {length}, 1");
        let has_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_capacity} = icmp ult i64 {length}, {capacity}"
        );
        let fast = self.temp();
        let _ = writeln!(self.output, "  {fast} = and i1 {is_unique}, {has_capacity}");
        let fast_label = self.label("array.append.in_place");
        let grow_label = self.label("array.append.grow");
        let join_label = self.label("array.append.done");
        let _ = writeln!(
            self.output,
            "  br i1 {fast}, label %{fast_label}, label %{grow_label}"
        );
        self.terminated = true;

        self.start_block(&fast_label);
        let fast_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {fast_slot} = getelementptr {element_llvm}, ptr {old_data}, i64 {length}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {}, ptr {fast_slot}",
            value.operand
        );
        let fast_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{join_label}");
        self.terminated = true;

        self.start_block(&grow_label);
        let max_half = self.temp();
        let _ = writeln!(self.output, "  {max_half} = udiv i64 {max_capacity}, 2");
        let can_double = self.temp();
        let _ = writeln!(
            self.output,
            "  {can_double} = icmp ule i64 {capacity}, {max_half}"
        );
        let doubled_capacity = self.temp();
        let _ = writeln!(self.output, "  {doubled_capacity} = mul i64 {capacity}, 2");
        let grown_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {grown_capacity} = select i1 {can_double}, i64 {doubled_capacity}, i64 {max_capacity}"
        );
        let has_initial_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_initial_capacity} = icmp uge i64 {max_capacity}, 4"
        );
        let initial_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {initial_capacity} = select i1 {has_initial_capacity}, i64 4, i64 {max_capacity}"
        );
        let capacity_is_zero = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_is_zero} = icmp eq i64 {capacity}, 0"
        );
        let first_or_grown = self.temp();
        let _ = writeln!(
            self.output,
            "  {first_or_grown} = select i1 {capacity_is_zero}, i64 {initial_capacity}, i64 {grown_capacity}"
        );
        let new_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_capacity} = select i1 {has_capacity}, i64 {capacity}, i64 {first_or_grown}"
        );
        let allocation_bytes = self.checked_allocation_size(&new_capacity, &stride, "array.append");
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
        let allocation_error = self.label("array.append.allocation.error");
        let allocation_ok = self.label("array.append.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{allocation_error}, label %{allocation_ok}"
        );
        self.terminated = true;
        self.start_block(&allocation_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&allocation_ok);
        let _ = writeln!(self.output, "  store i64 1, ptr {new_header}");
        let new_capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_capacity_slot} = getelementptr i8, ptr {new_header}, i64 8"
        );
        let _ = writeln!(
            self.output,
            "  store i64 {new_capacity}, ptr {new_capacity_slot}"
        );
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

        let copy_loop = self.label("array.append.copy.loop");
        let copy_body = self.label("array.append.copy.element");
        let copy_retain = self.label("array.append.copy.retain");
        let copy_advance = self.label("array.append.copy.advance");
        let copy_backedge = self.label("array.append.copy.backedge");
        let copy_done = self.label("array.append.copy.done");
        let copy_index = self.temp();
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_loop);
        let copied = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied} = phi i64 [ 0, %{allocation_ok} ], [ {copy_index}, %{copy_backedge} ]"
        );
        let copy_finished = self.temp();
        let _ = writeln!(
            self.output,
            "  {copy_finished} = icmp uge i64 {copied}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {copy_finished}, label %{copy_done}, label %{copy_body}"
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
            let shared = self.temp();
            let _ = writeln!(self.output, "  {shared} = icmp ugt i64 {references}, 1");
            let _ = writeln!(
                self.output,
                "  br i1 {shared}, label %{copy_retain}, label %{copy_advance}"
            );
            self.terminated = true;
            self.start_block(&copy_retain);
            let _ = writeln!(self.output, "  call void {retain}(ptr {destination_slot})");
            let _ = writeln!(self.output, "  br label %{copy_advance}");
            self.terminated = true;
            self.start_block(&copy_advance);
        }
        let _ = writeln!(self.output, "  {copy_index} = add i64 {copied}, 1");
        let _ = writeln!(self.output, "  br label %{copy_backedge}");
        self.terminated = true;
        self.start_block(&copy_backedge);
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_done);
        let stride_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {stride_value} = ptrtoint ptr {stride_end} to i64"
        );
        let dropper = self
            .module
            .drop_glue_for(&element_type)
            .unwrap_or_else(|| "null".to_owned());
        let transfer_dropper = self.temp();
        let _ = writeln!(
            self.output,
            "  {transfer_dropper} = select i1 {is_unique}, ptr null, ptr {dropper}"
        );
        let _ = writeln!(
            self.output,
            "  call void @ashe_array_release(ptr {old_data}, i64 {length}, i64 {stride_value}, ptr {transfer_dropper})"
        );
        let grow_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{join_label}");
        self.terminated = true;

        self.start_block(&join_label);
        let mutable_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {mutable_data} = phi ptr [ {old_data}, %{fast_end} ], [ {new_data}, %{grow_end} ]"
        );
        let appended_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {appended_slot} = getelementptr {element_llvm}, ptr {mutable_data}, i64 {length}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {}, ptr {appended_slot}",
            value.operand
        );
        let with_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {with_data} = insertvalue {array_llvm} {old_array}, ptr {mutable_data}, 0"
        );
        let updated_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {updated_array} = insertvalue {array_llvm} {with_data}, i64 {new_length}, 1"
        );
        let _ = writeln!(
            self.output,
            "  store {array_llvm} {updated_array}, ptr {}",
            local.pointer
        );
        self.transfer_temporary(value_temporary);
        self.finish_temporary_cleanup_scope();
        Value {
            type_: Type::Unit,
            operand: String::new(),
        }
    }
}
