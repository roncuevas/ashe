use ashe_ast::{
    BinaryOperator as AstBinaryOperator, BindingPattern as AstBindingPattern,
    Expression as AstExpression, ExpressionKind as AstExpressionKind, FunctionDecl as AstFunction,
    Program as AstProgram, Statement as AstStatement, StringPart as AstStringPart, TypeName,
    TypeNameKind, UnaryOperator as AstUnaryOperator,
};
use ashe_semantics::{Analysis, Type as SemanticType};

mod expressions;

use crate::{
    AssignmentTarget, BinaryOperator, BindingPattern, Enum, EnumCase, Expression, ExpressionKind,
    Function, LoweringError, LoweringErrorKind, Parameter, Program, Span, Statement, StringPart,
    Struct, StructField, SwitchCase, Type, UnaryOperator, ValueOwnership,
};

/// Lowers a semantically valid source program into the typed core IR.
pub fn lower(program: &AstProgram, analysis: &Analysis) -> Result<Program, Vec<LoweringError>> {
    let mut lowerer = Lowerer {
        analysis,
        errors: Vec::new(),
        enums: program
            .enums
            .iter()
            .map(|decl| Enum {
                name: decl.name.clone(),
                cases: decl
                    .cases
                    .iter()
                    .map(|case| EnumCase {
                        name: case.name.clone(),
                        payload_types: analysis
                            .enum_payloads
                            .get(&(decl.name.clone(), case.name.clone()))
                            .cloned()
                            .unwrap_or_default()
                            .into_iter()
                            .map(from_semantic_type)
                            .collect(),
                    })
                    .collect(),
            })
            .chain(analysis.synthetic_enums.iter().map(|enum_| {
                Enum {
                    name: enum_.name.clone(),
                    cases: enum_
                        .cases
                        .iter()
                        .map(|case| EnumCase {
                            name: case.name.clone(),
                            payload_types: case
                                .payload_types
                                .iter()
                                .cloned()
                                .map(from_semantic_type)
                                .collect(),
                        })
                        .collect(),
                }
            }))
            .collect(),
        struct_names: program
            .structs
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect(),
        substitutions: std::collections::HashMap::new(),
        current_specialized_name: String::new(),
    };
    let structs = program
        .structs
        .iter()
        .map(|declaration| {
            let fields = declaration
                .fields
                .iter()
                .map(|field| StructField {
                    name: field.name.clone(),
                    type_: lowerer.type_name(&field.type_name),
                })
                .collect();
            Struct {
                name: declaration.name.clone(),
                fields,
            }
        })
        .collect();
    let mut functions = Vec::new();
    for function in &program.functions {
        if function.type_parameters.is_empty() {
            lowerer.substitutions.clear();
            functions.push(lowerer.function(function, None));
        } else {
            for instance in analysis
                .generic_instances
                .iter()
                .filter(|instance| instance.function_name == function.name)
            {
                lowerer.substitutions = function
                    .type_parameters
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .zip(
                        instance
                            .type_arguments
                            .iter()
                            .cloned()
                            .map(from_semantic_type),
                    )
                    .collect();
                functions.push(lowerer.function(function, Some(&instance.specialized_name)));
            }
        }
    }
    if lowerer.errors.is_empty() {
        let mut ir = Program {
            enums: lowerer.enums.clone(),
            structs,
            functions,
        };
        super::ownership::insert_array_retains(&mut ir);
        super::ownership::insert_owned_value_drops(&mut ir);
        Ok(ir)
    } else {
        Err(lowerer.errors)
    }
}

struct Lowerer<'a> {
    analysis: &'a Analysis,
    errors: Vec<LoweringError>,
    enums: Vec<Enum>,
    struct_names: Vec<String>,
    substitutions: std::collections::HashMap<String, Type>,
    current_specialized_name: String,
}

impl Lowerer<'_> {
    fn function(&mut self, function: &AstFunction, specialized_name: Option<&str>) -> Function {
        let previous_specialized_name = std::mem::replace(
            &mut self.current_specialized_name,
            specialized_name.unwrap_or_default().to_owned(),
        );
        let parameters = function
            .parameters
            .iter()
            .map(|parameter| Parameter {
                name: parameter.name.clone(),
                type_: self.type_name(&parameter.type_name),
                span: parameter.span,
            })
            .collect();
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
        self.current_specialized_name = previous_specialized_name;
        Function {
            name: specialized_name.unwrap_or(&function.name).to_owned(),
            parameters,
            return_type,
            throws_type,
            body,
            span: function.span,
        }
    }

    fn type_name(&mut self, type_name: &TypeName) -> Type {
        let base = match &type_name.kind {
            TypeNameKind::Tuple(elements) => Some(Type::Tuple(
                elements
                    .iter()
                    .map(|element| self.type_name(element))
                    .collect(),
            )),
            TypeNameKind::Named { name, arguments } => match name.as_str() {
                "Int" => Some(Type::Int),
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

    fn statement(&mut self, statement: &AstStatement) -> Statement {
        match statement {
            AstStatement::Binding(binding) => {
                let mut value = self.expression(&binding.initializer);
                let type_ = binding.type_annotation.as_ref().map_or_else(
                    || value.type_.clone(),
                    |type_name| self.type_name(type_name),
                );
                if let Type::Optional(inner) = &type_
                    && inner.as_ref() == &value.type_
                {
                    value = Expression {
                        kind: ExpressionKind::OptionalSome(Box::new(value)),
                        type_: type_.clone(),
                        ownership: ValueOwnership::Owned,
                        span: binding.initializer.span,
                    };
                }
                match &binding.pattern {
                    AstBindingPattern::Tuple { .. } => Statement::TupleBinding {
                        pattern: lower_binding_pattern(&binding.pattern),
                        mutable: binding.mutable,
                        value,
                        span: binding.span,
                    },
                    AstBindingPattern::Name { name, .. } => Statement::Binding {
                        name: name.clone(),
                        mutable: binding.mutable,
                        type_,
                        value,
                        span: binding.span,
                    },
                    AstBindingPattern::Discard { .. } => Statement::Expression(value),
                }
            }
            AstStatement::Assignment(assignment) => {
                let target = match &assignment.target.kind {
                    AstExpressionKind::Subscript { target, index } => match &target.kind {
                        AstExpressionKind::Identifier(binding) => AssignmentTarget::ArrayElement {
                            binding: binding.clone(),
                            index: Box::new(self.expression(index)),
                        },
                        _ => assignment_target(&assignment.target),
                    },
                    _ => assignment_target(&assignment.target),
                };
                Statement::Assignment {
                    target,
                    value: self.expression(&assignment.value),
                    drops: Vec::new(),
                    error_drops: Vec::new(),
                    is_try: assignment.is_try,
                    span: assignment.span,
                }
            }
            AstStatement::Return { value, span } => Statement::Return {
                value: value.as_ref().map(|expression| self.expression(expression)),
                drops: Vec::new(),
                span: *span,
            },
            AstStatement::Throw { value, span } => Statement::Throw {
                value: self.expression(value),
                error_drops: Vec::new(),
                span: *span,
            },
            AstStatement::If {
                condition,
                then_block,
                else_block,
                span,
            } => Statement::If {
                condition: self.expression(condition),
                then_body: then_block
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                else_body: else_block.as_ref().map(|block| {
                    block
                        .statements
                        .iter()
                        .map(|statement| self.statement(statement))
                        .collect()
                }),
                span: *span,
            },
            AstStatement::IfLet {
                name,
                value,
                then_block,
                else_block,
                span,
                ..
            } => Statement::IfLet {
                name: name.clone(),
                optional: self.expression(value),
                then_body: then_block
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                else_body: else_block.as_ref().map(|block| {
                    block
                        .statements
                        .iter()
                        .map(|statement| self.statement(statement))
                        .collect()
                }),
                span: *span,
            },
            AstStatement::While {
                condition,
                body,
                span,
            } => Statement::While {
                condition: self.expression(condition),
                body: body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                span: *span,
            },
            AstStatement::DoWhile {
                body,
                condition,
                span,
            } => Statement::DoWhile {
                body: body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                condition: self.expression(condition),
                span: *span,
            },
            AstStatement::ForInRange {
                name,
                start,
                end,
                inclusive,
                body,
                span,
            } => Statement::ForInRange {
                name: name.clone(),
                start: self.expression(start),
                end: self.expression(end),
                inclusive: *inclusive,
                body: body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                span: *span,
            },
            AstStatement::ForInCollection {
                name,
                collection,
                body,
                span,
            } => Statement::ForInCollection {
                name: name.clone(),
                collection: self.expression(collection),
                snapshot_binding: format!("\0ashe.for.array.{}", span.start),
                body: body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                span: *span,
            },
            AstStatement::Break { span } => Statement::Break { span: *span },
            AstStatement::Continue { span } => Statement::Continue { span: *span },
            AstStatement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => Statement::DoCatch {
                body: body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                error_name: error_name.clone(),
                catch_body: catch_body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                span: *span,
            },
            AstStatement::Switch { value, cases, span } => {
                let enum_name = match self.analysis.type_of(value) {
                    Some(SemanticType::Enum(name)) => name,
                    _ => String::new(),
                };
                Statement::Switch {
                    value: self.expression(value),
                    cases: cases
                        .iter()
                        .map(|case| SwitchCase {
                            tag: case.case_name.as_ref().and_then(|case_name| {
                                self.enums
                                    .iter()
                                    .find(|enum_| enum_.name == enum_name)
                                    .and_then(|enum_| {
                                        enum_
                                            .cases
                                            .iter()
                                            .position(|enum_case| enum_case.name == *case_name)
                                    })
                                    .map(|tag| tag as u32)
                            }),
                            payload_bindings: case
                                .payload_bindings
                                .iter()
                                .map(lower_binding_pattern)
                                .collect(),
                            body: case
                                .body
                                .statements
                                .iter()
                                .map(|statement| self.statement(statement))
                                .collect(),
                        })
                        .collect(),
                    span: *span,
                }
            }
            AstStatement::Expression(expression) => {
                Statement::Expression(self.expression(expression))
            }
        }
    }
}

fn lower_binding_pattern(pattern: &AstBindingPattern) -> BindingPattern {
    match pattern {
        AstBindingPattern::Name { name, .. } => BindingPattern::Name(name.clone()),
        AstBindingPattern::Discard { .. } => BindingPattern::Discard,
        AstBindingPattern::Tuple { elements, .. } => {
            BindingPattern::Tuple(elements.iter().map(lower_binding_pattern).collect())
        }
    }
}

fn assignment_target(expression: &AstExpression) -> AssignmentTarget {
    fn root_and_path(expression: &AstExpression, path: &mut Vec<String>) -> String {
        match &expression.kind {
            AstExpressionKind::Identifier(name) => name.clone(),
            AstExpressionKind::MemberAccess { target, member } => {
                let root = root_and_path(target, path);
                path.push(member.clone());
                root
            }
            _ => String::new(),
        }
    }

    let mut path = Vec::new();
    let binding = root_and_path(expression, &mut path);
    if path.is_empty() {
        AssignmentTarget::Binding(binding)
    } else {
        AssignmentTarget::AggregateMembers { binding, path }
    }
}

fn from_semantic_type(type_: SemanticType) -> Type {
    match type_ {
        SemanticType::Int => Type::Int,
        SemanticType::Float64 => Type::Float64,
        SemanticType::Bool => Type::Bool,
        SemanticType::Char => Type::Char,
        SemanticType::String => Type::String,
        SemanticType::OverflowError => Type::OverflowError,
        SemanticType::DivisionError => Type::DivisionError,
        SemanticType::ConversionError => Type::ConversionError,
        SemanticType::BoundsError => Type::BoundsError,
        SemanticType::Error => Type::Error,
        SemanticType::Array(inner) => Type::Array(Box::new(from_semantic_type(*inner))),
        SemanticType::Tuple(elements) => {
            Type::Tuple(elements.into_iter().map(from_semantic_type).collect())
        }
        SemanticType::TypeParameter(name) => Type::TypeParameter(name),
        SemanticType::Enum(name) => Type::Enum(name),
        SemanticType::Struct(name) => Type::Struct(name),
        SemanticType::Optional(inner) => Type::Optional(Box::new(from_semantic_type(*inner))),
        SemanticType::Unit => Type::Unit,
    }
}

fn substitute_ir_type(
    type_: Type,
    substitutions: &std::collections::HashMap<String, Type>,
) -> Type {
    match type_ {
        Type::TypeParameter(name) => substitutions
            .get(&name)
            .cloned()
            .unwrap_or(Type::TypeParameter(name)),
        Type::Array(inner) => Type::Array(Box::new(substitute_ir_type(*inner, substitutions))),
        Type::Optional(inner) => {
            Type::Optional(Box::new(substitute_ir_type(*inner, substitutions)))
        }
        Type::Tuple(elements) => Type::Tuple(
            elements
                .into_iter()
                .map(|element| substitute_ir_type(element, substitutions))
                .collect(),
        ),
        other => other,
    }
}
