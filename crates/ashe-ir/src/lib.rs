//! Typed, backend-independent core representation for Ashe programs.

use std::fmt;

pub use ashe_ast::Span;
use ashe_ast::{
    BinaryOperator as AstBinaryOperator, BindingPattern as AstBindingPattern,
    Expression as AstExpression, ExpressionKind as AstExpressionKind, FunctionDecl as AstFunction,
    Program as AstProgram, Statement as AstStatement, StringPart as AstStringPart, TypeName,
    TypeNameKind, UnaryOperator as AstUnaryOperator,
};
use ashe_semantics::{Analysis, Type as SemanticType};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program {
    pub enums: Vec<Enum>,
    pub structs: Vec<Struct>,
    pub functions: Vec<Function>,
}

impl Program {
    pub fn contains_owned_storage(&self, type_: &Type) -> bool {
        type_contains_owned_storage(
            type_,
            &self.enums,
            &self.structs,
            &mut std::collections::HashSet::new(),
        )
    }
}

fn type_contains_owned_storage(
    type_: &Type,
    enums: &[Enum],
    structs: &[Struct],
    visiting: &mut std::collections::HashSet<String>,
) -> bool {
    match type_ {
        Type::Array(_) | Type::String | Type::Error | Type::BoundsError => true,
        Type::Optional(inner) => type_contains_owned_storage(inner, enums, structs, visiting),
        Type::Tuple(elements) => elements
            .iter()
            .any(|element| type_contains_owned_storage(element, enums, structs, visiting)),
        Type::Struct(name) => {
            if !visiting.insert(name.clone()) {
                return false;
            }
            let contains = structs
                .iter()
                .find(|structure| structure.name == *name)
                .is_some_and(|structure| {
                    structure.fields.iter().any(|field| {
                        type_contains_owned_storage(&field.type_, enums, structs, visiting)
                    })
                });
            visiting.remove(name);
            contains
        }
        Type::Enum(name) => {
            if !visiting.insert(name.clone()) {
                return false;
            }
            let contains = enums
                .iter()
                .find(|enum_| enum_.name == *name)
                .is_some_and(|enum_| {
                    enum_.cases.iter().any(|case| {
                        case.payload_types.iter().any(|payload| {
                            type_contains_owned_storage(payload, enums, structs, visiting)
                        })
                    })
                });
            visiting.remove(name);
            contains
        }
        _ => false,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Struct {
    pub name: String,
    pub fields: Vec<StructField>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructField {
    pub name: String,
    pub type_: Type,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Enum {
    pub name: String,
    pub cases: Vec<EnumCase>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnumCase {
    pub name: String,
    pub payload_types: Vec<Type>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Function {
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub return_type: Type,
    pub throws_type: Option<Type>,
    pub body: Vec<Statement>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub type_: Type,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Type {
    Int,
    Float64,
    Bool,
    Char,
    String,
    Optional(Box<Type>),
    Unit,
    OverflowError,
    DivisionError,
    ConversionError,
    BoundsError,
    Error,
    Array(Box<Type>),
    Tuple(Vec<Type>),
    TypeParameter(String),
    Enum(String),
    Struct(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Statement {
    Binding {
        name: String,
        mutable: bool,
        type_: Type,
        value: Expression,
        span: Span,
    },
    TupleBinding {
        pattern: BindingPattern,
        mutable: bool,
        value: Expression,
        span: Span,
    },
    Assignment {
        target: AssignmentTarget,
        value: Expression,
        drops: Vec<DropBinding>,
        error_drops: Vec<DropBinding>,
        is_try: bool,
        span: Span,
    },
    Return {
        value: Option<Expression>,
        drops: Vec<DropBinding>,
        span: Span,
    },
    Throw {
        value: Expression,
        error_drops: Vec<DropBinding>,
        span: Span,
    },
    If {
        condition: Expression,
        then_body: Vec<Statement>,
        else_body: Option<Vec<Statement>>,
        span: Span,
    },
    IfLet {
        name: String,
        optional: Expression,
        then_body: Vec<Statement>,
        else_body: Option<Vec<Statement>>,
        span: Span,
    },
    While {
        condition: Expression,
        body: Vec<Statement>,
        span: Span,
    },
    DoWhile {
        body: Vec<Statement>,
        condition: Expression,
        span: Span,
    },
    ForInRange {
        name: String,
        start: Expression,
        end: Expression,
        inclusive: bool,
        body: Vec<Statement>,
        span: Span,
    },
    ForInCollection {
        name: String,
        collection: Expression,
        snapshot_binding: String,
        body: Vec<Statement>,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    Drop {
        name: String,
        type_: Type,
        span: Span,
    },
    DoCatch {
        body: Vec<Statement>,
        error_name: String,
        catch_body: Vec<Statement>,
        span: Span,
    },
    Expression(Expression),
    Switch {
        value: Expression,
        cases: Vec<SwitchCase>,
        span: Span,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BindingPattern {
    Name(String),
    Discard,
    Tuple(Vec<BindingPattern>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssignmentTarget {
    Binding(String),
    AggregateMembers {
        binding: String,
        path: Vec<String>,
    },
    ArrayElement {
        binding: String,
        index: Box<Expression>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitchCase {
    pub tag: Option<u32>,
    pub payload_bindings: Vec<BindingPattern>,
    pub body: Vec<Statement>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expression {
    pub kind: ExpressionKind,
    pub type_: Type,
    pub ownership: ValueOwnership,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DropBinding {
    pub name: String,
    pub type_: Type,
    pub span: Span,
    pub path: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueOwnership {
    Borrowed,
    Owned,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpressionKind {
    Identifier(String),
    IntegerLiteral(String),
    FloatLiteral(String),
    CharacterLiteral(char),
    StringLiteral(String),
    StringInterpolation(Vec<StringPart>),
    BooleanLiteral(bool),
    NilLiteral,
    OptionalSome(Box<Expression>),
    NilCoalescing {
        optional: Box<Expression>,
        fallback: Box<Expression>,
    },
    Retain(Box<Expression>),
    StructLiteral {
        name: String,
        fields: Vec<(String, Expression)>,
    },
    Unary {
        operator: UnaryOperator,
        operand: Box<Expression>,
    },
    Binary {
        left: Box<Expression>,
        operator: BinaryOperator,
        right: Box<Expression>,
    },
    Call {
        function: String,
        arguments: Vec<Expression>,
    },
    ArrayAppend {
        binding: String,
        value: Box<Expression>,
    },
    Try {
        expression: Box<Expression>,
        error_drops: Vec<DropBinding>,
    },
    ArrayLiteral(Vec<Expression>),
    TupleLiteral(Vec<Expression>),
    EnumCase {
        tag: u32,
        payloads: Vec<Expression>,
    },
    Subscript {
        target: Box<Expression>,
        index: Box<Expression>,
    },
    MemberAccess {
        target: Box<Expression>,
        member: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StringPart {
    Text(String),
    Interpolation(Expression),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnaryOperator {
    Positive,
    Negative,
    Not,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOperator {
    LogicalOr,
    LogicalAnd,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoweringError {
    pub kind: LoweringErrorKind,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoweringErrorKind {
    MissingExpressionType,
    UnsupportedType(String),
    UnsupportedCallee,
}

impl fmt::Display for LoweringError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "IR lowering error at bytes {}..{}: {:?}",
            self.span.start, self.span.end, self.kind
        )
    }
}

impl std::error::Error for LoweringError {}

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
        insert_array_retains(&mut ir);
        insert_owned_value_drops(&mut ir);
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

    fn expression(&mut self, expression: &AstExpression) -> Expression {
        let semantic_type = self.analysis.type_of(expression);
        let type_ = match semantic_type.clone() {
            Some(type_) => substitute_ir_type(from_semantic_type(type_), &self.substitutions),
            None => {
                self.errors.push(LoweringError {
                    kind: LoweringErrorKind::MissingExpressionType,
                    span: expression.span,
                });
                Type::Unit
            }
        };
        let kind = if semantic_type == Some(SemanticType::Int)
            && let Some(value) = self.analysis.constant_integers.get(&expression.span)
        {
            ExpressionKind::IntegerLiteral(value.to_string())
        } else {
            self.expression_kind(&expression.kind, expression.span, &type_)
        };
        Expression {
            kind,
            type_,
            ownership: self.expression_ownership(expression),
            span: expression.span,
        }
    }

    fn expression_ownership(&self, expression: &AstExpression) -> ValueOwnership {
        match &expression.kind {
            AstExpressionKind::Identifier(_) => ValueOwnership::Borrowed,
            AstExpressionKind::Subscript { target, .. }
                if self.expression_ownership(target) == ValueOwnership::Owned =>
            {
                ValueOwnership::Owned
            }
            AstExpressionKind::Subscript { .. } => ValueOwnership::Borrowed,
            AstExpressionKind::Try(value) => self.expression_ownership(value),
            AstExpressionKind::MemberAccess { target, member }
                if matches!(&target.kind, AstExpressionKind::Identifier(enum_name)
                    if self.enums.iter().any(|enum_| enum_.name == *enum_name
                        && enum_.cases.iter().any(|case| case.name == *member))) =>
            {
                ValueOwnership::Owned
            }
            AstExpressionKind::MemberAccess { target, .. }
                if self.expression_ownership(target) == ValueOwnership::Owned =>
            {
                ValueOwnership::Owned
            }
            AstExpressionKind::MemberAccess { .. } => ValueOwnership::Borrowed,
            _ => ValueOwnership::Owned,
        }
    }

    fn expression_kind(
        &mut self,
        kind: &AstExpressionKind,
        span: Span,
        type_: &Type,
    ) -> ExpressionKind {
        match kind {
            AstExpressionKind::Identifier(name) => ExpressionKind::Identifier(name.clone()),
            AstExpressionKind::IntegerLiteral(value) => {
                ExpressionKind::IntegerLiteral(value.clone())
            }
            AstExpressionKind::FloatLiteral(value) => ExpressionKind::FloatLiteral(value.clone()),
            AstExpressionKind::CharacterLiteral(value) => ExpressionKind::CharacterLiteral(*value),
            AstExpressionKind::StringLiteral(value) => ExpressionKind::StringLiteral(value.clone()),
            AstExpressionKind::StringInterpolation(parts) => ExpressionKind::StringInterpolation(
                parts
                    .iter()
                    .map(|part| match part {
                        AstStringPart::Text(text) => StringPart::Text(text.clone()),
                        AstStringPart::Interpolation(expression) => {
                            StringPart::Interpolation(self.expression(expression))
                        }
                    })
                    .collect(),
            ),
            AstExpressionKind::BooleanLiteral(value) => ExpressionKind::BooleanLiteral(*value),
            AstExpressionKind::NilLiteral => ExpressionKind::NilLiteral,
            AstExpressionKind::NilCoalescing { optional, fallback } => {
                ExpressionKind::NilCoalescing {
                    optional: Box::new(self.expression(optional)),
                    fallback: Box::new(self.expression(fallback)),
                }
            }
            AstExpressionKind::StructLiteral { name, fields } => ExpressionKind::StructLiteral {
                name: name.clone(),
                fields: fields
                    .iter()
                    .map(|field| (field.name.clone(), self.expression(&field.value)))
                    .collect(),
            },
            AstExpressionKind::Unary { operator, operand } => ExpressionKind::Unary {
                operator: match operator {
                    AstUnaryOperator::Positive => UnaryOperator::Positive,
                    AstUnaryOperator::Negative => UnaryOperator::Negative,
                    AstUnaryOperator::Not => UnaryOperator::Not,
                },
                operand: Box::new(self.expression(operand)),
            },
            AstExpressionKind::Binary {
                left,
                operator,
                right,
            } => ExpressionKind::Binary {
                left: Box::new(self.expression(left)),
                operator: match operator {
                    AstBinaryOperator::LogicalOr => BinaryOperator::LogicalOr,
                    AstBinaryOperator::LogicalAnd => BinaryOperator::LogicalAnd,
                    AstBinaryOperator::Equal => BinaryOperator::Equal,
                    AstBinaryOperator::NotEqual => BinaryOperator::NotEqual,
                    AstBinaryOperator::Less => BinaryOperator::Less,
                    AstBinaryOperator::LessEqual => BinaryOperator::LessEqual,
                    AstBinaryOperator::Greater => BinaryOperator::Greater,
                    AstBinaryOperator::GreaterEqual => BinaryOperator::GreaterEqual,
                    AstBinaryOperator::Add => BinaryOperator::Add,
                    AstBinaryOperator::Subtract => BinaryOperator::Subtract,
                    AstBinaryOperator::Multiply => BinaryOperator::Multiply,
                    AstBinaryOperator::Divide => BinaryOperator::Divide,
                },
                right: Box::new(self.expression(right)),
            },
            AstExpressionKind::LabeledCall { callee, arguments } => {
                let positional = AstExpression {
                    kind: AstExpressionKind::Call {
                        callee: callee.clone(),
                        arguments: arguments
                            .iter()
                            .map(|argument| argument.value.clone())
                            .collect(),
                    },
                    span,
                };
                self.expression(&positional).kind
            }
            AstExpressionKind::Call { callee, arguments } => {
                if let AstExpressionKind::MemberAccess { target, member } = &callee.kind
                    && let AstExpressionKind::Identifier(enum_name) = &target.kind
                    && let Type::Enum(checked_enum_name) = type_
                    && checked_enum_name == enum_name
                    && let Some(tag) = self
                        .enums
                        .iter()
                        .find(|enum_| enum_.name == *enum_name)
                        .and_then(|enum_| enum_.cases.iter().position(|case| case.name == *member))
                {
                    return ExpressionKind::EnumCase {
                        tag: tag as u32,
                        payloads: arguments
                            .iter()
                            .map(|argument| self.expression(argument))
                            .collect(),
                    };
                }
                if let AstExpressionKind::MemberAccess { target, member } = &callee.kind
                    && member == "append"
                    && let AstExpressionKind::Identifier(binding) = &target.kind
                    && let Some(SemanticType::Array(element_type)) = self.analysis.type_of(target)
                    && arguments.len() == 1
                {
                    let element_type =
                        substitute_ir_type(from_semantic_type(*element_type), &self.substitutions);
                    let value =
                        Self::coerce_optional(self.expression(&arguments[0]), &element_type);
                    return ExpressionKind::ArrayAppend {
                        binding: binding.clone(),
                        value: Box::new(value),
                    };
                }
                let specialized_target = self
                    .analysis
                    .specialized_generic_call_targets
                    .get(&(self.current_specialized_name.clone(), span))
                    .cloned();
                let function = specialized_target
                    .or_else(|| self.analysis.generic_call_targets.get(&span).cloned())
                    .unwrap_or_else(|| match &callee.kind {
                        AstExpressionKind::Identifier(function) => function.clone(),
                        AstExpressionKind::MemberAccess { target, member }
                            if matches!(
                                member.as_str(),
                                "wrappingAdd"
                                    | "wrappingSubtract"
                                    | "wrappingMultiply"
                                    | "saturatingAdd"
                                    | "saturatingSubtract"
                                    | "saturatingMultiply"
                                    | "checkedAdd"
                                    | "checkedSubtract"
                                    | "checkedMultiply"
                                    | "checkedDivide"
                                    | "checkedAt"
                            ) =>
                        {
                            if member == "checkedAt" {
                                "__ashe_array_checkedAt".to_owned()
                            } else {
                                format!("__ashe_int_{member}")
                            }
                        }
                        _ => {
                            self.errors.push(LoweringError {
                                kind: LoweringErrorKind::UnsupportedCallee,
                                span: callee.span,
                            });
                            String::new()
                        }
                    });
                ExpressionKind::Call {
                    function,
                    arguments: match &callee.kind {
                        AstExpressionKind::MemberAccess { target, member }
                            if matches!(
                                member.as_str(),
                                "wrappingAdd"
                                    | "wrappingSubtract"
                                    | "wrappingMultiply"
                                    | "saturatingAdd"
                                    | "saturatingSubtract"
                                    | "saturatingMultiply"
                                    | "checkedAdd"
                                    | "checkedSubtract"
                                    | "checkedMultiply"
                                    | "checkedDivide"
                                    | "checkedAt"
                            ) =>
                        {
                            std::iter::once(self.expression(target))
                                .chain(arguments.iter().map(|argument| self.expression(argument)))
                                .collect()
                        }
                        _ => arguments
                            .iter()
                            .map(|argument| self.expression(argument))
                            .collect(),
                    },
                }
            }
            AstExpressionKind::Try(expression) => ExpressionKind::Try {
                expression: Box::new(self.expression(expression)),
                error_drops: Vec::new(),
            },
            AstExpressionKind::ArrayLiteral(elements) => self.array_literal(elements, type_),
            AstExpressionKind::TupleLiteral(elements) => self.tuple_literal(elements, type_),
            AstExpressionKind::Subscript { target, index } => ExpressionKind::Subscript {
                target: Box::new(self.expression(target)),
                index: Box::new(self.expression(index)),
            },
            AstExpressionKind::MemberAccess { target, member } => {
                if let (Type::Enum(enum_name), AstExpressionKind::Identifier(target_name)) =
                    (type_, &target.kind)
                    && enum_name == target_name
                {
                    let tag = self
                        .enums
                        .iter()
                        .find(|enum_| enum_.name == *enum_name)
                        .and_then(|enum_| enum_.cases.iter().position(|case| case.name == *member))
                        .unwrap_or(0) as u32;
                    ExpressionKind::EnumCase {
                        tag,
                        payloads: Vec::new(),
                    }
                } else {
                    ExpressionKind::MemberAccess {
                        target: Box::new(self.expression(target)),
                        member: member.clone(),
                    }
                }
            }
        }
    }

    fn array_literal(&mut self, elements: &[AstExpression], type_: &Type) -> ExpressionKind {
        let Type::Array(element_type) = type_ else {
            return ExpressionKind::ArrayLiteral(
                elements.iter().map(|e| self.expression(e)).collect(),
            );
        };
        ExpressionKind::ArrayLiteral(
            elements
                .iter()
                .map(|element| {
                    let value = self.expression(element);
                    Self::coerce_optional(value, element_type)
                })
                .collect(),
        )
    }

    fn tuple_literal(&mut self, elements: &[AstExpression], type_: &Type) -> ExpressionKind {
        let Type::Tuple(element_types) = type_ else {
            return ExpressionKind::TupleLiteral(
                elements.iter().map(|e| self.expression(e)).collect(),
            );
        };
        ExpressionKind::TupleLiteral(
            elements
                .iter()
                .zip(element_types)
                .map(|(element, expected)| {
                    let value = self.expression(element);
                    Self::coerce_optional(value, expected)
                })
                .collect(),
        )
    }

    fn coerce_optional(value: Expression, expected: &Type) -> Expression {
        if let Type::Optional(inner) = expected
            && inner.as_ref() == &value.type_
        {
            return Expression {
                kind: ExpressionKind::OptionalSome(Box::new(value.clone())),
                type_: expected.clone(),
                ownership: ValueOwnership::Owned,
                span: value.span,
            };
        }
        value
    }
}

fn insert_array_retains(program: &mut Program) {
    let Program {
        enums,
        structs,
        functions,
    } = program;
    for function in functions {
        insert_statement_retains(&mut function.body, enums, structs);
    }
}

fn insert_statement_retains(statements: &mut [Statement], enums: &[Enum], structs: &[Struct]) {
    for statement in statements {
        match statement {
            Statement::Binding { value, .. } | Statement::TupleBinding { value, .. } => {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
            Statement::Assignment { target, value, .. } => {
                if let AssignmentTarget::ArrayElement { index, .. } = target {
                    insert_expression_retains(index, enums, structs);
                }
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    insert_expression_retains(value, enums, structs);
                    retain_if_borrowed(value, enums, structs);
                }
            }
            Statement::Throw { value, .. } => {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                insert_expression_retains(condition, enums, structs);
                insert_statement_retains(then_body, enums, structs);
                if let Some(else_body) = else_body {
                    insert_statement_retains(else_body, enums, structs);
                }
            }
            Statement::IfLet {
                optional,
                then_body,
                else_body,
                ..
            } => {
                insert_expression_retains(optional, enums, structs);
                retain_if_borrowed(optional, enums, structs);
                insert_statement_retains(then_body, enums, structs);
                if let Some(else_body) = else_body {
                    insert_statement_retains(else_body, enums, structs);
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                insert_expression_retains(condition, enums, structs);
                insert_statement_retains(body, enums, structs);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                insert_statement_retains(body, enums, structs);
                insert_expression_retains(condition, enums, structs);
            }
            Statement::ForInRange {
                start, end, body, ..
            } => {
                insert_expression_retains(start, enums, structs);
                insert_expression_retains(end, enums, structs);
                insert_statement_retains(body, enums, structs);
            }
            Statement::ForInCollection {
                collection, body, ..
            } => {
                insert_expression_retains(collection, enums, structs);
                retain_if_borrowed(collection, enums, structs);
                insert_statement_retains(body, enums, structs);
            }
            Statement::DoCatch {
                body, catch_body, ..
            } => {
                insert_statement_retains(body, enums, structs);
                insert_statement_retains(catch_body, enums, structs);
            }
            Statement::Expression(expression) => {
                insert_expression_retains(expression, enums, structs)
            }
            Statement::Switch { value, cases, .. } => {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
                for case in cases {
                    insert_statement_retains(&mut case.body, enums, structs);
                }
            }
            Statement::Break { .. } | Statement::Continue { .. } | Statement::Drop { .. } => {}
        }
    }
}

fn insert_expression_retains(expression: &mut Expression, enums: &[Enum], structs: &[Struct]) {
    match &mut expression.kind {
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let StringPart::Interpolation(value) = part {
                    insert_expression_retains(value, enums, structs);
                }
            }
        }
        ExpressionKind::OptionalSome(value) => {
            insert_expression_retains(value, enums, structs);
            retain_if_borrowed(value, enums, structs);
        }
        ExpressionKind::Retain(value) => {
            insert_expression_retains(value, enums, structs);
        }
        ExpressionKind::NilCoalescing { optional, fallback } => {
            insert_expression_retains(optional, enums, structs);
            insert_expression_retains(fallback, enums, structs);
            retain_if_borrowed(optional, enums, structs);
            retain_if_borrowed(fallback, enums, structs);
        }
        ExpressionKind::StructLiteral { fields, .. } => {
            for (_, value) in fields {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
        }
        ExpressionKind::Unary { operand, .. }
        | ExpressionKind::Try {
            expression: operand,
            ..
        } => insert_expression_retains(operand, enums, structs),
        ExpressionKind::Binary { left, right, .. } => {
            insert_expression_retains(left, enums, structs);
            insert_expression_retains(right, enums, structs);
        }
        ExpressionKind::Call { arguments, .. } => {
            for argument in arguments {
                insert_expression_retains(argument, enums, structs);
            }
        }
        ExpressionKind::ArrayAppend { value, .. } => {
            insert_expression_retains(value, enums, structs);
            retain_if_borrowed(value, enums, structs);
        }
        ExpressionKind::ArrayLiteral(values)
        | ExpressionKind::TupleLiteral(values)
        | ExpressionKind::EnumCase {
            payloads: values, ..
        } => {
            for value in values {
                insert_expression_retains(value, enums, structs);
                retain_if_borrowed(value, enums, structs);
            }
        }
        ExpressionKind::Subscript { target, index } => {
            insert_expression_retains(target, enums, structs);
            insert_expression_retains(index, enums, structs);
        }
        ExpressionKind::MemberAccess { target, .. } => {
            insert_expression_retains(target, enums, structs)
        }
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral => {}
    }
}

fn retain_if_borrowed(expression: &mut Expression, enums: &[Enum], structs: &[Struct]) {
    if expression.ownership != ValueOwnership::Borrowed
        || !type_contains_owned_storage(
            &expression.type_,
            enums,
            structs,
            &mut std::collections::HashSet::new(),
        )
    {
        return;
    }
    let value = Box::new(expression.clone());
    expression.kind = ExpressionKind::Retain(value);
    expression.ownership = ValueOwnership::Owned;
}

#[derive(Clone)]
struct OwnedBinding {
    name: String,
    type_: Type,
    span: Span,
}

#[derive(Clone, Default)]
struct DropContext {
    loop_depths: Vec<(usize, usize)>,
    catch_depths: Vec<usize>,
}

fn insert_owned_value_drops(program: &mut Program) {
    let Program {
        enums,
        structs,
        functions,
    } = program;
    for function in functions {
        let body = std::mem::take(&mut function.body);
        function.body =
            rewrite_owned_scope(body, Vec::new(), 0, &DropContext::default(), enums, structs);
    }
}

fn rewrite_owned_scope(
    statements: Vec<Statement>,
    mut active: Vec<OwnedBinding>,
    scope_start: usize,
    context: &DropContext,
    enums: &[Enum],
    structs: &[Struct],
) -> Vec<Statement> {
    let mut rewritten = Vec::with_capacity(statements.len() + active.len());
    let error_cleanup_depth = context.catch_depths.last().copied().unwrap_or(0);
    for statement in statements {
        match statement {
            Statement::Binding {
                name,
                mutable,
                type_,
                mut value,
                span,
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                if type_contains_owned_storage(
                    &type_,
                    enums,
                    structs,
                    &mut std::collections::HashSet::new(),
                ) {
                    active.push(OwnedBinding {
                        name: name.clone(),
                        type_: type_.clone(),
                        span,
                    });
                }
                rewritten.push(Statement::Binding {
                    name,
                    mutable,
                    type_,
                    value,
                    span,
                });
            }
            Statement::TupleBinding {
                pattern,
                mutable,
                mut value,
                span,
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                add_pattern_owners(&pattern, &value.type_, span, &mut active, enums, structs);
                rewritten.push(Statement::TupleBinding {
                    pattern,
                    mutable,
                    value,
                    span,
                });
            }
            Statement::Assignment {
                mut target,
                mut value,
                is_try,
                span,
                ..
            } => {
                if let AssignmentTarget::ArrayElement { index, .. } = &mut target {
                    annotate_error_drops(index, &active, error_cleanup_depth);
                }
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                let drops = assignment_drop_targets(&target, &active, enums, structs);
                let error_drops = if is_try {
                    drop_binding_targets(&active, error_cleanup_depth)
                } else {
                    Vec::new()
                };
                rewritten.push(Statement::Assignment {
                    target,
                    value,
                    drops,
                    error_drops,
                    is_try,
                    span,
                });
            }
            Statement::Return {
                mut value, span, ..
            } => {
                let drops = drop_binding_targets(&active, 0);
                if let Some(value) = &mut value {
                    annotate_error_drops(value, &active, error_cleanup_depth);
                }
                rewritten.push(Statement::Return { value, drops, span });
            }
            Statement::Throw {
                mut value, span, ..
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                let error_drops = drop_binding_targets(&active, error_cleanup_depth);
                rewritten.push(Statement::Throw {
                    value,
                    error_drops,
                    span,
                });
            }
            Statement::If {
                mut condition,
                then_body,
                else_body,
                span,
            } => {
                annotate_error_drops(&mut condition, &active, error_cleanup_depth);
                let branch_start = active.len();
                let then_body = rewrite_owned_scope(
                    then_body,
                    active.clone(),
                    branch_start,
                    context,
                    enums,
                    structs,
                );
                let else_body = else_body.map(|body| {
                    rewrite_owned_scope(body, active.clone(), branch_start, context, enums, structs)
                });
                rewritten.push(Statement::If {
                    condition,
                    then_body,
                    else_body,
                    span,
                });
            }
            Statement::IfLet {
                name,
                mut optional,
                then_body,
                else_body,
                span,
            } => {
                annotate_error_drops(&mut optional, &active, error_cleanup_depth);
                let branch_start = active.len();
                let mut then_active = active.clone();
                if let Type::Optional(inner) = &optional.type_
                    && type_contains_owned_storage(inner, enums, structs, &mut Default::default())
                {
                    then_active.push(OwnedBinding {
                        name: name.clone(),
                        type_: *inner.clone(),
                        span,
                    });
                }
                let then_body = rewrite_owned_scope(
                    then_body,
                    then_active,
                    branch_start,
                    context,
                    enums,
                    structs,
                );
                let else_body = else_body.map(|body| {
                    rewrite_owned_scope(body, active.clone(), branch_start, context, enums, structs)
                });
                rewritten.push(Statement::IfLet {
                    name,
                    optional,
                    then_body,
                    else_body,
                    span,
                });
            }
            Statement::While {
                mut condition,
                body,
                span,
            } => {
                annotate_error_drops(&mut condition, &active, error_cleanup_depth);
                let mut loop_context = context.clone();
                loop_context.loop_depths.push((active.len(), active.len()));
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::While {
                    condition,
                    body,
                    span,
                });
            }
            Statement::DoWhile {
                body,
                mut condition,
                span,
            } => {
                annotate_error_drops(&mut condition, &active, error_cleanup_depth);
                let mut loop_context = context.clone();
                loop_context.loop_depths.push((active.len(), active.len()));
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::DoWhile {
                    body,
                    condition,
                    span,
                });
            }
            Statement::ForInRange {
                name,
                mut start,
                mut end,
                inclusive,
                body,
                span,
            } => {
                annotate_error_drops(&mut start, &active, error_cleanup_depth);
                annotate_error_drops(&mut end, &active, error_cleanup_depth);
                let mut loop_context = context.clone();
                loop_context.loop_depths.push((active.len(), active.len()));
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::ForInRange {
                    name,
                    start,
                    end,
                    inclusive,
                    body,
                    span,
                });
            }
            Statement::ForInCollection {
                name,
                mut collection,
                snapshot_binding,
                body,
                span,
            } => {
                annotate_error_drops(&mut collection, &active, error_cleanup_depth);
                let mut loop_active = active.clone();
                loop_active.push(OwnedBinding {
                    name: snapshot_binding.clone(),
                    type_: collection.type_.clone(),
                    span,
                });
                let loop_scope_start = loop_active.len();
                let mut loop_context = context.clone();
                loop_context
                    .loop_depths
                    .push((loop_scope_start, loop_scope_start));
                let body = rewrite_owned_scope(
                    body,
                    loop_active,
                    loop_scope_start,
                    &loop_context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::ForInCollection {
                    name,
                    collection,
                    snapshot_binding,
                    body,
                    span,
                });
            }
            Statement::Break { span } => {
                if let Some((break_depth, _)) = context.loop_depths.last() {
                    rewritten.extend(drop_bindings(&active, *break_depth));
                }
                rewritten.push(Statement::Break { span });
            }
            Statement::Continue { span } => {
                if let Some((_, continue_depth)) = context.loop_depths.last() {
                    rewritten.extend(drop_bindings(&active, *continue_depth));
                }
                rewritten.push(Statement::Continue { span });
            }
            Statement::Drop { name, type_, span } => {
                rewritten.push(Statement::Drop { name, type_, span });
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => {
                let mut body_context = context.clone();
                body_context.catch_depths.push(active.len());
                let body = rewrite_owned_scope(
                    body,
                    active.clone(),
                    active.len(),
                    &body_context,
                    enums,
                    structs,
                );
                let mut catch_active = active.clone();
                catch_active.push(OwnedBinding {
                    name: error_name.clone(),
                    type_: Type::Error,
                    span,
                });
                let catch_body = rewrite_owned_scope(
                    catch_body,
                    catch_active,
                    active.len(),
                    context,
                    enums,
                    structs,
                );
                rewritten.push(Statement::DoCatch {
                    body,
                    error_name,
                    catch_body,
                    span,
                });
            }
            Statement::Expression(mut expression) => {
                annotate_error_drops(&mut expression, &active, error_cleanup_depth);
                rewritten.push(Statement::Expression(expression));
            }
            Statement::Switch {
                mut value,
                cases,
                span,
            } => {
                annotate_error_drops(&mut value, &active, error_cleanup_depth);
                let cases = cases
                    .into_iter()
                    .map(|mut case| {
                        let mut case_active = active.clone();
                        add_switch_case_owners(
                            &case,
                            &value.type_,
                            span,
                            &mut case_active,
                            enums,
                            structs,
                        );
                        let body = std::mem::take(&mut case.body);
                        case.body = rewrite_owned_scope(
                            body,
                            case_active,
                            active.len(),
                            context,
                            enums,
                            structs,
                        );
                        case
                    })
                    .collect();
                rewritten.push(Statement::Switch { value, cases, span });
            }
        }
    }
    rewritten.extend(drop_bindings(&active, scope_start));
    rewritten
}

fn add_switch_case_owners(
    case: &SwitchCase,
    switch_type: &Type,
    span: Span,
    active: &mut Vec<OwnedBinding>,
    enums: &[Enum],
    structs: &[Struct],
) {
    let (Type::Enum(name), Some(tag)) = (switch_type, case.tag) else {
        return;
    };
    let Some(payload_types) = enums
        .iter()
        .find(|enum_| enum_.name == *name)
        .and_then(|enum_| enum_.cases.get(tag as usize))
        .map(|case| case.payload_types.as_slice())
    else {
        return;
    };
    for (pattern, type_) in case.payload_bindings.iter().zip(payload_types) {
        add_pattern_owners(pattern, type_, span, active, enums, structs);
    }
}

fn add_pattern_owners(
    pattern: &BindingPattern,
    type_: &Type,
    span: Span,
    active: &mut Vec<OwnedBinding>,
    enums: &[Enum],
    structs: &[Struct],
) {
    match (pattern, type_) {
        (BindingPattern::Name(name), type_)
            if type_contains_owned_storage(type_, enums, structs, &mut Default::default()) =>
        {
            active.push(OwnedBinding {
                name: name.clone(),
                type_: type_.clone(),
                span,
            });
        }
        (BindingPattern::Tuple(patterns), Type::Tuple(types)) => {
            for (pattern, type_) in patterns.iter().zip(types) {
                add_pattern_owners(pattern, type_, span, active, enums, structs);
            }
        }
        _ => {}
    }
}

fn drop_bindings(active: &[OwnedBinding], depth: usize) -> Vec<Statement> {
    drop_binding_targets(active, depth)
        .into_iter()
        .map(|binding| Statement::Drop {
            name: binding.name,
            type_: binding.type_,
            span: binding.span,
        })
        .collect()
}

fn drop_binding_targets(active: &[OwnedBinding], depth: usize) -> Vec<DropBinding> {
    active[depth.min(active.len())..]
        .iter()
        .rev()
        .map(|binding| DropBinding {
            name: binding.name.clone(),
            type_: binding.type_.clone(),
            span: binding.span,
            path: Vec::new(),
        })
        .collect()
}

fn assignment_drop_targets(
    target: &AssignmentTarget,
    active: &[OwnedBinding],
    enums: &[Enum],
    structs: &[Struct],
) -> Vec<DropBinding> {
    let (name, path) = match target {
        AssignmentTarget::Binding(name) => (name, &[][..]),
        AssignmentTarget::AggregateMembers { binding, path } => (binding, path.as_slice()),
        AssignmentTarget::ArrayElement { .. } => return Vec::new(),
    };
    let Some(owner) = active.iter().rev().find(|owner| owner.name == *name) else {
        return Vec::new();
    };
    let Some(type_) = aggregate_member_path_type(&owner.type_, path, structs) else {
        return Vec::new();
    };
    if !type_contains_owned_storage(
        &type_,
        enums,
        structs,
        &mut std::collections::HashSet::new(),
    ) {
        return Vec::new();
    }
    vec![DropBinding {
        name: owner.name.clone(),
        type_,
        span: owner.span,
        path: path.to_vec(),
    }]
}

fn aggregate_member_path_type(
    root_type: &Type,
    path: &[String],
    structs: &[Struct],
) -> Option<Type> {
    let mut current = root_type.clone();
    for member in path {
        current = match &current {
            Type::Struct(name) => structs
                .iter()
                .find(|structure| structure.name == *name)?
                .fields
                .iter()
                .find(|field| field.name == *member)?
                .type_
                .clone(),
            Type::Tuple(elements) => elements.get(member.parse::<usize>().ok()?)?.clone(),
            _ => return None,
        };
    }
    Some(current)
}

fn annotate_error_drops(
    expression: &mut Expression,
    active: &[OwnedBinding],
    cleanup_depth: usize,
) {
    match &mut expression.kind {
        ExpressionKind::Try {
            expression: inner,
            error_drops,
        } => {
            *error_drops = drop_binding_targets(active, cleanup_depth);
            annotate_error_drops(inner, active, cleanup_depth);
        }
        ExpressionKind::StringInterpolation(parts) => {
            for part in parts {
                if let StringPart::Interpolation(value) = part {
                    annotate_error_drops(value, active, cleanup_depth);
                }
            }
        }
        ExpressionKind::OptionalSome(value)
        | ExpressionKind::Retain(value)
        | ExpressionKind::Unary { operand: value, .. }
        | ExpressionKind::MemberAccess { target: value, .. } => {
            annotate_error_drops(value, active, cleanup_depth)
        }
        ExpressionKind::NilCoalescing { optional, fallback }
        | ExpressionKind::Binary {
            left: optional,
            right: fallback,
            ..
        }
        | ExpressionKind::Subscript {
            target: optional,
            index: fallback,
        } => {
            annotate_error_drops(optional, active, cleanup_depth);
            annotate_error_drops(fallback, active, cleanup_depth);
        }
        ExpressionKind::StructLiteral { fields, .. } => {
            for (_, value) in fields {
                annotate_error_drops(value, active, cleanup_depth);
            }
        }
        ExpressionKind::Call { arguments, .. }
        | ExpressionKind::ArrayLiteral(arguments)
        | ExpressionKind::TupleLiteral(arguments)
        | ExpressionKind::EnumCase {
            payloads: arguments,
            ..
        } => {
            for argument in arguments {
                annotate_error_drops(argument, active, cleanup_depth);
            }
        }
        ExpressionKind::ArrayAppend { value, .. } => {
            annotate_error_drops(value, active, cleanup_depth);
        }
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral => {}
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

#[cfg(test)]
mod tests {
    use ashe_parser::parse;
    use ashe_semantics::analyze;

    use super::{
        AssignmentTarget, Enum, EnumCase, ExpressionKind, Program, Statement, Struct, StructField,
        Type, ValueOwnership, lower,
    };

    #[test]
    fn lowers_typed_program_with_control_flow_and_calls() {
        let source = "fn main() { const maybe: String? = nil const label = maybe ?? \"guest\" if const name = maybe { print(name) } else { while false { print(label) } } }";
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("typed source lowers");
        let [main] = ir.functions.as_slice() else {
            panic!("expected main function");
        };
        let Statement::Binding { type_, value, .. } = &main.body[0] else {
            panic!("expected optional binding");
        };
        assert_eq!(*type_, Type::Optional(Box::new(Type::String)));
        assert_eq!(value.type_, Type::Optional(Box::new(Type::String)));
        let Statement::Binding { value, .. } = &main.body[1] else {
            panic!("expected coalesced binding");
        };
        assert!(matches!(value.kind, ExpressionKind::NilCoalescing { .. }));
        assert_eq!(value.type_, Type::String);
    }

    #[test]
    fn erases_argument_labels_before_typed_ir() {
        let source = "fn sum(lhs left: Int, _ right: Int) -> Int { return left + right } fn main() { const result = sum(lhs: 20, 22) print(result) }";
        let ast = parse(source).expect("labeled source parses");
        let analysis = analyze(source, &ast).expect("labeled source type checks");
        let ir = lower(&ast, &analysis).expect("labeled source lowers");
        let main = ir
            .functions
            .iter()
            .find(|function| function.name == "main")
            .unwrap();
        let Statement::Binding { value, .. } = &main.body[0] else {
            panic!("expected result binding");
        };
        let ExpressionKind::Call {
            function,
            arguments,
        } = &value.kind
        else {
            panic!("expected positional IR call");
        };
        assert_eq!(function, "sum");
        assert_eq!(arguments.len(), 2);
    }

    #[test]
    fn records_borrowed_and_owned_expression_values() {
        let source = "fn echo(values: Array<Int>) -> Array<Int> { return values } fn main() { const values = [1] const alias = values const returned = echo(alias) const pair = (returned, values) }";
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("typed source lowers");
        let [echo, main] = ir.functions.as_slice() else {
            panic!("expected two functions");
        };
        let Statement::Return {
            value: Some(returned),
            ..
        } = &echo.body[0]
        else {
            panic!("expected returned parameter");
        };
        assert_eq!(returned.ownership, ValueOwnership::Owned);
        assert!(matches!(returned.kind, ExpressionKind::Retain(_)));

        let bindings = main
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::Binding { value, .. } => Some(value),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(bindings.len(), 4);
        assert_eq!(
            main.body
                .iter()
                .filter(|statement| matches!(statement, Statement::Drop { .. }))
                .count(),
            4
        );
        let [literal, alias, call, tuple] = bindings.as_slice() else {
            panic!("expected four binding expressions");
        };
        assert_eq!(literal.ownership, ValueOwnership::Owned);
        assert_eq!(alias.ownership, ValueOwnership::Owned);
        assert!(matches!(alias.kind, ExpressionKind::Retain(_)));
        assert_eq!(call.ownership, ValueOwnership::Owned);
        assert_eq!(tuple.ownership, ValueOwnership::Owned);
        let ExpressionKind::TupleLiteral(elements) = &tuple.kind else {
            panic!("expected tuple literal");
        };
        assert!(
            elements
                .iter()
                .all(|element| matches!(element.kind, ExpressionKind::Retain(_)))
        );
    }

    #[test]
    fn drops_loop_local_owners_before_break_and_continue() {
        let source = r#"
fn main() {
    for value in [1] {
        const beforeBreak = [value]
        break
    }
    for value in [2] {
        const beforeContinue = [value]
        continue
    }
}
"#;
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("typed source lowers");
        let [main] = ir.functions.as_slice() else {
            panic!("expected main function");
        };

        let loops = main
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::ForInCollection { body, .. } => Some(body),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(loops.len(), 2);

        for (body, owner, control) in [
            (loops[0], "beforeBreak", "break"),
            (loops[1], "beforeContinue", "continue"),
        ] {
            let drop_index = body.iter().position(
                |statement| matches!(statement, Statement::Drop { name, .. } if name == owner),
            );
            let control_index = body.iter().position(|statement| {
                matches!(
                    (control, statement),
                    ("break", Statement::Break { .. }) | ("continue", Statement::Continue { .. })
                )
            });
            assert!(drop_index.is_some(), "missing drop for {owner}");
            assert!(
                drop_index < control_index,
                "drop for {owner} must precede {control}"
            );
        }
    }

    #[test]
    fn retains_borrowed_array_storage_inside_optional_and_struct_copies() {
        let source = "struct Box { values: Array<Int> } fn echo(value: Box) -> Box { return value } fn main() { const original = Box(values: [1]) const alias = original const optional: Box? = alias const selected = optional ?? alias const returned = echo(alias) }";
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("typed source lowers");
        let [echo, main] = ir.functions.as_slice() else {
            panic!("expected two functions");
        };
        let Statement::Return {
            value: Some(value), ..
        } = &echo.body[0]
        else {
            panic!("expected a returned value");
        };
        assert!(matches!(value.kind, ExpressionKind::Retain(_)));

        let bindings = main
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::Binding { value, .. } => Some(value),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(bindings.len(), 5);
        assert_eq!(
            main.body
                .iter()
                .filter(|statement| matches!(statement, Statement::Drop { .. }))
                .count(),
            5
        );
        let [_, alias, optional, selected, returned] = bindings.as_slice() else {
            panic!("expected five binding expressions");
        };
        assert!(matches!(alias.kind, ExpressionKind::Retain(_)));
        let ExpressionKind::OptionalSome(inner) = &optional.kind else {
            panic!("expected optional injection");
        };
        assert!(matches!(inner.kind, ExpressionKind::Retain(_)));
        let ExpressionKind::NilCoalescing { optional, fallback } = &selected.kind else {
            panic!("expected nil coalescing expression");
        };
        assert!(matches!(optional.kind, ExpressionKind::Retain(_)));
        assert!(matches!(fallback.kind, ExpressionKind::Retain(_)));
        assert!(matches!(returned.kind, ExpressionKind::Call { .. }));
    }

    #[test]
    fn attaches_error_cleanup_to_try_and_places_return_drops_after_value_evaluation() {
        let source = r#"
fn readOwned(index: Int) throws ConversionError -> Int {
    const values = [10]
    return try Int(1.5)
}
fn main() {
    const outer = [1]
    do {
        const scoped = [2]
        print(try readOwned(4))
    } catch error {
        print(outer.count)
    }

}
"#;
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("typed source lowers");
        let read_owned = ir
            .functions
            .iter()
            .find(|function| function.name == "readOwned")
            .expect("readOwned is lowered");
        let Statement::Return {
            value: Some(value),
            drops,
            ..
        } = &read_owned.body[1]
        else {
            panic!("expected return after local array binding");
        };
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].name, "values");
        let ExpressionKind::Try { error_drops, .. } = &value.kind else {
            panic!("expected try expression");
        };
        assert_eq!(error_drops.len(), 1);
        assert_eq!(error_drops[0].name, "values");

        let main = ir
            .functions
            .iter()
            .find(|function| function.name == "main")
            .expect("main is lowered");
        let Statement::DoCatch {
            body, catch_body, ..
        } = &main.body[1]
        else {
            panic!("expected do/catch after outer array binding");
        };
        assert!(catch_body.iter().any(|statement| {
            matches!(
                statement,
                Statement::Drop {
                    name,
                    type_: Type::Error,
                    ..
                } if name == "error"
            )
        }));
        let Statement::Binding { name, .. } = &body[0] else {
            panic!("expected scoped array binding");
        };
        let Statement::Expression(print_call) = &body[1] else {
            panic!("expected print expression with try");
        };
        let ExpressionKind::Call { arguments, .. } = &print_call.kind else {
            panic!("expected print call");
        };
        let ExpressionKind::Try { error_drops, .. } = &arguments[0].kind else {
            panic!("expected try around throwing call");
        };
        assert_eq!(error_drops.len(), 1);
        assert_eq!(error_drops[0].name, *name);
    }

    #[test]
    fn records_active_owner_cleanup_for_throwing_array_element_assignment_value() {
        let source = r#"
fn failArray() throws ConversionError -> Array<Int> { return [try Int(1.5)] }
fn update(index: Int) throws ConversionError {
    var groups = [[1]]
    try groups[index] = failArray()
}
fn main() {}
"#;
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("source lowers");
        let update = ir
            .functions
            .iter()
            .find(|function| function.name == "update")
            .expect("update is lowered");
        let Statement::Assignment {
            target,
            value,
            error_drops,
            is_try,
            ..
        } = &update.body[1]
        else {
            panic!("expected the array element assignment");
        };

        assert!(matches!(
            target,
            AssignmentTarget::ArrayElement { binding, .. } if binding == "groups"
        ));
        assert!(matches!(value.type_, Type::Array(_)));
        assert!(value.ownership == ValueOwnership::Owned);
        assert!(*is_try);
        assert_eq!(error_drops.len(), 1);
        assert_eq!(error_drops[0].name, "groups");
    }

    #[test]
    fn records_old_array_fields_for_reassignment_drops() {
        let source = r#"
struct Box { values: Array<Int> }
fn main() {
    var box = Box(values: [1])
    box.values = [2]
    var values = [3]
    values = [4]
}
"#;
        let ast = parse(source).expect("source parses");
        let analysis = analyze(source, &ast).expect("source type checks");
        let ir = lower(&ast, &analysis).expect("typed source lowers");
        let main = ir
            .functions
            .iter()
            .find(|function| function.name == "main")
            .expect("main is lowered");
        let assignments = main
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::Assignment { drops, .. } => Some(drops),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(assignments.len(), 2);
        assert_eq!(assignments[0].len(), 1);
        assert_eq!(assignments[0][0].name, "box");
        assert_eq!(assignments[0][0].path, ["values"]);
        assert_eq!(assignments[0][0].type_, Type::Array(Box::new(Type::Int)));
        assert_eq!(assignments[1].len(), 1);
        assert_eq!(assignments[1][0].name, "values");
        assert!(assignments[1][0].path.is_empty());
    }

    #[test]
    fn detects_owned_storage_through_nominal_and_structural_types() {
        let program = Program {
            enums: vec![Enum {
                name: "Envelope".to_owned(),
                cases: vec![EnumCase {
                    name: "payload".to_owned(),
                    payload_types: vec![Type::Struct("Payload".to_owned())],
                }],
            }],
            structs: vec![Struct {
                name: "Payload".to_owned(),
                fields: vec![StructField {
                    name: "items".to_owned(),
                    type_: Type::Optional(Box::new(Type::Array(Box::new(Type::Int)))),
                }],
            }],
            functions: vec![],
        };

        assert!(program.contains_owned_storage(&Type::Array(Box::new(Type::Int))));
        assert!(program.contains_owned_storage(&Type::Tuple(vec![
            Type::Bool,
            Type::Enum("Envelope".to_owned()),
        ])));
        assert!(program.contains_owned_storage(&Type::String));
        assert!(program.contains_owned_storage(&Type::Error));
        assert!(!program.contains_owned_storage(&Type::Enum("Unknown".to_owned())));
    }
}
