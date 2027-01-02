use super::*;
use crate::function_core::holds_future;

impl ModuleEmitter {
    pub(super) fn function_symbol(&self, name: &str) -> String {
        if self.library_mode {
            format!("@ashe_impl_{name}")
        } else {
            format!("@ashe_{name}")
        }
    }

    pub(super) fn validate_array_element_layout(
        &self,
        type_: &Type,
    ) -> Result<(), CodegenErrorKind> {
        match self.type_layout(type_) {
            Some((size, _)) if size <= i64::MAX as u128 => Ok(()),
            Some(_) => Err(CodegenErrorKind::TypeLayoutTooLarge(type_.clone())),
            None => Err(CodegenErrorKind::UnsupportedType(type_.clone())),
        }
    }

    pub(super) fn type_layout(&self, type_: &Type) -> Option<(u128, u128)> {
        self.type_layout_inner(type_, &mut HashSet::new(), &mut HashMap::new())
    }

    pub(super) fn type_layout_inner(
        &self,
        type_: &Type,
        visiting: &mut HashSet<Type>,
        cache: &mut HashMap<Type, Option<(u128, u128)>>,
    ) -> Option<(u128, u128)> {
        if let Some(layout) = cache.get(type_) {
            return *layout;
        }
        let layout = match type_ {
            Type::Bool => Some((1, 1)),
            Type::Char => Some((4, 4)),
            Type::Integer(kind) => {
                let bytes = u128::from(kind.bits / 8);
                Some((bytes, bytes))
            }
            Type::Float32 => Some((4, 4)),
            Type::Float64 => Some((8, 8)),
            Type::String
            | Type::Error
            | Type::OverflowError
            | Type::DivisionError
            | Type::BoundsError => Some((8, 8)),
            Type::Array(_) => Some((16, 8)),
            Type::Optional(inner) => self
                .type_layout_inner(inner, visiting, cache)
                .and_then(|inner| layout_struct(&[(1, 1), inner])),
            Type::Tuple(elements) => {
                let layouts = elements
                    .iter()
                    .map(|element| self.type_layout_inner(element, visiting, cache))
                    .collect::<Option<Vec<_>>>();
                layouts.and_then(|layouts| layout_struct(&layouts))
            }
            Type::Struct(name) => {
                let type_key = type_.clone();
                if !visiting.insert(type_key.clone()) {
                    return None;
                }
                let fields = self.structs.get(name).and_then(|structure| {
                    structure
                        .fields
                        .iter()
                        .map(|field| self.type_layout_inner(&field.type_, visiting, cache))
                        .collect::<Option<Vec<_>>>()
                });
                visiting.remove(&type_key);
                fields.and_then(|fields| layout_struct(&fields))
            }
            Type::Enum(name) => {
                let type_key = type_.clone();
                if !visiting.insert(type_key.clone()) {
                    return None;
                }
                let case_layouts = self.enums.get(name).and_then(|enum_| {
                    enum_
                        .cases
                        .iter()
                        .map(|case| {
                            if case.payload_types.is_empty() {
                                Some((1, 1)) // Payload-free cases use i8 in LLVM IR.
                            } else {
                                let fields = case
                                    .payload_types
                                    .iter()
                                    .map(|payload| self.type_layout_inner(payload, visiting, cache))
                                    .collect::<Option<Vec<_>>>()?;
                                layout_struct(&fields)
                            }
                        })
                        .collect::<Option<Vec<_>>>()
                });
                visiting.remove(&type_key);
                case_layouts.and_then(|case_layouts| {
                    layout_struct(&case_layouts)
                        .and_then(|payload| layout_struct(&[(4, 4), payload]))
                })
            }
            Type::Future(..) => Some((8, 8)),
            Type::Unit | Type::TypeParameter(_) => None,
        };
        cache.insert(type_.clone(), layout);
        layout
    }

    pub(super) fn contains_owned_storage(&mut self, type_: &Type) -> bool {
        let Self {
            enums,
            structs,
            owned_storage_visiting,
            ..
        } = self;
        owned_storage_visiting.clear();
        Self::contains_owned_storage_inner(enums, structs, type_, owned_storage_visiting)
    }

    fn contains_owned_storage_inner(
        enums: &HashMap<String, Enum>,
        structs: &HashMap<String, Struct>,
        type_: &Type,
        visiting: &mut HashSet<Type>,
    ) -> bool {
        if !visiting.insert(type_.clone()) {
            return false;
        }
        let contains = match type_ {
            Type::Array(_) | Type::String | Type::Error | Type::BoundsError | Type::Future(..) => {
                true
            }
            Type::Optional(inner) => {
                Self::contains_owned_storage_inner(enums, structs, inner, visiting)
            }
            Type::Tuple(elements) => elements.iter().any(|element| {
                Self::contains_owned_storage_inner(enums, structs, element, visiting)
            }),
            Type::Struct(name) => structs.get(name).is_some_and(|structure| {
                structure.fields.iter().any(|field| {
                    Self::contains_owned_storage_inner(enums, structs, &field.type_, visiting)
                })
            }),
            Type::Enum(name) => enums.get(name).is_some_and(|enum_| {
                enum_.cases.iter().any(|case| {
                    case.payload_types.iter().any(|payload| {
                        Self::contains_owned_storage_inner(enums, structs, payload, visiting)
                    })
                })
            }),
            _ => false,
        };
        visiting.remove(type_);
        contains
    }

    pub(super) fn drop_glue_for(&mut self, type_: &Type) -> Option<String> {
        if !self.contains_owned_storage(type_) {
            return None;
        }
        if let Some(name) = self.drop_glue.get(type_) {
            return Some(name.clone());
        }
        let name = format!("@ashe_drop_{}", self.next_drop_glue);
        self.next_drop_glue += 1;
        self.drop_glue.insert(type_.clone(), name.clone());
        let definition = self.emit_drop_glue(type_, &name);
        self.value_glue_definitions.push(definition);
        Some(name)
    }

    /// Defines, once and only in modules that need it, the release of an array
    /// one of whose elements was taken.
    pub(super) fn array_take_helper(&mut self) -> &'static str {
        if !self.defines_array_take {
            self.defines_array_take = true;
            self.value_glue_definitions
                .push(crate::runtime::ARRAY_TAKE_RUNTIME.to_owned());
        }
        "@ashe.array.take"
    }

    pub(super) fn emit_drop_glue(&mut self, type_: &Type, name: &str) -> String {
        let mut output = format!("define internal void {name}(ptr %value) {{\nentry:\n");
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                output.push_str(
                    "  %string = load ptr, ptr %value\n  call void @ashe_string_release(ptr %string)\n  ret void\n}",
                );
            }
            Type::Array(element_type) => {
                let element_llvm = llvm_type(element_type).expect("array element has LLVM type");
                output.push_str(
                    "  %data.slot = getelementptr { ptr, i64 }, ptr %value, i32 0, i32 0\n  %data = load ptr, ptr %data.slot\n  %length.slot = getelementptr { ptr, i64 }, ptr %value, i32 0, i32 1\n  %length = load i64, ptr %length.slot\n",
                );
                let _ = writeln!(
                    output,
                    "  %end = getelementptr {element_llvm}, ptr null, i64 1"
                );
                output.push_str("  %stride = ptrtoint ptr %end to i64\n");
                let dropper = self
                    .drop_glue_for(element_type)
                    .unwrap_or_else(|| "null".to_owned());
                let _ = writeln!(
                    output,
                    "  call void @ashe_array_release(ptr %data, i64 %length, i64 %stride, ptr {dropper})"
                );
                output.push_str("  ret void\n}");
            }
            Type::Optional(inner) => {
                let optional_llvm = llvm_type(type_).expect("optional has LLVM type");
                let _ = writeln!(
                    output,
                    "  %present.slot = getelementptr {optional_llvm}, ptr %value, i32 0, i32 0"
                );
                output.push_str(
                    "  %present = load i1, ptr %present.slot\n  br i1 %present, label %some, label %done\nsome:\n",
                );
                let _ = writeln!(
                    output,
                    "  %payload = getelementptr {optional_llvm}, ptr %value, i32 0, i32 1"
                );
                let dropper = self
                    .drop_glue_for(inner)
                    .expect("optional contains owned storage");
                let _ = writeln!(output, "  call void {dropper}(ptr %payload)");
                output.push_str("  br label %done\ndone:\n  ret void\n}");
            }
            Type::Tuple(elements) => {
                let tuple_llvm = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    if let Some(dropper) = self.drop_glue_for(element_type) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr {tuple_llvm}, ptr %value, i32 0, i32 {index}"
                        );
                        let _ = writeln!(output, "  call void {dropper}(ptr %field{index})");
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Struct(struct_name) => {
                let fields = self
                    .structs
                    .get(struct_name)
                    .expect("drop glue struct exists")
                    .fields
                    .clone();
                for (index, field) in fields.iter().enumerate() {
                    if let Some(dropper) = self.drop_glue_for(&field.type_) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr %ashe.struct.{struct_name}, ptr %value, i32 0, i32 {index}"
                        );
                        let _ = writeln!(output, "  call void {dropper}(ptr %field{index})");
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Future(..) => {
                let _ = writeln!(
                    output,
                    "  %frame = load ptr, ptr %value\n  call void {FUTURE_DESTROY}(ptr %frame)\n  ret void\n}}"
                );
            }
            Type::Enum(enum_name) => {
                let enum_ = self
                    .enums
                    .get(enum_name)
                    .expect("drop glue enum exists")
                    .clone();
                let _ = writeln!(
                    output,
                    "  %tag.slot = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 0"
                );
                output.push_str(
                    "  %tag = load i32, ptr %tag.slot\n  switch i32 %tag, label %drop.done [",
                );
                let labels = (0..enum_.cases.len())
                    .map(|index| format!("drop.case.{index}"))
                    .collect::<Vec<_>>();
                for (index, label) in labels.iter().enumerate() {
                    let _ = write!(output, " i32 {index}, label %{label}");
                }
                output.push_str(" ]\n");
                for (case_index, (case, label)) in enum_.cases.iter().zip(labels.iter()).enumerate()
                {
                    let _ = writeln!(output, "{label}:");
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        if let Some(dropper) = self.drop_glue_for(payload_type) {
                            let _ = writeln!(
                                output,
                                "  %payload{case_index}_{payload_index} = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 1, i32 {case_index}, i32 {payload_index}"
                            );
                            let _ = writeln!(
                                output,
                                "  call void {dropper}(ptr %payload{case_index}_{payload_index})"
                            );
                        }
                    }
                    output.push_str("  br label %drop.done\n");
                }
                output.push_str("drop.done:\n  ret void\n}");
            }
            _ => unreachable!("drop glue requested for a type without owned storage"),
        }
        output.push('\n');
        output
    }

    /// Retain for an element copied into a new buffer. A `Future` has one owner, so its
    /// array is never shared and the copy only relocates it.
    pub(super) fn copied_element_retain(&mut self, type_: &Type) -> Option<String> {
        if holds_future(type_) {
            return None;
        }
        self.retain_glue_for(type_)
    }

    pub(super) fn retain_glue_for(&mut self, type_: &Type) -> Option<String> {
        if !self.contains_owned_storage(type_) {
            return None;
        }
        if let Some(name) = self.retain_glue.get(type_) {
            return Some(name.clone());
        }
        let name = format!("@ashe_retain_{}", self.next_retain_glue);
        self.next_retain_glue += 1;
        self.retain_glue.insert(type_.clone(), name.clone());
        let definition = self.emit_retain_glue(type_, &name);
        self.value_glue_definitions.push(definition);
        Some(name)
    }

    pub(super) fn emit_retain_glue(&mut self, type_: &Type, name: &str) -> String {
        let mut output = format!("define internal void {name}(ptr %value) {{\nentry:\n");
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                output.push_str(
                    "  %string = load ptr, ptr %value\n  call void @ashe_string_retain(ptr %string)\n  ret void\n}",
                );
            }
            Type::Array(_) => {
                output.push_str(
                    "  %data.slot = getelementptr { ptr, i64 }, ptr %value, i32 0, i32 0\n  %data = load ptr, ptr %data.slot\n  call void @ashe_array_retain(ptr %data)\n  ret void\n}",
                );
            }
            Type::Optional(inner) => {
                let optional_llvm = llvm_type(type_).expect("optional has LLVM type");
                output.push_str(&format!(
                    "  %present.slot = getelementptr {optional_llvm}, ptr %value, i32 0, i32 0\n  %present = load i1, ptr %present.slot\n  br i1 %present, label %some, label %done\nsome:\n"
                ));
                let retain = self
                    .retain_glue_for(inner)
                    .expect("optional contains owned storage");
                let _ = writeln!(
                    output,
                    "  %payload = getelementptr {optional_llvm}, ptr %value, i32 0, i32 1\n  call void {retain}(ptr %payload)\n  br label %done\ndone:\n  ret void\n}}"
                );
            }
            Type::Tuple(elements) => {
                let tuple_llvm = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    if let Some(retain) = self.retain_glue_for(element_type) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr {tuple_llvm}, ptr %value, i32 0, i32 {index}\n  call void {retain}(ptr %field{index})"
                        );
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Struct(struct_name) => {
                let fields = self
                    .structs
                    .get(struct_name)
                    .expect("retain glue struct exists")
                    .fields
                    .clone();
                for (index, field) in fields.iter().enumerate() {
                    if let Some(retain) = self.retain_glue_for(&field.type_) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr %ashe.struct.{struct_name}, ptr %value, i32 0, i32 {index}\n  call void {retain}(ptr %field{index})"
                        );
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Enum(enum_name) => {
                let enum_ = self
                    .enums
                    .get(enum_name)
                    .expect("retain glue enum exists")
                    .clone();
                let _ = writeln!(
                    output,
                    "  %tag.slot = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 0\n  %tag = load i32, ptr %tag.slot\n  switch i32 %tag, label %retain.done ["
                );
                let labels = (0..enum_.cases.len())
                    .map(|index| format!("retain.case.{index}"))
                    .collect::<Vec<_>>();
                for (index, label) in labels.iter().enumerate() {
                    let _ = write!(output, " i32 {index}, label %{label}");
                }
                output.push_str(" ]\n");
                for (case_index, (case, label)) in enum_.cases.iter().zip(labels.iter()).enumerate()
                {
                    let _ = writeln!(output, "{label}:");
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        if let Some(retain) = self.retain_glue_for(payload_type) {
                            let _ = writeln!(
                                output,
                                "  %payload{case_index}_{payload_index} = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 1, i32 {case_index}, i32 {payload_index}\n  call void {retain}(ptr %payload{case_index}_{payload_index})"
                            );
                        }
                    }
                    output.push_str("  br label %retain.done\n");
                }
                output.push_str("retain.done:\n  ret void\n}");
            }
            _ => unreachable!("retain glue requested for a type without owned storage"),
        }
        output.push('\n');
        output
    }

    pub(super) fn string_pointer(&mut self, value: &str) -> String {
        let name = if let Some(name) = self.strings.get(value) {
            name.clone()
        } else {
            let name = format!(".ashe.str.{}", self.strings.len());
            self.strings.insert(value.to_owned(), name.clone());
            name
        };
        format!("@{name}")
    }

    pub(super) fn c_string_pointer(&mut self, value: &str) -> String {
        let descriptor = self.string_pointer(value);
        let name = descriptor.trim_start_matches('@');
        format!("@{name}.bytes")
    }
}

impl ModuleEmitter {
    pub(super) fn ensure_cancel_future_helper(
        &mut self,
        promise_type: &str,
        alignment: u128,
    ) -> String {
        let key = (promise_type.to_owned(), alignment);
        if let Some(name) = self.cancel_future_helpers.get(&key) {
            return name.clone();
        }
        let id = self.cancel_future_helpers.len();
        let name = format!("__ashe.cancel.future.{id}");
        let definition = format!(
            "define private void @{name}(ptr %frame) noinline {{
entry:
  %done0 = call i1 {FUTURE_IS_COMPLETE}(ptr %frame)
  br i1 %done0, label %done, label %request
request:
  %promise = call ptr @llvm.coro.promise(ptr %frame, i32 {alignment}, i1 false)
  %cancel_slot = getelementptr {promise_type}, ptr %promise, i32 0, i32 5
  store i1 true, ptr %cancel_slot
  call void @ashe_io_select_frame_current(ptr %frame)
  call void @ashe_io_request_cancel_current()
  br label %poll
poll:
  %done1 = call i1 {FUTURE_IS_COMPLETE}(ptr %frame)
  br i1 %done1, label %done, label %wait
wait:
  %ready = call i32 @ashe_io_queue_wait_current()
  %available = icmp ne i32 %ready, 0
  br i1 %available, label %resume, label %done
resume:
  call void {FUTURE_RESUME}(ptr %frame)
  br label %poll
done:
  call void @ashe_io_queue_finish_current(i32 1)
  ret void
}}
"
        );
        self.value_glue_definitions.push(definition);
        self.cancel_future_helpers.insert(key, name.clone());
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_storage_classification_reuses_scratch_and_handles_recursive_types() {
        let mut module = ModuleEmitter::default();
        module.structs.insert(
            "Node".to_owned(),
            Struct {
                name: "Node".to_owned(),
                fields: vec![
                    ashe_ir::StructField {
                        name: "next".to_owned(),
                        type_: Type::Optional(Box::new(Type::Struct("Node".to_owned()))),
                    },
                    ashe_ir::StructField {
                        name: "value".to_owned(),
                        type_: Type::String,
                    },
                ],
            },
        );
        module.structs.insert(
            "Point".to_owned(),
            Struct {
                name: "Point".to_owned(),
                fields: vec![ashe_ir::StructField {
                    name: "x".to_owned(),
                    type_: Type::Integer(IntegerKind::INT),
                }],
            },
        );

        assert!(!module.contains_owned_storage(&Type::Struct("Point".to_owned())));
        let retained_capacity = module.owned_storage_visiting.capacity();
        assert!(retained_capacity > 0);
        assert!(!module.contains_owned_storage(&Type::Struct("Point".to_owned())));
        assert!(module.contains_owned_storage(&Type::Struct("Node".to_owned())));
        assert!(module.contains_owned_storage(&Type::Tuple(vec![
            Type::Struct("Point".to_owned()),
            Type::Future(Box::new(Type::Integer(IntegerKind::INT)), None),
        ])));
        assert!(!module.contains_owned_storage(&Type::Struct("Point".to_owned())));
        assert_eq!(module.owned_storage_visiting.capacity(), retained_capacity);
    }

    #[test]
    fn cancel_future_helpers_deduplicate_and_avoid_ffi_collisions() {
        let mut module = ModuleEmitter::default();
        let first = module.ensure_cancel_future_helper("%promise.int", 8);
        let duplicate = module.ensure_cancel_future_helper("%promise.int", 8);
        let different_type = module.ensure_cancel_future_helper("%promise.string", 8);
        let different_align = module.ensure_cancel_future_helper("%promise.int", 16);

        assert_eq!(first, duplicate);
        assert_ne!(first, different_type);
        assert_ne!(first, different_align);
        assert_eq!(module.value_glue_definitions.len(), 3);

        for name in [&first, &different_type, &different_align] {
            assert!(
                name.starts_with("__ashe.cancel.future.") && name.contains('.'),
                "helper symbol must use dot separator to avoid FFI collisions: {name}"
            );
        }

        let def = &module.value_glue_definitions[0];
        assert!(def.contains("noinline"));
        assert!(def.contains("\n  %done0 = call i1 "));
        assert!(def.contains("\n  ret void\n"));
    }
}
