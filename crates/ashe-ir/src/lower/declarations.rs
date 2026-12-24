use super::*;
use crate::IntegerKind;

impl Lowerer<'_> {
    pub(super) fn function(
        &mut self,
        function: &AstFunction,
        specialized_name: Option<&str>,
    ) -> (Function, bool) {
        let previous_requires_owned_rewrite =
            std::mem::replace(&mut self.requires_owned_rewrite, false);
        let previous_specialized_name = std::mem::replace(
            &mut self.current_specialized_name,
            specialized_name.unwrap_or_default().to_owned(),
        );
        let parameters: Vec<Parameter> = function
            .parameters
            .iter()
            .map(|parameter| Parameter {
                name: parameter.name.clone(),
                ownership: match parameter.ownership {
                    ashe_ast::ParameterOwnership::Borrow => ParameterOwnership::Borrow,
                    ashe_ast::ParameterOwnership::BorrowMutable => {
                        ParameterOwnership::BorrowMutable
                    }
                    ashe_ast::ParameterOwnership::Own => ParameterOwnership::Own,
                    ashe_ast::ParameterOwnership::Copy => ParameterOwnership::Copy,
                },
                type_: self.type_name(&parameter.type_name),
                span: parameter.span,
            })
            .collect();
        for parameter in &parameters {
            if matches!(
                parameter.ownership,
                ParameterOwnership::Own
                    | ParameterOwnership::Copy
                    | ParameterOwnership::BorrowMutable
            ) {
                self.mark_owned_storage(&parameter.type_);
            }
        }
        let return_type = self
            .analysis
            .inferred_function_returns
            .get(&function.name)
            .cloned()
            .map(from_semantic_type)
            .map(|type_| substitute_ir_type(type_, &self.substitutions))
            .or_else(|| {
                function
                    .return_type
                    .as_ref()
                    .map(|type_name| self.type_name(type_name))
            })
            .unwrap_or(Type::Unit);
        let return_type = if function.async_span.is_some() {
            Type::Future(
                Box::new(return_type),
                function
                    .throws_type
                    .as_ref()
                    .map(|type_name| Box::new(self.type_name(type_name))),
            )
        } else {
            return_type
        };
        let throws_type = function
            .throws_type
            .as_ref()
            .map(|type_name| self.type_name(type_name));
        let body = function
            .body
            .statements
            .iter()
            .map(|statement| self.statement(statement))
            .collect();
        let requires_owned_rewrite = self.requires_owned_rewrite;
        self.requires_owned_rewrite = previous_requires_owned_rewrite;
        self.current_specialized_name = previous_specialized_name;
        (
            Function {
                name: specialized_name.unwrap_or(&function.name).to_owned(),
                parameters,
                return_type,
                throws_type,
                body,
                span: function.span,
            },
            requires_owned_rewrite,
        )
    }

    pub(super) fn type_name(&mut self, type_name: &TypeName) -> Type {
        let base = match &type_name.kind {
            TypeNameKind::Tuple(elements) => Some(Type::Tuple(
                elements
                    .iter()
                    .map(|element| self.type_name(element))
                    .collect(),
            )),
            TypeNameKind::Named { name, arguments } => match name.as_str() {
                _ if IntegerKind::from_type_name(name).is_some() => {
                    IntegerKind::from_type_name(name).map(Type::Integer)
                }
                "Float" | "Float64" => Some(Type::Float64),
                "Bool" => Some(Type::Bool),
                "Char" => Some(Type::Char),
                "String" => Some(Type::String),
                "OverflowError" => Some(Type::OverflowError),
                "DivisionError" => Some(Type::DivisionError),
                "ConversionError" => Some(Type::ConversionError),
                "BoundsError" => Some(Type::BoundsError),
                "Result" if arguments.len() == 2 => {
                    let success_type = self.type_name(&arguments[0]);
                    let failure_type = self.type_name(&arguments[1]);
                    self.analysis
                        .synthetic_enums
                        .iter()
                        .find(|enum_| {
                            enum_.name.starts_with("__AsheResult")
                                && enum_
                                    .cases
                                    .first()
                                    .and_then(|case| case.payload_types.first().cloned())
                                    .map(from_semantic_type)
                                    == Some(success_type.clone())
                                && enum_
                                    .cases
                                    .get(1)
                                    .and_then(|case| case.payload_types.first().cloned())
                                    .map(from_semantic_type)
                                    == Some(failure_type.clone())
                        })
                        .map(|enum_| Type::Enum(enum_.name.clone()))
                }
                "Array" if arguments.len() == 1 => {
                    let inner = self.type_name(&arguments[0]);
                    Some(Type::Array(Box::new(inner)))
                }
                _ if arguments.is_empty() && self.substitutions.contains_key(name) => {
                    self.substitutions.get(name).cloned()
                }
                _ if arguments.is_empty() && self.enums.iter().any(|enum_| enum_.name == *name) => {
                    Some(Type::Enum(name.clone()))
                }
                _ if arguments.is_empty() && self.struct_names.iter().any(|item| item == name) => {
                    Some(Type::Struct(name.clone()))
                }
                _ if arguments.is_empty() => self
                    .analysis
                    .type_aliases
                    .get(name)
                    .cloned()
                    .map(from_semantic_type)
                    .map(|type_| substitute_ir_type(type_, &self.substitutions)),
                _ => None,
            },
        };
        match base {
            Some(type_) if type_name.optional => Type::Optional(Box::new(type_)),
            Some(type_) => type_,
            None => {
                self.errors.push(LoweringError {
                    kind: LoweringErrorKind::UnsupportedType(format!("{type_name:?}")),
                    span: type_name.span,
                });
                Type::Unit
            }
        }
    }
}
