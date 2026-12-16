use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn emit_if(
        &mut self,
        condition: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let condition_value = self.expression(condition);
        if condition_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if condition must be Bool"),
                span,
            );
            return;
        }
        let then_label = self.label("if.then");
        let else_label = self.label("if.else");
        let merge_label = self.label("if.end");
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{then_label}, label %{else_label}",
            condition_value.operand
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    pub(super) fn emit_if_let(
        &mut self,
        name: &str,
        optional: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if let source is not optional"),
                span,
            );
            return;
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );

        let then_label = self.label("iflet.then");
        let else_label = self.label("iflet.else");
        let merge_label = self.label("iflet.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{then_label}, label %{else_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        if optional.ownership == ValueOwnership::Owned {
            if self.module.contains_owned_storage(inner_type) {
                self.retain_owned_value(inner_type, &payload);
            }
            self.emit_drop_value(&optional_value);
        }
        let slot = self.stack_slot(&inner_llvm_type);
        let _ = writeln!(
            self.output,
            "  store {inner_llvm_type} {payload}, ptr {slot}"
        );
        let local = Local {
            type_: *inner_type.clone(),
            pointer: slot,
        };
        self.binding_locals
            .insert((name.to_owned(), span), local.clone());
        self.locals.insert(name.to_owned(), local);
        self.register_owned_binding(name, span, inner_type);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if optional.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&optional_value);
        }
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    pub(super) fn nil_coalescing(
        &mut self,
        expression: &Expression,
        optional: &Expression,
        fallback: &Expression,
    ) -> Value {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("nil coalescing source is not optional"),
                optional.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );

        let some_label = self.label("coalesce.some");
        let none_label = self.label("coalesce.none");
        let merge_label = self.label("coalesce.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;

        self.start_block(&some_label);
        let some_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {some_value} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );
        if optional.ownership == ValueOwnership::Owned {
            if self.module.contains_owned_storage(inner_type) {
                self.retain_owned_value(inner_type, &some_value);
            }
            self.emit_drop_value(&optional_value);
        }
        let some_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&none_label);
        if optional.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&optional_value);
        }
        let fallback_value = self.expression(fallback);
        let fallback_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi {inner_llvm_type} [ {some_value}, %{some_predecessor} ], [ {}, %{fallback_predecessor} ]",
            fallback_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }
}
