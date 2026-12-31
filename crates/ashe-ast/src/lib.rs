//! Backend-independent syntax tree for the initial Ashe language slice.

pub mod reserved;
mod visit;

pub use visit::NodeKind;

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
