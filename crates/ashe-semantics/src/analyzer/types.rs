use super::*;
use crate::IntegerKind;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn error_type_of_expression(&self, expression: &Expression) -> Option<Type> {
        match &expression.kind {
            ExpressionKind::Try(inner) => self.error_type_of_expression(inner),
            ExpressionKind::Await(inner) => match self.expression_types.get(&inner.span) {
                Some(Type::Future(_, Some(error_type))) => Some((**error_type).clone()),
                _ => self.error_type_of_expression(inner),
            },
            ExpressionKind::Call { callee, arguments } => {
                if let ExpressionKind::Identifier(name) = &callee.kind
                    && IntegerKind::from_type_name(name).is_some()
                    && !self.signatures.contains_key(name)
                    && arguments.first().is_some_and(|argument| {
                        matches!(
                            self.expression_types.get(&argument.span),
                            Some(Type::Float32 | Type::Float64)
                        )
                    })
                {
                    return Some(Type::Enum("ConversionError".to_owned()));
                }
                let call_error = match &callee.kind {
                    ExpressionKind::Identifier(name) => self
                        .signatures
                        .get(name)
                        .and_then(|signature| signature.throws_type.clone()),
                    _ => None,
                };
                call_error.or_else(|| {
                    arguments
                        .iter()
                        .find_map(|argument| self.error_type_of_expression(argument))
                })
            }
            ExpressionKind::LabeledCall { callee, arguments } => {
                let error = if let ExpressionKind::Identifier(name) = &callee.kind {
                    self.signatures
                        .get(name)
                        .and_then(|signature| signature.throws_type.clone())
                } else {
                    None
                };
                error.or_else(|| {
                    arguments
                        .iter()
                        .find_map(|argument| self.error_type_of_expression(&argument.value))
                })
            }
            ExpressionKind::Subscript { target, index } => self
                .error_type_of_expression(target)
                .or_else(|| self.error_type_of_expression(index)),
            ExpressionKind::NilCoalescing { optional, fallback } => self
                .error_type_of_expression(optional)
                .or_else(|| self.error_type_of_expression(fallback)),
            ExpressionKind::Binary { left, right, .. } => self
                .error_type_of_expression(left)
                .or_else(|| self.error_type_of_expression(right)),
            ExpressionKind::Unary { operand, .. } => self.error_type_of_expression(operand),
            ExpressionKind::StringInterpolation(parts) => parts.iter().find_map(|part| {
                if let StringPart::Interpolation(expression) = part {
                    self.error_type_of_expression(expression)
                } else {
                    None
                }
            }),
            ExpressionKind::Identifier(_)
            | ExpressionKind::IntegerLiteral(_)
            | ExpressionKind::FloatLiteral(_)
            | ExpressionKind::CharacterLiteral(_)
            | ExpressionKind::StringLiteral(_)
            | ExpressionKind::BooleanLiteral(_)
            | ExpressionKind::NilLiteral => None,
            ExpressionKind::ArrayLiteral(elements) | ExpressionKind::TupleLiteral(elements) => {
                elements
                    .iter()
                    .find_map(|element| self.error_type_of_expression(element))
            }
            ExpressionKind::StructLiteral { fields, .. } => fields
                .iter()
                .find_map(|field| self.error_type_of_expression(&field.value)),
            ExpressionKind::MemberAccess { target, .. } => self.error_type_of_expression(target),
            ExpressionKind::UnsafeBlock(block) => {
                block
                    .statements
                    .iter()
                    .rev()
                    .find_map(|statement| match statement {
                        ashe_ast::Statement::Expression(expression) => {
                            self.error_type_of_expression(expression)
                        }
                        _ => None,
                    })
            }
        }
    }

    pub(super) fn resolve_type(&mut self, type_name: &TypeName) -> Option<Type> {
        let started = self.profile.start();
        let result = self.resolve_type_inner(type_name);
        self.profile.record("type_resolution", started);
        result
    }

    pub(super) fn resolve_type_inner(&mut self, type_name: &TypeName) -> Option<Type> {
        let type_ = match &type_name.kind {
            TypeNameKind::Tuple(elements) => elements
                .iter()
                .map(|element| self.resolve_type_inner(element))
                .collect::<Option<Vec<_>>>()
                .map(Type::Tuple),
            TypeNameKind::Named { name, arguments } => {
                let type_ = match name.as_str() {
                    _ if arguments.is_empty() && self.current_type_parameters.contains(name) => {
                        Some(Type::TypeParameter(name.clone()))
                    }
                    _ if IntegerKind::from_type_name(name).is_some() => {
                        IntegerKind::from_type_name(name).map(Type::Integer)
                    }
                    "Float" | "Float64" => Some(Type::Float64),
                    "Float32" => Some(Type::Float32),
                    "Bool" => Some(Type::Bool),
                    "Char" => Some(Type::Char),
                    "String" => Some(Type::String),
                    "OverflowError" => Some(Type::OverflowError),
                    "DivisionError" => Some(Type::DivisionError),
                    "BoundsError" => Some(Type::BoundsError),
                    "Result" if arguments.len() == 2 => {
                        let success = self.resolve_type_inner(&arguments[0]);
                        let failure = self.resolve_type_inner(&arguments[1]);
                        match (success, failure) {
                            (Some(success), Some(failure)) => {
                                Some(self.result_enum_type(success, failure))
                            }
                            _ => None,
                        }
                    }
                    "Array" if arguments.len() == 1 => self
                        .resolve_type_inner(&arguments[0])
                        .map(|inner| Type::Array(Box::new(inner))),
                    _ if !arguments.is_empty() && self.generic_structs.is_declared(name) => {
                        // A failed application has already reported its own diagnostic
                        // (arity, unknown argument, or a limit), so no unknown type follows.
                        return self
                            .resolve_generic_application(name, arguments, type_name.span)
                            .map(|type_| {
                                if type_name.optional {
                                    Type::Optional(Box::new(type_))
                                } else {
                                    type_
                                }
                            });
                    }
                    _ if arguments.is_empty() && self.enum_cases.contains_key(name) => {
                        Some(Type::Enum(name.clone()))
                    }
                    _ if arguments.is_empty() && self.struct_names.contains(name) => {
                        Some(Type::Struct(name.clone()))
                    }
                    _ if arguments.is_empty()
                        && self.type_alias_declarations.contains_key(name) =>
                    {
                        self.resolve_type_alias(name)
                    }
                    _ => None,
                };
                if type_.is_none() {
                    self.error(SemanticErrorKind::UnknownType(name.clone()), type_name.span);
                }
                type_
            }
        };
        type_.map(|type_| {
            if type_name.optional {
                Type::Optional(Box::new(type_))
            } else {
                type_
            }
        })
    }

    pub(super) fn result_enum_type(&mut self, success: Type, failure: Type) -> Type {
        let key = (success.clone(), failure.clone());
        if let Some(name) = self.result_enum_names.get(&key) {
            return Type::Enum(name.clone());
        }

        let name = format!("__AsheResult{}", self.result_enum_names.len());
        let depth = 1 + nesting_depth(&success, &|name| self.synthetic_result_depth(name)).max(
            nesting_depth(&failure, &|name| self.synthetic_result_depth(name)),
        );
        let info = SyntheticResultInfo {
            generic_instance: self.contains_generic_struct(&success)
                || self.contains_generic_struct(&failure),
            template: self.is_template_type(&success) || self.is_template_type(&failure),
            depth,
        };
        self.result_enum_info.insert(name.clone(), info);
        self.result_enum_components
            .insert(name.clone(), key.clone());
        self.result_enum_names.insert(key, name.clone());
        self.enum_cases.insert(
            name.clone(),
            vec!["success".to_owned(), "failure".to_owned()],
        );
        self.enum_payloads
            .insert((name.clone(), "success".to_owned()), vec![success.clone()]);
        self.enum_payloads
            .insert((name.clone(), "failure".to_owned()), vec![failure.clone()]);
        self.synthetic_enums.push(SyntheticEnum {
            name: name.clone(),
            cases: vec![
                SyntheticEnumCase {
                    name: "success".to_owned(),
                    payload_types: vec![success],
                },
                SyntheticEnumCase {
                    name: "failure".to_owned(),
                    payload_types: vec![failure],
                },
            ],
        });
        Type::Enum(name)
    }

    pub(super) fn error(&mut self, kind: SemanticErrorKind, span: Span) {
        let source = self.source;
        let (line, column) = if self.line_index.is_some()
            || self.errors.len() >= super::super::source_position::INDEX_AFTER_ERRORS
        {
            self.line_index
                .get_or_insert_with(|| super::super::source_position::SourceLineIndex::new(source))
                .position(source, span.start)
        } else {
            super::super::source_position::position(source, span.start)
        };
        self.errors.push(SemanticError {
            kind,
            span,
            line,
            column,
        });
    }
}
