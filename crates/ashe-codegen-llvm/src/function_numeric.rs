use super::*;
use ashe_ir::IntegerKind;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn checked_integer_operation(
        &mut self,
        kind: IntegerKind,
        operation: &str,
        left: &str,
        right: &str,
        _span: Span,
    ) -> Value {
        let ty = llvm_integer(kind);
        let intrinsic = overflow_intrinsic(operation, kind);
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ {ty}, i1 }} @{intrinsic}({ty} {left}, {ty} {right})"
        );
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = extractvalue {{ {ty}, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ {ty}, i1 }} {pair}, 1"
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
            type_: Type::Integer(kind),
            operand: result,
        }
    }

    /// Emits `left / right`, or `left % right` when `remainder` is set. Both
    /// trap on a zero divisor, and signed operations also trap on `MIN` with `-1`
    /// before the instruction, because LLVM leaves that case undefined.
    pub(super) fn checked_integer_division(
        &mut self,
        kind: IntegerKind,
        remainder: bool,
        left: &str,
        right: &str,
        _span: Span,
    ) -> Value {
        let ty = llvm_integer(kind);
        let divisor_is_zero = self.temp();
        let _ = writeln!(self.output, "  {divisor_is_zero} = icmp eq {ty} {right}, 0");
        let division_by_zero_label = self.label("division.zero.trap");
        let check_overflow_label = self.label("division.check.overflow");
        let overflow_label = self.label("division.overflow");
        let success_label = self.label("division.ok");
        // Only signed division can overflow (`MIN / -1`), so unsigned kinds
        // go straight from the zero check to the quotient.
        let next_label = if kind.signed {
            check_overflow_label.clone()
        } else {
            success_label.clone()
        };
        let _ = writeln!(
            self.output,
            "  br i1 {divisor_is_zero}, label %{division_by_zero_label}, label %{next_label}"
        );
        self.terminated = true;

        self.start_block(&division_by_zero_label);
        self.emit_integer_trap();

        if kind.signed {
            self.start_block(&next_label);
            let numerator_is_min = self.temp();
            let _ = writeln!(
                self.output,
                "  {numerator_is_min} = icmp eq {ty} {left}, {}",
                signed_minimum(kind)
            );
            let divisor_is_negative_one = self.temp();
            let _ = writeln!(
                self.output,
                "  {divisor_is_negative_one} = icmp eq {ty} {right}, -1"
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
        }

        self.start_block(&success_label);
        let opcode = match (kind.signed, remainder) {
            (true, false) => "sdiv",
            (false, false) => "udiv",
            (true, true) => "srem",
            (false, true) => "urem",
        };
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = {opcode} {ty} {left}, {right}");
        Value {
            type_: Type::Integer(kind),
            operand: result,
        }
    }

    /// Emits `and`, `or`, or `xor` on two operands of one integer kind. These
    /// never overflow, so no check is needed.
    pub(super) fn bitwise_integer(
        &mut self,
        kind: IntegerKind,
        opcode: &str,
        left: &str,
        right: &str,
    ) -> Value {
        let ty = llvm_integer(kind);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = {opcode} {ty} {left}, {right}");
        Value {
            type_: Type::Integer(kind),
            operand: result,
        }
    }

    /// Emits `left << count` or `left >> count` for an `Int` count. A count that
    /// is negative or not less than the bit width traps in every profile. The
    /// guard is one unsigned comparison, because a negative count is a large
    /// unsigned value. `shl` drops bits shifted out; `lshr` and `ashr` fill with
    /// zero or with the sign bit. None carries `nsw` or `nuw`, so no result is
    /// poison, and the guard is removed when the optimizer proves the count valid.
    pub(super) fn checked_integer_shift(
        &mut self,
        kind: IntegerKind,
        opcode: &str,
        left: &str,
        count: &str,
    ) -> Value {
        let ty = llvm_integer(kind);
        let count_ty = llvm_integer(IntegerKind::INT);
        let out_of_range = self.temp();
        let _ = writeln!(
            self.output,
            "  {out_of_range} = icmp uge {count_ty} {count}, {}",
            kind.bits
        );
        let trap_label = self.label("shift.count.trap");
        let ok_label = self.label("shift.count.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {out_of_range}, label %{trap_label}, label %{ok_label}"
        );
        self.terminated = true;
        self.start_block(&trap_label);
        self.emit_integer_trap();
        self.start_block(&ok_label);
        let amount = if kind.bits == IntegerKind::INT.bits {
            count.to_owned()
        } else {
            let truncated = self.temp();
            let _ = writeln!(
                self.output,
                "  {truncated} = trunc {count_ty} {count} to {ty}"
            );
            truncated
        };
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = {opcode} {ty} {left}, {amount}");
        Value {
            type_: Type::Integer(kind),
            operand: result,
        }
    }

    pub(super) fn emit_integer_trap(&mut self) {
        self.output
            .push_str("  call void @llvm.trap()\n  unreachable\n");
        self.terminated = true;
    }

    pub(super) fn checked_float_to_integer(
        &mut self,
        kind: IntegerKind,
        value: Value,
        span: Span,
    ) -> Value {
        let ty = llvm_integer(kind);
        let half_range_exponent = u32::from(kind.bits) - 1;
        let minimum = double_power_of_two(half_range_exponent, true);
        let maximum_exclusive = double_power_of_two(half_range_exponent, false);
        let at_or_above_minimum = self.temp();
        let _ = writeln!(
            self.output,
            "  {at_or_above_minimum} = fcmp oge double {}, {minimum}",
            value.operand
        );
        let below_maximum = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_maximum} = fcmp olt double {}, {maximum_exclusive}",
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
        let error_text = self.module.c_string_pointer(Self::CONVERSION_ERROR_TEXT);
        let error = self.wrap_error_text(&error_text);
        self.route_error(&error, span);

        self.start_block(&in_range_label);
        let truncated = self.temp();
        let _ = writeln!(
            self.output,
            "  {truncated} = fptosi double {} to {ty}",
            value.operand
        );
        let round_trip = self.temp();
        let _ = writeln!(
            self.output,
            "  {round_trip} = sitofp {ty} {truncated} to double"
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
        let error_text = self.module.c_string_pointer(Self::CONVERSION_ERROR_TEXT);
        let error = self.wrap_error_text(&error_text);
        self.route_error(&error, span);
        self.start_block(&success);
        Value {
            type_: Type::Integer(kind),
            operand: truncated,
        }
    }

    pub(super) fn integer_wrapping_or_saturating(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        let operand_types: Vec<&Type> = arguments.iter().map(|argument| &argument.type_).collect();
        let Some(kind) = shared_integer_kind(&operand_types).filter(|_| arguments.len() == 2)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "wrapping and saturating operations require two operands of one integer kind",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let ty = llvm_integer(kind);
        let (operation, saturating) = match function {
            "__ashe_int_wrappingAdd" => ("add", false),
            "__ashe_int_wrappingSubtract" => ("sub", false),
            "__ashe_int_wrappingMultiply" => ("mul", false),
            "__ashe_int_saturatingAdd" => ("add", true),
            "__ashe_int_saturatingSubtract" => ("sub", true),
            "__ashe_int_saturatingMultiply" => ("mul", true),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("unknown built-in integer operation"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };
        let left = self.expression(&arguments[0]);
        let right = self.expression(&arguments[1]);
        if !saturating {
            // Plain LLVM add, sub and mul without nsw/nuw wrap modulo 2^bits.
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = {operation} {ty} {}, {}",
                left.operand, right.operand
            );
            return Value {
                type_: Type::Integer(kind),
                operand: result,
            };
        }
        if operation != "mul" {
            // The saturating intrinsics clamp to the representable range directly.
            let result = self.temp();
            let intrinsic = saturating_intrinsic(operation, kind);
            let _ = writeln!(
                self.output,
                "  {result} = call {ty} @{intrinsic}({ty} {}, {ty} {})",
                left.operand, right.operand
            );
            return Value {
                type_: Type::Integer(kind),
                operand: result,
            };
        }

        // LLVM has no saturating multiply: detect overflow, then pick the bound.
        let intrinsic = overflow_intrinsic(operation, kind);
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ {ty}, i1 }} @{intrinsic}({ty} {}, {ty} {})",
            left.operand, right.operand
        );
        let wrapped = self.temp();
        let _ = writeln!(
            self.output,
            "  {wrapped} = extractvalue {{ {ty}, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ {ty}, i1 }} {pair}, 1"
        );
        let saturation = if kind.signed {
            // Overflow of a product saturates toward the sign of the true result.
            let left_negative = self.temp();
            let right_negative = self.temp();
            let signs_differ = self.temp();
            let positive_overflow = self.temp();
            let _ = writeln!(
                self.output,
                "  {left_negative} = icmp slt {ty} {}, 0\n  {right_negative} = icmp slt {ty} {}, 0\n  {signs_differ} = xor i1 {left_negative}, {right_negative}\n  {positive_overflow} = xor i1 {signs_differ}, true",
                left.operand, right.operand
            );
            let bound = self.temp();
            let _ = writeln!(
                self.output,
                "  {bound} = select i1 {positive_overflow}, {ty} {}, {ty} {}",
                signed_maximum(kind),
                signed_minimum(kind)
            );
            bound
        } else {
            llvm_integer_constant(kind.maximum(), kind)
        };
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = select i1 {overflow}, {ty} {saturation}, {ty} {wrapped}"
        );
        Value {
            type_: Type::Integer(kind),
            operand: result,
        }
    }
}
