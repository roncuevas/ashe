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
        if left_value.type_ == Type::Int {
            let intrinsic = match operator {
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual => unreachable!("comparisons returned above"),
                BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr => {
                    unreachable!("logical operators use short-circuit lowering")
                }
                BinaryOperator::Add => "llvm.sadd.with.overflow.i64",
                BinaryOperator::Subtract => "llvm.ssub.with.overflow.i64",
                BinaryOperator::Multiply => "llvm.smul.with.overflow.i64",
                BinaryOperator::Divide => {
                    return self.checked_integer_division(
                        &left_value.operand,
                        &right_value.operand,
                        expression.span,
                    );
                }
            };
            return self.checked_integer_operation(
                intrinsic,
                &left_value.operand,
                &right_value.operand,
                expression.span,
            );
        }
        let (ty, opcode) = match (&left_value.type_, operator) {
            (Type::Float64, BinaryOperator::Add) => ("double", "fadd"),
            (Type::Float64, BinaryOperator::Subtract) => ("double", "fsub"),
            (Type::Float64, BinaryOperator::Multiply) => ("double", "fmul"),
            (Type::Float64, BinaryOperator::Divide) => ("double", "fdiv"),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("arithmetic operand type"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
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
