use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn checked_integer_operation(
        &mut self,
        intrinsic: &str,
        left: &str,
        right: &str,
        _span: Span,
    ) -> Value {
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ i64, i1 }} @{intrinsic}(i64 {left}, i64 {right})"
        );
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = extractvalue {{ i64, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
        );
        let error_label = self.label("overflow.trap");
        let success_label = self.label("overflow.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {overflow}, label %{error_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        self.emit_integer_trap();
        self.start_block(&success_label);
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    pub(super) fn checked_integer_division(
        &mut self,
        left: &str,
        right: &str,
        _span: Span,
    ) -> Value {
        let divisor_is_zero = self.temp();
        let _ = writeln!(self.output, "  {divisor_is_zero} = icmp eq i64 {right}, 0");
        let division_by_zero_label = self.label("division.zero.trap");
        let check_overflow_label = self.label("division.check.overflow");
        let overflow_label = self.label("division.overflow");
        let success_label = self.label("division.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {divisor_is_zero}, label %{division_by_zero_label}, label %{check_overflow_label}"
        );
        self.terminated = true;

        self.start_block(&division_by_zero_label);
        self.emit_integer_trap();

        self.start_block(&check_overflow_label);
        let numerator_is_min = self.temp();
        let _ = writeln!(
            self.output,
            "  {numerator_is_min} = icmp eq i64 {left}, -9223372036854775808"
        );
        let divisor_is_negative_one = self.temp();
        let _ = writeln!(
            self.output,
            "  {divisor_is_negative_one} = icmp eq i64 {right}, -1"
        );
        let overflows = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflows} = and i1 {numerator_is_min}, {divisor_is_negative_one}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {overflows}, label %{overflow_label}, label %{success_label}"
        );
        self.terminated = true;

        self.start_block(&overflow_label);
        self.emit_integer_trap();

        self.start_block(&success_label);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = sdiv i64 {left}, {right}");
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    pub(super) fn emit_integer_trap(&mut self) {
        self.output
            .push_str("  call void @llvm.trap()\n  unreachable\n");
        self.terminated = true;
    }

    pub(super) fn checked_float_to_integer(&mut self, value: Value, span: Span) -> Value {
        let at_or_above_minimum = self.temp();
        let _ = writeln!(
            self.output,
            "  {at_or_above_minimum} = fcmp oge double {}, 0xC3E0000000000000",
            value.operand
        );
        let below_maximum = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_maximum} = fcmp olt double {}, 0x43E0000000000000",
            value.operand
        );
        let in_range = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_range} = and i1 {at_or_above_minimum}, {below_maximum}"
        );
        let range_error = self.label("conversion.range.error");
        let in_range_label = self.label("conversion.in.range");
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{in_range_label}, label %{range_error}"
        );
        self.terminated = true;
        self.start_block(&range_error);
        let error_text = self.module.c_string_pointer("conversion error");
        let error = self.wrap_error_text(&error_text);
        self.route_error(&error, span);

        self.start_block(&in_range_label);
        let truncated = self.temp();
        let _ = writeln!(
            self.output,
            "  {truncated} = fptosi double {} to i64",
            value.operand
        );
        let round_trip = self.temp();
        let _ = writeln!(
            self.output,
            "  {round_trip} = sitofp i64 {truncated} to double"
        );
        let integral = self.temp();
        let _ = writeln!(
            self.output,
            "  {integral} = fcmp oeq double {}, {round_trip}",
            value.operand
        );
        let fraction_error = self.label("conversion.fraction.error");
        let success = self.label("conversion.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {integral}, label %{success}, label %{fraction_error}"
        );
        self.terminated = true;
        self.start_block(&fraction_error);
        let error_text = self.module.c_string_pointer("conversion error");
        let error = self.wrap_error_text(&error_text);
        self.route_error(&error, span);
        self.start_block(&success);
        Value {
            type_: Type::Int,
            operand: truncated,
        }
    }

    pub(super) fn integer_wrapping_or_saturating(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        let invalid = || Value {
            type_: Type::Int,
            operand: "0".to_owned(),
        };
        if arguments.len() != 2 || arguments.iter().any(|argument| argument.type_ != Type::Int) {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "integer operation requires two Int operands",
                ),
                expression.span,
            );
            return invalid();
        }
        let left = self.expression(&arguments[0]);
        let right = self.expression(&arguments[1]);
        let (opcode, intrinsic, operation) = match function {
            "__ashe_int_wrappingAdd" => (Some("add"), None, "add"),
            "__ashe_int_wrappingSubtract" => (Some("sub"), None, "sub"),
            "__ashe_int_wrappingMultiply" => (Some("mul"), None, "mul"),
            "__ashe_int_saturatingAdd" => (None, Some("llvm.sadd.with.overflow.i64"), "add"),
            "__ashe_int_saturatingSubtract" => (None, Some("llvm.ssub.with.overflow.i64"), "sub"),
            "__ashe_int_saturatingMultiply" => (None, Some("llvm.smul.with.overflow.i64"), "mul"),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("unknown built-in integer operation"),
                    expression.span,
                );
                return invalid();
            }
        };
        if let Some(opcode) = opcode {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = {opcode} i64 {}, {}",
                left.operand, right.operand
            );
            return Value {
                type_: Type::Int,
                operand: result,
            };
        }

        let intrinsic = intrinsic.expect("saturating operations use an overflow intrinsic");
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ i64, i1 }} @{intrinsic}(i64 {}, i64 {})",
            left.operand, right.operand
        );
        let wrapped = self.temp();
        let _ = writeln!(
            self.output,
            "  {wrapped} = extractvalue {{ i64, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
        );
        let positive_overflow = self.temp();
        if operation == "mul" {
            let left_negative = self.temp();
            let right_negative = self.temp();
            let signs_differ = self.temp();
            let _ = writeln!(
                self.output,
                "  {left_negative} = icmp slt i64 {}, 0\n  {right_negative} = icmp slt i64 {}, 0\n  {signs_differ} = xor i1 {left_negative}, {right_negative}\n  {positive_overflow} = xor i1 {signs_differ}, true",
                left.operand, right.operand
            );
        } else {
            let _ = writeln!(
                self.output,
                "  {positive_overflow} = icmp sge i64 {}, 0",
                left.operand
            );
        }
        let saturation = self.temp();
        let _ = writeln!(
            self.output,
            "  {saturation} = select i1 {positive_overflow}, i64 9223372036854775807, i64 -9223372036854775808"
        );
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = select i1 {overflow}, i64 {saturation}, i64 {wrapped}"
        );
        Value {
            type_: Type::Int,
            operand: result,
        }
    }
}
