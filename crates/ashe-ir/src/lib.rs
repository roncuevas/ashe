//! Typed, backend-independent core representation for Ashe programs.

use std::fmt;

pub use ashe_ast::Span;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program {
    pub enums: Vec<Enum>,
    pub structs: Vec<Struct>,
    pub functions: Vec<Function>,
    pub foreign_functions: Vec<ForeignFunction>,
    pub exported_functions: Vec<ExportedFunction>,
    pub library_mode: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForeignFunction {
    pub name: String,
    pub span: Span,
    pub symbol: String,
    pub library: String,
    pub parameters: Vec<Parameter>,
    pub return_type: Type,
    pub abi: ForeignAbi,
    pub throws_type: Option<Type>,
    pub status_errors: Vec<ForeignStatusError>,
    pub unknown_status_error: Option<String>,
}

/// The wire representation used by a foreign function.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ForeignAbi {
    /// Existing scalar-only C ABI used by source `foreign "C"` declarations.
    #[default]
    C,
    /// Internal generated adapter ABI for one borrowed String to one String.
    AsheString,
    /// Internal status-returning adapter ABI for concrete scalar Rust calls.
    RustScalarStatus,
}

/// Maps one nonzero status from a generated adapter to a case in its declared
/// Ashe error enum. Unknown statuses use `ForeignFunction::unknown_status_error`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForeignStatusError {
    pub status: i32,
    pub case: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportedFunction {
    pub function: String,
    pub symbol: String,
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
    // This is a managed-storage predicate for retain/drop lowering. It is not
    // a Copyable or trivial-copy predicate: copyable strings and arrays still
    // need deterministic retain/release handling.
    match type_ {
        Type::Array(_) | Type::String | Type::Error | Type::BoundsError => true,
        Type::Optional(inner) => type_contains_owned_storage(inner, enums, structs, visiting),
        Type::Future(..) => true,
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
    pub ownership: ParameterOwnership,
    pub type_: Type,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ParameterOwnership {
    #[default]
    Borrow,
    BorrowMutable,
    Own,
    Copy,
}

pub use ashe_semantics::IntegerKind;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Type {
    Integer(IntegerKind),
    Float32,
    Float64,
    Bool,
    Char,
    String,
    Optional(Box<Type>),
    Future(Box<Type>, Option<Box<Type>>),
    Unit,
    OverflowError,
    DivisionError,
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
        async_child: bool,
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
    /// `drops` are the bindings the loop body owns, released after whatever
    /// else the exit abandons, as for `Return`.
    Break {
        drops: Vec<DropBinding>,
        span: Span,
    },
    Continue {
        drops: Vec<DropBinding>,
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
    TaskGroup {
        body: Vec<Statement>,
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
    /// Transfers a complete local binding into an `own` call parameter.
    Move(Box<Expression>),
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
    Await(Box<Expression>),
    UnsafeBlock {
        body: Vec<Statement>,
        value: Option<Box<Expression>>,
        cleanup: Vec<DropBinding>,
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
    UnsupportedAsyncSyntax,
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

mod lower;
mod ownership;
pub use lower::lower;
#[cfg(test)]
mod tests;
