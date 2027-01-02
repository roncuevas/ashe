use std::fmt;

use ashe_ast::{ParameterOwnership, Span};

use super::Type;

/// A source-located semantic diagnostic.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticError {
    pub kind: SemanticErrorKind,
    pub span: Span,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SemanticErrorKind {
    MissingEntryPoint,
    InvalidEntryPoint(&'static str),
    AwaitOutsideAsyncFunction,
    AwaitRequiresFuture(Type),
    AsyncFunctionRequiresOwnedParameters,
    AsyncConstOutsideTaskGroup,
    AsyncConstRequiresAsyncCall(Type),
    TaskOutsideTaskGroup,
    TaskMutableCapture(String),
    UnknownType(String),
    DuplicateTypeAlias(String),
    RecursiveTypeAlias(String),
    DuplicateFunction(String),
    UnsupportedForeignDeclaration(String),
    UnsafeCallRequired(String),
    DuplicateForeignSymbol(String),
    InvalidExport(String),
    DuplicateExportSymbol(String),
    DuplicateName(String),
    TuplePatternRequiresTuple(Type),
    TuplePatternArity {
        expected: usize,
        actual: usize,
    },
    ForInRequiresIterable(Type),
    UnknownName(String),
    UnknownFunction(String),
    UnsupportedParameterOwnership(ParameterOwnership),
    MutableBorrowRequiresMutableBinding,
    MutableBorrowRequiresWholeBinding,
    OverlappingMutableBorrow(String),
    MoveWhileBorrowed(String),
    MutationWhileBorrowed(String),
    UseAfterMove(String),
    FutureHandleMoved {
        name: String,
        line: usize,
    },
    TaskHandleEscape {
        name: String,
        operation: &'static str,
    },
    MaybeMoved(String),
    PartialMoveUnsupported,
    CannotMoveBorrowed(String),
    ArgumentCount {
        function: String,
        expected: usize,
        actual: usize,
    },
    ArgumentLabel {
        function: String,
        index: usize,
        expected: Option<String>,
        actual: Option<String>,
    },
    TypeMismatch {
        expected: Type,
        actual: Type,
    },
    ImmutableAssignment(String),
    InvalidAssignmentTarget,
    InvalidOperands {
        operator: String,
        left: Type,
        right: Option<Type>,
    },
    CannotInferNil,
    CannotInferArray,
    ExpectedOptional,
    ReturnTypeRequired,
    CannotInferReturnType(String),
    MissingReturnValue,
    MissingReturn,
    NotCallable,
    IntegerOverflow,
    IntegerDivisionByZero,
    IntegerLiteralOutOfRange {
        literal: String,
        kind: crate::IntegerKind,
    },
    FloatLiteralOutOfRange {
        literal: String,
        kind: Type,
    },
    MissingTry,
    UnnecessaryTry,
    UnhandledError(Type),
    TaskBlockMultipleErrorTypes {
        first: Type,
        second: Type,
    },
    UnsupportedThrownType(Type),
    DuplicateEnum(String),
    DuplicateEnumCase(String),
    UnknownEnumCase {
        enum_name: String,
        case_name: String,
    },
    SwitchRequiresEnum(Type),
    DuplicateSwitchCase(String),
    WildcardSwitchCaseMustBeLast,
    LoopControlOutsideLoop(String),
    MissingSwitchCases(Vec<String>),
    EnumPayloadArity {
        enum_name: String,
        case_name: String,
        expected: usize,
        actual: usize,
    },
    RecursiveValueType(String),
    UnsupportedProtocol(String),
    UnsupportedIntegerConversion(String),
    UnsupportedFloatConversion(String),
    DuplicateProtocolConformance(String),
    DuplicateProtocolDeclaration(String),
    DuplicateProtocolProperty(String),
    UnknownProtocolProperty {
        type_parameter: String,
        property: String,
    },
    ConflictingProtocolProperty(String),
    DuplicateStruct(String),
    DuplicateStructField(String),
    UnknownStruct(String),
    UnknownStructField {
        struct_name: String,
        field_name: String,
    },
    /// A field read on a generic struct instance that CORE-3c-3.3 does not enable yet: a
    /// managed, nested, composite or type-parameter field, or any read of a template.
    /// Temporary: it is removed when instance layout and ownership exist (CORE-3c-4).
    GenericFieldUnsupported {
        type_: Type,
        field_name: String,
    },
    /// A generic struct instance in a position that CORE-3c-3.4 blocks temporarily: an async
    /// signature, an async or task body, or an expression statement. Temporary: it is retired
    /// when the blocked operation is supported by analysis and lowering (design §16.1, P1).
    GenericPositionUnsupported {
        position: GenericPosition,
        type_: Type,
    },
    DuplicateStructInitializerField(String),
    MissingStructFields(Vec<String>),
    RecursiveStruct(String),
    DuplicateTypeParameter(String),
    /// Temporary CORE-3b boundary: generic `struct` and `enum` declarations are
    /// parsed and resolved, but not yet instantiated semantically (CORE-3c/3d).
    UnsupportedGenericDeclaration {
        kind: &'static str,
        name: String,
    },
    DuplicateProtocolConstraint(String),
    UnsupportedTypeParameterConstraint(String),
    TypeDoesNotConform {
        type_: Type,
        protocol: String,
    },
    CannotInferTypeParameter(String),
    /// Two fields bind the same type parameter to different types (CORE-3c-3.2). Names the
    /// binding already established and the field whose value disagrees with it.
    ConflictingTypeEvidence {
        parameter: String,
        field: String,
        established: Type,
        actual: Type,
    },
    RecursiveGenericInstantiation(String),
    /// Internal: two different specialization keys produced the same name.
    /// Reported instead of merging the instances.
    SpecializationNameCollision(String),
    /// A generic struct application with a number of type arguments other than
    /// the declared arity.
    GenericArgumentCount {
        declaration: String,
        expected: usize,
        actual: usize,
    },
    /// Instantiation stopped at an internal budget (CORE-3c-2). The limit is
    /// deterministic and checked before the work it bounds.
    InstantiationLimitExceeded {
        declaration: String,
        limit: InstantiationLimit,
    },
}

/// The internal instantiation budget that was exceeded, with its maximum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstantiationLimit {
    /// Nesting depth of the type arguments.
    ArgumentDepth(usize),
    /// Distinct instances registered for one generic declaration.
    UniqueInstances(usize),
    /// Type nodes built or cloned by substitution.
    SubstitutionWork(usize),
}

impl fmt::Display for SemanticError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}: semantic error: {}",
            self.line,
            self.column,
            self.message()
        )
    }
}

impl SemanticError {
    pub fn message(&self) -> String {
        match &self.kind {
            SemanticErrorKind::MissingEntryPoint => "program must define `fn main()`".to_owned(),
            SemanticErrorKind::InvalidEntryPoint(reason) => (*reason).to_owned(),
            SemanticErrorKind::AwaitOutsideAsyncFunction => {
                "`await` is only valid inside an `async fn` or `taskgroup`".to_owned()
            }
            SemanticErrorKind::AwaitRequiresFuture(type_) => {
                format!("`await` requires an async operation, found `{type_}`")
            }
            SemanticErrorKind::AsyncFunctionRequiresOwnedParameters => {
                "async functions cannot accept borrowed parameters until borrow lifetimes across suspension are checked; use `own` or a valid `copy` parameter".to_owned()
            }
            SemanticErrorKind::AsyncConstOutsideTaskGroup => {
                "`async const` is only valid inside `taskgroup` or `concurrent`".to_owned()
            }
            SemanticErrorKind::AsyncConstRequiresAsyncCall(type_) => {
                format!("`async const` requires an async call, found `{type_}`")
            }
            SemanticErrorKind::TaskOutsideTaskGroup => {
                "`task` is only valid inside `taskgroup` or `concurrent`".to_owned()
            }
            SemanticErrorKind::TaskMutableCapture(name) => format!(
                "task blocks cannot capture mutable binding `{name}`; use an immutable value or pass an owned value to an async function"
            ),
            SemanticErrorKind::UnknownType(name) => format!("unknown type `{name}`"),
            SemanticErrorKind::DuplicateTypeAlias(name) => {
                format!("type alias `{name}` conflicts with an existing type or alias")
            }
            SemanticErrorKind::RecursiveTypeAlias(name) => {
                format!("type alias `{name}` is part of a recursive alias cycle")
            }
            SemanticErrorKind::DuplicateFunction(name) => {
                format!("function `{name}` is declared more than once")
            }
            SemanticErrorKind::UnsupportedForeignDeclaration(reason) => {
                format!("unsupported foreign declaration: {reason}")
            }
            SemanticErrorKind::UnsafeCallRequired(name) => {
                format!("calling foreign function `{name}` requires an `unsafe` block")
            }
            SemanticErrorKind::DuplicateForeignSymbol(name) => {
                format!("foreign symbol `{name}` is declared more than once")
            }
            SemanticErrorKind::InvalidExport(reason) => {
                format!("invalid C export: {reason}")
            }
            SemanticErrorKind::DuplicateExportSymbol(name) => {
                format!("C export symbol `{name}` is declared more than once")
            }
            SemanticErrorKind::DuplicateName(name) => {
                format!("name `{name}` is already declared in this scope")
            }
            SemanticErrorKind::TuplePatternRequiresTuple(actual) => {
                format!("tuple binding pattern requires a tuple value, found {actual}")
            }
            SemanticErrorKind::TuplePatternArity { expected, actual } => {
                format!("tuple binding pattern has {expected} elements, but the value has {actual}")
            }
            SemanticErrorKind::ForInRequiresIterable(actual) => {
                format!("for-in iteration requires an Array or String value, found {actual}")
            }
            SemanticErrorKind::UnknownName(name) => format!("unknown name `{name}`"),
            SemanticErrorKind::UnknownFunction(name) => format!("unknown function `{name}`"),
            SemanticErrorKind::UnsupportedParameterOwnership(mode) => format!(
                "parameter ownership mode `{}` is parsed but not implemented yet",
                match mode {
                    ParameterOwnership::Borrow => "borrow",
                    ParameterOwnership::BorrowMutable => "borrow mutable",
                    ParameterOwnership::Own => "own",
                    ParameterOwnership::Copy => "copy",
                }
            ),
            SemanticErrorKind::MutableBorrowRequiresMutableBinding => {
                "mutable borrow requires a mutable `var` binding".to_owned()
            }
            SemanticErrorKind::MutableBorrowRequiresWholeBinding => {
                "mutable borrow currently requires a whole local binding".to_owned()
            }
            SemanticErrorKind::OverlappingMutableBorrow(name) => format!(
                "call contains overlapping arguments for `{name}` while it is mutably borrowed"
            ),
            SemanticErrorKind::MoveWhileBorrowed(name) => format!(
                "cannot move `{name}` while it is borrowed by an earlier argument"
            ),
            SemanticErrorKind::MutationWhileBorrowed(name) => format!(
                "cannot mutate `{name}` while it is borrowed by an earlier argument"
            ),
            SemanticErrorKind::UseAfterMove(name) => {
                format!("cannot use `{name}` after its value was moved")
            }
            SemanticErrorKind::FutureHandleMoved { name, line } => format!(
                "cannot use `{name}` after its future handle was moved on line {line}; a `Future` has one owner"
            ),
            SemanticErrorKind::TaskHandleEscape { name, operation } => format!(
                "cannot {operation}: `{name}` owns a task of this `taskgroup`, and for now its handle can only move to a new `const` or `var` in the same block"
            ),
            SemanticErrorKind::MaybeMoved(name) => {
                format!("cannot use `{name}` because it may have been moved on another path")
            }
            SemanticErrorKind::PartialMoveUnsupported => {
                "moving an aggregate field or indexed element is not supported yet; move the whole value".to_owned()
            }
            SemanticErrorKind::CannotMoveBorrowed(name) => {
                format!("cannot move borrowed parameter `{name}`; declare it `own` first")
            }
            SemanticErrorKind::ArgumentCount {
                function,
                expected,
                actual,
            } => format!(
                "function `{function}` expects {expected} argument(s), but received {actual}"
            ),
            SemanticErrorKind::ArgumentLabel {
                function,
                index,
                expected,
                actual,
            } => match (expected, actual) {
                (Some(expected), Some(actual)) => format!(
                    "argument {} of `{function}` must use label `{expected}`, not `{actual}`",
                    index + 1
                ),
                (Some(expected), None) => format!(
                    "argument {} of `{function}` is missing label `{expected}`",
                    index + 1
                ),
                (None, Some(actual)) => format!(
                    "argument {} of `{function}` does not accept label `{actual}`",
                    index + 1
                ),
                (None, None) => unreachable!("matching labels do not produce a diagnostic"),
            },
            SemanticErrorKind::TypeMismatch { expected, actual } => {
                format!("expected type {expected}, found {actual}")
            }
            SemanticErrorKind::ConflictingTypeEvidence {
                parameter,
                field,
                established,
                actual,
            } => format!(
                "conflicting evidence for type parameter `{parameter}`: field `{field}` has type {actual}, but `{parameter}` is already {established}"
            ),
            SemanticErrorKind::ImmutableAssignment(name) => {
                format!("cannot assign to immutable binding `{name}`")
            }
            SemanticErrorKind::InvalidAssignmentTarget => {
                "assignment target must be a variable or an aggregate member".to_owned()
            }
            SemanticErrorKind::InvalidOperands {
                operator,
                left,
                right,
            } => match right {
                Some(right) => {
                    format!("operator `{operator}` cannot be applied to {left} and {right}")
                }
                None => format!("operator `{operator}` cannot be applied to {left}"),
            },
            SemanticErrorKind::CannotInferNil => {
                "cannot infer the type of `nil`; add an optional type annotation".to_owned()
            }
            SemanticErrorKind::CannotInferArray => {
                "cannot infer the element type of an empty array; add an `Array<T>` annotation"
                    .to_owned()
            }
            SemanticErrorKind::ExpectedOptional => {
                "expected an optional value for this operation".to_owned()
            }
            SemanticErrorKind::ReturnTypeRequired => {
                "this function needs an explicit return type".to_owned()
            }
            SemanticErrorKind::CannotInferReturnType(name) => {
                format!("cannot infer the return type of `{name}`; add an explicit `->` type")
            }
            SemanticErrorKind::MissingReturnValue => {
                "this return statement needs a value".to_owned()
            }
            SemanticErrorKind::MissingReturn => "not all paths return a value".to_owned(),
            SemanticErrorKind::NotCallable => {
                "this value cannot be called as a function".to_owned()
            }
            SemanticErrorKind::IntegerOverflow => {
                "integer overflow in constant expression".to_owned()
            }
            SemanticErrorKind::IntegerLiteralOutOfRange { literal, kind } => {
                format!("integer literal {literal} is out of range for {}", kind.name())
            }
            SemanticErrorKind::IntegerDivisionByZero => {
                "division by zero in constant expression".to_owned()
            }
            SemanticErrorKind::FloatLiteralOutOfRange { literal, kind } => {
                format!("floating-point literal {literal} is out of range for {kind}")
            }
            SemanticErrorKind::MissingTry => {
                "this operation can fail; handle it with `try`".to_owned()
            }
            SemanticErrorKind::UnnecessaryTry => {
                "`try` is only valid on an operation that can fail".to_owned()
            }
            SemanticErrorKind::UnhandledError(error) => {
                format!("error `{error}` must be caught or declared with `throws`")
            }
            SemanticErrorKind::TaskBlockMultipleErrorTypes { first, second } => format!(
                "task block cannot propagate both `{first}` and `{second}` without a union error type; catch one inside the task"
            ),
            SemanticErrorKind::UnsupportedThrownType(error) => {
                format!("`throws {error}` is not supported in this compiler version")
            }
            SemanticErrorKind::DuplicateEnum(name) => format!(
                "enum `{name}` is declared more than once or conflicts with a built-in type"
            ),
            SemanticErrorKind::DuplicateEnumCase(name) => {
                format!("enum case `{name}` is declared more than once")
            }
            SemanticErrorKind::UnknownEnumCase {
                enum_name,
                case_name,
            } => format!("enum `{enum_name}` has no case `{case_name}`"),
            SemanticErrorKind::SwitchRequiresEnum(actual) => {
                format!("`switch` requires an enum value, found {actual}")
            }
            SemanticErrorKind::DuplicateSwitchCase(name) => {
                if name == "_" {
                    "switch wildcard `case _` appears more than once".to_owned()
                } else {
                    format!("switch case `.{name}` appears more than once")
                }
            }
            SemanticErrorKind::WildcardSwitchCaseMustBeLast => {
                "wildcard `case _` must be the last switch branch".to_owned()
            }
            SemanticErrorKind::LoopControlOutsideLoop(keyword) => {
                format!("`{keyword}` can only be used inside a loop")
            }
            SemanticErrorKind::MissingSwitchCases(names) => format!(
                "switch is missing case(s): {}",
                names
                    .iter()
                    .map(|name| format!(".{name}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            SemanticErrorKind::EnumPayloadArity {
                enum_name,
                case_name,
                expected,
                actual,
            } => format!(
                "enum case `{enum_name}.{case_name}` expects {expected} payload value(s), but received {actual}"
            ),
            SemanticErrorKind::RecursiveValueType(name) => {
                format!("value type `{name}` has an infinitely sized recursive layout")
            }
            SemanticErrorKind::DuplicateStruct(name) => {
                format!("struct `{name}` is declared more than once or conflicts with another type")
            }
            SemanticErrorKind::DuplicateStructField(name) => {
                format!("struct field `{name}` is declared more than once")
            }
            SemanticErrorKind::UnknownStruct(name) => format!("unknown struct `{name}`"),
            SemanticErrorKind::UnknownStructField {
                struct_name,
                field_name,
            } => format!("struct `{struct_name}` has no field `{field_name}`"),
            SemanticErrorKind::GenericFieldUnsupported { type_, field_name } => format!(
                "field `{field_name}` of `{type_}` is not supported yet: only scalar fields of concrete generic struct instances can be read"
            ),
            SemanticErrorKind::GenericPositionUnsupported { position, type_ } => format!(
                "generic struct instance `{type_}` is not supported yet in {}",
                position.description()
            ),
            SemanticErrorKind::DuplicateStructInitializerField(name) => {
                format!("struct field `{name}` is initialized more than once")
            }
            SemanticErrorKind::MissingStructFields(names) => format!(
                "struct initializer is missing field(s): {}",
                names.join(", ")
            ),
            SemanticErrorKind::RecursiveStruct(name) => {
                format!("struct `{name}` has an infinitely sized recursive field layout")
            }
            SemanticErrorKind::DuplicateTypeParameter(name) => {
                format!("generic type parameter `{name}` is declared more than once")
            }
            SemanticErrorKind::UnsupportedGenericDeclaration { kind, name } => {
                format!("generic {kind} `{name}` is not supported yet")
            }
            SemanticErrorKind::DuplicateProtocolConstraint(name) => {
                format!("protocol constraint `{name}` is repeated")
            }
            SemanticErrorKind::UnsupportedTypeParameterConstraint(name) => {
                format!("unsupported protocol constraint `{name}`; declare the protocol first")
            }
            SemanticErrorKind::TypeDoesNotConform { type_, protocol } => {
                format!("type `{type_}` does not conform to `{protocol}`")
            }
            SemanticErrorKind::CannotInferTypeParameter(name) => {
                format!("cannot infer generic type parameter `{name}` from the arguments")
            }
            SemanticErrorKind::RecursiveGenericInstantiation(name) => format!(
                "recursive generic instantiation of `{name}` changes type arguments and cannot be monomorphized finitely"
            ),
            SemanticErrorKind::SpecializationNameCollision(name) => format!(
                "internal compiler error: two distinct generic specializations share the name `{name}`"
            ),
            SemanticErrorKind::GenericArgumentCount {
                declaration,
                expected,
                actual,
            } => format!(
                "generic type `{declaration}` expects {expected} type argument(s), but received {actual}"
            ),
            SemanticErrorKind::InstantiationLimitExceeded { declaration, limit } => match limit {
                InstantiationLimit::ArgumentDepth(max) => format!(
                    "instantiating generic type `{declaration}` nests type arguments deeper than {max} levels"
                ),
                InstantiationLimit::UniqueInstances(max) => format!(
                    "instantiating generic type `{declaration}` creates more than {max} distinct instances"
                ),
                InstantiationLimit::SubstitutionWork(max) => format!(
                    "instantiating generic type `{declaration}` substitutes more than {max} type nodes"
                ),
            },
            SemanticErrorKind::UnsupportedProtocol(name) => {
                format!("protocol `{name}` is not available")
            }
            SemanticErrorKind::UnsupportedIntegerConversion(reason) => {
                format!("unsupported integer conversion: {reason}")
            }
            SemanticErrorKind::UnsupportedFloatConversion(reason) => {
                format!("unsupported floating-point conversion: {reason}")
            }
            SemanticErrorKind::DuplicateProtocolDeclaration(name) => {
                format!("protocol `{name}` is declared more than once")
            }
            SemanticErrorKind::DuplicateProtocolProperty(name) => {
                format!("protocol property `{name}` is declared more than once")
            }
            SemanticErrorKind::UnknownProtocolProperty {
                type_parameter,
                property,
            } => format!(
                "protocol constraints on `{type_parameter}` do not provide a readable property `{property}`"
            ),
            SemanticErrorKind::ConflictingProtocolProperty(name) => {
                format!("composed protocols require incompatible types for property `{name}`")
            }
            SemanticErrorKind::DuplicateProtocolConformance(name) => {
                format!("type declares conformance to `{name}` more than once")
            }
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Integer(kind) => formatter.write_str(&kind.name()),
            Type::Float32 => formatter.write_str("Float32"),
            Type::Float64 => formatter.write_str("Float64"),
            Type::Bool => formatter.write_str("Bool"),
            Type::Char => formatter.write_str("Char"),
            Type::String => formatter.write_str("String"),
            Type::OverflowError => formatter.write_str("OverflowError"),
            Type::DivisionError => formatter.write_str("DivisionError"),
            Type::BoundsError => formatter.write_str("BoundsError"),
            Type::Error => formatter.write_str("Error"),
            Type::Optional(inner) => write!(formatter, "{inner}?"),
            Type::Future(output, None) => write!(formatter, "Future<{output}>"),
            Type::Future(output, Some(error)) => write!(formatter, "Future<{output}, {error}>"),
            Type::Array(inner) => write!(formatter, "Array<{inner}>"),
            Type::Tuple(elements) => {
                formatter.write_str("(")?;
                for (index, element) in elements.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{element}")?;
                }
                formatter.write_str(")")
            }
            Type::Enum(name) => formatter.write_str(name),
            Type::Struct(name) => formatter.write_str(name),
            Type::GenericStruct(application) => {
                // Source name: identifiers contain no dots, so the last segment of a
                // canonical name is the declared name.
                let declaration = application.declaration.as_str();
                formatter.write_str(declaration.rsplit('.').next().unwrap_or(declaration))?;
                formatter.write_str("<")?;
                for (index, argument) in application.arguments.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{argument}")?;
                }
                formatter.write_str(">")
            }
            Type::TypeParameter(name) => formatter.write_str(name),
            Type::Unit => formatter.write_str("Unit"),
        }
    }
}

impl std::error::Error for SemanticError {}

/// The positions that CORE-3c-3.4 blocks for generic struct instances (design §16.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenericPosition {
    /// A parameter or return type of an `async` function.
    AsyncSignature,
    /// A local or a construction inside an `async` function or a `task` body.
    AsyncOrTaskBody,
    /// An expression statement whose value is an instance.
    ExpressionStatement,
}

impl GenericPosition {
    fn description(self) -> &'static str {
        match self {
            GenericPosition::AsyncSignature => "an async function signature",
            GenericPosition::AsyncOrTaskBody => "an async function or task body",
            GenericPosition::ExpressionStatement => "an expression statement",
        }
    }
}
