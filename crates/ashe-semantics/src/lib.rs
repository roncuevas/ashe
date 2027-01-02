//! Provisional name and type checking for the initial Ashe syntax slice.

use std::collections::{BTreeMap, HashMap, HashSet};
mod analyzer;
mod diagnostics;
mod generic_inference;
mod move_analysis;
mod profile;
mod recording;
mod source_position;

use analyzer::Analyzer;
pub use analyzer::is_valid_portable_c_identifier;
pub use diagnostics::{InstantiationLimit, SemanticError, SemanticErrorKind};
use generic_inference::*;
use recording::{DefinitionId, Recorder};
pub use recording::{
    LocalDefinition, LocalReferences, Member, MemberKind, MemberReferences, Recorded,
};

use ashe_ast::{
    BinaryOperator, BindingPattern, Expression, ExpressionKind, FunctionDecl, ParameterOwnership,
    Program, Span, Statement, StringPart, TypeAliasDecl, TypeName, TypeNameKind, UnaryOperator,
};

/// Width and signedness of a built-in integer type.
///
/// `Int` is the signed 64-bit kind. Each integer type is one `Type::Integer`
/// value, so lowering is parameterized by this kind rather than by a variant.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IntegerKind {
    pub signed: bool,
    pub bits: u8,
}

impl IntegerKind {
    /// The built-in `Int` type.
    pub const INT: Self = Self {
        signed: true,
        bits: 64,
    };

    /// The canonical source spelling of this kind, used in diagnostics.
    /// `Int` and `UInt` are the canonical 64-bit names; `Int64` and `UInt64`
    /// are equivalent aliases that resolve to them.
    pub fn name(self) -> String {
        match (self.signed, self.bits) {
            (true, 64) => "Int".to_owned(),
            (true, bits) => format!("Int{bits}"),
            (false, 64) => "UInt".to_owned(),
            (false, bits) => format!("UInt{bits}"),
        }
    }

    /// The kind named by a builtin integer type name. `Int64` and `UInt64`
    /// are aliases of `Int` and `UInt`.
    pub fn from_type_name(name: &str) -> Option<Self> {
        Some(match name {
            "Int" | "Int64" => Self::INT,
            "Int8" => Self {
                signed: true,
                bits: 8,
            },
            "Int16" => Self {
                signed: true,
                bits: 16,
            },
            "Int32" => Self {
                signed: true,
                bits: 32,
            },
            "UInt" | "UInt64" => Self {
                signed: false,
                bits: 64,
            },
            "UInt8" => Self {
                signed: false,
                bits: 8,
            },
            "UInt16" => Self {
                signed: false,
                bits: 16,
            },
            "UInt32" => Self {
                signed: false,
                bits: 32,
            },
            _ => return None,
        })
    }

    /// The smallest value representable in this kind.
    pub fn minimum(self) -> i128 {
        if self.signed {
            -(1i128 << (self.bits - 1))
        } else {
            0
        }
    }

    /// The largest value representable in this kind.
    pub fn maximum(self) -> i128 {
        if self.signed {
            (1i128 << (self.bits - 1)) - 1
        } else {
            (1i128 << self.bits) - 1
        }
    }

    /// Whether `value` is representable in this kind.
    pub fn contains(self, value: i128) -> bool {
        (self.minimum()..=self.maximum()).contains(&value)
    }
}

/// The primitive types checked in the current v0.1 implementation slice.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Type {
    Integer(IntegerKind),
    Float32,
    Float64,
    Bool,
    Char,
    String,
    OverflowError,
    DivisionError,
    BoundsError,
    Error,
    Array(Box<Type>),
    Tuple(Vec<Type>),
    TypeParameter(String),
    Enum(String),
    Struct(String),
    /// An application `Name<Arguments>` of a generic struct (CORE-3c). Its payload
    /// is boxed so that `Type` keeps its size; see [`GenericStructApplication`].
    GenericStruct(Box<GenericStructApplication>),
    Optional(Box<Type>),
    /// An inferred, single-owner handle returned by calling an `async fn`.
    /// Source code cannot name this type directly.
    Future(Box<Type>, Option<Box<Type>>),
    Unit,
}

/// The payload of [`Type::GenericStruct`]. `declaration` is the canonical name of
/// the generic declaration, which is the nominal identity: homonymous declarations
/// from different modules or packages are different types. Equality is structural
/// over the declaration and the arguments; no layout is part of it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct GenericStructApplication {
    pub declaration: String,
    pub arguments: Vec<Type>,
}

/// Results needed by later compiler stages.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Analysis {
    pub expression_types: HashMap<Span, Type>,
    pub constant_integers: HashMap<Span, i128>,
    pub type_aliases: HashMap<String, Type>,
    pub enum_payloads: HashMap<(String, String), Vec<Type>>,
    pub synthetic_enums: Vec<SyntheticEnum>,
    pub struct_fields: HashMap<String, Vec<(String, Type)>>,
    pub generic_instances: Vec<GenericInstance>,
    pub generic_call_targets: HashMap<Span, String>,
    pub specialized_generic_call_targets: HashMap<(String, Span), String>,
    pub inferred_function_returns: HashMap<String, Type>,
    /// Spans of whole local values transferred into owned contexts.
    pub ownership_transfers: HashSet<Span>,
    /// Spans of `T(exactly: value)` calls accepted by the analyzer. Lowering uses
    /// this set, not the name, so a user function of the same name is unaffected.
    pub exact_integer_conversions: HashSet<Span>,
    /// Captured values and copyability by task block, keyed by task span.
    pub task_captures: HashMap<Span, Vec<TaskCapture>>,
    /// Single inferred failure effect of each task block, keyed by task span.
    pub task_error_types: HashMap<Span, Type>,
    /// Imported C symbols keyed by their Ashe declaration name.
    pub foreign_functions: HashMap<String, ForeignFunctionInfo>,
    /// Exported source function names mapped to their C symbols.
    pub exported_functions: HashMap<String, String>,
    /// Whether this analysis targets a library artifact without `main`.
    pub library_mode: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForeignFunctionInfo {
    pub symbol: String,
    pub library: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskCapture {
    pub name: String,
    pub type_: Type,
    pub copyable: bool,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntheticEnum {
    pub name: String,
    pub cases: Vec<SyntheticEnumCase>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntheticEnumCase {
    pub name: String,
    pub payload_types: Vec<Type>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericInstance {
    pub function_name: String,
    pub specialized_name: String,
    pub type_arguments: Vec<Type>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericCallTarget {
    pub function_name: String,
    pub type_arguments: Vec<Type>,
}

#[derive(Clone)]
struct GenericExpansionPathEntry {
    function_name: String,
    type_arguments: Vec<Type>,
}

impl Analysis {
    pub fn type_of(&self, expression: &Expression) -> Option<Type> {
        self.expression_types.get(&expression.span).cloned()
    }
}

/// Checks names, supported types, calls, and return values in a parsed program.
pub fn analyze(source: &str, program: &Program) -> Result<Analysis, Vec<SemanticError>> {
    Analyzer::new(source, program, true).run()
}

/// Checks a program intended for a library artifact, which may omit `main`.
pub fn analyze_library(source: &str, program: &Program) -> Result<Analysis, Vec<SemanticError>> {
    Analyzer::new(source, program, false).run()
}

/// [`analyze`], or [`analyze_library`] when `library` is set, that also
/// returns the local, member and conformance references. The analysis and its
/// errors are the same.
pub fn analyze_recording(
    source: &str,
    program: &Program,
    library: bool,
) -> Result<(Analysis, Recorded), Vec<SemanticError>> {
    let mut analyzer = Analyzer::new(source, program, !library);
    analyzer.record_references();
    analyzer.run_recording()
}

#[derive(Clone)]
struct Signature {
    is_async: bool,
    type_parameters: Vec<String>,
    protocol_constraints: BTreeMap<String, Vec<String>>,
    parameter_types: Vec<Option<Type>>,
    parameter_ownership: Vec<ParameterOwnership>,
    argument_labels: Vec<Option<String>>,
    has_return_annotation: bool,
    infer_return_type: bool,
    return_type: Option<Type>,
    throws_type: Option<Type>,
    foreign: bool,
}

#[derive(Clone)]
struct LocalBinding {
    type_: Option<Type>,
    mutable: bool,
    constant_integer: Option<i128>,
    /// Which definition this is, while recording; see [`DefinitionId`].
    definition: DefinitionId,
}

#[derive(Clone, Copy)]
enum ConstIntError {
    Overflow(Span),
    DivisionByZero(Span),
}

fn const_integer_value<S>(
    expression: &Expression,
    symbols: &HashMap<String, LocalBinding>,
    signatures: &HashMap<String, S>,
) -> Result<Option<i128>, ConstIntError> {
    match &expression.kind {
        ExpressionKind::Try(expression) => const_integer_value(expression, symbols, signatures),
        ExpressionKind::Await(_) => Ok(None),
        ExpressionKind::IntegerLiteral(value) => {
            let value = value
                .parse::<i128>()
                .map_err(|_| ConstIntError::Overflow(expression.span))?;
            Ok(Some(value))
        }
        ExpressionKind::Identifier(name) => {
            Ok(symbols.get(name).and_then(|binding| match binding.type_ {
                Some(Type::Integer(_)) => binding.constant_integer,
                _ => None,
            }))
        }
        ExpressionKind::Call { callee, arguments } => {
            // An ordinary integer conversion of a known value is known too. A
            // value outside the target range is an overflow at this conversion.
            let (ExpressionKind::Identifier(name), [argument]) =
                (&callee.kind, arguments.as_slice())
            else {
                return Ok(None);
            };
            // A user-declared function of the same name takes precedence.
            if signatures.contains_key(name) {
                return Ok(None);
            }
            let Some(target) = IntegerKind::from_type_name(name) else {
                return Ok(None);
            };
            match const_integer_value(argument, symbols, signatures)? {
                Some(value) if target.contains(value) => Ok(Some(value)),
                Some(_) => Err(ConstIntError::Overflow(expression.span)),
                None => Ok(None),
            }
        }
        ExpressionKind::Unary { operator, operand } => {
            // The magnitude of the most-negative Int is one greater than
            // Int::MAX, so allow it while evaluating a directly negated literal.
            let value = if *operator == UnaryOperator::Negative {
                if let ExpressionKind::IntegerLiteral(value) = &operand.kind {
                    Some(
                        value
                            .parse::<i128>()
                            .map_err(|_| ConstIntError::Overflow(expression.span))?,
                    )
                } else {
                    const_integer_value(operand, symbols, signatures)?
                }
            } else {
                const_integer_value(operand, symbols, signatures)?
            };
            let Some(value) = value else {
                return Ok(None);
            };
            let value = match operator {
                UnaryOperator::Positive => value,
                UnaryOperator::Negative => value
                    .checked_neg()
                    .ok_or(ConstIntError::Overflow(expression.span))?,
                // Bitwise not and shifts depend on the operand's width, which
                // this i128 evaluation does not model, so they are never folded.
                UnaryOperator::Not | UnaryOperator::BitwiseNot => return Ok(None),
            };
            Ok(Some(value))
        }
        ExpressionKind::Binary {
            left,
            operator,
            right,
        } => {
            let Some(left) = const_integer_value(left, symbols, signatures)? else {
                return Ok(None);
            };
            let Some(right) = const_integer_value(right, symbols, signatures)? else {
                return Ok(None);
            };
            let value = match operator {
                BinaryOperator::LogicalOr | BinaryOperator::LogicalAnd => return Ok(None),
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual => return Ok(None),
                // Bitwise results and shifts discard or reinterpret bits at the
                // operand's width. Folding them in i128 would disagree with runtime,
                // so they are left to the runtime check (see the `IntegerKind` contract).
                BinaryOperator::BitwiseOr
                | BinaryOperator::BitwiseXor
                | BinaryOperator::BitwiseAnd
                | BinaryOperator::ShiftLeft
                | BinaryOperator::ShiftRight => return Ok(None),
                BinaryOperator::Add => left.checked_add(right),
                BinaryOperator::Subtract => left.checked_sub(right),
                BinaryOperator::Multiply => left.checked_mul(right),
                BinaryOperator::Divide if right == 0 => {
                    return Err(ConstIntError::DivisionByZero(expression.span));
                }
                BinaryOperator::Divide => left.checked_div(right),
                BinaryOperator::Remainder if right == 0 => {
                    return Err(ConstIntError::DivisionByZero(expression.span));
                }
                // `MIN % -1` depends on the operand's width, which this i128
                // evaluation does not model, so the runtime guard decides it.
                BinaryOperator::Remainder if right == -1 => return Ok(None),
                BinaryOperator::Remainder => left.checked_rem(right),
            }
            .ok_or(ConstIntError::Overflow(expression.span))?;
            Ok(Some(value))
        }
        _ => Ok(None),
    }
}

fn expression_children(expression: &Expression) -> Vec<&Expression> {
    match &expression.kind {
        ExpressionKind::StringInterpolation(parts) => parts
            .iter()
            .filter_map(|part| match part {
                StringPart::Interpolation(expression) => Some(expression),
                StringPart::Text(_) => None,
            })
            .collect(),
        ExpressionKind::NilCoalescing { optional, fallback } => vec![optional, fallback],
        ExpressionKind::Try(expression) => vec![expression],
        ExpressionKind::Await(expression) => vec![expression],
        ExpressionKind::UnsafeBlock(block) => block
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Expression(expression) => Some(expression),
                _ => None,
            })
            .collect(),
        ExpressionKind::Unary {
            operator: UnaryOperator::Negative,
            operand,
        } if matches!(&operand.kind, ExpressionKind::IntegerLiteral(_)) => Vec::new(),
        ExpressionKind::Unary { operand, .. } => vec![operand],
        ExpressionKind::Binary { left, right, .. } => vec![left, right],
        ExpressionKind::Call { callee, arguments } => std::iter::once(callee.as_ref())
            .chain(arguments.iter())
            .collect(),
        ExpressionKind::LabeledCall { callee, arguments } => std::iter::once(callee.as_ref())
            .chain(arguments.iter().map(|argument| &argument.value))
            .collect(),
        ExpressionKind::ArrayLiteral(elements) | ExpressionKind::TupleLiteral(elements) => {
            elements.iter().collect()
        }
        ExpressionKind::StructLiteral { fields, .. } => {
            fields.iter().map(|field| &field.value).collect()
        }
        ExpressionKind::Subscript { target, index } => vec![target, index],
        ExpressionKind::MemberAccess { target, .. } => vec![target],
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral => Vec::new(),
    }
}

fn assignment_root_name(expression: &Expression) -> Option<&str> {
    match &expression.kind {
        ExpressionKind::Identifier(name) => Some(name),
        ExpressionKind::MemberAccess { target, .. } => assignment_root_name(target),
        ExpressionKind::Subscript { target, .. } => assignment_root_name(target),
        _ => None,
    }
}

/// The value of an integer expression when it is known at compile time and
/// representable in `kind`, the kind of the binding that will hold it.
fn known_integer_in<S>(
    expression: &Expression,
    symbols: &HashMap<String, LocalBinding>,
    signatures: &HashMap<String, S>,
    kind: IntegerKind,
) -> Option<i128> {
    const_integer_value(expression, symbols, signatures)
        .ok()
        .flatten()
        .filter(|value| kind.contains(*value))
}

fn clear_mutable_constants(symbols: &mut HashMap<String, LocalBinding>) {
    for binding in symbols.values_mut().filter(|binding| binding.mutable) {
        binding.constant_integer = None;
    }
}

fn is_numeric(type_: &Type) -> bool {
    matches!(type_, Type::Integer(_) | Type::Float32 | Type::Float64)
}

fn is_comparison(operator: BinaryOperator) -> bool {
    matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
}

fn is_bitwise(operator: BinaryOperator) -> bool {
    matches!(
        operator,
        BinaryOperator::BitwiseOr | BinaryOperator::BitwiseXor | BinaryOperator::BitwiseAnd
    )
}

fn is_ordering(operator: BinaryOperator) -> bool {
    matches!(
        operator,
        BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual
    )
}

fn is_comparable(type_: &Type) -> bool {
    matches!(
        type_,
        Type::Integer(_)
            | Type::Float32
            | Type::Float64
            | Type::Bool
            | Type::Char
            | Type::String
            | Type::Enum(_)
    )
}

/// `counts` picks which returning value blocks, as in `const r = unsafe { return 7 }`,
/// also count. The language does not accept them as leaving the function yet (#241),
/// so definite return only counts the ones that already have their own report.
fn block_definitely_returns(
    block: &ashe_ast::Block,
    counts: &dyn Fn(&ashe_ast::Expression) -> bool,
) -> bool {
    block
        .statements
        .iter()
        .any(|statement| statement_definitely_returns(statement, counts))
}

fn statement_definitely_returns(
    statement: &Statement,
    counts: &dyn Fn(&ashe_ast::Expression) -> bool,
) -> bool {
    let returns = |block: &ashe_ast::Block| block_definitely_returns(block, counts);
    let value_returns = |value: &ashe_ast::Expression| {
        // Inside a counted block, nested ones need no report of their own.
        matches!(&value.kind, ashe_ast::ExpressionKind::UnsafeBlock(block)
            if counts(value) && block_definitely_returns(block, &|_| true))
    };
    match statement {
        Statement::Return { .. } => true,
        Statement::Throw { .. } => true,
        Statement::If {
            then_block,
            else_block: Some(else_block),
            ..
        }
        | Statement::IfLet {
            then_block,
            else_block: Some(else_block),
            ..
        } => returns(then_block) && returns(else_block),
        Statement::DoCatch {
            body, catch_body, ..
        } => returns(body) && returns(catch_body),
        Statement::DoWhile { body, .. } => returns(body),
        Statement::Switch { cases, .. } => {
            !cases.is_empty() && cases.iter().all(|case| returns(&case.body))
        }
        Statement::Binding(binding) => value_returns(&binding.initializer),
        Statement::Assignment(assignment) => value_returns(&assignment.value),
        Statement::Expression(value) => value_returns(value),
        Statement::If { .. }
        | Statement::IfLet { .. }
        | Statement::While { .. }
        | Statement::ForInRange { .. }
        | Statement::ForInCollection { .. }
        | Statement::Break { .. }
        | Statement::Continue { .. }
        | Statement::TaskGroup { .. }
        | Statement::Task { .. } => false,
    }
}

fn is_assignable(expected: &Type, actual: &Type) -> bool {
    expected == actual || matches!(expected, Type::Optional(inner) if inner.as_ref() == actual)
}

fn inline_value_types(type_: &Type) -> Vec<String> {
    match type_ {
        Type::Struct(name) | Type::Enum(name) => vec![name.clone()],
        Type::Tuple(elements) => elements.iter().flat_map(inline_value_types).collect(),
        Type::Optional(inner) => inline_value_types(inner),
        // Coroutine frames are stored out of line.
        Type::Future(..) => Vec::new(),
        // Array storage is indirect, so it breaks inline layout cycles.
        Type::Array(_) => Vec::new(),
        _ => Vec::new(),
    }
}

fn unary_name(operator: UnaryOperator) -> &'static str {
    match operator {
        UnaryOperator::Positive => "+",
        UnaryOperator::Negative => "-",
        UnaryOperator::Not => "!",
        UnaryOperator::BitwiseNot => "~",
    }
}

fn binary_name(operator: BinaryOperator) -> &'static str {
    match operator {
        BinaryOperator::LogicalOr => "||",
        BinaryOperator::LogicalAnd => "&&",
        BinaryOperator::Equal => "==",
        BinaryOperator::NotEqual => "!=",
        BinaryOperator::Less => "<",
        BinaryOperator::LessEqual => "<=",
        BinaryOperator::Greater => ">",
        BinaryOperator::GreaterEqual => ">=",
        BinaryOperator::BitwiseOr => "|",
        BinaryOperator::BitwiseXor => "^",
        BinaryOperator::BitwiseAnd => "&",
        BinaryOperator::ShiftLeft => "<<",
        BinaryOperator::ShiftRight => ">>",
        BinaryOperator::Add => "+",
        BinaryOperator::Subtract => "-",
        BinaryOperator::Multiply => "*",
        BinaryOperator::Divide => "/",
        BinaryOperator::Remainder => "%",
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
