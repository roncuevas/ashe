use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn new(
        function: &'function Function,
        module: &'module mut ModuleEmitter,
        debug_info: Option<&'debug DebugMetadata>,
    ) -> Self {
        let function_id =
            debug_info.and_then(|debug| debug.function_ids.get(&function.name).copied());
        let function_location_id =
            debug_info.and_then(|debug| debug.function_locations.get(&function.name).copied());
        Self {
            function,
            module,
            debug_info,
            function_id,
            function_location_id,
            output: String::new(),
            allocas: Vec::new(),
            locals: HashMap::new(),
            binding_locals: HashMap::new(),
            next_value: 0,
            next_label: 0,
            current_label: "entry".to_owned(),
            terminated: false,
            catch_targets: Vec::new(),
            loop_targets: Vec::new(),
            current_error_drops: Vec::new(),
            temporary_cleanup_scopes: Vec::new(),
        }
    }

    pub(super) fn emit(mut self) -> String {
        let parameters = self
            .function
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                format!(
                    "{} %arg{index}",
                    llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = function_return_type(self.function);
        let debug_attachment = self
            .function_id
            .map_or_else(String::new, |id| format!(" !dbg !{id}"));
        let _ = writeln!(
            self.output,
            "define {return_type} @ashe_{}({parameters}){debug_attachment} {{\nentry:",
            self.function.name,
        );

        for (index, parameter) in self.function.parameters.iter().enumerate() {
            let ty = llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned());
            let slot = self.stack_slot(&ty);
            let _ = writeln!(self.output, "  store {ty} %arg{index}, ptr {slot}");
            self.locals.insert(
                parameter.name.clone(),
                Local {
                    type_: parameter.type_.clone(),
                    pointer: slot,
                },
            );
        }

        for statement in &self.function.body {
            self.statement(statement);
        }

        if !self.terminated {
            if self.function.return_type == Type::Unit {
                self.emit_success_return(None);
                if let Some(location_id) = self.function_location_id {
                    self.attach_debug_locations(0, location_id);
                }
            } else {
                self.report(
                    CodegenErrorKind::UnsupportedStatement(
                        "function can fall through without returning a value",
                    ),
                    self.function.span,
                );
            }
        }
        self.emit_entry_allocas();
        self.output.push_str("}\n");
        self.output
    }

    pub(super) fn emit_drop_binding(&mut self, drop: &DropBinding) {
        let Some(local) = self
            .binding_locals
            .get(&(drop.name.clone(), drop.span))
            .cloned()
        else {
            self.report(
                CodegenErrorKind::UnsupportedStatement("drop target is unavailable"),
                drop.span,
            );
            return;
        };
        let mut type_ = local.type_.clone();
        let mut pointer = local.pointer;
        for member in &drop.path {
            let Some((index, member_type)) = aggregate_member(&self.module.structs, &type_, member)
            else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("invalid drop member path"),
                    drop.span,
                );
                return;
            };
            let llvm_type = llvm_type(&type_).expect("drop path aggregate has LLVM type");
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = getelementptr {llvm_type}, ptr {pointer}, i32 0, i32 {index}"
            );
            pointer = next;
            type_ = member_type;
        }
        if type_ != drop.type_ {
            self.report(
                CodegenErrorKind::UnsupportedType(drop.type_.clone()),
                drop.span,
            );
            return;
        }
        let Some(dropper) = self.module.drop_glue_for(&drop.type_) else {
            return;
        };
        let _ = writeln!(self.output, "  call void {dropper}(ptr {pointer})");
    }

    pub(super) fn emit_drop_value(&mut self, value: &Value) {
        let Some(llvm_type) = llvm_type(&value.type_) else {
            return;
        };
        let Some(dropper) = self.module.drop_glue_for(&value.type_) else {
            return;
        };
        let storage = self.stack_slot(&llvm_type);
        let _ = writeln!(
            self.output,
            "  store {} {}, ptr {storage}",
            llvm_type, value.operand
        );
        let _ = writeln!(self.output, "  call void {dropper}(ptr {storage})");
    }

    pub(super) fn release_string_value(&mut self, value: &StringValue) {
        if value.owned {
            let _ = writeln!(
                self.output,
                "  call void @ashe_string_release(ptr {})",
                value.operand
            );
        }
    }

    pub(super) fn drop_owned_expression_value(&mut self, expression: &Expression, value: &Value) {
        if expression.ownership == ashe_ir::ValueOwnership::Owned {
            self.emit_drop_value(value);
        }
    }

    pub(super) fn emit_error_drops(&mut self) {
        let temporary_values = self
            .temporary_cleanup_scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .collect::<Vec<_>>();
        for value in &temporary_values {
            self.emit_drop_value(value);
        }
        for drop in self.current_error_drops.clone() {
            self.emit_drop_binding(&drop);
        }
    }

    pub(super) fn track_owned_temporary(&mut self, expression: &Expression, value: &Value) {
        if expression.ownership == ValueOwnership::Owned
            && self.module.contains_owned_storage(&value.type_)
            && let Some(scope) = self.temporary_cleanup_scopes.last_mut()
        {
            scope.push(value.clone());
        }
    }

    pub(super) fn finish_temporary_cleanup_scope(&mut self) {
        self.temporary_cleanup_scopes
            .pop()
            .expect("temporary cleanup scope was pushed");
    }

    pub(super) fn attach_debug_locations(&mut self, output_start: usize, location_id: usize) {
        let mut annotated = String::with_capacity(self.output.len() - output_start);
        for line in self.output[output_start..].split_inclusive('\n') {
            if line.starts_with("  ") && !line.contains("!dbg") {
                if let Some(instruction) = line.strip_suffix('\n') {
                    let _ = writeln!(annotated, "{instruction}, !dbg !{location_id}");
                } else {
                    let _ = write!(annotated, "{line}, !dbg !{location_id}");
                }
            } else {
                annotated.push_str(line);
            }
        }
        self.output.truncate(output_start);
        self.output.push_str(&annotated);
    }

    pub(super) fn retain_owned_value(&mut self, type_: &Type, operand: &str) {
        let Some(llvm_type) = llvm_type(type_) else {
            return;
        };
        let storage = self.stack_slot(&llvm_type);
        let _ = writeln!(self.output, "  store {llvm_type} {operand}, ptr {storage}");
        self.retain_owned_value_at(type_, &storage);
    }

    pub(super) fn retain_owned_value_at(&mut self, type_: &Type, storage: &str) {
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                let string = self.temp();
                let _ = writeln!(self.output, "  {string} = load ptr, ptr {storage}");
                let _ = writeln!(self.output, "  call void @ashe_string_retain(ptr {string})");
            }
            Type::Array(_) => {
                let data_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {data_slot} = getelementptr {{ ptr, i64 }}, ptr {storage}, i32 0, i32 0"
                );
                let data = self.temp();
                let _ = writeln!(self.output, "  {data} = load ptr, ptr {data_slot}");
                let _ = writeln!(self.output, "  call void @ashe_array_retain(ptr {data})");
            }
            Type::Optional(inner) => {
                let optional_type = llvm_type(type_).expect("optional has LLVM type");
                let flag_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {flag_slot} = getelementptr {optional_type}, ptr {storage}, i32 0, i32 0"
                );
                let flag = self.temp();
                let _ = writeln!(self.output, "  {flag} = load i1, ptr {flag_slot}");
                let some_label = self.label("retain.optional.some");
                let merge_label = self.label("retain.optional.end");
                let _ = writeln!(
                    self.output,
                    "  br i1 {flag}, label %{some_label}, label %{merge_label}"
                );
                self.terminated = true;
                self.start_block(&some_label);
                let payload_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {payload_slot} = getelementptr {optional_type}, ptr {storage}, i32 0, i32 1"
                );
                self.retain_owned_value_at(inner, &payload_slot);
                if !self.terminated {
                    let _ = writeln!(self.output, "  br label %{merge_label}");
                    self.terminated = true;
                }
                self.start_block(&merge_label);
            }
            Type::Tuple(elements) => {
                let aggregate_type = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    let field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {field} = getelementptr {aggregate_type}, ptr {storage}, i32 0, i32 {index}"
                    );
                    self.retain_owned_value_at(element_type, &field);
                }
            }
            Type::Struct(name) => {
                let Some(structure) = self.module.structs.get(name).cloned() else {
                    return;
                };
                for (index, field_type) in structure.fields.iter().enumerate() {
                    let field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {field} = getelementptr %ashe.struct.{name}, ptr {storage}, i32 0, i32 {index}"
                    );
                    self.retain_owned_value_at(&field_type.type_, &field);
                }
            }
            Type::Enum(name) => {
                let Some(enum_) = self.module.enums.get(name).cloned() else {
                    return;
                };
                let tag_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {tag_slot} = getelementptr %ashe.enum.{name}, ptr {storage}, i32 0, i32 0"
                );
                let tag = self.temp();
                let _ = writeln!(self.output, "  {tag} = load i32, ptr {tag_slot}");
                let merge_label = self.label("retain.enum.end");
                let cases = enum_
                    .cases
                    .iter()
                    .enumerate()
                    .map(|(index, _)| {
                        format!("i32 {index}, label %{}", self.label("retain.enum.case"))
                    })
                    .collect::<Vec<_>>();
                let case_labels = cases
                    .iter()
                    .map(|case| {
                        case.split_once("label %")
                            .expect("generated switch case has a label")
                            .1
                            .to_owned()
                    })
                    .collect::<Vec<_>>();
                let _ = writeln!(
                    self.output,
                    "  switch i32 {tag}, label %{merge_label} [ {} ]",
                    cases.join(" ")
                );
                self.terminated = true;
                for (case_index, (case, label)) in enum_.cases.iter().zip(case_labels).enumerate() {
                    self.start_block(&label);
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        let payload_slot = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {payload_slot} = getelementptr %ashe.enum.{name}, ptr {storage}, i32 0, i32 1, i32 {case_index}, i32 {payload_index}"
                        );
                        self.retain_owned_value_at(payload_type, &payload_slot);
                    }
                    if !self.terminated {
                        let _ = writeln!(self.output, "  br label %{merge_label}");
                        self.terminated = true;
                    }
                }
                self.start_block(&merge_label);
            }
            Type::Int
            | Type::Float64
            | Type::Bool
            | Type::Char
            | Type::Unit
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::TypeParameter(_) => {}
        }
    }

    pub(super) fn temp(&mut self) -> String {
        let name = format!("%v{}", self.next_value);
        self.next_value += 1;
        name
    }

    pub(super) fn stack_slot(&mut self, type_: &str) -> String {
        let slot = self.temp();
        self.allocas.push((slot.clone(), type_.to_owned()));
        slot
    }

    pub(super) fn emit_entry_allocas(&mut self) {
        if self.allocas.is_empty() {
            return;
        }
        let insertion = self
            .output
            .find("entry:\n")
            .expect("function entry block is emitted")
            + "entry:\n".len();
        let mut declarations = String::new();
        for (slot, type_) in &self.allocas {
            let _ = writeln!(declarations, "  {slot} = alloca {type_}");
        }
        self.output.insert_str(insertion, &declarations);
    }

    pub(super) fn label(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}.{}", self.next_label);
        self.next_label += 1;
        name
    }

    pub(super) fn start_block(&mut self, label: &str) {
        let _ = writeln!(self.output, "{label}:");
        self.current_label = label.to_owned();
        self.terminated = false;
    }

    pub(super) fn report(&mut self, kind: CodegenErrorKind, span: Span) {
        self.module.errors.push(CodegenError { kind, span });
    }
}
