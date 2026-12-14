//! Typed, backend-independent core representation for Ashe programs.

use std::fmt;

pub use ashe_ast::Span;
use ashe_ast::{
    BinaryOperator as AstBinaryOperator, Expression as AstExpression,
    ExpressionKind as AstExpressionKind, FunctionDecl as AstFunction, Program as AstProgram,
    Statement as AstStatement, StringPart as AstStringPart, TypeName, TypeNameKind,
    UnaryOperator as AstUnaryOperator,
};
use ashe_semantics::{Analysis, Type as SemanticType};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program {
    pub functions: Vec<Function>,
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

#[derive(Clone, Debug, Eq, PartialEq)]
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
    Assignment {
        name: String,
        value: Expression,
        span: Span,
    },
    Return {
        value: Option<Expression>,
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
    ForInRange {
        name: String,
        start: Expression,
        end: Expression,
        inclusive: bool,
        body: Vec<Statement>,
        span: Span,
    },
    DoCatch {
        body: Vec<Statement>,
        error_name: String,
        catch_body: Vec<Statement>,
        span: Span,
    },
    Expression(Expression),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expression {
    pub kind: ExpressionKind,
    pub type_: Type,
    pub span: Span,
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
    Try(Box<Expression>),
    ArrayLiteral(Vec<Expression>),
    TupleLiteral(Vec<Expression>),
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOperator {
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
    };
    let functions = program
        .functions
        .iter()
        .map(|function| lowerer.function(function))
        .collect();
    if lowerer.errors.is_empty() {
        Ok(Program { functions })
    } else {
        Err(lowerer.errors)
    }
}

struct Lowerer<'a> {
    analysis: &'a Analysis,
    errors: Vec<LoweringError>,
}

impl Lowerer<'_> {
    fn function(&mut self, function: &AstFunction) -> Function {
        let parameters = function
            .parameters
            .iter()
            .map(|parameter| Parameter {
                name: parameter.name.clone(),
                type_: self.type_name(&parameter.type_name),
                span: parameter.span,
            })
            .collect();
        let return_type = function
            .return_type
            .as_ref()
            .map_or(Type::Unit, |type_name| self.type_name(type_name));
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
        Function {
            name: function.name.clone(),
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
                "Array" if arguments.len() == 1 => {
                    let inner = self.type_name(&arguments[0]);
                    Some(Type::Array(Box::new(inner)))
                }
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
                        span: binding.initializer.span,
                    };
                }
                Statement::Binding {
                    name: binding.name.clone(),
                    mutable: binding.mutable,
                    type_,
                    value,
                    span: binding.span,
                }
            }
            AstStatement::Assignment(assignment) => Statement::Assignment {
                name: assignment.name.clone(),
                value: self.expression(&assignment.value),
                span: assignment.span,
            },
            AstStatement::Return { value, span } => Statement::Return {
                value: value.as_ref().map(|expression| self.expression(expression)),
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
            AstStatement::Expression(expression) => {
                Statement::Expression(self.expression(expression))
            }
        }
    }

    fn expression(&mut self, expression: &AstExpression) -> Expression {
        let semantic_type = self.analysis.type_of(expression);
        let type_ = match semantic_type.clone() {
            Some(type_) => from_semantic_type(type_),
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
            self.expression_kind(&expression.kind, &type_)
        };
        Expression {
            kind,
            type_,
            span: expression.span,
        }
    }

    fn expression_kind(&mut self, kind: &AstExpressionKind, type_: &Type) -> ExpressionKind {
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
            AstExpressionKind::Unary { operator, operand } => ExpressionKind::Unary {
                operator: match operator {
                    AstUnaryOperator::Positive => UnaryOperator::Positive,
                    AstUnaryOperator::Negative => UnaryOperator::Negative,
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
            AstExpressionKind::Call { callee, arguments } => {
                let function = match &callee.kind {
                    AstExpressionKind::Identifier(function) => function.clone(),
                    _ => {
                        self.errors.push(LoweringError {
                            kind: LoweringErrorKind::UnsupportedCallee,
                            span: callee.span,
                        });
                        String::new()
                    }
                };
                ExpressionKind::Call {
                    function,
                    arguments: arguments
                        .iter()
                        .map(|argument| self.expression(argument))
                        .collect(),
                }
            }
            AstExpressionKind::Try(expression) => {
                ExpressionKind::Try(Box::new(self.expression(expression)))
            }
            AstExpressionKind::ArrayLiteral(elements) => self.array_literal(elements, type_),
            AstExpressionKind::TupleLiteral(elements) => self.tuple_literal(elements, type_),
            AstExpressionKind::Subscript { target, index } => ExpressionKind::Subscript {
                target: Box::new(self.expression(target)),
                index: Box::new(self.expression(index)),
            },
            AstExpressionKind::MemberAccess { target, member } => ExpressionKind::MemberAccess {
                target: Box::new(self.expression(target)),
                member: member.clone(),
            },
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
                span: value.span,
            };
        }
        value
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
        SemanticType::Optional(inner) => Type::Optional(Box::new(from_semantic_type(*inner))),
        SemanticType::Unit => Type::Unit,
    }
}

#[cfg(test)]
mod tests {
    use ashe_parser::parse;
    use ashe_semantics::analyze;

    use super::{ExpressionKind, Statement, Type, lower};

    #[test]
    fn lowers_typed_program_with_control_flow_and_calls() {
        let source = "fn main() { const maybe: String? = nil const label = maybe ?? \"guest\" if let name = maybe { print(name) } else { while false { print(label) } } }";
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
}
