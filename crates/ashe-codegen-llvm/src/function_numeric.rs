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

    pub(super) fn checked_integer_division(
        &mut self,
        kind: IntegerKind,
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
        let opcode = if kind.signed { "sdiv" } else { "udiv" };
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = {opcode} {ty} {left}, {right}");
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
        let error_text = self.module.c_string_pointer("conversion error");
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
        let error_text = self.module.c_string_pointer("conversion error");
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
        let kind = IntegerKind::INT;
        let ty = llvm_integer(kind);
        let invalid = || Value {
            type_: Type::Integer(kind),
            operand: "0".to_owned(),
        };
        if arguments.len() != 2
            || arguments
                .iter()
                .any(|argument| argument.type_ != Type::Integer(kind))
        {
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
        let (opcode, operation) = match function {
            "__ashe_int_wrappingAdd" => (Some("add"), "add"),
            "__ashe_int_wrappingSubtract" => (Some("sub"), "sub"),
            "__ashe_int_wrappingMultiply" => (Some("mul"), "mul"),
            "__ashe_int_saturatingAdd" => (None, "add"),
            "__ashe_int_saturatingSubtract" => (None, "sub"),
            "__ashe_int_saturatingMultiply" => (None, "mul"),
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
                "  {result} = {opcode} {ty} {}, {}",
                left.operand, right.operand
            );
            return Value {
                type_: Type::Integer(kind),
                operand: result,
            };
        }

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
        let positive_overflow = self.temp();
        if operation == "mul" {
            let left_negative = self.temp();
            let right_negative = self.temp();
            let signs_differ = self.temp();
            let _ = writeln!(
                self.output,
                "  {left_negative} = icmp slt {ty} {}, 0\n  {right_negative} = icmp slt {ty} {}, 0\n  {signs_differ} = xor i1 {left_negative}, {right_negative}\n  {positive_overflow} = xor i1 {signs_differ}, true",
                left.operand, right.operand
            );
        } else {
            let _ = writeln!(
                self.output,
                "  {positive_overflow} = icmp sge {ty} {}, 0",
                left.operand
            );
        }
        let saturation = self.temp();
        let _ = writeln!(
            self.output,
            "  {saturation} = select i1 {positive_overflow}, {ty} {}, {ty} {}",
            signed_maximum(kind),
            signed_minimum(kind)
        );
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
