use super::function_operators::float_llvm_type;
use super::*;
use ashe_ir::IntegerKind;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn call(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        // `T(exactly: value)`, accepted by the analyzer, is a builtin with its
        // own precondition checks. It is never shadowed by a user function.
        if let Some(name) = function.strip_prefix("exactly:")
            && let Some(target) = IntegerKind::from_type_name(name)
            && let [argument] = arguments
        {
            return self.exact_conversion(expression, target, argument);
        }
        // A declared or foreign function of the same name takes precedence over
        // the builtin conversion, as it does in call resolution.
        let shadowed = self.module.functions.contains_key(function)
            || self.module.foreign_functions.contains_key(function);
        let integer_target = IntegerKind::from_type_name(function).filter(|_| !shadowed);
        let float_target = match function {
            _ if shadowed => None,
            "Float32" => Some(Type::Float32),
            "Float" | "Float64" => Some(Type::Float64),
            _ => None,
        };
        if (integer_target.is_some() || float_target.is_some()) && arguments.len() == 1 {
            let value = self.expression(&arguments[0]);
            if let Some(target) = float_target {
                return self.float_conversion(target, value, expression.span);
            }
            if let Some(target) = integer_target
                && !(target == IntegerKind::INT
                    && matches!(value.type_, Type::Float32 | Type::Float64))
            {
                let Type::Integer(source) = arguments[0].type_ else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("integer conversion operand"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                return self.integer_conversion(source, target, value);
            }
            if integer_target.is_some() && value.type_ == Type::Float32 {
                let widened = self.widen_float32(value);
                return self.checked_float_to_integer(IntegerKind::INT, widened, expression.span);
            }
            match (integer_target, &value.type_) {
                (Some(_), Type::Float64) => {
                    return self.checked_float_to_integer(IntegerKind::INT, value, expression.span);
                }
                _ => {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("numeric conversion operand"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                }
            }
        }
        if function == "print" {
            if let [argument] = arguments {
                if let ExpressionKind::StringInterpolation(parts) = &argument.kind {
                    self.emit_interpolation_print(parts, expression.span);
                } else {
                    self.emit_print(argument, expression.span);
                }
            } else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("print requires exactly one argument"),
                    expression.span,
                );
            }
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }

        let foreign = self.module.foreign_functions.get(function).cloned();
        if let Some(foreign) = foreign.as_ref()
            && foreign.abi == ashe_ir::ForeignAbi::RustScalarStatus
        {
            return self.call_rust_scalar_adapter(expression, arguments, foreign);
        }
        if let Some(foreign) = foreign.as_ref()
            && foreign.abi == ashe_ir::ForeignAbi::AsheString
        {
            return self.call_string_adapter(expression, arguments, foreign);
        }
        let signature = self
            .module
            .functions
            .get(function)
            .cloned()
            .or_else(|| foreign.as_ref().map(|foreign| foreign.signature.clone()));
        let Some(signature) = signature else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("function signature is unavailable"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let target = foreign.as_ref().map_or_else(
            || self.module.function_symbol(function),
            |foreign| format!("@{}", foreign.symbol),
        );
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let mut call_arguments = Vec::new();
        let mut argument_temporaries = Vec::new();
        let mut copied_argument_temporaries = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            if signature.parameter_ownership.get(index) == Some(&ParameterOwnership::BorrowMutable)
            {
                let ExpressionKind::Identifier(name) = &argument.kind else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "mutable borrow requires a whole local binding",
                        ),
                        argument.span,
                    );
                    self.finish_temporary_cleanup_scope();
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                let Some(local) = self.locals.get(name) else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "mutable borrow source is unresolved",
                        ),
                        argument.span,
                    );
                    self.finish_temporary_cleanup_scope();
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                call_arguments.push(format!("ptr {}", local.pointer));
                argument_temporaries.push(None);
                copied_argument_temporaries.push(None);
                continue;
            }
            let value = self.expression(argument);
            let value = match signature.parameters.get(index) {
                Some(expected) => match self.coerce(value, expected, argument.span) {
                    Some(value) => value,
                    None => {
                        self.finish_temporary_cleanup_scope();
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                },
                None => value,
            };
            let copied_temporary =
                if signature.parameter_ownership.get(index) == Some(&ParameterOwnership::Copy) {
                    self.retain_owned_value(&value.type_, &value.operand);
                    self.track_retained_temporary(argument, &value)
                } else {
                    None
                };
            let temporary = self.track_owned_temporary(argument, &value);
            call_arguments.push(format!(
                "{} {}",
                llvm_type(&value.type_).unwrap_or_else(|| "i64".to_owned()),
                value.operand
            ));
            argument_temporaries.push(temporary);
            copied_argument_temporaries.push(copied_temporary);
        }
        let args = call_arguments.join(", ");
        let return_type = callable_return_type(&signature.return_type, &signature.throws_type);
        for (index, temporary) in argument_temporaries.into_iter().enumerate() {
            match signature.parameter_ownership.get(index) {
                Some(ParameterOwnership::Own) => self.transfer_temporary(temporary),
                Some(ParameterOwnership::Copy) => {
                    self.transfer_temporary(copied_argument_temporaries[index]);
                }
                _ => {}
            }
        }
        if signature.throws_type.is_some() && !matches!(signature.return_type, Type::Future(..)) {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = call {return_type} {target}({args})"
            );
            self.release_call_argument_temporaries();
            let succeeded = self.temp();
            let _ = writeln!(
                self.output,
                "  {succeeded} = extractvalue {return_type} {result}, 0"
            );
            let error = self.temp();
            let _ = writeln!(
                self.output,
                "  {error} = extractvalue {return_type} {result}, 1"
            );
            let error_label = self.label("call.error");
            let success_label = self.label("call.ok");
            let _ = writeln!(
                self.output,
                "  br i1 {succeeded}, label %{success_label}, label %{error_label}"
            );
            self.terminated = true;
            self.start_block(&error_label);
            self.route_error(&error, expression.span);
            self.start_block(&success_label);
            if signature.return_type == Type::Unit {
                return Value {
                    type_: Type::Unit,
                    operand: "0".to_owned(),
                };
            }
            let value = self.temp();
            let _ = writeln!(
                self.output,
                "  {value} = extractvalue {return_type} {result}, 2"
            );
            Value {
                type_: expression.type_.clone(),
                operand: value,
            }
        } else if signature.return_type == Type::Unit {
            let _ = writeln!(self.output, "  call void {target}({args})");
            self.release_call_argument_temporaries();
            Value {
                type_: Type::Unit,
                operand: String::new(),
            }
        } else {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = call {return_type} {target}({args})"
            );
            self.release_call_argument_temporaries();
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        }
    }

    pub(super) fn release_call_argument_temporaries(&mut self) {
        let Some(scope) = self.temporary_cleanup_scopes.last() else {
            return;
        };
        let entry_count = scope.entries.len();
        let scope_index = self.temporary_cleanup_scopes.len() - 1;
        for entry in (0..entry_count).rev() {
            self.drop_temporary(Some(TemporaryId {
                scope: scope_index,
                entry,
            }));
        }
        self.finish_temporary_cleanup_scope();
    }

    pub(super) fn coerce(&mut self, value: Value, expected: &Type, span: Span) -> Option<Value> {
        if &value.type_ == expected {
            return Some(value);
        }
        if let Type::Optional(inner) = expected
            && inner.as_ref() == &value.type_
        {
            return Some(self.optional_some(value, expected));
        }
        self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
        None
    }

    pub(super) fn optional_some(&mut self, payload: Value, optional_type: &Type) -> Value {
        let optional_llvm_type =
            llvm_type(optional_type).expect("optional has an LLVM representation");
        let payload_llvm_type =
            llvm_type(&payload.type_).expect("optional payload has an LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = insertvalue {optional_llvm_type} zeroinitializer, i1 true, 0"
        );
        let value = self.temp();
        let _ = writeln!(
            self.output,
            "  {value} = insertvalue {optional_llvm_type} {has_value}, {payload_llvm_type} {}, 1",
            payload.operand
        );
        Value {
            type_: optional_type.clone(),
            operand: value,
        }
    }

    /// Lowers an explicit floating-point conversion whose argument has already
    /// been checked by the analyzer. `Int` rounds to nearest with ties to even
    /// (`sitofp`); `Float32` widens exactly to `Float64` (`fpext`).
    fn float_conversion(&mut self, target: Type, value: Value, span: Span) -> Value {
        let llvm_target = float_llvm_type(&target);
        match (&target, &value.type_) {
            (Type::Float32 | Type::Float64, Type::Integer(source)) => {
                let result = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {result} = sitofp {} {} to {}",
                    llvm_integer(*source),
                    value.operand,
                    llvm_target.expect("float conversion target")
                );
                Value {
                    type_: target,
                    operand: result,
                }
            }
            (Type::Float64, Type::Float32) => self.widen_float32(value),
            (Type::Float32, Type::Float64) => {
                let result = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {result} = fptrunc double {} to float",
                    value.operand
                );
                Value {
                    type_: target,
                    operand: result,
                }
            }
            (Type::Float32, Type::Float32) | (Type::Float64, Type::Float64) => value,
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("numeric conversion operand"),
                    span,
                );
                Value {
                    type_: target,
                    operand: "undef".to_owned(),
                }
            }
        }
    }

    /// Widens a binary32 value to binary64. The conversion is exact, so it is
    /// used only to reuse binary64 checks such as `Int(Float64)`.
    pub(super) fn widen_float32(&mut self, value: Value) -> Value {
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = fpext float {} to double",
            value.operand
        );
        Value {
            type_: Type::Float64,
            operand: result,
        }
    }
}
