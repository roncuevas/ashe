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

    pub(super) fn statement(&mut self, statement: &Statement) {
        if self.terminated {
            return;
        }
        let output_start = self.output.len();
        let debug_location = self.debug_info.and_then(|debug| {
            debug
                .statement_locations
                .get(&(self.function.name.clone(), statement_span(statement)))
                .copied()
        });
        match statement {
            Statement::Binding {
                name,
                type_,
                value,
                span,
                ..
            } => {
                let Some(ty) = llvm_type(type_) else {
                    self.report(CodegenErrorKind::UnsupportedType(type_.clone()), *span);
                    return;
                };
                let value = self.expression(value);
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} {}, ptr {slot}", value.operand);
                let local = Local {
                    type_: type_.clone(),
                    pointer: slot,
                };
                self.binding_locals
                    .insert((name.clone(), *span), local.clone());
                self.locals.insert(name.clone(), local);
            }
            Statement::TupleBinding {
                pattern,
                value,
                span,
                ..
            } => {
                let ownership = value.ownership;
                let value = self.expression(value);
                self.bind_tuple_pattern(pattern, value, ownership, *span);
            }
            Statement::Assignment {
                target,
                value,
                drops,
                error_drops,
                is_try,
                span,
            } => {
                let previous_error_drops = if *is_try {
                    Some(std::mem::replace(
                        &mut self.current_error_drops,
                        error_drops.clone(),
                    ))
                } else {
                    None
                };
                match target {
                    AssignmentTarget::Binding(name) => {
                        let Some(local) = self.locals.get(name).cloned() else {
                            self.report(
                                CodegenErrorKind::UnsupportedStatement(
                                    "assignment target is unavailable",
                                ),
                                *span,
                            );
                            return;
                        };
                        let value = self.expression(value);
                        let value = match self.coerce(value, &local.type_, *span) {
                            Some(value) => value,
                            None => return,
                        };
                        if value.type_ != local.type_ {
                            self.report(CodegenErrorKind::UnsupportedType(value.type_), *span);
                            return;
                        }
                        for drop in drops {
                            self.emit_drop_binding(drop);
                        }
                        let ty =
                            llvm_type(&local.type_).expect("local type was checked on declaration");
                        let _ = writeln!(
                            self.output,
                            "  store {ty} {}, ptr {}",
                            value.operand, local.pointer
                        );
                    }
                    AssignmentTarget::AggregateMembers { binding, path } => {
                        let value = self.expression(value);
                        self.assign_aggregate_member(binding, path, value, drops, *span);
                    }
                    AssignmentTarget::ArrayElement { binding, index } => {
                        self.assign_array_element(binding, index, value, *span);
                    }
                }
                if let Some(previous_error_drops) = previous_error_drops {
                    self.current_error_drops = previous_error_drops;
                }
            }
            Statement::Return { value, drops, span } => {
                if let Some(value) = value {
                    let value = self.expression(value);
                    let value = match self.coerce(value, &self.function.return_type.clone(), *span)
                    {
                        Some(value) => value,
                        None => return,
                    };
                    for drop in drops {
                        self.emit_drop_binding(drop);
                    }
                    self.emit_success_return(Some(&value));
                } else {
                    for drop in drops {
                        self.emit_drop_binding(drop);
                    }
                    self.emit_success_return(None);
                }
                self.terminated = true;
            }
            Statement::Throw {
                value,
                error_drops,
                span,
            } => {
                let previous_error_drops =
                    std::mem::replace(&mut self.current_error_drops, error_drops.clone());
                let thrown_value = self.expression(value);
                if !self.terminated
                    && let Some(description) = self.string_value(thrown_value.clone(), *span)
                {
                    // The error ABI transfers the owned String descriptor to the caller or catch.
                    let error = description.operand;
                    self.drop_owned_expression_value(value, &thrown_value);
                    self.route_error(&error, *span);
                }
                self.current_error_drops = previous_error_drops;
            }
            Statement::Expression(expression) => {
                let value = self.expression(expression);
                if expression.ownership == ashe_ir::ValueOwnership::Owned {
                    self.emit_drop_value(&value);
                }
            }
            Statement::Drop { name, type_, span } => self.emit_drop_binding(&DropBinding {
                name: name.clone(),
                type_: type_.clone(),
                span: *span,
                path: Vec::new(),
            }),
            Statement::If {
                condition,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if(condition, then_body, else_body.as_deref(), *span);
            }
            Statement::IfLet {
                name,
                optional,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if_let(name, optional, then_body, else_body.as_deref(), *span);
            }
            Statement::While {
                condition,
                body,
                span,
            } => self.emit_while(condition, body, *span),
            Statement::DoWhile {
                body,
                condition,
                span,
            } => self.emit_do_while(body, condition, *span),
            Statement::ForInRange {
                name,
                start,
                end,
                inclusive,
                body,
                span,
            } => self.emit_for_in_range(name, start, end, *inclusive, body, *span),
            Statement::ForInCollection {
                name,
                collection,
                snapshot_binding,
                body,
                span,
            } => self.emit_for_in_collection(name, collection, snapshot_binding, body, *span),
            Statement::Break { span } => {
                if let Some(target) = self.loop_targets.last() {
                    let _ = writeln!(self.output, "  br label %{}", target.break_label);
                    self.terminated = true;
                } else {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement("`break` is outside a loop"),
                        *span,
                    );
                }
            }
            Statement::Continue { span } => {
                if let Some(target) = self.loop_targets.last() {
                    let _ = writeln!(self.output, "  br label %{}", target.continue_label);
                    self.terminated = true;
                } else {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement("`continue` is outside a loop"),
                        *span,
                    );
                }
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => self.emit_do_catch(body, error_name, catch_body, *span),
            Statement::Switch { value, cases, span } => self.emit_switch(value, cases, *span),
        }
        if let Some(location_id) = debug_location {
            self.attach_debug_locations(output_start, location_id);
        }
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
