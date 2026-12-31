//! Backend-independent syntax tree for the initial Ashe language slice.

pub mod reserved;

/// A half-open byte range in a source file.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program {
    pub imports: Vec<ImportDecl>,
    pub foreign_blocks: Vec<ForeignBlockDecl>,
    pub type_aliases: Vec<TypeAliasDecl>,
    pub protocols: Vec<ProtocolDecl>,
    pub enums: Vec<EnumDecl>,
    pub structs: Vec<StructDecl>,
    pub functions: Vec<FunctionDecl>,
    pub span: Span,
}

impl Program {
    /// Shifts every source span by `offset`, for deterministic multi-source bundles.
    #[doc(hidden)]
    pub fn shift_spans(&mut self, offset: usize) {
        self.for_each_span(&mut |span| {
            span.start += offset;
            span.end += offset;
        });
    }

    /// Visits every source span in the program, so that positions can be
    /// moved, or cleared to compare two programs by structure alone.
    #[doc(hidden)]
    pub fn for_each_span<F: FnMut(&mut Span)>(&mut self, visit: &mut F) {
        fn visit_type<F: FnMut(&mut Span)>(type_name: &mut TypeName, visit: &mut F) {
            visit(&mut type_name.span);
            if let TypeNameKind::Named { arguments, .. } = &mut type_name.kind {
                for argument in arguments {
                    visit_type(argument, visit);
                }
            } else if let TypeNameKind::Tuple(elements) = &mut type_name.kind {
                for element in elements {
                    visit_type(element, visit);
                }
            }
        }

        fn visit_pattern<F: FnMut(&mut Span)>(pattern: &mut BindingPattern, visit: &mut F) {
            match pattern {
                BindingPattern::Name { span, .. } | BindingPattern::Discard { span } => {
                    visit(span);
                }
                BindingPattern::Tuple { elements, span } => {
                    visit(span);
                    for element in elements {
                        visit_pattern(element, visit);
                    }
                }
            }
        }

        fn visit_expression<F: FnMut(&mut Span)>(expression: &mut Expression, visit: &mut F) {
            visit(&mut expression.span);
            match &mut expression.kind {
                ExpressionKind::NilCoalescing { optional, fallback }
                | ExpressionKind::Binary {
                    left: optional,
                    right: fallback,
                    ..
                } => {
                    visit_expression(optional, visit);
                    visit_expression(fallback, visit);
                }
                ExpressionKind::Await(inner)
                | ExpressionKind::Try(inner)
                | ExpressionKind::Unary { operand: inner, .. } => visit_expression(inner, visit),
                ExpressionKind::UnsafeBlock(block) => visit_block(block, visit),
                ExpressionKind::StructLiteral { fields, .. } => {
                    for field in fields {
                        visit(&mut field.span);
                        visit_expression(&mut field.value, visit);
                    }
                }
                ExpressionKind::Call { callee, arguments } => {
                    visit_expression(callee, visit);
                    for argument in arguments {
                        visit_expression(argument, visit);
                    }
                }
                ExpressionKind::LabeledCall { callee, arguments } => {
                    visit_expression(callee, visit);
                    for argument in arguments {
                        visit(&mut argument.span);
                        visit_expression(&mut argument.value, visit);
                    }
                }
                ExpressionKind::ArrayLiteral(elements) | ExpressionKind::TupleLiteral(elements) => {
                    for element in elements {
                        visit_expression(element, visit);
                    }
                }
                ExpressionKind::Subscript { target, index } => {
                    visit_expression(target, visit);
                    visit_expression(index, visit);
                }
                ExpressionKind::MemberAccess { target, .. } => visit_expression(target, visit),
                ExpressionKind::StringInterpolation(parts) => {
                    for part in parts {
                        if let StringPart::Interpolation(expression) = part {
                            visit_expression(expression, visit);
                        }
                    }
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

        fn visit_block<F: FnMut(&mut Span)>(block: &mut Block, visit: &mut F) {
            visit(&mut block.span);
            for statement in &mut block.statements {
                visit_statement(statement, visit);
            }
        }

        fn visit_statement<F: FnMut(&mut Span)>(statement: &mut Statement, visit: &mut F) {
            match statement {
                Statement::Binding(binding) => {
                    visit(&mut binding.span);
                    if let Some(span) = &mut binding.async_span {
                        visit(span);
                    }
                    visit_pattern(&mut binding.pattern, visit);
                    if let Some(type_name) = &mut binding.type_annotation {
                        visit_type(type_name, visit);
                    }
                    visit_expression(&mut binding.initializer, visit);
                }
                Statement::Assignment(assignment) => {
                    visit(&mut assignment.span);
                    visit_expression(&mut assignment.target, visit);
                    visit_expression(&mut assignment.value, visit);
                }
                Statement::Return { value, span } => {
                    visit(span);
                    if let Some(value) = value {
                        visit_expression(value, visit);
                    }
                }
                Statement::Throw { value, span } => {
                    visit(span);
                    visit_expression(value, visit);
                }
                Statement::If {
                    condition,
                    then_block,
                    else_block,
                    span,
                } => {
                    visit(span);
                    visit_expression(condition, visit);
                    visit_block(then_block, visit);
                    if let Some(block) = else_block {
                        visit_block(block, visit);
                    }
                }
                Statement::IfLet {
                    target_span,
                    value,
                    then_block,
                    else_block,
                    span,
                    ..
                } => {
                    visit(span);
                    visit(target_span);
                    visit_expression(value, visit);
                    visit_block(then_block, visit);
                    if let Some(block) = else_block {
                        visit_block(block, visit);
                    }
                }
                Statement::While {
                    condition,
                    body,
                    span,
                } => {
                    visit(span);
                    visit_expression(condition, visit);
                    visit_block(body, visit);
                }
                Statement::DoWhile {
                    body,
                    condition,
                    span,
                } => {
                    visit(span);
                    visit_block(body, visit);
                    visit_expression(condition, visit);
                }
                Statement::ForInRange {
                    start,
                    end,
                    body,
                    span,
                    ..
                } => {
                    visit(span);
                    visit_expression(start, visit);
                    visit_expression(end, visit);
                    visit_block(body, visit);
                }
                Statement::ForInCollection {
                    collection,
                    body,
                    span,
                    ..
                } => {
                    visit(span);
                    visit_expression(collection, visit);
                    visit_block(body, visit);
                }
                Statement::Break { span } | Statement::Continue { span } => visit(span),
                Statement::DoCatch {
                    body,
                    catch_body,
                    span,
                    ..
                } => {
                    visit(span);
                    visit_block(body, visit);
                    visit_block(catch_body, visit);
                }
                Statement::TaskGroup { body, span } | Statement::Task { body, span } => {
                    visit(span);
                    visit_block(body, visit);
                }
                Statement::Switch { value, cases, span } => {
                    visit(span);
                    visit_expression(value, visit);
                    for case in cases {
                        visit(&mut case.span);
                        for pattern in &mut case.payload_bindings {
                            visit_pattern(pattern, visit);
                        }
                        visit_block(&mut case.body, visit);
                    }
                }
                Statement::Expression(expression) => visit_expression(expression, visit),
            }
        }

        visit(&mut self.span);
        for import in &mut self.imports {
            visit(&mut import.span);
        }
        for block in &mut self.foreign_blocks {
            visit(&mut block.span);
            for function in &mut block.functions {
                visit(&mut function.span);
                if let Some(span) = &mut function.async_span {
                    visit(span);
                }
                for parameter in &mut function.parameters {
                    visit(&mut parameter.span);
                    visit_type(&mut parameter.type_name, visit);
                }
                for parameter in &mut function.type_parameters {
                    visit(&mut parameter.span);
                }
                if let Some(type_name) = &mut function.return_type {
                    visit_type(type_name, visit);
                }
                if let Some(type_name) = &mut function.throws_type {
                    visit_type(type_name, visit);
                }
            }
        }
        for alias in &mut self.type_aliases {
            visit(&mut alias.span);
            visit_type(&mut alias.type_name, visit);
        }
        for protocol in &mut self.protocols {
            visit(&mut protocol.span);
            for property in &mut protocol.properties {
                visit(&mut property.span);
                visit_type(&mut property.type_name, visit);
            }
        }
        for declaration in &mut self.enums {
            visit(&mut declaration.span);
            for parameter in &mut declaration.type_parameters {
                visit(&mut parameter.span);
            }
            for case in &mut declaration.cases {
                visit(&mut case.span);
                for type_name in &mut case.payload_types {
                    visit_type(type_name, visit);
                }
            }
        }
        for declaration in &mut self.structs {
            visit(&mut declaration.span);
            for parameter in &mut declaration.type_parameters {
                visit(&mut parameter.span);
            }
            for field in &mut declaration.fields {
                visit(&mut field.span);
                visit_type(&mut field.type_name, visit);
            }
        }
        for function in &mut self.functions {
            visit(&mut function.span);
            if let Some(span) = &mut function.async_span {
                visit(span);
            }
            for parameter in &mut function.parameters {
                visit(&mut parameter.span);
                visit_type(&mut parameter.type_name, visit);
            }
            for parameter in &mut function.type_parameters {
                visit(&mut parameter.span);
            }
            if let Some(type_name) = &mut function.return_type {
                visit_type(type_name, visit);
            }
            if let Some(type_name) = &mut function.throws_type {
                visit_type(type_name, visit);
            }
            if let Some(export) = &mut function.export {
                visit(&mut export.span);
            }
            visit_block(&mut function.body, visit);
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportDecl {
    pub path: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForeignBlockDecl {
    pub abi: String,
    pub library: String,
    pub functions: Vec<ForeignFunctionDecl>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForeignFunctionDecl {
    /// Name the declaration is referenced by. Module resolution may rename it.
    pub name: String,
    /// External C symbol the declaration links to. Set from the source name by
    /// the parser; module resolution never changes it.
    pub symbol: String,
    pub async_span: Option<Span>,
    pub type_parameters: Vec<TypeParameter>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<TypeName>,
    pub throws_type: Option<TypeName>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportAttribute {
    pub abi: String,
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Visibility {
    #[default]
    Private,
    Package,
    Public,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypeAliasDecl {
    pub name: String,
    pub type_name: TypeName,
    pub visibility: Visibility,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtocolDecl {
    pub name: String,
    pub properties: Vec<ProtocolPropertyRequirement>,
    pub visibility: Visibility,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtocolPropertyRequirement {
    pub name: String,
    pub type_name: TypeName,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructDecl {
    pub name: String,
    /// Generic parameters of `struct Name<T, U>`; empty for non-generic structs.
    pub type_parameters: Vec<TypeParameter>,
    pub conformances: Vec<String>,
    pub fields: Vec<StructFieldDecl>,
    pub visibility: Visibility,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructFieldDecl {
    pub name: String,
    pub type_name: TypeName,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    /// Generic parameters of `enum Name<T>`; empty for non-generic enums.
    pub type_parameters: Vec<TypeParameter>,
    pub conformances: Vec<String>,
    pub cases: Vec<EnumCaseDecl>,
    pub visibility: Visibility,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnumCaseDecl {
    pub name: String,
    pub payload_types: Vec<TypeName>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitchCase {
    /// `None` represents either catch-all spelling (`default` or `case _`).
    pub case_name: Option<String>,
    /// Destructures the case's positional associated values.
    pub payload_bindings: Vec<BindingPattern>,
    pub span: Span,
    pub body: Block,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FunctionDecl {
    pub name: String,
    pub export: Option<ExportAttribute>,
    pub visibility: Visibility,
    /// Source span of the `async` modifier; `None` for synchronous functions.
    pub async_span: Option<Span>,
    pub type_parameters: Vec<TypeParameter>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<TypeName>,
    /// `true` when the function uses `= expression` and infers its result type.
    pub expression_body: bool,
    pub throws_type: Option<TypeName>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypeParameter {
    pub name: String,
    pub constraints: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Parameter {
    /// External call-site label; `None` means positional.
    pub external_label: Option<String>,
    pub name: String,
    pub ownership: ParameterOwnership,
    pub type_name: TypeName,
    pub span: Span,
}

/// Ownership contract declared for a function parameter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ParameterOwnership {
    /// Read-only access for the duration of the call.
    #[default]
    Borrow,
    /// Exclusive mutable access for the duration of the call.
    BorrowMutable,
    /// Transfers ownership to the callee.
    Own,
    /// Passes an independent value copy to the callee.
    Copy,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypeName {
    pub kind: TypeNameKind,
    pub optional: bool,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TypeNameKind {
    Named {
        name: String,
        arguments: Vec<TypeName>,
    },
    Tuple(Vec<TypeName>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Statement {
    Binding(BindingDecl),
    Assignment(Assignment),
    Return {
        value: Option<Expression>,
        span: Span,
    },
    Throw {
        value: Expression,
        span: Span,
    },
    If {
        condition: Expression,
        then_block: Block,
        else_block: Option<Block>,
        span: Span,
    },
    IfLet {
        name: String,
        target_span: Span,
        value: Expression,
        then_block: Block,
        else_block: Option<Block>,
        span: Span,
    },
    While {
        condition: Expression,
        body: Block,
        span: Span,
    },
    DoWhile {
        body: Block,
        condition: Expression,
        span: Span,
    },
    ForInRange {
        name: String,
        start: Expression,
        end: Expression,
        inclusive: bool,
        body: Block,
        span: Span,
    },
    ForInCollection {
        name: String,
        collection: Expression,
        body: Block,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    DoCatch {
        body: Block,
        error_name: String,
        catch_body: Block,
        span: Span,
    },
    /// `taskgroup` and `concurrent` share this AST node and semantics.
    TaskGroup {
        body: Block,
        span: Span,
    },
    Task {
        body: Block,
        span: Span,
    },
    Switch {
        value: Expression,
        cases: Vec<SwitchCase>,
        span: Span,
    },
    Expression(Expression),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assignment {
    pub target: Expression,
    pub value: Expression,
    /// Whether `try` applies to this complete assignment statement.
    pub is_try: bool,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingDecl {
    pub mutable: bool,
    /// Source span of `async` in an `async const` child declaration.
    pub async_span: Option<Span>,
    pub pattern: BindingPattern,
    pub type_annotation: Option<TypeName>,
    pub initializer: Expression,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BindingPattern {
    Name {
        name: String,
        span: Span,
    },
    Discard {
        span: Span,
    },
    Tuple {
        elements: Vec<BindingPattern>,
        span: Span,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expression {
    pub kind: ExpressionKind,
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
    NilCoalescing {
        optional: Box<Expression>,
        fallback: Box<Expression>,
    },
    Await(Box<Expression>),
    UnsafeBlock(Block),
    StructLiteral {
        name: String,
        fields: Vec<StructFieldValue>,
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
        callee: Box<Expression>,
        arguments: Vec<Expression>,
    },
    LabeledCall {
        callee: Box<Expression>,
        arguments: Vec<CallArgument>,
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
pub struct CallArgument {
    /// `None` means this argument is positional.
    pub label: Option<String>,
    pub value: Expression,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructFieldValue {
    pub name: String,
    pub value: Expression,
    pub span: Span,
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
    BitwiseNot,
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
    BitwiseOr,
    BitwiseXor,
    BitwiseAnd,
    ShiftLeft,
    ShiftRight,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}
