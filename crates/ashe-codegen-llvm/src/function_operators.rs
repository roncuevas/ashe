use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn binary(
        &mut self,
        expression: &Expression,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
    ) -> Value {
        if matches!(
            operator,
            BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
        ) {
            return self.logical(expression, left, operator, right);
        }
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let left_value = self.expression(left);
        self.track_owned_temporary(left, &left_value);
        let right_value = self.expression(right);
        self.track_owned_temporary(right, &right_value);
        // A shift count is always `Int`, so it is checked before the operands'
        // widths are compared: `UInt8 << Int` is legal.
        if matches!(
            operator,
            BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight
        ) {
            let result = self.shift(expression, operator, &left_value, &right_value);
            self.drop_owned_expression_value(right, &right_value);
            self.drop_owned_expression_value(left, &left_value);
            self.finish_temporary_cleanup_scope();
            return result;
        }
        if left_value.type_ != right_value.type_ {
            self.report(
                CodegenErrorKind::UnsupportedExpression("mixed-type arithmetic"),
                expression.span,
            );
            self.drop_owned_expression_value(right, &right_value);
            self.drop_owned_expression_value(left, &left_value);
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        if matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
        ) {
            let result = self.comparison(
                expression,
                operator,
                left_value.clone(),
                right_value.clone(),
            );
            self.drop_owned_expression_value(right, &right_value);
            self.drop_owned_expression_value(left, &left_value);
            self.finish_temporary_cleanup_scope();
            return result;
        }
        self.finish_temporary_cleanup_scope();
        if let Type::Integer(kind) = left_value.type_ {
            let operation = match operator {
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual => unreachable!("comparisons returned above"),
                BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr => {
                    unreachable!("logical operators use short-circuit lowering")
                }
                // Bitwise operators cannot overflow, so they need no trap.
                BinaryOperator::BitwiseAnd => {
                    return self.bitwise_integer(
                        kind,
                        "and",
                        &left_value.operand,
                        &right_value.operand,
                    );
                }
                BinaryOperator::BitwiseOr => {
                    return self.bitwise_integer(
                        kind,
                        "or",
                        &left_value.operand,
                        &right_value.operand,
                    );
                }
                BinaryOperator::BitwiseXor => {
                    return self.bitwise_integer(
                        kind,
                        "xor",
                        &left_value.operand,
                        &right_value.operand,
                    );
                }
                BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight => {
                    unreachable!("shifts are lowered before the mixed-type check")
                }
                BinaryOperator::Add => "add",
                BinaryOperator::Subtract => "sub",
                BinaryOperator::Multiply => "mul",
                BinaryOperator::Divide => {
                    return self.checked_integer_division(
                        kind,
                        false,
                        &left_value.operand,
                        &right_value.operand,
                        expression.span,
                    );
                }
                BinaryOperator::Remainder => {
                    return self.checked_integer_division(
                        kind,
                        true,
                        &left_value.operand,
                        &right_value.operand,
                        expression.span,
                    );
                }
            };
            return self.checked_integer_operation(
                kind,
                operation,
                &left_value.operand,
                &right_value.operand,
                expression.span,
            );
        }
        let opcode = match operator {
            BinaryOperator::Add => Some("fadd"),
            BinaryOperator::Subtract => Some("fsub"),
            BinaryOperator::Multiply => Some("fmul"),
            BinaryOperator::Divide => Some("fdiv"),
            _ => None,
        };
        let (Some(ty), Some(opcode)) = (float_llvm_type(&left_value.type_), opcode) else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("arithmetic operand type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = {opcode} {ty} {}, {}",
            left_value.operand, right_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    /// Lowers a shift. The left operand has an integer kind; the count is `Int`.
    pub(super) fn shift(
        &mut self,
        expression: &Expression,
        operator: BinaryOperator,
        left: &Value,
        count: &Value,
    ) -> Value {
        let (Type::Integer(kind), Type::Integer(count_kind)) = (&left.type_, &count.type_) else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("shift operands must be integers"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        debug_assert_eq!(*count_kind, IntegerKind::INT, "shift counts are Int");
        let opcode = match operator {
            BinaryOperator::ShiftLeft => "shl",
            // Signed values shift arithmetically, unsigned values logically.
            BinaryOperator::ShiftRight if kind.signed => "ashr",
            BinaryOperator::ShiftRight => "lshr",
            _ => unreachable!("shift lowering received a non-shift operator"),
        };
        self.checked_integer_shift(*kind, opcode, &left.operand, &count.operand)
    }

    pub(super) fn logical(
        &mut self,
        _expression: &Expression,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
    ) -> Value {
        let left_value = self.expression(left);
        if left_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("logical operand must be Bool"),
                left.span,
            );
            return Value {
                type_: Type::Bool,
                operand: "false".to_owned(),
            };
        }

        let right_label = self.label("logical.rhs");
        let merge_label = self.label("logical.end");
        let short_block = self.current_label.clone();
        let (true_label, false_label, short_value) = match operator {
            BinaryOperator::LogicalAnd => (right_label.clone(), merge_label.clone(), "false"),
            BinaryOperator::LogicalOr => (merge_label.clone(), right_label.clone(), "true"),
            _ => unreachable!("logical emitter received a non-logical operator"),
        };
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{true_label}, label %{false_label}",
            left_value.operand
        );
        self.terminated = true;

        self.start_block(&right_label);
        let right_value = self.expression(right);
        if right_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("logical operand must be Bool"),
                right.span,
            );
        }
        let right_block = self.current_label.clone();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi i1 [ {}, %{right_block} ], [ {short_value}, %{short_block} ]",
            right_value.operand
        );
        Value {
            type_: Type::Bool,
            operand: result,
        }
    }
}

/// The LLVM type of a binary floating-point value: `float` for binary32 and
/// `double` for binary64. Returns `None` for every other type.
pub(super) fn float_llvm_type(type_: &Type) -> Option<&'static str> {
    match type_ {
        Type::Float32 => Some("float"),
        Type::Float64 => Some("double"),
        _ => None,
    }
}
