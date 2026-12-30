use super::builtins::BuiltinProtocol;
use super::*;

impl Type {
    /// Struct and enum declarations cannot spell a `Future`, so only the
    /// structural types can hold one.
    pub(super) fn holds_future(&self) -> bool {
        match self {
            Type::Future(..) => true,
            Type::Optional(inner) | Type::Array(inner) => inner.holds_future(),
            Type::Tuple(elements) => elements.iter().any(Type::holds_future),
            _ => false,
        }
    }
}

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn is_copyable_type(&self, type_: &Type) -> bool {
        self.is_copyable_type_with_seen(type_, &mut HashSet::new())
    }

    pub(super) fn is_repeatable_future_type(&self, type_: &Type) -> bool {
        let Type::Future(output, failure) = type_ else {
            return false;
        };

        self.is_copyable_type(output)
            && failure
                .as_deref()
                .is_none_or(|failure| self.is_copyable_type(failure))
    }

    fn is_copyable_type_with_seen(&self, type_: &Type, seen: &mut HashSet<String>) -> bool {
        match type_ {
            Type::TypeParameter(name) => {
                self.current_protocol_constraints
                    .get(name)
                    .is_some_and(|constraints| {
                        constraints.iter().any(|item| {
                            BuiltinProtocol::from_name(item) == Some(BuiltinProtocol::Copyable)
                        })
                    })
            }
            Type::Optional(inner) | Type::Array(inner) => {
                self.is_copyable_type_with_seen(inner, seen)
            }
            Type::Future(..) => false,
            // Per-instance Copyable is derived from substituted fields in CORE-3c-4
            // (design D3). Until then an instance is conservatively not Copyable.
            Type::GenericStruct(_) => false,
            Type::Tuple(elements) => elements
                .iter()
                .all(|element| self.is_copyable_type_with_seen(element, seen)),
            Type::Struct(name) => {
                if !seen.insert(name.clone()) {
                    return true;
                }
                let copyable = self.struct_fields.get(name).is_some_and(|fields| {
                    fields
                        .iter()
                        .all(|(_, field)| self.is_copyable_type_with_seen(field, seen))
                });
                seen.remove(name);
                copyable
            }
            Type::Enum(name) => {
                if !seen.insert(name.clone()) {
                    return true;
                }
                let copyable = self.enum_cases.get(name).is_some_and(|cases| {
                    cases.iter().all(|case| {
                        self.enum_payloads
                            .get(&(name.clone(), case.clone()))
                            .is_some_and(|payloads| {
                                payloads
                                    .iter()
                                    .all(|payload| self.is_copyable_type_with_seen(payload, seen))
                            })
                    })
                });
                seen.remove(name);
                copyable
            }
            Type::Integer(_)
            | Type::Float32
            | Type::Float64
            | Type::Bool
            | Type::Char
            | Type::String
            | Type::OverflowError
            | Type::DivisionError
            | Type::BoundsError
            | Type::Error
            | Type::Unit => true,
        }
    }

    pub(super) fn is_comparable_type(&self, type_: &Type) -> bool {
        self.is_comparable_type_with_seen(type_, &mut HashSet::new())
    }

    pub(super) fn is_comparable_type_with_seen(
        &self,
        type_: &Type,
        seen: &mut HashSet<String>,
    ) -> bool {
        match type_ {
            Type::TypeParameter(name) => self.current_equatable_parameters.contains(name),
            Type::Optional(inner) => self.is_comparable_type_with_seen(inner, seen),
            Type::Future(..) => false,
            Type::Enum(name) => {
                if !seen.insert(name.clone()) {
                    return false;
                }
                let comparable = self.enum_cases.get(name).is_some_and(|cases| {
                    cases.iter().all(|case| {
                        self.enum_payloads
                            .get(&(name.clone(), case.clone()))
                            .is_some_and(|payloads| {
                                payloads
                                    .iter()
                                    .all(|payload| self.is_comparable_type_with_seen(payload, seen))
                            })
                    })
                });
                seen.remove(name);
                comparable
            }
            Type::Struct(name) => {
                if !seen.insert(name.clone()) {
                    return false;
                }
                let comparable = self.struct_fields.get(name).is_some_and(|fields| {
                    fields
                        .iter()
                        .all(|(_, field_type)| self.is_comparable_type_with_seen(field_type, seen))
                });
                seen.remove(name);
                comparable
            }
            _ => is_comparable(type_),
        }
    }

    pub(super) fn type_conforms_to_protocol(&self, type_: &Type, protocol: &str) -> bool {
        match BuiltinProtocol::from_name(protocol) {
            Some(BuiltinProtocol::Copyable) => self.is_copyable_type(type_),
            Some(BuiltinProtocol::Equatable) => match type_ {
                Type::Optional(inner) => self.type_conforms_to_protocol(inner, protocol),
                Type::TypeParameter(name) => self.current_equatable_parameters.contains(name),
                Type::Struct(name) | Type::Enum(name) => self.equatable_types.contains(name),
                _ => is_comparable(type_),
            },
            None => match type_ {
                Type::TypeParameter(name) => self
                    .current_protocol_constraints
                    .get(name)
                    .is_some_and(|constraints| constraints.iter().any(|item| item == protocol)),
                Type::Struct(name) | Type::Enum(name) => self
                    .protocol_conformances
                    .contains(&(name.clone(), protocol.to_owned())),
                _ => false,
            },
        }
    }

    pub(super) fn protocol_property_type(
        &mut self,
        type_parameter: &str,
        property: &str,
        span: Span,
        name_span: Span,
    ) -> Option<Type> {
        let candidates = self
            .current_protocol_constraints
            .get(type_parameter)
            .into_iter()
            .flatten()
            .filter_map(|protocol| {
                self.protocol_properties
                    .get(protocol)
                    .and_then(|properties| {
                        properties
                            .iter()
                            .find(|(name, _)| name == property)
                            .map(|(_, type_)| type_.clone())
                    })
            })
            .collect::<Vec<_>>();

        let Some(type_) = candidates.first().cloned() else {
            self.error(
                SemanticErrorKind::UnknownProtocolProperty {
                    type_parameter: type_parameter.to_owned(),
                    property: property.to_owned(),
                },
                span,
            );
            return None;
        };
        if candidates.iter().any(|candidate| candidate != &type_) {
            self.error(
                SemanticErrorKind::ConflictingProtocolProperty(property.to_owned()),
                span,
            );
            return None;
        }
        self.record_requirements(type_parameter, property, name_span);
        Some(type_)
    }

    /// A property reached through several bounds belongs to each requirement
    /// that declares it.
    fn record_requirements(&mut self, type_parameter: &str, property: &str, span: Span) {
        let Some(recorder) = &mut self.recorder else {
            return;
        };
        for protocol in self
            .current_protocol_constraints
            .get(type_parameter)
            .into_iter()
            .flatten()
        {
            let declares = self
                .protocol_properties
                .get(protocol)
                .is_some_and(|properties| properties.iter().any(|(name, _)| name == property));
            if declares {
                recorder.record_member(span, MemberKind::Requirement, protocol, property);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn future_replay_requires_copyable_output_and_failure() {
        let source = "fn main() {}";
        let program = ashe_parser::parse(source).expect("test program parses");
        let mut analyzer = Analyzer::new(source, &program, true);

        assert!(analyzer.is_repeatable_future_type(&Type::Future(
            Box::new(Type::Integer(IntegerKind::INT)),
            None
        )));
        assert!(analyzer.is_repeatable_future_type(&Type::Future(
            Box::new(Type::Integer(IntegerKind::INT)),
            Some(Box::new(Type::Error))
        )));
        assert!(!analyzer.is_repeatable_future_type(&Type::Future(
            Box::new(Type::Integer(IntegerKind::INT)),
            Some(Box::new(Type::Future(
                Box::new(Type::Integer(IntegerKind::INT)),
                None
            )))
        )));
        assert!(!analyzer.is_repeatable_future_type(&Type::Future(
            Box::new(Type::Future(
                Box::new(Type::Integer(IntegerKind::INT)),
                None
            )),
            Some(Box::new(Type::Error))
        )));
        let generic_future = Type::Future(
            Box::new(Type::Integer(IntegerKind::INT)),
            Some(Box::new(Type::TypeParameter("E".to_owned()))),
        );
        assert!(!analyzer.is_repeatable_future_type(&generic_future));
        analyzer
            .current_protocol_constraints
            .insert("E".to_owned(), vec!["Copyable".to_owned()]);
        assert!(analyzer.is_repeatable_future_type(&generic_future));
    }
}
