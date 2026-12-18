use super::*;

fn aggregate_member_path_type(
    structs: &HashMap<String, Struct>,
    root_type: &Type,
    path: &[String],
) -> Option<Type> {
    let (member, remaining) = path.split_first()?;
    let (_, member_type) = aggregate_member(structs, root_type, member)?;
    if remaining.is_empty() {
        Some(member_type)
    } else {
        aggregate_member_path_type(structs, &member_type, remaining)
    }
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn enum_case(
        &mut self,
        expression: &Expression,
        tag: u32,
        payloads: &[Expression],
    ) -> Value {
        let Type::Enum(enum_name) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("enum case has a non-enum type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let Some(case) = self
            .module
            .enums
            .get(enum_name)
            .and_then(|enum_| enum_.cases.get(tag as usize))
            .cloned()
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("unknown enum case tag"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if payloads.len() != case.payload_types.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("enum payload arity mismatch"),
                expression.span,
            );
        }
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let enum_type = llvm_type(&expression.type_).expect("enum type has LLVM representation");
        let mut aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {enum_type} undef, i32 {tag}, 0"
        );
        let mut temporaries = Vec::with_capacity(payloads.len());
        for (index, (payload, expected_type)) in
            payloads.iter().zip(&case.payload_types).enumerate()
        {
            let payload_value = self.expression(payload);
            temporaries.push(self.track_owned_temporary(payload, &payload_value));
            if payload_value.type_ != *expected_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(payload_value.type_),
                    payload.span,
                );
                continue;
            }
            let Some(payload_llvm_type) = llvm_type(expected_type) else {
                self.report(
                    CodegenErrorKind::UnsupportedType(expected_type.clone()),
                    payload.span,
                );
                continue;
            };
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {enum_type} {aggregate}, {payload_llvm_type} {}, 1, {}, {index}",
                payload_value.operand, tag
            );
            aggregate = next;
        }
        for temporary in temporaries {
            self.transfer_temporary(temporary);
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn tuple_literal(
        &mut self,
        expression: &Expression,
        elements: &[Expression],
    ) -> Value {
        let Type::Tuple(element_types) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has no tuple type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if element_types.len() != elements.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has an invalid arity"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let aggregate_type = llvm_type(&expression.type_).expect("tuple has an LLVM type");
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let mut temporaries = Vec::with_capacity(elements.len());
        let mut aggregate = "poison".to_owned();
        for (index, (element, element_type)) in elements.iter().zip(element_types).enumerate() {
            let value = self.expression(element);
            temporaries.push(self.track_owned_temporary(element, &value));
            if &value.type_ != element_type {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), element.span);
                continue;
            }
            let next = self.temp();
            let element_llvm_type = llvm_type(element_type).expect("tuple element has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {element_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        for temporary in temporaries {
            self.transfer_temporary(temporary);
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    pub(super) fn assign_aggregate_member(
        &mut self,
        binding: &str,
        path: &[String],
        value: Value,
        drops: &[DropBinding],
        span: Span,
    ) {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "aggregate assignment binding is unavailable",
                ),
                span,
            );
            return;
        };
        let Some(target_type) =
            aggregate_member_path_type(&self.module.structs, &local.type_, path)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return;
        };
        let Some(value) = self.coerce(value, &target_type, span) else {
            return;
        };
        if value.type_ != target_type {
            self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
            return;
        }
        for drop in drops {
            self.emit_drop_binding(drop);
        }

        let root_type = llvm_type(&local.type_).expect("local aggregate has LLVM type");
        let old_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_value} = load {root_type}, ptr {}",
            local.pointer
        );
        let Some(updated) =
            self.replace_aggregate_path(&local.type_, &old_value, path, &value, span)
        else {
            return;
        };
        let _ = writeln!(
            self.output,
            "  store {root_type} {updated}, ptr {}",
            local.pointer
        );
    }

    pub(super) fn replace_aggregate_path(
        &mut self,
        aggregate_type: &Type,
        aggregate: &str,
        path: &[String],
        replacement: &Value,
        span: Span,
    ) -> Option<String> {
        let Some((member, remaining)) = path.split_first() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return None;
        };
        let Some((index, member_type)) =
            aggregate_member(&self.module.structs, aggregate_type, member)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return None;
        };
        let llvm_aggregate_type = llvm_type(aggregate_type).expect("aggregate has LLVM type");
        if remaining.is_empty() {
            if replacement.type_ != member_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(replacement.type_.clone()),
                    span,
                );
                return None;
            }
            let next = self.temp();
            let member_llvm_type = llvm_type(&member_type).expect("aggregate member has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {llvm_aggregate_type} {aggregate}, {member_llvm_type} {}, {index}",
                replacement.operand
            );
            return Some(next);
        }

        let child = self.temp();
        let _ = writeln!(
            self.output,
            "  {child} = extractvalue {llvm_aggregate_type} {aggregate}, {index}"
        );
        let updated_child =
            self.replace_aggregate_path(&member_type, &child, remaining, replacement, span)?;
        let next = self.temp();
        let member_llvm_type =
            llvm_type(&member_type).expect("nested aggregate member has LLVM type");
        let _ = writeln!(
            self.output,
            "  {next} = insertvalue {llvm_aggregate_type} {aggregate}, {member_llvm_type} {updated_child}, {index}"
        );
        Some(next)
    }

    pub(super) fn struct_literal(
        &mut self,
        expression: &Expression,
        name: &str,
        values: &[(String, Expression)],
    ) -> Value {
        let Some(structure) = self.module.structs.get(name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("struct type is unavailable"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let aggregate_type = llvm_type(&expression.type_).expect("struct literal has LLVM type");
        self.temporary_cleanup_scopes
            .push(TemporaryCleanupScope::default());
        let mut evaluated = Vec::with_capacity(values.len());
        let mut temporaries = Vec::with_capacity(values.len());
        for (field_name, source) in values {
            let value = self.expression(source);
            let field_type = structure
                .fields
                .iter()
                .find(|field| field.name == *field_name)
                .map(|field| field.type_.clone())
                .expect("semantic analysis validated struct field names");
            let Some(value) = self.coerce(value, &field_type, source.span) else {
                self.finish_temporary_cleanup_scope();
                return Value {
                    type_: expression.type_.clone(),
                    operand: "poison".to_owned(),
                };
            };
            temporaries.push(self.track_owned_temporary(source, &value));
            evaluated.push((field_name, value));
        }
        let mut aggregate = "poison".to_owned();
        for (index, field) in structure.fields.iter().enumerate() {
            let Some((_, value)) = evaluated
                .iter()
                .find(|(field_name, _)| **field_name == field.name)
            else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("struct field value is unavailable"),
                    expression.span,
                );
                continue;
            };
            if value.type_ != field.type_ {
                self.report(
                    CodegenErrorKind::UnsupportedType(value.type_.clone()),
                    expression.span,
                );
                continue;
            }
            let next = self.temp();
            let field_llvm_type = llvm_type(&field.type_).expect("validated struct field type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {field_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        for temporary in temporaries {
            self.transfer_temporary(temporary);
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }
}
