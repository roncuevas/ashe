//! Generated synchronous foreign adapter calls.

use super::*;
use ashe_ir::IntegerKind;

#[derive(Clone)]
pub(super) struct ForeignFunctionSignature {
    pub(super) symbol: String,
    pub(super) abi: ForeignAbi,
    pub(super) status_errors: Vec<ashe_ir::ForeignStatusError>,
    pub(super) unknown_status_error: Option<String>,
    pub(super) signature: FunctionSignature,
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn call_rust_scalar_adapter(
        &mut self,
        expression: &Expression,
        arguments: &[Expression],
        foreign: &ForeignFunctionSignature,
    ) -> Value {
        let valid_scalar =
            |type_: &Type| matches!(type_, Type::Integer(IntegerKind::INT) | Type::Float64);
        let signature = &foreign.signature;
        if arguments.len() != signature.parameters.len()
            || signature
                .parameters
                .iter()
                .any(|type_| !valid_scalar(type_))
            || signature
                .parameter_ownership
                .iter()
                .any(|ownership| *ownership != ParameterOwnership::Borrow)
            || !(valid_scalar(&signature.return_type) || signature.return_type == Type::Unit)
            || !matches!(signature.throws_type, Some(Type::Enum(_)))
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "Rust scalar adapter requires concrete Int/Float64 parameters and an Int, Float64, or Void result with a typed error enum",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let Type::Enum(error_name) = signature.throws_type.as_ref().expect("checked error type")
        else {
            unreachable!("checked adapter error enum")
        };
        let fallback = foreign
            .unknown_status_error
            .as_deref()
            .unwrap_or("adapterFailure");
        let valid_error_case = |name: &str| {
            self.module.enums.get(error_name).is_some_and(|enum_| {
                enum_
                    .cases
                    .iter()
                    .any(|case| case.name == name && case.payload_types.is_empty())
            })
        };
        let mut statuses = std::collections::HashSet::new();
        if !valid_error_case(fallback)
            || fallback != "adapterFailure"
            || !foreign
                .status_errors
                .iter()
                .any(|mapping| mapping.status == 1 && mapping.case == "invalidArgument")
            || !foreign
                .status_errors
                .iter()
                .any(|mapping| mapping.status == 256 && mapping.case == "panicked")
            || foreign.status_errors.iter().any(|mapping| {
                (mapping.status != 1 && mapping.status < 256)
                    || mapping.status == 0
                    || !statuses.insert(mapping.status)
                    || !valid_error_case(&mapping.case)
            })
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "Rust scalar adapter has invalid status-to-error metadata",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }

        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let mut call_arguments = Vec::with_capacity(arguments.len() + 1);
        for (argument, expected) in arguments.iter().zip(&signature.parameters) {
            let value = self.expression(argument);
            let Some(value) = self.coerce(value, expected, argument.span) else {
                self.finish_temporary_cleanup_scope();
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            };
            let llvm_type = llvm_type(expected).expect("validated scalar parameter type");
            call_arguments.push(format!("{llvm_type} {}", value.operand));
        }

        let output_slot = if signature.return_type == Type::Unit {
            None
        } else {
            let output_type = llvm_type(&signature.return_type).expect("validated scalar result");
            let slot = self.stack_slot(&output_type);
            let zero = if signature.return_type == Type::Float64 {
                "0.000000e+00"
            } else {
                "0"
            };
            let _ = writeln!(self.output, "  store {output_type} {zero}, ptr {slot}");
            call_arguments.push(format!("ptr {slot}"));
            Some((output_type, slot))
        };
        let status = self.temp();
        let _ = writeln!(
            self.output,
            "  {status} = call i32 @{}({})",
            foreign.symbol,
            call_arguments.join(", ")
        );
        self.release_call_argument_temporaries();

        let succeeded = self.temp();
        let _ = writeln!(self.output, "  {succeeded} = icmp eq i32 {status}, 0");
        let error_label = self.label("ffi.scalar.error");
        let success_label = self.label("ffi.scalar.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {succeeded}, label %{success_label}, label %{error_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        let error = self.adapter_error_value(foreign, &status);
        self.route_error(&error, expression.span);

        self.start_block(&success_label);
        if let Some((output_type, slot)) = output_slot {
            let result = self.temp();
            let _ = writeln!(self.output, "  {result} = load {output_type}, ptr {slot}");
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        } else {
            Value {
                type_: Type::Unit,
                operand: "0".to_owned(),
            }
        }
    }

    pub(super) fn call_string_adapter(
        &mut self,
        expression: &Expression,
        arguments: &[Expression],
        foreign: &ForeignFunctionSignature,
    ) -> Value {
        if arguments.len() != 1
            || foreign.signature.parameters != [Type::String]
            || foreign.signature.return_type != Type::String
            || !matches!(foreign.signature.throws_type, Some(Type::Enum(_)))
            || foreign.signature.parameter_ownership != [ParameterOwnership::Borrow]
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "generated String adapter must be String to String and declare an Ashe error enum",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let Type::Enum(error_name) = foreign
            .signature
            .throws_type
            .as_ref()
            .expect("checked above")
        else {
            unreachable!("checked adapter error enum")
        };
        let fallback = foreign
            .unknown_status_error
            .as_deref()
            .unwrap_or("unknownFailure");
        let valid_error_case = |name: &str| {
            self.module.enums.get(error_name).is_some_and(|enum_| {
                enum_
                    .cases
                    .iter()
                    .any(|case| case.name == name && case.payload_types.is_empty())
            })
        };
        let mut statuses = std::collections::HashSet::new();
        if !valid_error_case(fallback)
            || foreign.status_errors.iter().any(|mapping| {
                (mapping.status == 0
                    || (mapping.status > 3 && mapping.status < 256)
                    || mapping.status < 0)
                    || !statuses.insert(mapping.status)
                    || !valid_error_case(&mapping.case)
            })
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "generated String adapter has invalid status-to-error metadata",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }

        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let input = self.expression(&arguments[0]);
        let input = match self.coerce(input, &Type::String, arguments[0].span) {
            Some(input) => input,
            None => {
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };
        let data = self.temp();
        let length = self.temp();
        let output_slot = self.stack_slot("ptr");
        let output_length_slot = self.stack_slot("i64");
        let status = self.temp();
        let output = self.temp();
        let output_length = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = call ptr @ashe_string_data(ptr {})",
            input.operand
        );
        let _ = writeln!(
            self.output,
            "  {length} = call i64 @ashe_string_length(ptr {})",
            input.operand
        );
        let _ = writeln!(self.output, "  store ptr null, ptr {output_slot}");
        let _ = writeln!(self.output, "  store i64 0, ptr {output_length_slot}");
        let _ = writeln!(
            self.output,
            "  {status} = call i32 @{}(ptr {data}, i64 {length}, ptr {output_slot}, ptr {output_length_slot})",
            foreign.symbol
        );
        let input_temporary = self.track_owned_temporary(&arguments[0], &input);
        self.drop_temporary(input_temporary);
        self.finish_temporary_cleanup_scope();
        let _ = writeln!(self.output, "  {output} = load ptr, ptr {output_slot}");
        let _ = writeln!(
            self.output,
            "  {output_length} = load i64, ptr {output_length_slot}"
        );
        let has_output = self.temp();
        let _ = writeln!(self.output, "  {has_output} = icmp ne ptr {output}, null");

        let status_ok = self.temp();
        let _ = writeln!(self.output, "  {status_ok} = icmp eq i32 {status}, 0");
        let ok_label = self.label("ffi.string.ok");
        let error_label = self.label("ffi.string.error");
        let _ = writeln!(
            self.output,
            "  br i1 {status_ok}, label %{ok_label}, label %{error_label}"
        );
        self.terminated = true;

        self.start_block(&error_label);
        self.release_adapter_output_if_present(
            &foreign.symbol,
            &has_output,
            &output,
            &output_length,
        );
        let error = self.adapter_error_value(foreign, &status);
        self.route_error(&error, expression.span);

        self.start_block(&ok_label);
        let length_fits = self.temp();
        let _ = writeln!(
            self.output,
            "  {length_fits} = icmp ule i64 {output_length}, 9223372036854775807"
        );
        let empty = self.temp();
        let _ = writeln!(self.output, "  {empty} = icmp eq i64 {output_length}, 0");
        let empty_is_null = self.temp();
        let _ = writeln!(self.output, "  {empty_is_null} = xor i1 {has_output}, true");
        let canonical_empty = self.temp();
        let _ = writeln!(
            self.output,
            "  {canonical_empty} = and i1 {empty}, {empty_is_null}"
        );
        let nonempty_pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonempty_pointer} = and i1 {has_output}, {length_fits}"
        );
        let nonempty_length = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonempty_length} = icmp ugt i64 {output_length}, 0"
        );
        let nonempty = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonempty} = and i1 {nonempty_pointer}, {nonempty_length}"
        );
        let valid_shape = self.temp();
        let _ = writeln!(
            self.output,
            "  {valid_shape} = or i1 {canonical_empty}, {nonempty}"
        );
        let shape_label = self.label("ffi.string.shape.ok");
        let malformed_label = self.label("ffi.string.malformed");
        let _ = writeln!(
            self.output,
            "  br i1 {valid_shape}, label %{shape_label}, label %{malformed_label}"
        );
        self.terminated = true;

        self.start_block(&malformed_label);
        self.release_adapter_output_if_present(
            &foreign.symbol,
            &has_output,
            &output,
            &output_length,
        );
        let error = self.adapter_error_value(foreign, "-1");
        self.route_error(&error, expression.span);

        self.start_block(&shape_label);
        let valid_utf8 = self.temp();
        let _ = writeln!(
            self.output,
            "  {valid_utf8} = call i1 @__ashe_ffi_utf8_validate(ptr {output}, i64 {output_length})"
        );
        let utf8_label = self.label("ffi.string.utf8.ok");
        let invalid_utf8_label = self.label("ffi.string.invalid.utf8");
        let _ = writeln!(
            self.output,
            "  br i1 {valid_utf8}, label %{utf8_label}, label %{invalid_utf8_label}"
        );
        self.terminated = true;
        self.start_block(&invalid_utf8_label);
        self.release_adapter_output_if_present(
            &foreign.symbol,
            &has_output,
            &output,
            &output_length,
        );
        let invalid_status = self.temp();
        let _ = writeln!(self.output, "  {invalid_status} = add i32 0, 2");
        let error = self.adapter_error_value(foreign, &invalid_status);
        self.route_error(&error, expression.span);

        self.start_block(&utf8_label);
        let copy_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {copy_size} = select i1 {empty}, i64 1, i64 {output_length}"
        );
        let copy = self.temp();
        let _ = writeln!(self.output, "  {copy} = call ptr @malloc(i64 {copy_size})");
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {copy}, null"
        );
        let allocation_failure = self.label("ffi.string.copy.alloc.failed");
        let copy_label = self.label("ffi.string.copy");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{allocation_failure}, label %{copy_label}"
        );
        self.terminated = true;
        self.start_block(&allocation_failure);
        self.release_adapter_output_if_present(
            &foreign.symbol,
            &has_output,
            &output,
            &output_length,
        );
        let _ = writeln!(self.output, "  call void @abort()\n  unreachable");
        self.terminated = true;
        self.start_block(&copy_label);
        let copy_nonempty = self.label("ffi.string.copy.nonempty");
        let copied = self.label("ffi.string.copied");
        let _ = writeln!(
            self.output,
            "  br i1 {empty}, label %{copied}, label %{copy_nonempty}"
        );
        self.terminated = true;
        self.start_block(&copy_nonempty);
        let _ = writeln!(
            self.output,
            "  call ptr @memcpy(ptr {copy}, ptr {output}, i64 {output_length})"
        );
        let _ = writeln!(self.output, "  br label %{copied}");
        self.terminated = true;
        self.start_block(&copied);
        self.release_adapter_output_if_present(
            &foreign.symbol,
            &has_output,
            &output,
            &output_length,
        );
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_make_string(ptr {copy}, i64 {output_length})"
        );
        Value {
            type_: expression.type_.clone(),
            operand: descriptor,
        }
    }

    fn release_adapter_output_if_present(
        &mut self,
        symbol: &str,
        has_output: &str,
        output: &str,
        length: &str,
    ) {
        // A foreign release routine may reconstruct a Box<[u8]> from this
        // length. Never pass it a null, zero, or unrepresentable allocation
        // layout while rejecting a malformed adapter result.
        let nonempty = self.temp();
        let _ = writeln!(self.output, "  {nonempty} = icmp ugt i64 {length}, 0");
        let in_range = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_range} = icmp ule i64 {length}, 9223372036854775807"
        );
        let representable = self.temp();
        let _ = writeln!(
            self.output,
            "  {representable} = and i1 {nonempty}, {in_range}"
        );
        let release_output = self.temp();
        let _ = writeln!(
            self.output,
            "  {release_output} = and i1 {has_output}, {representable}"
        );
        let release_label = self.label("ffi.string.release");
        let continue_label = self.label("ffi.string.after.release");
        let _ = writeln!(
            self.output,
            "  br i1 {release_output}, label %{release_label}, label %{continue_label}"
        );
        self.terminated = true;
        self.start_block(&release_label);
        let _ = writeln!(
            self.output,
            "  call void @{}_release(ptr {output}, i64 {length})",
            symbol
        );
        let _ = writeln!(self.output, "  br label %{continue_label}");
        self.terminated = true;
        self.start_block(&continue_label);
    }

    fn adapter_error_value(&mut self, foreign: &ForeignFunctionSignature, status: &str) -> String {
        let Type::Enum(error_type) = foreign
            .signature
            .throws_type
            .as_ref()
            .expect("validated error type")
        else {
            unreachable!("validated adapter error enum")
        };
        let error_display = error_type.rsplit('.').next().unwrap_or(error_type);
        let fallback = foreign
            .unknown_status_error
            .as_deref()
            .unwrap_or("unknownFailure");
        let mut selected = self
            .module
            .string_pointer(&format!("{error_display}.{fallback}"));
        for mapping in &foreign.status_errors {
            let compare = self.temp();
            let _ = writeln!(
                self.output,
                "  {compare} = icmp eq i32 {status}, {}",
                mapping.status
            );
            let error_case = self
                .module
                .string_pointer(&format!("{error_display}.{}", mapping.case));
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = select i1 {compare}, ptr {error_case}, ptr {selected}"
            );
            selected = next;
        }
        selected
    }
}
