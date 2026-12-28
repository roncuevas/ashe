use super::*;

impl FunctionEmitter<'_, '_, '_> {
    pub(super) fn checked_integer_method(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        let operand_types: Vec<&Type> = arguments.iter().map(|argument| &argument.type_).collect();
        let kind = shared_integer_kind(&operand_types);
        let Some(kind) =
            kind.filter(|_| arguments.len() == 2 && matches!(expression.type_, Type::Enum(_)))
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "checked integer operation requires two operands of one integer kind and a Result type",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let left = self.expression(&arguments[0]);
        let right = self.expression(&arguments[1]);
        let result_type = llvm_type(&expression.type_).expect("Result enum has LLVM type");
        let payload_type = Type::Integer(kind);
        let ty = llvm_integer(kind);
        let operation = match function {
            "__ashe_int_checkedAdd" => "add",
            "__ashe_int_checkedSubtract" => "sub",
            "__ashe_int_checkedMultiply" => "mul",
            "__ashe_int_checkedDivide" => "div",
            "__ashe_int_checkedRemainder" => "rem",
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
        if operation == "div" || operation == "rem" {
            let zero = self.temp();
            let _ = writeln!(self.output, "  {zero} = icmp eq {ty} {}, 0", right.operand);
            // Unsigned quotients cannot overflow, so only division by zero fails.
            let invalid = if kind.signed {
                let is_min = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {is_min} = icmp eq {ty} {}, {}",
                    left.operand,
                    signed_minimum(kind)
                );
                let is_negative_one = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {is_negative_one} = icmp eq {ty} {}, -1",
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
                invalid
            } else {
                zero.clone()
            };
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
            let instruction = match (operation, kind.signed) {
                ("rem", true) => "srem",
                ("rem", false) => "urem",
                (_, true) => "sdiv",
                (_, false) => "udiv",
            };
            let _ = writeln!(
                self.output,
                "  {quotient} = {instruction} {ty} {}, {}",
                left.operand, right.operand
            );
            let success_value = self.emit_checked_result_success(
                &expression.type_,
                &result_type,
                &payload_type,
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
                &payload_type,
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
        payload_type: &Type,
        value: &str,
        span: Span,
    ) -> String {
        self.build_enum_aggregate(
            result_type,
            "0",
            Some((0, payload_type, value)),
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
        self.emit_result_failure(
            result_type,
            result_llvm_type,
            &Type::Enum("ArithmeticError".to_owned()),
            arithmetic_error_tag,
            span,
        )
    }

    /// `.failure(error)` for a `Result` whose error is the enum `error_type`,
    /// with `error_tag` as the case index of that error.
    pub(super) fn emit_result_failure(
        &mut self,
        result_type: &Type,
        result_llvm_type: &str,
        error_type: &Type,
        error_tag: &str,
        span: Span,
    ) -> String {
        let error_llvm_type = llvm_type(error_type).expect("error enum has LLVM type");
        let error_value =
            self.build_enum_aggregate(error_type, error_tag, None, &error_llvm_type, span);
        self.build_enum_aggregate(
            result_type,
            "1",
            Some((1, error_type, &error_value)),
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
}
