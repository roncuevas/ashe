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
        self.temporary_cleanup_scopes.push(Vec::new());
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

    pub(super) fn comparison(
        &mut self,
        expression: &Expression,
        operator: BinaryOperator,
        left: Value,
        right: Value,
    ) -> Value {
        let predicate = match operator {
            BinaryOperator::Equal => "eq",
            BinaryOperator::NotEqual => "ne",
            BinaryOperator::Less => "slt",
            BinaryOperator::LessEqual => "sle",
            BinaryOperator::Greater => "sgt",
            BinaryOperator::GreaterEqual => "sge",
            _ => unreachable!("only comparison operators reach this function"),
        };
        let result = self.temp();
        match left.type_.clone() {
            Type::Int | Type::Bool | Type::Char => {
                let ty = llvm_type(&left.type_).expect("comparable primitive type");
                let _ = writeln!(
                    self.output,
                    "  {result} = icmp {predicate} {ty} {}, {}",
                    left.operand, right.operand
                );
            }
            Type::Enum(name)
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                self.enum_comparison(expression, operator, &name, left, right, &result);
            }
            Type::Struct(name)
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let Some(structure) = self.module.structs.get(&name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedType(Type::Struct(name)),
                        expression.span,
                    );
                    return Value {
                        type_: Type::Bool,
                        operand: "false".to_owned(),
                    };
                };
                let structure_type = llvm_type(&Type::Struct(name)).expect("struct LLVM type");
                let mut equal_fields = Vec::with_capacity(structure.fields.len());
                for (index, field) in structure.fields.iter().enumerate() {
                    let left_field = self.temp();
                    let right_field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {left_field} = extractvalue {structure_type} {}, {index}",
                        left.operand
                    );
                    let _ = writeln!(
                        self.output,
                        "  {right_field} = extractvalue {structure_type} {}, {index}",
                        right.operand
                    );
                    let field_equal = self.comparison(
                        expression,
                        BinaryOperator::Equal,
                        Value {
                            type_: field.type_.clone(),
                            operand: left_field,
                        },
                        Value {
                            type_: field.type_.clone(),
                            operand: right_field,
                        },
                    );
                    equal_fields.push(field_equal.operand);
                }
                let equal = if let Some(first) = equal_fields.first() {
                    equal_fields
                        .iter()
                        .skip(1)
                        .fold(first.clone(), |combined, field| {
                            let next = self.temp();
                            let _ = writeln!(self.output, "  {next} = and i1 {combined}, {field}");
                            next
                        })
                } else {
                    "true".to_owned()
                };
                if operator == BinaryOperator::Equal {
                    let _ = writeln!(self.output, "  {result} = or i1 {equal}, false");
                } else {
                    let _ = writeln!(self.output, "  {result} = xor i1 {equal}, true");
                }
            }
            Type::Optional(inner_type)
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let optional_type = llvm_type(&Type::Optional(inner_type.clone()))
                    .expect("comparable optional has LLVM type");
                let left_has_value = self.temp();
                let right_has_value = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_has_value} = extractvalue {optional_type} {}, 0",
                    left.operand
                );
                let _ = writeln!(
                    self.output,
                    "  {right_has_value} = extractvalue {optional_type} {}, 0",
                    right.operand
                );
                let both_have_values = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {both_have_values} = and i1 {left_has_value}, {right_has_value}"
                );
                let payload_label = self.label("optional.eq.payload");
                let empty_label = self.label("optional.eq.empty");
                let merge_label = self.label("optional.eq.end");
                let _ = writeln!(
                    self.output,
                    "  br i1 {both_have_values}, label %{payload_label}, label %{empty_label}"
                );
                self.terminated = true;

                self.start_block(&payload_label);
                let left_payload = self.temp();
                let right_payload = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_payload} = extractvalue {optional_type} {}, 1",
                    left.operand
                );
                let _ = writeln!(
                    self.output,
                    "  {right_payload} = extractvalue {optional_type} {}, 1",
                    right.operand
                );
                let payload_equal = self.comparison(
                    expression,
                    BinaryOperator::Equal,
                    Value {
                        type_: *inner_type.clone(),
                        operand: left_payload,
                    },
                    Value {
                        type_: *inner_type,
                        operand: right_payload,
                    },
                );
                let payload_result = if operator == BinaryOperator::Equal {
                    payload_equal.operand
                } else {
                    let not_equal = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {not_equal} = xor i1 {}, true",
                        payload_equal.operand
                    );
                    not_equal
                };
                let payload_end = self.current_label.clone();
                if !self.terminated {
                    let _ = writeln!(self.output, "  br label %{merge_label}");
                    self.terminated = true;
                }

                self.start_block(&empty_label);
                let left_is_empty = self.temp();
                let right_is_empty = self.temp();
                let both_empty = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_is_empty} = xor i1 {left_has_value}, true"
                );
                let _ = writeln!(
                    self.output,
                    "  {right_is_empty} = xor i1 {right_has_value}, true"
                );
                let _ = writeln!(
                    self.output,
                    "  {both_empty} = and i1 {left_is_empty}, {right_is_empty}"
                );
                let empty_result = if operator == BinaryOperator::Equal {
                    both_empty
                } else {
                    let not_equal = self.temp();
                    let _ = writeln!(self.output, "  {not_equal} = xor i1 {both_empty}, true");
                    not_equal
                };
                let empty_end = self.current_label.clone();
                let _ = writeln!(self.output, "  br label %{merge_label}");
                self.terminated = true;

                self.start_block(&merge_label);
                let _ = writeln!(
                    self.output,
                    "  {result} = phi i1 [ {payload_result}, %{payload_end} ], [ {empty_result}, %{empty_end} ]"
                );
            }
            Type::Float64 => {
                let float_predicate = match operator {
                    BinaryOperator::Equal => "oeq",
                    BinaryOperator::NotEqual => "une",
                    BinaryOperator::Less => "olt",
                    BinaryOperator::LessEqual => "ole",
                    BinaryOperator::Greater => "ogt",
                    BinaryOperator::GreaterEqual => "oge",
                    _ => unreachable!("only comparison operators reach this function"),
                };
                let _ = writeln!(
                    self.output,
                    "  {result} = fcmp {float_predicate} double {}, {}",
                    left.operand, right.operand
                );
            }
            Type::String
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let left_length = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_length} = call i64 @ashe_string_length(ptr {})",
                    left.operand
                );
                let right_length = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {right_length} = call i64 @ashe_string_length(ptr {})",
                    right.operand
                );
                let left_data = self.string_data(&left.operand);
                let right_data = self.string_data(&right.operand);
                let left_is_shorter = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_is_shorter} = icmp ult i64 {left_length}, {right_length}"
                );
                let compared_length = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {compared_length} = select i1 {left_is_shorter}, i64 {left_length}, i64 {right_length}"
                );
                let comparison = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {comparison} = call i32 @memcmp(ptr {left_data}, ptr {right_data}, i64 {compared_length})"
                );
                let same_length = self.temp();
                let same_bytes = self.temp();
                let equal = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {same_length} = icmp eq i64 {left_length}, {right_length}"
                );
                let _ = writeln!(self.output, "  {same_bytes} = icmp eq i32 {comparison}, 0");
                let _ = writeln!(
                    self.output,
                    "  {equal} = and i1 {same_length}, {same_bytes}"
                );
                if operator == BinaryOperator::Equal {
                    let _ = writeln!(self.output, "  {result} = or i1 {equal}, false");
                } else {
                    let _ = writeln!(self.output, "  {result} = xor i1 {equal}, true");
                }
            }
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("comparison operand type"),
                    expression.span,
                );
                return Value {
                    type_: Type::Bool,
                    operand: "false".to_owned(),
                };
            }
        }
        Value {
            type_: Type::Bool,
            operand: result,
        }
    }

    pub(super) fn enum_comparison(
        &mut self,
        expression: &Expression,
        operator: BinaryOperator,
        enum_name: &str,
        left: Value,
        right: Value,
        result: &str,
    ) {
        let Some(enum_) = self.module.enums.get(enum_name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedType(Type::Enum(enum_name.to_owned())),
                expression.span,
            );
            self.output.push_str("  unreachable\n");
            self.terminated = true;
            return;
        };
        let enum_type = llvm_type(&Type::Enum(enum_name.to_owned())).expect("enum LLVM type");
        let left_tag = self.temp();
        let right_tag = self.temp();
        let _ = writeln!(
            self.output,
            "  {left_tag} = extractvalue {enum_type} {}, 0",
            left.operand
        );
        let _ = writeln!(
            self.output,
            "  {right_tag} = extractvalue {enum_type} {}, 0",
            right.operand
        );
        let tags_match = self.temp();
        let _ = writeln!(
            self.output,
            "  {tags_match} = icmp eq i32 {left_tag}, {right_tag}"
        );
        let dispatch_label = self.label("enum.eq.dispatch");
        let different_label = self.label("enum.eq.different");
        let invalid_label = self.label("enum.eq.invalid");
        let merge_label = self.label("enum.eq.end");
        let case_labels = enum_
            .cases
            .iter()
            .map(|_| self.label("enum.eq.case"))
            .collect::<Vec<_>>();
        let _ = writeln!(
            self.output,
            "  br i1 {tags_match}, label %{dispatch_label}, label %{different_label}"
        );
        self.terminated = true;

        self.start_block(&different_label);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&dispatch_label);
        let cases = enum_
            .cases
            .iter()
            .zip(&case_labels)
            .enumerate()
            .map(|(tag, (_, label))| format!("i32 {tag}, label %{label}"))
            .collect::<Vec<_>>();
        let _ = writeln!(
            self.output,
            "  switch i32 {left_tag}, label %{invalid_label} [ {} ]",
            cases.join(" ")
        );
        self.terminated = true;

        let mut incoming = vec![("false".to_owned(), different_label)];
        for (tag, (case, label)) in enum_.cases.iter().zip(case_labels).enumerate() {
            self.start_block(&label);
            let mut payload_equalities = Vec::with_capacity(case.payload_types.len());
            for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                let left_payload = self.temp();
                let right_payload = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_payload} = extractvalue {enum_type} {}, 1, {tag}, {payload_index}",
                    left.operand
                );
                let _ = writeln!(
                    self.output,
                    "  {right_payload} = extractvalue {enum_type} {}, 1, {tag}, {payload_index}",
                    right.operand
                );
                let payload_equal = self.comparison(
                    expression,
                    BinaryOperator::Equal,
                    Value {
                        type_: payload_type.clone(),
                        operand: left_payload,
                    },
                    Value {
                        type_: payload_type.clone(),
                        operand: right_payload,
                    },
                );
                payload_equalities.push(payload_equal.operand);
            }
            let case_equal = if let Some(first) = payload_equalities.first() {
                payload_equalities
                    .iter()
                    .skip(1)
                    .fold(first.clone(), |combined, payload| {
                        let next = self.temp();
                        let _ = writeln!(self.output, "  {next} = and i1 {combined}, {payload}");
                        next
                    })
            } else {
                "true".to_owned()
            };
            let case_end = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
            incoming.push((case_equal, case_end));
        }

        self.start_block(&invalid_label);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        incoming.push(("false".to_owned(), invalid_label));

        self.start_block(&merge_label);
        let equal_value = if operator == BinaryOperator::Equal {
            result.to_owned()
        } else {
            self.temp()
        };
        let incoming_values = incoming
            .iter()
            .map(|(value, label)| format!("[ {value}, %{label} ]"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(self.output, "  {equal_value} = phi i1 {incoming_values}");
        if operator == BinaryOperator::NotEqual {
            let _ = writeln!(self.output, "  {result} = xor i1 {equal_value}, true");
        }
    }

    pub(super) fn constant_negated_literal(
        &mut self,
        operand: &Expression,
        span: Span,
    ) -> Option<Value> {
        let ExpressionKind::IntegerLiteral(value) = &operand.kind else {
            return None;
        };
        let value = value.parse::<i128>().ok()?.checked_neg()?;
        let value = i64::try_from(value).ok()?;
        let _ = span;
        Some(Value {
            type_: Type::Int,
            operand: value.to_string(),
        })
    }
}
