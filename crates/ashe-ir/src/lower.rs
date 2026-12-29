use ashe_ast::{
    BinaryOperator as AstBinaryOperator, BindingPattern as AstBindingPattern,
    Expression as AstExpression, ExpressionKind as AstExpressionKind, FunctionDecl as AstFunction,
    Program as AstProgram, Statement as AstStatement, StringPart as AstStringPart, TypeName,
    TypeNameKind, UnaryOperator as AstUnaryOperator,
};
use ashe_semantics::{Analysis, Type as SemanticType};

mod declarations;
mod expressions;

use crate::{
    AssignmentTarget, BinaryOperator, BindingPattern, Enum, EnumCase, ExportedFunction, Expression,
    ExpressionKind, ForeignAbi, ForeignFunction, Function, LoweringError, LoweringErrorKind,
    Parameter, ParameterOwnership, Program, Span, Statement, StringPart, Struct, StructField,
    SwitchCase, Type, UnaryOperator, ValueOwnership,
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
        structs: Vec::new(),
        struct_names: program
            .structs
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect(),
        substitutions: std::collections::HashMap::new(),
        current_specialized_name: String::new(),
        synthetic_functions: Vec::new(),
        requires_owned_rewrite: false,
        owned_storage_visiting: std::collections::HashSet::new(),
        used_function_names: program
            .functions
            .iter()
            .map(|function| function.name.clone())
            .chain(
                analysis
                    .generic_instances
                    .iter()
                    .map(|instance| instance.specialized_name.clone()),
            )
            .collect(),
    };
    let lowered_structs: Vec<Struct> = program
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
    lowerer.structs = lowered_structs;
    let mut functions = Vec::new();
    let mut requires_owned_rewrite = Vec::new();
    for function in &program.functions {
        if function.type_parameters.is_empty() {
            lowerer.substitutions.clear();
            let (function, requires_rewrite) = lowerer.function(function, None);
            functions.push(function);
            requires_owned_rewrite.push(requires_rewrite);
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
                let (function, requires_rewrite) =
                    lowerer.function(function, Some(&instance.specialized_name));
                functions.push(function);
                requires_owned_rewrite.push(requires_rewrite);
            }
        }
    }
    for (function, requires_rewrite) in lowerer.synthetic_functions.drain(..) {
        functions.push(function);
        requires_owned_rewrite.push(requires_rewrite);
    }
    if lowerer.errors.is_empty() {
        let mut foreign_functions = Vec::new();
        for block in &program.foreign_blocks {
            for function in &block.functions {
                let Some(info) = analysis.foreign_functions.get(&function.name) else {
                    continue;
                };
                foreign_functions.push(ForeignFunction {
                    name: function.name.clone(),
                    span: function.span,
                    symbol: info.symbol.clone(),
                    library: info.library.clone(),
                    parameters: function
                        .parameters
                        .iter()
                        .map(|parameter| Parameter {
                            name: parameter.name.clone(),
                            ownership: ParameterOwnership::Borrow,
                            type_: lowerer.type_name(&parameter.type_name),
                            span: parameter.span,
                        })
                        .collect(),
                    return_type: function
                        .return_type
                        .as_ref()
                        .map(|type_name| lowerer.type_name(type_name))
                        .unwrap_or(Type::Unit),
                    abi: ForeignAbi::C,
                    throws_type: None,
                    status_errors: Vec::new(),
                    unknown_status_error: None,
                });
            }
        }
        let exported_functions = analysis
            .exported_functions
            .iter()
            .map(|(function, symbol)| ExportedFunction {
                function: function.clone(),
                symbol: symbol.clone(),
            })
            .collect();
        let mut ir = Program {
            enums: lowerer.enums.clone(),
            structs: std::mem::take(&mut lowerer.structs),
            functions,
            foreign_functions,
            exported_functions,
            library_mode: analysis.library_mode,
        };
        super::ownership::insert_array_retains(&mut ir);
        super::ownership::insert_owned_value_drops(&mut ir, &requires_owned_rewrite);
        Ok(ir)
    } else {
        Err(lowerer.errors)
    }
}

struct Lowerer<'a> {
    analysis: &'a Analysis,
    errors: Vec<LoweringError>,
    enums: Vec<Enum>,
    structs: Vec<Struct>,
    struct_names: Vec<String>,
    substitutions: std::collections::HashMap<String, Type>,
    current_specialized_name: String,
    synthetic_functions: Vec<(Function, bool)>,
    requires_owned_rewrite: bool,
    owned_storage_visiting: std::collections::HashSet<String>,
    used_function_names: std::collections::HashSet<String>,
}

impl Lowerer<'_> {
    fn contains_owned_storage(&mut self, type_: &Type) -> bool {
        self.owned_storage_visiting.clear();
        crate::type_contains_owned_storage(
            type_,
            &self.enums,
            &self.structs,
            &mut self.owned_storage_visiting,
        )
    }

    fn mark_owned_storage(&mut self, type_: &Type) {
        if self.contains_owned_storage(type_) {
            self.requires_owned_rewrite = true;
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
                self.mark_owned_storage(&type_);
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
                        async_child: binding.async_span.is_some(),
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
            } => {
                let optional = self.expression(value);
                self.mark_owned_storage(&optional.type_);
                Statement::IfLet {
                    name: name.clone(),
                    optional,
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
                }
            }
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
            } => {
                let collection = self.expression(collection);
                self.mark_owned_storage(&collection.type_);
                Statement::ForInCollection {
                    name: name.clone(),
                    collection,
                    snapshot_binding: format!("\0ashe.for.array.{}", span.start),
                    body: body
                        .statements
                        .iter()
                        .map(|statement| self.statement(statement))
                        .collect(),
                    span: *span,
                }
            }
            AstStatement::Break { span } => Statement::Break {
                drops: Vec::new(),
                span: *span,
            },
            AstStatement::Continue { span } => Statement::Continue {
                drops: Vec::new(),
                span: *span,
            },
            AstStatement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => {
                self.mark_owned_storage(&Type::Error);
                Statement::DoCatch {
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
                }
            }
            AstStatement::TaskGroup { body, span, .. } => Statement::TaskGroup {
                body: body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect(),
                span: *span,
            },
            AstStatement::Task { body, span } => {
                let mut suffix = 0usize;
                let function_name = loop {
                    let candidate = if suffix == 0 {
                        format!("__ashe_task_{}", span.start)
                    } else {
                        format!("__ashe_task_{}_{}", span.start, suffix)
                    };
                    if self.used_function_names.insert(candidate.clone()) {
                        break candidate;
                    }
                    suffix += 1;
                };
                let captures = self
                    .analysis
                    .task_captures
                    .get(span)
                    .cloned()
                    .unwrap_or_default();
                let parameters = captures
                    .iter()
                    .map(|capture| Parameter {
                        name: capture.name.clone(),
                        ownership: if capture.copyable {
                            ParameterOwnership::Copy
                        } else {
                            ParameterOwnership::Own
                        },
                        type_: substitute_ir_type(
                            from_semantic_type(capture.type_.clone()),
                            &self.substitutions,
                        ),
                        span: capture.span,
                    })
                    .collect::<Vec<_>>();
                let arguments = captures
                    .iter()
                    .map(|capture| {
                        let type_ = substitute_ir_type(
                            from_semantic_type(capture.type_.clone()),
                            &self.substitutions,
                        );
                        let identifier = Expression {
                            kind: ExpressionKind::Identifier(capture.name.clone()),
                            type_,
                            ownership: ValueOwnership::Borrowed,
                            span: capture.span,
                        };
                        if !capture.copyable
                            && self.analysis.ownership_transfers.contains(&capture.span)
                        {
                            Expression {
                                kind: ExpressionKind::Move(Box::new(identifier.clone())),
                                type_: identifier.type_.clone(),
                                ownership: ValueOwnership::Owned,
                                span: identifier.span,
                            }
                        } else {
                            identifier
                        }
                    })
                    .collect();
                let parent_requires_rewrite =
                    std::mem::replace(&mut self.requires_owned_rewrite, false);
                let task_body = body
                    .statements
                    .iter()
                    .map(|statement| self.statement(statement))
                    .collect();
                let task_body_requires_rewrite = self.requires_owned_rewrite;
                self.requires_owned_rewrite = parent_requires_rewrite;
                let task_parameters_require_rewrite = parameters.iter().any(|parameter| {
                    matches!(
                        parameter.ownership,
                        ParameterOwnership::Own
                            | ParameterOwnership::Copy
                            | ParameterOwnership::BorrowMutable
                    ) && self.contains_owned_storage(&parameter.type_)
                });
                let failure_type = self
                    .analysis
                    .task_error_types
                    .get(span)
                    .cloned()
                    .map(from_semantic_type);
                let future_type =
                    Type::Future(Box::new(Type::Unit), failure_type.clone().map(Box::new));
                self.synthetic_functions.push((
                    Function {
                        name: function_name.clone(),
                        parameters,
                        return_type: future_type.clone(),
                        throws_type: failure_type,
                        body: task_body,
                        span: *span,
                    },
                    task_body_requires_rewrite || task_parameters_require_rewrite,
                ));
                self.mark_owned_storage(&future_type);
                let child_name = format!("\0ashe.task.child.{}", span.start);
                Statement::Binding {
                    name: child_name,
                    mutable: false,
                    type_: future_type.clone(),
                    async_child: true,
                    value: Expression {
                        kind: ExpressionKind::Call {
                            function: function_name,
                            arguments,
                        },
                        type_: future_type,
                        ownership: ValueOwnership::Owned,
                        span: *span,
                    },
                    span: *span,
                }
            }
            AstStatement::Switch { value, cases, span } => {
                let enum_name = match self.analysis.type_of(value) {
                    Some(SemanticType::Enum(name)) => name,
                    _ => String::new(),
                };
                let value = self.expression(value);
                self.mark_owned_storage(&value.type_);
                Statement::Switch {
                    value,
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
        SemanticType::Integer(kind) => Type::Integer(kind),
        SemanticType::Float32 => Type::Float32,
        SemanticType::Float64 => Type::Float64,
        SemanticType::Bool => Type::Bool,
        SemanticType::Char => Type::Char,
        SemanticType::String => Type::String,
        SemanticType::OverflowError => Type::OverflowError,
        SemanticType::DivisionError => Type::DivisionError,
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
        SemanticType::Future(output, error) => Type::Future(
            Box::new(from_semantic_type(*output)),
            error.map(|error| Box::new(from_semantic_type(*error))),
        ),
        SemanticType::Unit => Type::Unit,
        // Analysis stops at the CORE-3b boundary before any generic instance exists,
        // so no instance can reach lowering (design: docs/CORE_3C_GENERICS_DESIGN.md §3).
        SemanticType::GenericStruct(_) => {
            unreachable!("generic struct instances are not lowered before CORE-3c-4")
        }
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
        Type::Future(output, error) => Type::Future(
            Box::new(substitute_ir_type(*output, substitutions)),
            error.map(|error| Box::new(substitute_ir_type(*error, substitutions))),
        ),
        Type::Tuple(elements) => Type::Tuple(
            elements
                .into_iter()
                .map(|element| substitute_ir_type(element, substitutions))
                .collect(),
        ),
        other => other,
    }
}
