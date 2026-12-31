use super::*;

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    pub(super) fn new(
        function: &'function Function,
        module: &'module mut ModuleEmitter,
        debug_info: Option<&'debug DebugMetadata>,
    ) -> Self {
        let output_capacity = 96usize
            .saturating_add(function.name.len())
            .saturating_add(function.parameters.len().saturating_mul(32))
            .saturating_add(function.body.len().saturating_mul(128));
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
            output: String::with_capacity(output_capacity),
            allocas: Vec::new(),
            entry_initializations: Vec::new(),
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
            await_cleanup: None,
            error_cleanup_tail: None,
            active_taskgroups: Vec::new(),
            owned_flags: HashMap::new(),
            owned_binding_order: Vec::new(),
            frame_obligations: Vec::new(),
            requires_drop_flags: function_move_tracking::move_sources(&function.body),
            async_group_children: HashSet::new(),
            moved_out_bindings: HashSet::new(),
            is_async: matches!(&function.return_type, Type::Future(..)),
            coroutine_id: None,
            coroutine_handle: None,
            coroutine_final_label: None,
            coroutine_cleanup_label: None,
            coroutine_end_label: None,
            promise_type: None,
            promise_alignment: None,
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
                    if parameter.ownership == ParameterOwnership::BorrowMutable {
                        "ptr".to_owned()
                    } else {
                        llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned())
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = function_return_type(self.function);
        let debug_attachment = self
            .function_id
            .map_or_else(String::new, |id| format!(" !dbg !{id}"));
        let coroutine_attribute = if self.is_async {
            " presplitcoroutine"
        } else {
            ""
        };
        let function_symbol = self.module.function_symbol(&self.function.name);
        let _ = writeln!(
            self.output,
            "define {return_type} {function_symbol}({parameters}){coroutine_attribute}{debug_attachment} {{\nentry:",
        );

        for (index, parameter) in self.function.parameters.iter().enumerate() {
            let ty = llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned());
            let pointer = if parameter.ownership == ParameterOwnership::BorrowMutable {
                format!("%arg{index}")
            } else {
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} %arg{index}, ptr {slot}");
                slot
            };
            let local = Local {
                type_: parameter.type_.clone(),
                pointer,
            };
            self.locals.insert(parameter.name.clone(), local.clone());
            self.binding_locals
                .insert((parameter.name.clone(), parameter.span), local);
            if matches!(
                parameter.ownership,
                ParameterOwnership::Own | ParameterOwnership::Copy
            ) {
                self.register_owned_binding(&parameter.name, parameter.span, &parameter.type_);
            }
        }

        if self.is_async {
            self.emit_async_entry();
        }

        for statement in &self.function.body {
            self.statement(statement);
        }

        if !self.terminated {
            if self.source_return_type() == Type::Unit {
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
        if self.is_async {
            self.emit_async_epilogue();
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
        let cancel_async_child = drop.path.is_empty()
            && self
                .async_group_children
                .contains(&(drop.name.clone(), drop.span));
        if let Some(flag) = self
            .owned_flags
            .get(&(drop.name.clone(), drop.span))
            .cloned()
        {
            let is_live = self.temp();
            let drop_label = self.label("drop.live");
            let end_label = self.label("drop.end");
            let _ = writeln!(self.output, "  {is_live} = load i1, ptr {flag}");
            let _ = writeln!(
                self.output,
                "  br i1 {is_live}, label %{drop_label}, label %{end_label}"
            );
            self.terminated = true;
            self.start_block(&drop_label);
            let _ = writeln!(self.output, "  store i1 false, ptr {flag}");
            if cancel_async_child {
                let frame = self.temp();
                let _ = writeln!(self.output, "  {frame} = load ptr, ptr {pointer}");
                self.emit_cancel_future_frame(&frame, &drop.type_, drop.span);
            }
            let _ = writeln!(self.output, "  call void {dropper}(ptr {pointer})");
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
            self.start_block(&end_label);
        } else {
            if cancel_async_child {
                let frame = self.temp();
                let _ = writeln!(self.output, "  {frame} = load ptr, ptr {pointer}");
                self.emit_cancel_future_frame(&frame, &drop.type_, drop.span);
            }
            let _ = writeln!(self.output, "  call void {dropper}(ptr {pointer})");
        }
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
        if expression.ownership == ashe_ir::ValueOwnership::Owned
            && !self.consume_tracked_value(value)
        {
            self.emit_drop_value(value);
        }
    }

    pub(super) fn emit_error_drops(&mut self, abandoned: TemporaryMark) {
        self.emit_pending_temporary_drops(abandoned);
        for drop in self.current_error_drops.clone() {
            self.emit_drop_binding(&drop);
        }
    }

    /// Releases, newest first, the temporaries created after `mark` and still
    /// owned by an expression in progress, for an exit that abandons those
    /// expressions. Dispositions are unchanged: the code emitted after the exit
    /// still accounts for them.
    pub(super) fn emit_pending_temporary_drops(&mut self, mark: TemporaryMark) {
        for value in &self.pending_temporaries_since(mark) {
            self.emit_drop_value(value);
        }
    }

    pub(super) fn attach_debug_locations(&mut self, output_start: usize, location_id: usize) {
        let mut annotated = String::with_capacity(self.output.len() - output_start);
        let implicit_location_id = self.debug_info.and_then(|debug| {
            debug
                .function_implicit_locations
                .get(&self.function.name)
                .copied()
        });
        let mut in_compiler_cleanup = false;
        for line in self.output[output_start..].split_inclusive('\n') {
            let block_label = line.strip_suffix('\n').unwrap_or(line);
            if !block_label.starts_with("  ") && block_label.ends_with(':') {
                let cleanup_entry = block_label.starts_with("await.cleanup.")
                    || block_label.starts_with("error.cleanup.");
                let cleanup_successor = block_label.starts_with("drop.live.")
                    || block_label.starts_with("drop.end.")
                    || block_label.starts_with("taskgroup.cancel.");
                in_compiler_cleanup = cleanup_entry || (in_compiler_cleanup && cleanup_successor);
            }
            if line.starts_with("  ") && !line.contains("!dbg") {
                let instruction_location = if in_compiler_cleanup {
                    implicit_location_id.unwrap_or(location_id)
                } else {
                    location_id
                };
                if let Some(instruction) = line.strip_suffix('\n') {
                    let _ = writeln!(annotated, "{instruction}, !dbg !{instruction_location}");
                } else {
                    let _ = write!(annotated, "{line}, !dbg !{instruction_location}");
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
        // A coroutine frame has no reference count: a second owner frees it twice.
        if holds_future(type_) {
            self.report(
                CodegenErrorKind::OwnershipInvariant(
                    "a Future handle has one owner and cannot be retained",
                ),
                self.function.span,
            );
            return;
        }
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
            Type::Integer(_)
            | Type::Float32
            | Type::Float64
            | Type::Bool
            | Type::Char
            | Type::Unit
            | Type::OverflowError
            | Type::DivisionError
            | Type::TypeParameter(_)
            | Type::Future(..) => {}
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
        for initialization in &self.entry_initializations {
            let _ = writeln!(declarations, "  {initialization}");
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

    pub(super) fn register_owned_binding(&mut self, name: &str, span: Span, type_: &Type) {
        let key = (name.to_owned(), span);
        if (self.is_async || self.requires_drop_flags.contains(name))
            && self.module.contains_owned_storage(type_)
        {
            let flag = self.stack_slot("i1");
            self.entry_initializations
                .push(format!("store i1 false, ptr {flag}"));
            let _ = writeln!(self.output, "  store i1 true, ptr {flag}");
            self.await_cleanup = None;
            if self.is_async {
                if let Some(local) = self.binding_locals.get(&key) {
                    self.frame_obligations.push(FrameObligation {
                        name: name.to_owned(),
                        span,
                        local: local.clone(),
                        flag: flag.clone(),
                        async_child: self.async_group_children.contains(&key),
                    });
                } else {
                    self.report(
                        CodegenErrorKind::OwnershipInvariant(
                            "async cleanup owner has no registered storage",
                        ),
                        span,
                    );
                }
            }
            self.owned_flags.insert(key, flag);
            self.owned_binding_order.push((name.to_owned(), span));
        }
    }

    pub(super) fn source_return_type(&self) -> Type {
        match &self.function.return_type {
            Type::Future(output, _) => output.as_ref().clone(),
            type_ => type_.clone(),
        }
    }

    pub(super) fn set_binding_live(&mut self, name: &str, live: bool) {
        let Some(local) = self.locals.get(name) else {
            return;
        };
        let key = self
            .binding_locals
            .iter()
            .find(|(_, binding)| binding.pointer == local.pointer)
            .map(|(key, _)| key.clone());
        let Some(key) = key else {
            return;
        };
        let Some(flag) = self.owned_flags.get(&key).cloned() else {
            return;
        };
        if !live {
            self.moved_out_bindings.insert(key);
        }
        let _ = writeln!(self.output, "  store i1 {}, ptr {flag}", live);
    }
}

pub(super) fn holds_future(type_: &Type) -> bool {
    match type_ {
        Type::Future(..) => true,
        Type::Optional(inner) | Type::Array(inner) => holds_future(inner),
        Type::Tuple(elements) => elements.iter().any(holds_future),
        _ => false,
    }
}
