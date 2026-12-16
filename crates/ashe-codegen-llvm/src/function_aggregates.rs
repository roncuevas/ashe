use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn enum_case(
        &mut self,
        expression: &Expression,
        tag: u32,
        payloads: &[Expression],
    ) -> Value {
        let Type::Enum(enum_name) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("enum case has a non-enum type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let Some(case) = self
            .module
            .enums
            .get(enum_name)
            .and_then(|enum_| enum_.cases.get(tag as usize))
            .cloned()
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("unknown enum case tag"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if payloads.len() != case.payload_types.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("enum payload arity mismatch"),
                expression.span,
            );
        }
        self.temporary_cleanup_scopes.push(Vec::new());
        let enum_type = llvm_type(&expression.type_).expect("enum type has LLVM representation");
        let mut aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {enum_type} undef, i32 {tag}, 0"
        );
        for (index, (payload, expected_type)) in
            payloads.iter().zip(&case.payload_types).enumerate()
        {
            let payload_value = self.expression(payload);
            self.track_owned_temporary(payload, &payload_value);
            if payload_value.type_ != *expected_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(payload_value.type_),
                    payload.span,
                );
                continue;
            }
            let Some(payload_llvm_type) = llvm_type(expected_type) else {
                self.report(
                    CodegenErrorKind::UnsupportedType(expected_type.clone()),
                    payload.span,
                );
                continue;
            };
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {enum_type} {aggregate}, {payload_llvm_type} {}, 1, {}, {index}",
                payload_value.operand, tag
            );
            aggregate = next;
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn tuple_literal(
        &mut self,
        expression: &Expression,
        elements: &[Expression],
    ) -> Value {
        let Type::Tuple(element_types) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has no tuple type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if element_types.len() != elements.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has an invalid arity"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let aggregate_type = llvm_type(&expression.type_).expect("tuple has an LLVM type");
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut aggregate = "poison".to_owned();
        for (index, (element, element_type)) in elements.iter().zip(element_types).enumerate() {
            let value = self.expression(element);
            self.track_owned_temporary(element, &value);
            if &value.type_ != element_type {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), element.span);
                continue;
            }
            let next = self.temp();
            let element_llvm_type = llvm_type(element_type).expect("tuple element has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {element_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn assign_aggregate_member(
        &mut self,
        binding: &str,
        path: &[String],
        value: Value,
        drops: &[DropBinding],
        span: Span,
    ) {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "aggregate assignment binding is unavailable",
                ),
                span,
            );
            return;
        };
        let Some(target_type) =
            aggregate_member_path_type(&self.module.structs, &local.type_, path)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return;
        };
        let Some(value) = self.coerce(value, &target_type, span) else {
            return;
        };
        if value.type_ != target_type {
            self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
            return;
        }
        for drop in drops {
            self.emit_drop_binding(drop);
        }

        let root_type = llvm_type(&local.type_).expect("local aggregate has LLVM type");
        let old_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_value} = load {root_type}, ptr {}",
            local.pointer
        );
        let Some(updated) =
            self.replace_aggregate_path(&local.type_, &old_value, path, &value, span)
        else {
            return;
        };
        let _ = writeln!(
            self.output,
            "  store {root_type} {updated}, ptr {}",
            local.pointer
        );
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

        self.temporary_cleanup_scopes.push(Vec::new());
        let index_value = self.expression(index);
        let replacement_value = self.expression(replacement);
        self.track_owned_temporary(replacement, &replacement_value);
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
        self.module.uses_heap_allocations = true;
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
        let _ = writeln!(
            self.output,
            "  call void @ashe_track_allocation(ptr {new_header})"
        );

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
        if let Some(retain) = self.module.retain_glue_for(&element_type) {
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
        self.finish_temporary_cleanup_scope();
    }

    pub(super) fn replace_aggregate_path(
        &mut self,
        aggregate_type: &Type,
        aggregate: &str,
        path: &[String],
        replacement: &Value,
        span: Span,
    ) -> Option<String> {
        let Some((member, remaining)) = path.split_first() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return None;
        };
        let Some((index, member_type)) =
            aggregate_member(&self.module.structs, aggregate_type, member)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return None;
        };
        let llvm_aggregate_type = llvm_type(aggregate_type).expect("aggregate has LLVM type");
        if remaining.is_empty() {
            if replacement.type_ != member_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(replacement.type_.clone()),
                    span,
                );
                return None;
            }
            let next = self.temp();
            let member_llvm_type = llvm_type(&member_type).expect("aggregate member has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {llvm_aggregate_type} {aggregate}, {member_llvm_type} {}, {index}",
                replacement.operand
            );
            return Some(next);
        }

        let child = self.temp();
        let _ = writeln!(
            self.output,
            "  {child} = extractvalue {llvm_aggregate_type} {aggregate}, {index}"
        );
        let updated_child =
            self.replace_aggregate_path(&member_type, &child, remaining, replacement, span)?;
        let next = self.temp();
        let member_llvm_type =
            llvm_type(&member_type).expect("nested aggregate member has LLVM type");
        let _ = writeln!(
            self.output,
            "  {next} = insertvalue {llvm_aggregate_type} {aggregate}, {member_llvm_type} {updated_child}, {index}"
        );
        Some(next)
    }

    pub(super) fn struct_literal(
        &mut self,
        expression: &Expression,
        name: &str,
        values: &[(String, Expression)],
    ) -> Value {
        let Some(structure) = self.module.structs.get(name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("struct type is unavailable"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let aggregate_type = llvm_type(&expression.type_).expect("struct literal has LLVM type");
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut evaluated = Vec::with_capacity(values.len());
        for (field_name, source) in values {
            let value = self.expression(source);
            let field_type = structure
                .fields
                .iter()
                .find(|field| field.name == *field_name)
                .map(|field| field.type_.clone())
                .expect("semantic analysis validated struct field names");
            let Some(value) = self.coerce(value, &field_type, source.span) else {
                self.finish_temporary_cleanup_scope();
                return Value {
                    type_: expression.type_.clone(),
                    operand: "poison".to_owned(),
                };
            };
            self.track_owned_temporary(source, &value);
            evaluated.push((field_name, value));
        }
        let mut aggregate = "poison".to_owned();
        for (index, field) in structure.fields.iter().enumerate() {
            let Some((_, value)) = evaluated
                .iter()
                .find(|(field_name, _)| **field_name == field.name)
            else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("struct field value is unavailable"),
                    expression.span,
                );
                continue;
            };
            if value.type_ != field.type_ {
                self.report(
                    CodegenErrorKind::UnsupportedType(value.type_.clone()),
                    expression.span,
                );
                continue;
            }
            let next = self.temp();
            let field_llvm_type = llvm_type(&field.type_).expect("validated struct field type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {field_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn subscript(
        &mut self,
        expression: &Expression,
        target: &Expression,
        index: &Expression,
    ) -> Value {
        self.temporary_cleanup_scopes.push(Vec::new());
        let array = self.expression(target);
        self.track_owned_temporary(target, &array);
        let subscript = self.expression(index);
        let Type::Array(element_type) = &array.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("subscript target is not an array"),
                target.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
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
        if target.ownership == ValueOwnership::Owned
            && self.module.contains_owned_storage(element_type)
        {
            self.retain_owned_value(element_type, &value);
        }
        let owned_array_temporaries = self
            .temporary_cleanup_scopes
            .pop()
            .expect("subscript cleanup scope was pushed");
        for temporary in owned_array_temporaries.iter().rev() {
            self.emit_drop_value(temporary);
        }
        Value {
            type_: (**element_type).clone(),
            operand: value,
        }
    }
}
