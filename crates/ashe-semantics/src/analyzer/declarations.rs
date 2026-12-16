use super::*;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn collect_protocols(&mut self) {
        for protocol in &self.program.protocols {
            if matches!(protocol.name.as_str(), "Equatable" | "Copyable") {
                self.error(
                    SemanticErrorKind::UnsupportedProtocol(protocol.name.clone()),
                    protocol.span,
                );
            } else if !self.protocol_names.insert(protocol.name.clone()) {
                self.error(
                    SemanticErrorKind::DuplicateProtocolDeclaration(protocol.name.clone()),
                    protocol.span,
                );
            }
        }
    }

    pub(super) fn collect_protocol_properties(&mut self) {
        let protocols = self.program.protocols.clone();
        for protocol in &protocols {
            if !self.protocol_names.contains(&protocol.name) {
                continue;
            }
            let mut names = HashSet::new();
            let mut properties = Vec::new();
            for property in &protocol.properties {
                if !names.insert(property.name.as_str()) {
                    self.error(
                        SemanticErrorKind::DuplicateProtocolProperty(property.name.clone()),
                        property.span,
                    );
                    continue;
                }
                if let Some(type_) = self.resolve_type(&property.type_name) {
                    properties.push((property.name.clone(), type_));
                }
            }
            self.protocol_properties
                .insert(protocol.name.clone(), properties);
        }
    }

    pub(super) fn collect_enums(&mut self) {
        let builtin_names = [
            "Int",
            "Float",
            "Float64",
            "Bool",
            "Char",
            "String",
            "Array",
            "OverflowError",
            "DivisionError",
            "ConversionError",
            "BoundsError",
            "ArithmeticError",
            "Result",
            "Error",
            "Unit",
        ];
        for enum_decl in &self.program.enums {
            if builtin_names.contains(&enum_decl.name.as_str())
                || self.enum_cases.contains_key(&enum_decl.name)
            {
                self.error(
                    SemanticErrorKind::DuplicateEnum(enum_decl.name.clone()),
                    enum_decl.span,
                );
                continue;
            }
            let mut cases = Vec::new();
            for case in &enum_decl.cases {
                if cases.contains(&case.name) {
                    self.error(
                        SemanticErrorKind::DuplicateEnumCase(case.name.clone()),
                        case.span,
                    );
                } else {
                    cases.push(case.name.clone());
                }
            }
            self.enum_cases.insert(enum_decl.name.clone(), cases);
        }
    }

    pub(super) fn collect_struct_names(&mut self) {
        let builtin_names = [
            "Int",
            "Float",
            "Float64",
            "Bool",
            "Char",
            "String",
            "Array",
            "OverflowError",
            "DivisionError",
            "ConversionError",
            "BoundsError",
            "ArithmeticError",
            "Result",
            "Error",
            "Unit",
        ];
        for declaration in &self.program.structs {
            if builtin_names.contains(&declaration.name.as_str())
                || self.enum_cases.contains_key(&declaration.name)
                || !self.struct_names.insert(declaration.name.clone())
            {
                self.error(
                    SemanticErrorKind::DuplicateStruct(declaration.name.clone()),
                    declaration.span,
                );
            }
        }
    }

    pub(super) fn collect_type_aliases(&mut self) {
        let builtin_names = [
            "Int",
            "Float",
            "Float64",
            "Bool",
            "Char",
            "String",
            "Array",
            "OverflowError",
            "DivisionError",
            "ConversionError",
            "BoundsError",
            "ArithmeticError",
            "Result",
            "Error",
            "Unit",
        ];
        for declaration in &self.program.type_aliases {
            let name = &declaration.name;
            if builtin_names.contains(&name.as_str())
                || self.enum_cases.contains_key(name)
                || self.struct_names.contains(name)
                || self.protocol_names.contains(name)
                || self.type_alias_declarations.contains_key(name)
            {
                self.error(
                    SemanticErrorKind::DuplicateTypeAlias(name.clone()),
                    declaration.span,
                );
                continue;
            }
            self.type_alias_declarations
                .insert(name.clone(), declaration.clone());
        }
        let names = self
            .program
            .type_aliases
            .iter()
            .filter(|declaration| self.type_alias_declarations.contains_key(&declaration.name))
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>();
        for name in names {
            self.resolve_type_alias(&name);
        }
    }

    pub(super) fn resolve_type_alias(&mut self, name: &str) -> Option<Type> {
        if let Some(type_) = self.type_aliases.get(name) {
            return Some(type_.clone());
        }
        let declaration = self.type_alias_declarations.get(name).cloned()?;
        if !self.resolving_type_aliases.insert(name.to_owned()) {
            self.error(
                SemanticErrorKind::RecursiveTypeAlias(name.to_owned()),
                declaration.span,
            );
            return None;
        }
        let type_ = self.resolve_type(&declaration.type_name);
        self.resolving_type_aliases.remove(name);
        if let Some(type_) = &type_ {
            self.type_aliases.insert(name.to_owned(), type_.clone());
        }
        type_
    }

    pub(super) fn collect_struct_fields(&mut self) {
        for declaration in &self.program.structs {
            if !self.struct_names.contains(&declaration.name) {
                continue;
            }
            let mut field_names = HashSet::new();
            let mut fields = Vec::new();
            for field in &declaration.fields {
                if !field_names.insert(field.name.clone()) {
                    self.error(
                        SemanticErrorKind::DuplicateStructField(field.name.clone()),
                        field.span,
                    );
                    continue;
                }
                if let Some(type_) = self.resolve_type(&field.type_name) {
                    fields.push((field.name.clone(), type_));
                }
            }
            self.struct_fields.insert(declaration.name.clone(), fields);
        }
    }

    pub(super) fn collect_type_conformances(&mut self) {
        for (name, conformances, span, type_) in self
            .program
            .structs
            .iter()
            .map(|declaration| {
                (
                    declaration.name.as_str(),
                    &declaration.conformances,
                    declaration.span,
                    Type::Struct(declaration.name.clone()),
                )
            })
            .chain(self.program.enums.iter().map(|declaration| {
                (
                    declaration.name.as_str(),
                    &declaration.conformances,
                    declaration.span,
                    Type::Enum(declaration.name.clone()),
                )
            }))
        {
            let mut seen = HashSet::new();
            for protocol in conformances {
                if !seen.insert(protocol) {
                    self.error(
                        SemanticErrorKind::DuplicateProtocolConformance(protocol.clone()),
                        span,
                    );
                    continue;
                }
                if !matches!(protocol.as_str(), "Equatable" | "Copyable")
                    && !self.protocol_names.contains(protocol)
                {
                    self.error(
                        SemanticErrorKind::UnsupportedProtocol(protocol.clone()),
                        span,
                    );
                    continue;
                }
                if !matches!(protocol.as_str(), "Equatable" | "Copyable") {
                    let requirements = self
                        .protocol_properties
                        .get(protocol)
                        .cloned()
                        .unwrap_or_default();
                    let properties_match = match &type_ {
                        Type::Struct(struct_name) => {
                            self.struct_fields.get(struct_name).is_some_and(|fields| {
                                requirements.iter().all(|(required_name, required_type)| {
                                    fields.iter().any(|(field_name, field_type)| {
                                        field_name == required_name && field_type == required_type
                                    })
                                })
                            })
                        }
                        Type::Enum(_) => requirements.is_empty(),
                        _ => false,
                    };
                    if !properties_match {
                        self.error(
                            SemanticErrorKind::TypeDoesNotConform {
                                type_: type_.clone(),
                                protocol: protocol.clone(),
                            },
                            span,
                        );
                        continue;
                    }
                }
                if protocol == "Equatable" && !self.is_comparable_type(&type_) {
                    self.error(
                        SemanticErrorKind::TypeDoesNotConform {
                            type_: type_.clone(),
                            protocol: protocol.clone(),
                        },
                        span,
                    );
                    continue;
                }
                if protocol == "Equatable" {
                    self.equatable_types.insert(name.to_owned());
                }
                if protocol == "Copyable" && !self.is_copyable_type(&type_) {
                    self.error(
                        SemanticErrorKind::TypeDoesNotConform {
                            type_: type_.clone(),
                            protocol: protocol.clone(),
                        },
                        span,
                    );
                    continue;
                }
                self.protocol_conformances
                    .insert((name.to_owned(), protocol.clone()));
            }
        }
    }

    pub(super) fn collect_enum_payloads(&mut self) {
        for declaration in &self.program.enums {
            for case in &declaration.cases {
                let payload_types = case
                    .payload_types
                    .iter()
                    .filter_map(|type_name| self.resolve_type(type_name))
                    .collect::<Vec<_>>();
                self.enum_payloads
                    .insert((declaration.name.clone(), case.name.clone()), payload_types);
            }
        }
    }

    pub(super) fn validate_value_type_layouts(&mut self) {
        let mut roots = self
            .struct_names
            .iter()
            .cloned()
            .chain(self.enum_cases.keys().cloned())
            .collect::<Vec<_>>();
        roots.sort();
        let mut reported = HashSet::new();
        for name in roots {
            let mut visiting = Vec::new();
            if let Some(cycle_member) = self.value_type_cycle(&name, &mut visiting)
                && reported.insert(cycle_member.clone())
            {
                let span = self
                    .program
                    .structs
                    .iter()
                    .find(|candidate| candidate.name == cycle_member)
                    .map(|candidate| candidate.span)
                    .or_else(|| {
                        self.program
                            .enums
                            .iter()
                            .find(|candidate| candidate.name == cycle_member)
                            .map(|candidate| candidate.span)
                    })
                    .unwrap_or(self.program.span);
                let kind = if self.struct_names.contains(&cycle_member) {
                    SemanticErrorKind::RecursiveStruct(cycle_member)
                } else {
                    SemanticErrorKind::RecursiveValueType(cycle_member)
                };
                self.error(kind, span);
            }
        }
    }

    pub(super) fn value_type_cycle(
        &self,
        name: &str,
        visiting: &mut Vec<String>,
    ) -> Option<String> {
        if visiting.iter().any(|visited| visited == name) {
            return Some(name.to_owned());
        }
        visiting.push(name.to_owned());
        let struct_fields = self
            .struct_fields
            .get(name)
            .into_iter()
            .flatten()
            .map(|(_, type_)| type_);
        let enum_payloads = self
            .enum_payloads
            .iter()
            .filter(|((enum_name, _), _)| enum_name == name)
            .flat_map(|(_, payload_types)| payload_types.iter());
        for type_ in struct_fields.chain(enum_payloads) {
            for nested in inline_value_types(type_) {
                if let Some(cycle) = self.value_type_cycle(&nested, visiting) {
                    return Some(cycle);
                }
            }
        }
        visiting.pop();
        None
    }
}
