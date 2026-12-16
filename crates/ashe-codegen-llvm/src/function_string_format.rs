use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn enum_string_value(
        &mut self,
        enum_value: String,
        enum_name: &str,
        span: Span,
    ) -> Option<StringValue> {
        let Some(enum_) = self.module.enums.get(enum_name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedType(Type::Enum(enum_name.to_owned())),
                span,
            );
            return None;
        };
        let enum_type = llvm_type(&Type::Enum(enum_name.to_owned()))?;
        let tag = self.temp();
        let _ = writeln!(
            self.output,
            "  {tag} = extractvalue {enum_type} {enum_value}, 0"
        );
        let cases = enum_.cases;
        if cases.iter().all(|case| case.payload_types.is_empty()) {
            let labels = cases
                .iter()
                .map(|_| self.label("enum.format.case"))
                .collect::<Vec<_>>();
            let invalid = self.label("enum.format.invalid");
            let merge = self.label("enum.format.end");
            let _ = write!(self.output, "  switch i32 {tag}, label %{invalid} [");
            for (index, label) in labels.iter().enumerate() {
                let _ = write!(self.output, " i32 {index}, label %{label}");
            }
            self.output.push_str(" ]\n");
            self.terminated = true;
            let strings = cases
                .iter()
                .map(|case| self.module.string_pointer(&case.name))
                .collect::<Vec<_>>();
            for label in &labels {
                self.start_block(label);
                let _ = writeln!(self.output, "  br label %{merge}");
                self.terminated = true;
            }
            self.start_block(&invalid);
            self.output.push_str("  unreachable\n");
            self.terminated = true;
            self.start_block(&merge);
            let result = self.temp();
            let incoming = labels
                .iter()
                .zip(strings)
                .map(|(label, string)| format!("[ {string}, %{label} ]"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(self.output, "  {result} = phi ptr {incoming}");
            return Some(StringValue {
                operand: result,
                owned: false,
            });
        }

        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.enum");
        let labels = cases
            .iter()
            .map(|_| self.label("enum.format.case"))
            .collect::<Vec<_>>();
        let invalid = self.label("enum.format.invalid");
        let merge = self.label("enum.format.end");
        let _ = write!(self.output, "  switch i32 {tag}, label %{invalid} [");
        for (index, label) in labels.iter().enumerate() {
            let _ = write!(self.output, " i32 {index}, label %{label}");
        }
        self.output.push_str(" ]\n");
        self.terminated = true;
        for (case_index, (case, label)) in cases.iter().zip(&labels).enumerate() {
            self.start_block(label);
            let case_name = self.module.string_pointer(&case.name);
            self.emit_stream_write(&stream, &case_name);
            if !case.payload_types.is_empty() {
                let opening = self.module.string_pointer("(");
                self.emit_stream_write(&stream, &opening);
                for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                    if payload_index > 0 {
                        let separator = self.module.string_pointer(", ");
                        self.emit_stream_write(&stream, &separator);
                    }
                    let payload = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {payload} = extractvalue {enum_type} {enum_value}, 1, {case_index}, {payload_index}"
                    );
                    let payload_string = self.string_value(
                        Value {
                            type_: payload_type.clone(),
                            operand: payload,
                        },
                        span,
                    )?;
                    self.emit_stream_write(&stream, &payload_string.operand);
                    self.release_string_value(&payload_string);
                }
                let closing = self.module.string_pointer(")");
                self.emit_stream_write(&stream, &closing);
            }
            let _ = writeln!(self.output, "  br label %{merge}");
            self.terminated = true;
        }
        self.start_block(&invalid);
        self.output.push_str("  unreachable\n");
        self.terminated = true;
        self.start_block(&merge);
        let result = self.finish_string_stream(&stream, &buffer_slot, &size_slot);
        Some(StringValue {
            operand: result,
            owned: true,
        })
    }

    pub(super) fn tuple_string_value(
        &mut self,
        tuple: String,
        element_types: &[Type],
        span: Span,
    ) -> Option<StringValue> {
        let tuple_type = Type::Tuple(element_types.to_vec());
        let llvm_tuple_type = llvm_type(&tuple_type).expect("tuple has an LLVM representation");
        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.tuple");
        let opening = self.module.string_pointer("(");
        self.emit_stream_write(&stream, &opening);
        for (index, element_type) in element_types.iter().enumerate() {
            if index > 0 {
                let separator = self.module.string_pointer(", ");
                self.emit_stream_write(&stream, &separator);
            }
            let element = self.temp();
            let _ = writeln!(
                self.output,
                "  {element} = extractvalue {llvm_tuple_type} {tuple}, {index}"
            );
            let string = self.string_value(
                Value {
                    type_: element_type.clone(),
                    operand: element,
                },
                span,
            )?;
            self.emit_stream_write(&stream, &string.operand);
            self.release_string_value(&string);
        }
        let closing = self.module.string_pointer(")");
        self.emit_stream_write(&stream, &closing);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    pub(super) fn struct_string_value(
        &mut self,
        struct_value: String,
        struct_name: &str,
        span: Span,
    ) -> Option<StringValue> {
        let Some(structure) = self.module.structs.get(struct_name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedType(Type::Struct(struct_name.to_owned())),
                span,
            );
            return None;
        };
        let structure_type = Type::Struct(struct_name.to_owned());
        let llvm_struct_type = llvm_type(&structure_type).expect("struct has an LLVM type");
        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.struct");
        let name = self.module.string_pointer(struct_name);
        self.emit_stream_write(&stream, &name);
        let opening = self.module.string_pointer("(");
        self.emit_stream_write(&stream, &opening);
        for (index, field) in structure.fields.iter().enumerate() {
            if index > 0 {
                let separator = self.module.string_pointer(", ");
                self.emit_stream_write(&stream, &separator);
            }
            let label = self.module.string_pointer(&format!("{}: ", field.name));
            self.emit_stream_write(&stream, &label);
            let value = self.temp();
            let _ = writeln!(
                self.output,
                "  {value} = extractvalue {llvm_struct_type} {struct_value}, {index}"
            );
            let field_string = self.string_value(
                Value {
                    type_: field.type_.clone(),
                    operand: value,
                },
                span,
            )?;
            self.emit_stream_write(&stream, &field_string.operand);
            self.release_string_value(&field_string);
        }
        let closing = self.module.string_pointer(")");
        self.emit_stream_write(&stream, &closing);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    pub(super) fn open_string_stream(&mut self, prefix: &str) -> (String, String, String) {
        self.module.uses_array_streams = true;
        self.module.uses_heap_allocations = true;
        let buffer_slot = self.stack_slot("ptr");
        let size_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store ptr null, ptr {buffer_slot}");
        let _ = writeln!(self.output, "  store i64 0, ptr {size_slot}");
        let stream = self.temp();
        let _ = writeln!(
            self.output,
            "  {stream} = call ptr @open_memstream(ptr {buffer_slot}, ptr {size_slot})"
        );
        let stream_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {stream_failed} = icmp eq ptr {stream}, null"
        );
        let open_failed = self.label(&format!("{prefix}.stream.failed"));
        let opened = self.label(&format!("{prefix}.stream.opened"));
        let _ = writeln!(
            self.output,
            "  br i1 {stream_failed}, label %{open_failed}, label %{opened}"
        );
        self.terminated = true;
        self.start_block(&open_failed);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&opened);
        (stream, buffer_slot, size_slot)
    }

    pub(super) fn finish_string_stream(
        &mut self,
        stream: &str,
        buffer_slot: &str,
        size_slot: &str,
    ) -> String {
        let close_status = self.temp();
        let _ = writeln!(
            self.output,
            "  {close_status} = call i32 @fclose(ptr {stream})"
        );
        let close_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {close_failed} = icmp ne i32 {close_status}, 0"
        );
        let close_failure = self.label("interpolation.stream.close.failed");
        let closed = self.label("interpolation.stream.closed");
        let _ = writeln!(
            self.output,
            "  br i1 {close_failed}, label %{close_failure}, label %{closed}"
        );
        self.terminated = true;
        self.start_block(&close_failure);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&closed);
        let buffer = self.temp();
        let _ = writeln!(self.output, "  {buffer} = load ptr, ptr {buffer_slot}");
        let length = self.temp();
        let _ = writeln!(self.output, "  {length} = load i64, ptr {size_slot}");
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_make_string(ptr {buffer}, i64 {length})"
        );
        descriptor
    }

    pub(super) fn array_string_value(
        &mut self,
        array: String,
        element_type: &Type,
        span: Span,
    ) -> Option<StringValue> {
        let array_type = Type::Array(Box::new(element_type.clone()));
        let llvm_array_type = llvm_type(&array_type).expect("array has an LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {llvm_array_type} {array}, 0"
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {llvm_array_type} {array}, 1"
        );

        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.array");
        let opening = self.module.string_pointer("[");
        self.emit_stream_write(&stream, &opening);

        let preheader = self.current_label.clone();
        let condition_label = self.label("interpolation.array.condition");
        let body_label = self.label("interpolation.array.body");
        let end_label = self.label("interpolation.array.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let index = self.temp();
        let phi_insertion = self.output.len();
        let has_element = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_element} = icmp ult i64 {index}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {has_element}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let element_llvm_type = llvm_type(element_type).expect("array element has LLVM type");
        let element_pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_pointer} = getelementptr {element_llvm_type}, ptr {data}, i64 {index}"
        );
        let element_operand = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_operand} = load {element_llvm_type}, ptr {element_pointer}"
        );
        let element = self.string_value(
            Value {
                type_: element_type.clone(),
                operand: element_operand,
            },
            span,
        )?;
        let first_element = self.temp();
        let _ = writeln!(self.output, "  {first_element} = icmp eq i64 {index}, 0");
        let separator = self.temp();
        let empty = self.module.string_pointer("");
        let comma = self.module.string_pointer(", ");
        let _ = writeln!(
            self.output,
            "  {separator} = select i1 {first_element}, ptr {empty}, ptr {comma}"
        );
        self.emit_stream_write(&stream, &separator);
        self.emit_stream_write(&stream, &element.operand);
        self.release_string_value(&element);
        let index_next = self.temp();
        let _ = writeln!(self.output, "  {index_next} = add i64 {index}, 1");
        let body_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        let phis =
            format!("  {index} = phi i64 [ 0, %{preheader} ], [ {index_next}, %{body_end} ]\n");
        self.output.insert_str(phi_insertion, &phis);

        self.start_block(&end_label);
        let closing = self.module.string_pointer("]");
        self.emit_stream_write(&stream, &closing);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    pub(super) fn emit_stream_write(&mut self, stream: &str, string: &str) {
        let status = self.temp();
        let _ = writeln!(
            self.output,
            "  {status} = call i32 @ashe_write_string(ptr {string}, ptr {stream})"
        );
        let failed = self.temp();
        let _ = writeln!(self.output, "  {failed} = icmp slt i32 {status}, 0");
        let failure = self.label("interpolation.stream.write.failed");
        let success = self.label("interpolation.stream.write.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure}, label %{success}"
        );
        self.terminated = true;
        self.start_block(&failure);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success);
    }

    pub(super) fn optional_string_value(
        &mut self,
        optional: String,
        inner: &Type,
        span: Span,
    ) -> Option<StringValue> {
        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.optional");
        let optional_type = Type::Optional(Box::new(inner.clone()));
        let llvm_optional = llvm_type(&optional_type).expect("optional value has LLVM type");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {llvm_optional} {optional}, 0"
        );
        let some_label = self.label("interpolation.some");
        let none_label = self.label("interpolation.none");
        let merge_label = self.label("interpolation.optional.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;
        self.start_block(&some_label);
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {llvm_optional} {optional}, 1"
        );
        let some = self.string_value(
            Value {
                type_: inner.clone(),
                operand: payload,
            },
            span,
        )?;
        self.emit_stream_write(&stream, &some.operand);
        self.release_string_value(&some);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        self.start_block(&none_label);
        let nil = self.module.string_pointer("nil");
        self.emit_stream_write(&stream, &nil);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        self.start_block(&merge_label);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    pub(super) fn emit_asprintf(&mut self, format: &str, arguments: &[(String, String)]) -> String {
        self.module.uses_heap_allocations = true;
        let format_pointer = self.module.c_string_pointer(format);
        let output_slot = self.stack_slot("ptr");
        let status = self.temp();
        let arguments = arguments
            .iter()
            .map(|(type_, operand)| format!("{type_} {operand}"))
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if arguments.is_empty() {
            String::new()
        } else {
            format!(", {arguments}")
        };
        let _ = writeln!(
            self.output,
            "  {status} = call i32 (ptr, ptr, ...) @asprintf(ptr {output_slot}, ptr {format_pointer}{suffix})"
        );
        let failed = self.temp();
        let _ = writeln!(self.output, "  {failed} = icmp slt i32 {status}, 0");
        let failure_label = self.label("string.allocation.failed");
        let success_label = self.label("string.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success_label);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = load ptr, ptr {output_slot}");
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_wrap_c_string(ptr {result})"
        );
        let _ = writeln!(self.output, "  call void @free(ptr {result})");
        descriptor
    }

    pub(super) fn emit_printf(&mut self, format: &str, type_: &str, operand: &str) {
        let format_pointer = self.module.c_string_pointer(format);
        let _ = writeln!(
            self.output,
            "  call i32 (ptr, ...) @printf(ptr {format_pointer}, {type_} {operand})"
        );
    }

    pub(super) fn boolean_string_pointer(&mut self, value: &str) -> String {
        let true_pointer = self.module.string_pointer("true");
        let false_pointer = self.module.string_pointer("false");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = select i1 {value}, ptr {true_pointer}, ptr {false_pointer}"
        );
        pointer
    }
}
