use super::*;
use crate::function_lending::is_temporary_element;
use ashe_ir::IntegerKind;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn expression(&mut self, expression: &Expression) -> Value {
        match &expression.kind {
            ExpressionKind::Identifier(name) => {
                let Some(local) = self.locals.get(name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("unresolved identifier"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                let ty = llvm_type(&local.type_).expect("local type was checked on declaration");
                let result = self.temp();
                let _ = writeln!(self.output, "  {result} = load {ty}, ptr {}", local.pointer);
                Value {
                    type_: local.type_,
                    operand: result,
                }
            }
            ExpressionKind::Move(value) => {
                let ExpressionKind::Identifier(name) = &value.kind else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "move source must be a whole local binding",
                        ),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                let Some(local) = self.locals.get(name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("unresolved move source"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                let ty = llvm_type(&local.type_).expect("local type was checked on declaration");
                let result = self.temp();
                let _ = writeln!(self.output, "  {result} = load {ty}, ptr {}", local.pointer);
                let _ = writeln!(
                    self.output,
                    "  store {ty} zeroinitializer, ptr {}",
                    local.pointer
                );
                self.set_binding_live(name, false);
                Value {
                    type_: local.type_,
                    operand: result,
                }
            }
            ExpressionKind::IntegerLiteral(value) => {
                match (value.parse::<i128>(), &expression.type_) {
                    (Ok(value), Type::Integer(kind)) if kind.contains(value) => Value {
                        type_: expression.type_.clone(),
                        operand: llvm_integer_constant(value, *kind),
                    },
                    _ => {
                        self.report(
                            CodegenErrorKind::InvalidLiteral(
                                "integer literal is outside the range of its type",
                            ),
                            expression.span,
                        );
                        Value {
                            type_: Type::Integer(IntegerKind::INT),
                            operand: "0".to_owned(),
                        }
                    }
                }
            }
            ExpressionKind::FloatLiteral(value) => {
                match float_literal_bits(&expression.type_, value) {
                    Some(bits) => Value {
                        type_: expression.type_.clone(),
                        operand: format!("0x{bits:016X}"),
                    },
                    _ => {
                        self.report(
                            CodegenErrorKind::InvalidLiteral(
                                "floating-point literal is not finite or valid",
                            ),
                            expression.span,
                        );
                        Value {
                            type_: Type::Float64,
                            operand: "0x0000000000000000".to_owned(),
                        }
                    }
                }
            }
            ExpressionKind::CharacterLiteral(value) => Value {
                type_: Type::Char,
                operand: (*value as u32).to_string(),
            },
            // The parser stores the decoded string contents in typed IR. Treat
            // them as data here: decoding again corrupts values whose first
            // and last characters happen to be quotes and rejects `\\u` text.
            ExpressionKind::StringLiteral(value) => Value {
                type_: Type::String,
                operand: self.module.string_pointer(value),
            },
            ExpressionKind::StringInterpolation(parts) => {
                self.interpolation_value(parts, expression.span)
            }
            ExpressionKind::BooleanLiteral(value) => Value {
                type_: Type::Bool,
                operand: if *value { "true" } else { "false" }.to_owned(),
            },
            ExpressionKind::NilLiteral => Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            },
            ExpressionKind::OptionalSome(payload) => {
                let payload = self.expression(payload);
                self.optional_some(payload, &expression.type_)
            }
            ExpressionKind::Retain(value) => {
                let value = self.expression(value);
                self.retain_owned_value(&value.type_, &value.operand);
                Value {
                    type_: value.type_,
                    operand: value.operand,
                }
            }
            ExpressionKind::NilCoalescing { optional, fallback } => {
                self.nil_coalescing(expression, optional, fallback)
            }
            ExpressionKind::StructLiteral { name, fields } => {
                self.struct_literal(expression, name, fields)
            }
            ExpressionKind::Try {
                expression: inner,
                error_drops,
            } => {
                let previous_drops =
                    std::mem::replace(&mut self.current_error_drops, error_drops.clone());
                let value = self.expression(inner);
                self.current_error_drops = previous_drops;
                value
            }
            ExpressionKind::Await(_) => {
                let ExpressionKind::Await(future) = &expression.kind else {
                    unreachable!()
                };
                self.emit_await(expression, future)
            }
            ExpressionKind::UnsafeBlock {
                body,
                value,
                cleanup,
            } => self.unsafe_block(expression, body, value.as_deref(), cleanup),
            ExpressionKind::ArrayLiteral(elements) => self.array_literal(expression, elements),
            ExpressionKind::TupleLiteral(elements) => self.tuple_literal(expression, elements),
            ExpressionKind::EnumCase { tag, payloads } => {
                self.enum_case(expression, *tag, payloads)
            }
            ExpressionKind::Subscript { target, index } => {
                self.subscript(expression, target, index)
            }
            ExpressionKind::MemberAccess { target, member } => {
                // A temporary reached through such an element stays whole until
                // this member has been read from it, unless the member itself
                // has to be taken out.
                let taken = is_temporary_element(expression);
                let lent = !taken && is_temporary_element(target);
                let (base, aggregate) = if lent {
                    self.temporary_cleanup_scopes
                        .push(TemporaryCleanupScope::default());
                    self.lend(target)
                } else {
                    (self.expression(target), None)
                };
                match &base.type_ {
                    Type::Array(_) if member == "count" => {
                        let aggregate_type =
                            llvm_type(&base.type_).expect("array has an LLVM representation");
                        let count = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {count} = extractvalue {aggregate_type} {}, 1",
                            base.operand
                        );
                        if lent {
                            self.finish_loan(aggregate);
                        } else if target.ownership == ashe_ir::ValueOwnership::Owned {
                            self.emit_drop_value(&base);
                        }
                        Value {
                            type_: Type::Integer(IntegerKind::INT),
                            operand: count,
                        }
                    }
                    Type::Tuple(_) => {
                        let element = self.tuple_element(expression, &base, member);
                        if taken {
                            self.drop_other_elements(&base, member);
                        } else if target.ownership == ashe_ir::ValueOwnership::Owned {
                            if self.module.contains_owned_storage(&element.type_) {
                                self.retain_owned_value(&element.type_, &element.operand);
                            }
                            if !lent {
                                self.emit_drop_value(&base);
                            }
                        }
                        if lent {
                            self.finish_loan(aggregate);
                        }
                        element
                    }
                    Type::Struct(name) => {
                        let field = self.module.structs.get(name).and_then(|structure| {
                            structure
                                .fields
                                .iter()
                                .enumerate()
                                .find(|(_, field)| field.name == *member)
                                .map(|(index, field)| (index, field.type_.clone()))
                        });
                        let Some((index, field_type)) = field else {
                            self.report(
                                CodegenErrorKind::UnsupportedExpression(
                                    "invalid struct field access",
                                ),
                                expression.span,
                            );
                            return Value {
                                type_: expression.type_.clone(),
                                operand: "undef".to_owned(),
                            };
                        };
                        let aggregate_type = llvm_type(&base.type_).expect("struct has LLVM type");
                        let value = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {value} = extractvalue {aggregate_type} {}, {index}",
                            base.operand
                        );
                        if target.ownership == ashe_ir::ValueOwnership::Owned {
                            if self.module.contains_owned_storage(&field_type) {
                                self.retain_owned_value(&field_type, &value);
                            }
                            self.emit_drop_value(&base);
                        }
                        Value {
                            type_: field_type,
                            operand: value,
                        }
                    }
                    _ => {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("unsupported member access"),
                            expression.span,
                        );
                        Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        }
                    }
                }
            }
            ExpressionKind::Unary { operator, operand } => {
                if *operator == UnaryOperator::Negative
                    && let Type::Integer(kind) = expression.type_
                    && let Some(value) = self.constant_negated_literal(operand, kind)
                {
                    return value;
                }
                let operand = self.expression(operand);
                if *operator == UnaryOperator::Not {
                    if operand.type_ != Type::Bool {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("`!` operand must be Bool"),
                            expression.span,
                        );
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                    let result = self.temp();
                    let _ = writeln!(self.output, "  {result} = xor i1 {}, true", operand.operand);
                    return Value {
                        type_: Type::Bool,
                        operand: result,
                    };
                }
                if *operator == UnaryOperator::BitwiseNot {
                    let Type::Integer(kind) = &operand.type_ else {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression(
                                "`~` operand must be an integer",
                            ),
                            expression.span,
                        );
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    };
                    // XOR with all ones flips every bit at the operand's width.
                    let ty = llvm_integer(*kind);
                    let result = self.temp();
                    let _ = writeln!(self.output, "  {result} = xor {ty} {}, -1", operand.operand);
                    return Value {
                        type_: Type::Integer(*kind),
                        operand: result,
                    };
                }
                let ty = llvm_type(&operand.type_).unwrap_or_else(|| "i64".to_owned());
                let result = self.temp();
                let opcode = match (operator, &operand.type_) {
                    (UnaryOperator::Positive, _) => return operand,
                    (UnaryOperator::Negative, Type::Integer(kind)) => {
                        return self.checked_integer_operation(
                            *kind,
                            "sub",
                            "0",
                            &operand.operand,
                            expression.span,
                        );
                    }
                    (UnaryOperator::Negative, Type::Float32 | Type::Float64) => "fneg",
                    _ => {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("unary operand type"),
                            expression.span,
                        );
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                };
                if opcode == "sub" {
                    let _ = writeln!(self.output, "  {result} = sub {ty} 0, {}", operand.operand);
                } else {
                    let _ = writeln!(self.output, "  {result} = fneg {ty} {}", operand.operand);
                }
                Value {
                    type_: expression.type_.clone(),
                    operand: result,
                }
            }
            ExpressionKind::Binary {
                left,
                operator,
                right,
            } => self.binary(expression, left, *operator, right),
            ExpressionKind::Call {
                function,
                arguments,
            } if function.starts_with("__ashe_int_") => {
                if function.starts_with("__ashe_int_checked") {
                    self.checked_integer_method(expression, function, arguments)
                } else {
                    self.integer_wrapping_or_saturating(expression, function, arguments)
                }
            }
            ExpressionKind::Call {
                function,
                arguments,
            } if function == "__ashe_array_checkedAt" => {
                self.checked_array_access(expression, arguments)
            }
            ExpressionKind::Call {
                function,
                arguments,
            } => self.call(expression, function, arguments),
            ExpressionKind::ArrayAppend { binding, value } => {
                self.array_append(expression, binding, value)
            }
        }
    }

    fn unsafe_block(
        &mut self,
        expression: &Expression,
        body: &[Statement],
        value: Option<&Expression>,
        cleanup: &[DropBinding],
    ) -> Value {
        let locals = self.locals.clone();
        let binding_locals = self.binding_locals.clone();
        let owned_flags = self.owned_flags.clone();
        let owned_binding_order = self.owned_binding_order.clone();
        let async_group_children = self.async_group_children.clone();

        for statement in body {
            self.statement(statement);
        }
        // A body that always leaves can still be followed by a value. That code is
        // unreachable, and it needs a block of its own to be valid IR.
        if self.terminated && value.is_some() {
            let label = self.label("unsafe.unreachable");
            self.start_block(&label);
        }
        let result = value.map_or_else(
            || Value {
                type_: Type::Unit,
                operand: String::new(),
            },
            |value| {
                let result = self.expression(value);
                if result.type_ == expression.type_
                    && expression.ownership == ValueOwnership::Owned
                    && value.ownership == ValueOwnership::Borrowed
                    && self.module.contains_owned_storage(&result.type_)
                {
                    self.retain_owned_value(&result.type_, &result.operand);
                }
                result
            },
        );
        if !self.terminated {
            for drop in cleanup {
                self.emit_drop_binding(drop);
            }
        }

        self.locals = locals;
        self.binding_locals = binding_locals;
        self.await_cleanup = None;
        self.owned_flags = owned_flags;
        self.owned_binding_order = owned_binding_order;
        self.async_group_children = async_group_children;
        Value {
            type_: expression.type_.clone(),
            operand: result.operand,
        }
    }
}

/// The LLVM hexadecimal bit pattern of a finite floating-point literal typed
/// `expression_type`. A `Float32` literal is parsed directly to binary32 and its
/// value is widened exactly to the double encoding that LLVM requires for
/// `float` constants, so no second rounding happens. `None` if the text is not
/// a finite value of that width.
fn float_literal_bits(expression_type: &Type, text: &str) -> Option<u64> {
    match expression_type {
        Type::Float32 => text
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| f64::from(value).to_bits()),
        _ => text
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(f64::to_bits),
    }
}
