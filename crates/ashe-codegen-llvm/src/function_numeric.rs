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

    pub(super) fn checked_integer_method(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        if arguments.len() != 2
            || arguments.iter().any(|argument| argument.type_ != Type::Int)
            || !matches!(expression.type_, Type::Enum(_))
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "checked integer operation requires Int operands and a Result type",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let left = self.expression(&arguments[0]);
        let right = self.expression(&arguments[1]);
        let result_type = llvm_type(&expression.type_).expect("Result enum has LLVM type");
        let (operation, intrinsic) = match function {
            "__ashe_int_checkedAdd" => ("add", Some("llvm.sadd.with.overflow.i64")),
            "__ashe_int_checkedSubtract" => ("sub", Some("llvm.ssub.with.overflow.i64")),
            "__ashe_int_checkedMultiply" => ("mul", Some("llvm.smul.with.overflow.i64")),
            "__ashe_int_checkedDivide" => ("div", None),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("unknown checked integer operation"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };

        let failure_label = self.label("checked.integer.failure");
        let success_label = self.label("checked.integer.success");
        let merge_label = self.label("checked.integer.end");
        if operation == "div" {
            let zero = self.temp();
            let _ = writeln!(self.output, "  {zero} = icmp eq i64 {}, 0", right.operand);
            let is_min = self.temp();
            let _ = writeln!(
                self.output,
                "  {is_min} = icmp eq i64 {}, -9223372036854775808",
                left.operand
            );
            let is_negative_one = self.temp();
            let _ = writeln!(
                self.output,
                "  {is_negative_one} = icmp eq i64 {}, -1",
                right.operand
            );
            let quotient_overflow = self.temp();
            let _ = writeln!(
                self.output,
                "  {quotient_overflow} = and i1 {is_min}, {is_negative_one}"
            );
            let invalid = self.temp();
            let _ = writeln!(
                self.output,
                "  {invalid} = or i1 {zero}, {quotient_overflow}"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {invalid}, label %{failure_label}, label %{success_label}"
            );
            self.terminated = true;

            self.start_block(&failure_label);
            let error_tag = self.temp();
            let _ = writeln!(
                self.output,
                "  {error_tag} = select i1 {zero}, i32 1, i32 0"
            );
            let failure_value = self.emit_checked_result_failure(
                &expression.type_,
                &result_type,
                &error_tag,
                expression.span,
            );
            let failure_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&success_label);
            let quotient = self.temp();
            let _ = writeln!(
                self.output,
                "  {quotient} = sdiv i64 {}, {}",
                left.operand, right.operand
            );
            let success_value = self.emit_checked_result_success(
                &expression.type_,
                &result_type,
                &quotient,
                expression.span,
            );
            let success_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&merge_label);
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = phi {result_type} [ {failure_value}, %{failure_block} ], [ {success_value}, %{success_block} ]"
            );
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        } else {
            let intrinsic = intrinsic.expect("non-division checked operations use LLVM intrinsics");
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
            let _ = writeln!(
                self.output,
                "  br i1 {overflow}, label %{failure_label}, label %{success_label}"
            );
            self.terminated = true;
            self.start_block(&failure_label);
            let failure_value = self.emit_checked_result_failure(
                &expression.type_,
                &result_type,
                "0",
                expression.span,
            );
            let failure_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&success_label);
            let success_value = self.emit_checked_result_success(
                &expression.type_,
                &result_type,
                &wrapped,
                expression.span,
            );
            let success_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&merge_label);
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = phi {result_type} [ {failure_value}, %{failure_block} ], [ {success_value}, %{success_block} ]"
            );
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        }
    }

    pub(super) fn emit_checked_result_success(
        &mut self,
        result_type: &Type,
        result_llvm_type: &str,
        value: &str,
        span: Span,
    ) -> String {
        self.build_enum_aggregate(
            result_type,
            "0",
            Some((0, &Type::Int, value)),
            result_llvm_type,
            span,
        )
    }

    pub(super) fn emit_checked_result_failure(
        &mut self,
        result_type: &Type,
        result_llvm_type: &str,
        arithmetic_error_tag: &str,
        span: Span,
    ) -> String {
        let error_type = Type::Enum("ArithmeticError".to_owned());
        let error_llvm_type = llvm_type(&error_type).expect("ArithmeticError has LLVM type");
        let error_value = self.build_enum_aggregate(
            &error_type,
            arithmetic_error_tag,
            None,
            &error_llvm_type,
            span,
        );
        self.build_enum_aggregate(
            result_type,
            "1",
            Some((1, &error_type, &error_value)),
            result_llvm_type,
            span,
        )
    }

    pub(super) fn build_enum_aggregate(
        &mut self,
        type_: &Type,
        case_tag: &str,
        payload: Option<(usize, &Type, &str)>,
        aggregate_llvm_type: &str,
        span: Span,
    ) -> String {
        let Type::Enum(enum_name) = type_ else {
            self.report(CodegenErrorKind::UnsupportedType(type_.clone()), span);
            return "undef".to_owned();
        };
        let Some(enum_) = self.module.enums.get(enum_name) else {
            self.report(CodegenErrorKind::UnsupportedType(type_.clone()), span);
            return "undef".to_owned();
        };
        if let Some((case_index, payload_type, _)) = payload
            && enum_
                .cases
                .get(case_index)
                .and_then(|case| case.payload_types.first())
                != Some(payload_type)
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression("Result payload type mismatch"),
                span,
            );
            return "undef".to_owned();
        }
        let mut aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {aggregate_llvm_type} undef, i32 {case_tag}, 0"
        );
        if let Some((case_index, payload_type, payload_value)) = payload {
            let payload_llvm_type = llvm_type(payload_type).expect("enum payload has LLVM type");
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_llvm_type} {aggregate}, {payload_llvm_type} {payload_value}, 1, {case_index}, 0"
            );
            aggregate = next;
        }
        aggregate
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
