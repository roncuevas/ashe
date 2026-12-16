use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn array_literal(
        &mut self,
        expression: &Expression,
        elements: &[Expression],
    ) -> Value {
        let Type::Array(element_type) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("array literal has no element type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        };
        let element_llvm = llvm_type(element_type).expect("validated array element type");
        if !elements.is_empty()
            && let Err(error) = self.module.validate_array_element_layout(element_type)
        {
            self.report(error, expression.span);
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        }
        // Evaluate children first so an error cannot expose an array buffer with
        // uninitialized elements to its recursive drop glue.
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut values = Vec::with_capacity(elements.len());
        for element in elements {
            let value = self.expression(element);
            self.track_owned_temporary(element, &value);
            values.push(value);
        }
        self.module.uses_heap_allocations = true;
        let allocation_bytes = if elements.is_empty() {
            "16".to_owned()
        } else {
            let end = self.temp();
            let _ = writeln!(
                self.output,
                "  {end} = getelementptr {element_llvm}, ptr null, i64 1"
            );
            let stride = self.temp();
            let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {end} to i64");
            self.checked_allocation_size(&elements.len().to_string(), &stride, "array.literal")
        };
        let header = self.temp();
        let _ = writeln!(
            self.output,
            "  {header} = call ptr @malloc(i64 {allocation_bytes})"
        );
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {header}, null"
        );
        let failure_label = self.label("array.allocation.failed");
        let success_label = self.label("array.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success_label);
        let storage = self.temp();
        let _ = writeln!(self.output, "  store i64 1, ptr {header}");
        let capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_slot} = getelementptr i8, ptr {header}, i64 8"
        );
        let _ = writeln!(
            self.output,
            "  store i64 {}, ptr {capacity_slot}",
            elements.len()
        );
        let _ = writeln!(
            self.output,
            "  {storage} = getelementptr i8, ptr {header}, i64 16"
        );
        let _ = writeln!(
            self.output,
            "  call void @ashe_track_allocation(ptr {header})"
        );
        for (index, (element, value)) in elements.iter().zip(&values).enumerate() {
            if value.type_ != **element_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(value.type_.clone()),
                    element.span,
                );
                continue;
            }
            let slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {slot} = getelementptr {element_llvm}, ptr {storage}, i64 {index}"
            );
            let _ = writeln!(
                self.output,
                "  store {element_llvm} {}, ptr {slot}",
                value.operand
            );
        }
        let aggregate_type = llvm_type(&expression.type_).expect("array has LLVM representation");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = insertvalue {aggregate_type} poison, ptr {storage}, 0"
        );
        let aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {aggregate_type} {pointer}, i64 {}, 1",
            elements.len()
        );
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn checked_allocation_size(
        &mut self,
        count: &str,
        stride: &str,
        prefix: &str,
    ) -> String {
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = call {{ i64, i1 }} @llvm.umul.with.overflow.i64(i64 {count}, i64 {stride})"
        );
        let payload_bytes = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload_bytes} = extractvalue {{ i64, i1 }} {payload}, 0"
        );
        let multiplication_overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {multiplication_overflow} = extractvalue {{ i64, i1 }} {payload}, 1"
        );
        let multiplication_error = self.label(&format!("{prefix}.size.multiplication.overflow"));
        let multiplication_ok = self.label(&format!("{prefix}.size.multiplication.ok"));
        let _ = writeln!(
            self.output,
            "  br i1 {multiplication_overflow}, label %{multiplication_error}, label %{multiplication_ok}"
        );
        self.terminated = true;
        self.start_block(&multiplication_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&multiplication_ok);

        let allocation_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_size} = call {{ i64, i1 }} @llvm.uadd.with.overflow.i64(i64 {payload_bytes}, i64 16)"
        );
        let allocation_bytes = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_bytes} = extractvalue {{ i64, i1 }} {allocation_size}, 0"
        );
        let addition_overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {addition_overflow} = extractvalue {{ i64, i1 }} {allocation_size}, 1"
        );
        let too_large = self.temp();
        let _ = writeln!(
            self.output,
            "  {too_large} = icmp ugt i64 {allocation_bytes}, 9223372036854775807"
        );
        let invalid_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {invalid_size} = or i1 {addition_overflow}, {too_large}"
        );
        let addition_error = self.label(&format!("{prefix}.size.header.overflow"));
        let addition_ok = self.label(&format!("{prefix}.size.header.ok"));
        let _ = writeln!(
            self.output,
            "  br i1 {invalid_size}, label %{addition_error}, label %{addition_ok}"
        );
        self.terminated = true;
        self.start_block(&addition_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&addition_ok);
        allocation_bytes
    }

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

        self.temporary_cleanup_scopes.push(Vec::new());
        let value = self.expression(value_expression);
        let Some(value) = self.coerce(value, &element_type, expression.span) else {
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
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
        self.module.uses_heap_allocations = true;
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
        let _ = writeln!(
            self.output,
            "  call void @ashe_track_allocation(ptr {new_header})"
        );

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
        if let Some(retain) = self.module.retain_glue_for(&element_type) {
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
        self.finish_temporary_cleanup_scope();
        Value {
            type_: Type::Unit,
            operand: String::new(),
        }
    }

    pub(super) fn retain_owned_value(&mut self, type_: &Type, operand: &str) {
        let Some(llvm_type) = llvm_type(type_) else {
            return;
        };
        let storage = self.stack_slot(&llvm_type);
        let _ = writeln!(self.output, "  store {llvm_type} {operand}, ptr {storage}");
        self.retain_owned_value_at(type_, &storage);
    }

    pub(super) fn retain_owned_value_at(&mut self, type_: &Type, storage: &str) {
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                let string = self.temp();
                let _ = writeln!(self.output, "  {string} = load ptr, ptr {storage}");
                let _ = writeln!(self.output, "  call void @ashe_string_retain(ptr {string})");
            }
            Type::Array(_) => {
                let data_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {data_slot} = getelementptr {{ ptr, i64 }}, ptr {storage}, i32 0, i32 0"
                );
                let data = self.temp();
                let _ = writeln!(self.output, "  {data} = load ptr, ptr {data_slot}");
                let _ = writeln!(self.output, "  call void @ashe_array_retain(ptr {data})");
            }
            Type::Optional(inner) => {
                let optional_type = llvm_type(type_).expect("optional has LLVM type");
                let flag_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {flag_slot} = getelementptr {optional_type}, ptr {storage}, i32 0, i32 0"
                );
                let flag = self.temp();
                let _ = writeln!(self.output, "  {flag} = load i1, ptr {flag_slot}");
                let some_label = self.label("retain.optional.some");
                let merge_label = self.label("retain.optional.end");
                let _ = writeln!(
                    self.output,
                    "  br i1 {flag}, label %{some_label}, label %{merge_label}"
                );
                self.terminated = true;
                self.start_block(&some_label);
                let payload_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {payload_slot} = getelementptr {optional_type}, ptr {storage}, i32 0, i32 1"
                );
                self.retain_owned_value_at(inner, &payload_slot);
                if !self.terminated {
                    let _ = writeln!(self.output, "  br label %{merge_label}");
                    self.terminated = true;
                }
                self.start_block(&merge_label);
            }
            Type::Tuple(elements) => {
                let aggregate_type = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    let field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {field} = getelementptr {aggregate_type}, ptr {storage}, i32 0, i32 {index}"
                    );
                    self.retain_owned_value_at(element_type, &field);
                }
            }
            Type::Struct(name) => {
                let Some(structure) = self.module.structs.get(name).cloned() else {
                    return;
                };
                for (index, field_type) in structure.fields.iter().enumerate() {
                    let field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {field} = getelementptr %ashe.struct.{name}, ptr {storage}, i32 0, i32 {index}"
                    );
                    self.retain_owned_value_at(&field_type.type_, &field);
                }
            }
            Type::Enum(name) => {
                let Some(enum_) = self.module.enums.get(name).cloned() else {
                    return;
                };
                let tag_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {tag_slot} = getelementptr %ashe.enum.{name}, ptr {storage}, i32 0, i32 0"
                );
                let tag = self.temp();
                let _ = writeln!(self.output, "  {tag} = load i32, ptr {tag_slot}");
                let merge_label = self.label("retain.enum.end");
                let cases = enum_
                    .cases
                    .iter()
                    .enumerate()
                    .map(|(index, _)| {
                        format!("i32 {index}, label %{}", self.label("retain.enum.case"))
                    })
                    .collect::<Vec<_>>();
                let case_labels = cases
                    .iter()
                    .map(|case| {
                        case.split_once("label %")
                            .expect("generated switch case has a label")
                            .1
                            .to_owned()
                    })
                    .collect::<Vec<_>>();
                let _ = writeln!(
                    self.output,
                    "  switch i32 {tag}, label %{merge_label} [ {} ]",
                    cases.join(" ")
                );
                self.terminated = true;
                for (case_index, (case, label)) in enum_.cases.iter().zip(case_labels).enumerate() {
                    self.start_block(&label);
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        let payload_slot = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {payload_slot} = getelementptr %ashe.enum.{name}, ptr {storage}, i32 0, i32 1, i32 {case_index}, i32 {payload_index}"
                        );
                        self.retain_owned_value_at(payload_type, &payload_slot);
                    }
                    if !self.terminated {
                        let _ = writeln!(self.output, "  br label %{merge_label}");
                        self.terminated = true;
                    }
                }
                self.start_block(&merge_label);
            }
            Type::Int
            | Type::Float64
            | Type::Bool
            | Type::Char
            | Type::Unit
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::TypeParameter(_) => {}
        }
    }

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
        if index_expression.type_ != Type::Int {
            self.report(
                CodegenErrorKind::UnsupportedExpression("checkedAt index must be Int"),
                index_expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }

        self.temporary_cleanup_scopes.push(Vec::new());
        let array = self.expression(array_expression);
        self.track_owned_temporary(array_expression, &array);
        let index = self.expression(index_expression);
        self.finish_temporary_cleanup_scope();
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
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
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
}
