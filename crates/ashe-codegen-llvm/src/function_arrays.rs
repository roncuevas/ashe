use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn array_literal(
        &mut self,
        expression: &Expression,
        elements: &[Expression],
    ) -> Value {
        let Type::Array(element_type) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("array literal has no element type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        };
        let element_llvm = llvm_type(element_type).expect("validated array element type");
        if !elements.is_empty()
            && let Err(error) = self.module.validate_array_element_layout(element_type)
        {
            self.report(error, expression.span);
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        }
        // Evaluate children first so an error cannot expose an array buffer with
        // uninitialized elements to its recursive drop glue.
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let mut values = Vec::with_capacity(elements.len());
        let mut temporaries = Vec::with_capacity(elements.len());
        for element in elements {
            let value = self.expression(element);
            temporaries.push(self.track_owned_temporary(element, &value));
            values.push(value);
        }
        let allocation_bytes = if elements.is_empty() {
            "16".to_owned()
        } else {
            let end = self.temp();
            let _ = writeln!(
                self.output,
                "  {end} = getelementptr {element_llvm}, ptr null, i64 1"
            );
            let stride = self.temp();
            let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {end} to i64");
            self.checked_allocation_size(&elements.len().to_string(), &stride, "array.literal")
        };
        let header = self.temp();
        let _ = writeln!(
            self.output,
            "  {header} = call ptr @malloc(i64 {allocation_bytes})"
        );
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {header}, null"
        );
        let failure_label = self.label("array.allocation.failed");
        let success_label = self.label("array.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success_label);
        let storage = self.temp();
        let _ = writeln!(self.output, "  store i64 1, ptr {header}");
        let capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_slot} = getelementptr i8, ptr {header}, i64 8"
        );
        let _ = writeln!(
            self.output,
            "  store i64 {}, ptr {capacity_slot}",
            elements.len()
        );
        let _ = writeln!(
            self.output,
            "  {storage} = getelementptr i8, ptr {header}, i64 16"
        );
        if self.module.track_allocations {
            let _ = writeln!(
                self.output,
                "  call void @ashe_track_allocation(ptr {header})"
            );
        }
        for (index, (element, value)) in elements.iter().zip(&values).enumerate() {
            if value.type_ != **element_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(value.type_.clone()),
                    element.span,
                );
                continue;
            }
            let slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {slot} = getelementptr {element_llvm}, ptr {storage}, i64 {index}"
            );
            let _ = writeln!(
                self.output,
                "  store {element_llvm} {}, ptr {slot}",
                value.operand
            );
        }
        let aggregate_type = llvm_type(&expression.type_).expect("array has LLVM representation");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = insertvalue {aggregate_type} poison, ptr {storage}, 0"
        );
        let aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {aggregate_type} {pointer}, i64 {}, 1",
            elements.len()
        );
        for temporary in temporaries {
            self.transfer_temporary(temporary);
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn checked_allocation_size(
        &mut self,
        count: &str,
        stride: &str,
        prefix: &str,
    ) -> String {
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = call {{ i64, i1 }} @llvm.umul.with.overflow.i64(i64 {count}, i64 {stride})"
        );
        let payload_bytes = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload_bytes} = extractvalue {{ i64, i1 }} {payload}, 0"
        );
        let multiplication_overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {multiplication_overflow} = extractvalue {{ i64, i1 }} {payload}, 1"
        );
        let multiplication_error = self.label(&format!("{prefix}.size.multiplication.overflow"));
        let multiplication_ok = self.label(&format!("{prefix}.size.multiplication.ok"));
        let _ = writeln!(
            self.output,
            "  br i1 {multiplication_overflow}, label %{multiplication_error}, label %{multiplication_ok}"
        );
        self.terminated = true;
        self.start_block(&multiplication_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&multiplication_ok);

        let allocation_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_size} = call {{ i64, i1 }} @llvm.uadd.with.overflow.i64(i64 {payload_bytes}, i64 16)"
        );
        let allocation_bytes = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_bytes} = extractvalue {{ i64, i1 }} {allocation_size}, 0"
        );
        let addition_overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {addition_overflow} = extractvalue {{ i64, i1 }} {allocation_size}, 1"
        );
        let too_large = self.temp();
        let _ = writeln!(
            self.output,
            "  {too_large} = icmp ugt i64 {allocation_bytes}, 9223372036854775807"
        );
        let invalid_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {invalid_size} = or i1 {addition_overflow}, {too_large}"
        );
        let addition_error = self.label(&format!("{prefix}.size.header.overflow"));
        let addition_ok = self.label(&format!("{prefix}.size.header.ok"));
        let _ = writeln!(
            self.output,
            "  br i1 {invalid_size}, label %{addition_error}, label %{addition_ok}"
        );
        self.terminated = true;
        self.start_block(&addition_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&addition_ok);
        allocation_bytes
    }
}
