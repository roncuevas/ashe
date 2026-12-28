use super::*;
use ashe_ir::IntegerKind;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    /// Converts a `Float64` to Ashe's textual form through the private Ryu-backed
    /// runtime function (docs/FLOAT64_TEXT_FORMAT.md). The returned pointer
    /// refers to a thread-local buffer and is valid until the next conversion.
    fn float64_text_pointer(&mut self, operand: String) -> String {
        self.module.uses_float64_text = true;
        let text = self.temp();
        let _ = writeln!(
            self.output,
            "  {text} = call ptr @ashe_float64_text(double {operand})"
        );
        text
    }

    /// Converts a `Float32` to Ashe's textual form through the binary32 runtime
    /// function. It shares the layout of `Float64` and uses shortest digits for
    /// binary32; it never widens the value to `Float64` first.
    fn float32_text_pointer(&mut self, operand: String) -> String {
        self.module.uses_float32_text = true;
        let text = self.temp();
        let _ = writeln!(
            self.output,
            "  {text} = call ptr @ashe_float32_text(float {operand})"
        );
        text
    }

    pub(super) fn string_data(&mut self, descriptor: &str) -> String {
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = call ptr @ashe_string_data(ptr {descriptor})"
        );
        data
    }

    pub(super) fn write_string(&mut self, descriptor: &str, stream: &str) {
        if stream == "@stdout" {
            let _ = writeln!(
                self.output,
                "  call void @ashe_print_string(ptr {descriptor})"
            );
        } else {
            let status = self.temp();
            let _ = writeln!(
                self.output,
                "  {status} = call i32 @ashe_write_string(ptr {descriptor}, ptr {stream})"
            );
        }
    }

    pub(super) fn emit_print(&mut self, argument: &Expression, span: Span) {
        let value = self.expression(argument);
        if matches!(value.type_, Type::String | Type::Error | Type::BoundsError) {
            self.write_string(&value.operand, "@stdout");
            let newline = self.module.string_pointer("\n");
            self.write_string(&newline, "@stdout");
            self.drop_owned_expression_value(argument, &value);
            return;
        }
        if matches!(
            &value.type_,
            Type::Array(_) | Type::Tuple(_) | Type::Optional(_) | Type::Enum(_) | Type::Struct(_)
        ) {
            if let Some(string) = self.string_value(value.clone(), span) {
                self.write_string(&string.operand, "@stdout");
                let newline = self.module.string_pointer("\n");
                self.write_string(&newline, "@stdout");
                self.release_string_value(&string);
            }
            self.drop_owned_expression_value(argument, &value);
            return;
        }
        let (format, ty, operand) = match value.type_ {
            Type::String
            | Type::OverflowError
            | Type::DivisionError
            | Type::BoundsError
            | Type::Error => ("%s\n", "ptr", value.operand),
            Type::Integer(kind) => {
                let operand = self.widen_integer_for_printf(kind, value.operand);
                (printf_integer_format(kind, true), "i64", operand)
            }
            Type::Float32 => {
                let text = self.float32_text_pointer(value.operand);
                ("%s\n", "ptr", text)
            }
            Type::Float64 => {
                let text = self.float64_text_pointer(value.operand);
                ("%s\n", "ptr", text)
            }
            Type::Bool => {
                let string = self.boolean_string_pointer(&value.operand);
                self.write_string(&string, "@stdout");
                let newline = self.module.string_pointer("\n");
                self.write_string(&newline, "@stdout");
                return;
            }
            Type::Char => {
                let _ = writeln!(
                    self.output,
                    "  call void @ashe_print_char(i32 {})",
                    value.operand
                );
                let newline = self.module.string_pointer("\n");
                self.write_string(&newline, "@stdout");
                return;
            }
            _ => {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
                return;
            }
        };
        let format_pointer = self.module.c_string_pointer(format);
        let _ = writeln!(
            self.output,
            "  call i32 (ptr, ...) @printf(ptr {format_pointer}, {ty} {operand})"
        );
    }

    pub(super) fn emit_interpolation_print(&mut self, parts: &[StringPart], span: Span) {
        for part in parts {
            match part {
                StringPart::Text(text) => {
                    let pointer = self.module.string_pointer(text);
                    self.write_string(&pointer, "@stdout");
                }
                StringPart::Interpolation(expression) => {
                    let value = self.expression(expression);
                    if matches!(
                        &value.type_,
                        Type::Char
                            | Type::Array(_)
                            | Type::Tuple(_)
                            | Type::Optional(_)
                            | Type::Enum(_)
                            | Type::Struct(_)
                            | Type::OverflowError
                            | Type::DivisionError
                            | Type::BoundsError
                    ) {
                        if let Some(string) = self.string_value(value.clone(), expression.span) {
                            self.write_string(&string.operand, "@stdout");
                            self.release_string_value(&string);
                        }
                    } else {
                        let printable = match &value.type_ {
                            Type::String => {
                                self.write_string(&value.operand, "@stdout");
                                None
                            }
                            Type::Error | Type::BoundsError => {
                                self.write_string(&value.operand, "@stdout");
                                None
                            }
                            Type::Integer(kind) => {
                                let operand =
                                    self.widen_integer_for_printf(*kind, value.operand.clone());
                                Some((printf_integer_format(*kind, false), "i64", operand))
                            }
                            Type::Float32 => {
                                let text = self.float32_text_pointer(value.operand.clone());
                                Some(("%s", "ptr", text))
                            }
                            Type::Float64 => {
                                let text = self.float64_text_pointer(value.operand.clone());
                                Some(("%s", "ptr", text))
                            }
                            Type::Bool => {
                                let string = self.boolean_string_pointer(&value.operand);
                                self.write_string(&string, "@stdout");
                                None
                            }
                            unsupported => {
                                self.report(
                                    CodegenErrorKind::UnsupportedType(unsupported.clone()),
                                    expression.span,
                                );
                                self.drop_owned_expression_value(expression, &value);
                                return;
                            }
                        };
                        if let Some((format, type_, operand)) = printable {
                            self.emit_printf(format, type_, &operand);
                        }
                    }
                    self.drop_owned_expression_value(expression, &value);
                }
            }
        }
        let newline = self.module.string_pointer("\n");
        self.write_string(&newline, "@stdout");
        let _ = span;
    }

    pub(super) fn interpolation_value(&mut self, parts: &[StringPart], span: Span) -> Value {
        // Evaluate expressions before opening the stream. A `try` inside an
        // interpolation can leave its caller through the error path, so keep
        // earlier owned values in the active cleanup scope until evaluation
        // has completed.
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let values = parts
            .iter()
            .map(|part| match part {
                StringPart::Text(_) => None,
                StringPart::Interpolation(expression) => {
                    let value = self.expression(expression);
                    self.track_owned_temporary(expression, &value);
                    Some(value)
                }
            })
            .collect::<Vec<_>>();

        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.string");
        for (part, value) in parts.iter().zip(values) {
            match part {
                StringPart::Text(text) => {
                    let piece = self.module.string_pointer(text);
                    self.emit_stream_write(&stream, &piece);
                }
                StringPart::Interpolation(expression) => {
                    let value = value.expect("interpolation expression was evaluated");
                    if let Some(string) = self.string_value(value.clone(), expression.span) {
                        self.emit_stream_write(&stream, &string.operand);
                        self.release_string_value(&string);
                    }
                    self.drop_owned_expression_value(expression, &value);
                }
            }
        }
        let operand = self.finish_string_stream(&stream, &buffer_slot, &size_slot);
        self.finish_temporary_cleanup_scope();
        let _ = span;
        Value {
            type_: Type::String,
            operand,
        }
    }

    pub(super) fn string_value(&mut self, value: Value, span: Span) -> Option<StringValue> {
        match value.type_ {
            Type::String => Some(StringValue {
                operand: value.operand,
                owned: false,
            }),
            Type::BoundsError => Some(StringValue {
                operand: value.operand,
                owned: false,
            }),
            Type::OverflowError | Type::DivisionError => {
                let descriptor = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {descriptor} = call ptr @ashe_wrap_c_string(ptr {})",
                    value.operand
                );
                Some(StringValue {
                    operand: descriptor,
                    owned: true,
                })
            }
            Type::Error => Some(StringValue {
                operand: value.operand,
                owned: false,
            }),
            Type::Integer(kind) => {
                let operand = self.widen_integer_for_printf(kind, value.operand);
                Some(StringValue {
                    operand: self.emit_asprintf(
                        printf_integer_format(kind, false),
                        &[("i64".to_owned(), operand)],
                    ),
                    owned: true,
                })
            }
            Type::Float32 => {
                let text = self.float32_text_pointer(value.operand);
                Some(StringValue {
                    operand: self.emit_asprintf("%s", &[("ptr".to_owned(), text)]),
                    owned: true,
                })
            }
            Type::Float64 => {
                let text = self.float64_text_pointer(value.operand);
                Some(StringValue {
                    operand: self.emit_asprintf("%s", &[("ptr".to_owned(), text)]),
                    owned: true,
                })
            }
            Type::Bool => Some(StringValue {
                operand: self.boolean_string_pointer(&value.operand),
                owned: false,
            }),
            Type::Char => {
                self.module.uses_char_strings = true;
                let string = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {string} = call ptr @ashe_char_string(i32 {})",
                    value.operand
                );
                Some(StringValue {
                    operand: string,
                    owned: true,
                })
            }
            Type::Tuple(elements) => self.tuple_string_value(value.operand, &elements, span),
            Type::Array(inner) => self.array_string_value(value.operand, &inner, span),
            Type::Optional(inner) => self.optional_string_value(value.operand, &inner, span),
            Type::Enum(name) => self.enum_string_value(value.operand, &name, span),
            Type::Struct(name) => self.struct_string_value(value.operand, &name, span),
            unsupported => {
                self.report(CodegenErrorKind::UnsupportedType(unsupported), span);
                None
            }
        }
    }

    pub(super) fn open_string_stream(&mut self, prefix: &str) -> (String, String, String) {
        self.module.uses_array_streams = true;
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

    /// Widens an integer operand to `i64` for printf. Narrow kinds are sign- or
    /// zero-extended, so one 64-bit conversion covers every kind.
    pub(super) fn widen_integer_for_printf(
        &mut self,
        kind: IntegerKind,
        operand: String,
    ) -> String {
        if kind.bits == 64 {
            return operand;
        }
        let widened = self.temp();
        let extension = if kind.signed { "sext" } else { "zext" };
        let _ = writeln!(
            self.output,
            "  {widened} = {extension} {} {operand} to i64",
            llvm_integer(kind)
        );
        widened
    }
}

/// The printf conversion for an integer of `kind`. Unsigned kinds use `%llu`,
/// so `UInt64` values above the signed maximum print correctly.
fn printf_integer_format(kind: IntegerKind, newline: bool) -> &'static str {
    match (kind.signed, newline) {
        (true, false) => "%lld",
        (true, true) => "%lld\n",
        (false, false) => "%llu",
        (false, true) => "%llu\n",
    }
}
