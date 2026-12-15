//! Provisional name and type checking for the initial Ashe syntax slice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use ashe_ast::{
    BinaryOperator, BindingPattern, Expression, ExpressionKind, FunctionDecl, Program, Span,
    Statement, StringPart, TypeAliasDecl, TypeName, TypeNameKind, UnaryOperator,
};

/// The primitive types checked in the current v0.1 implementation slice.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Type {
    Int,
    Float64,
    Bool,
    Char,
    String,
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
    Optional(Box<Type>),
    Unit,
}

/// Results needed by later compiler stages.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Analysis {
    pub expression_types: HashMap<Span, Type>,
    pub constant_integers: HashMap<Span, i64>,
    pub type_aliases: HashMap<String, Type>,
    pub enum_payloads: HashMap<(String, String), Vec<Type>>,
    pub synthetic_enums: Vec<SyntheticEnum>,
    pub struct_fields: HashMap<String, Vec<(String, Type)>>,
    pub generic_instances: Vec<GenericInstance>,
    pub generic_call_targets: HashMap<Span, String>,
    pub specialized_generic_call_targets: HashMap<(String, Span), String>,
    pub inferred_function_returns: HashMap<String, Type>,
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
    UnknownType(String),
    DuplicateTypeAlias(String),
    RecursiveTypeAlias(String),
    DuplicateFunction(String),
    DuplicateName(String),
    TuplePatternRequiresTuple(Type),
    TuplePatternArity {
        expected: usize,
        actual: usize,
    },
    ForInRequiresIterable(Type),
    UnknownName(String),
    UnknownFunction(String),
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
    MissingTry,
    UnnecessaryTry,
    UnhandledError(Type),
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
    DuplicateStructInitializerField(String),
    MissingStructFields(Vec<String>),
    RecursiveStruct(String),
    DuplicateTypeParameter(String),
    DuplicateProtocolConstraint(String),
    UnsupportedTypeParameterConstraint(String),
    TypeDoesNotConform {
        type_: Type,
        protocol: String,
    },
    CannotInferTypeParameter(String),
    RecursiveGenericInstantiation(String),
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
            SemanticErrorKind::IntegerDivisionByZero => {
                "division by zero in constant expression".to_owned()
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
            SemanticErrorKind::UnsupportedProtocol(name) => {
                format!("protocol `{name}` is not available")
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
            Type::Int => formatter.write_str("Int"),
            Type::Float64 => formatter.write_str("Float64"),
            Type::Bool => formatter.write_str("Bool"),
            Type::Char => formatter.write_str("Char"),
            Type::String => formatter.write_str("String"),
            Type::OverflowError => formatter.write_str("OverflowError"),
            Type::DivisionError => formatter.write_str("DivisionError"),
            Type::ConversionError => formatter.write_str("ConversionError"),
            Type::BoundsError => formatter.write_str("BoundsError"),
            Type::Error => formatter.write_str("Error"),
            Type::Optional(inner) => write!(formatter, "{inner}?"),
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
            Type::TypeParameter(name) => formatter.write_str(name),
            Type::Unit => formatter.write_str("Unit"),
        }
    }
}

impl std::error::Error for SemanticError {}

fn infer_type_arguments(
    expected: &Type,
    actual: &Type,
    substitutions: &mut HashMap<String, Type>,
) -> bool {
    match (expected, actual) {
        (Type::TypeParameter(name), actual) => match substitutions.get(name) {
            Some(previous) => previous == actual,
            None => {
                substitutions.insert(name.clone(), actual.clone());
                true
            }
        },
        (Type::Array(expected), Type::Array(actual))
        | (Type::Optional(expected), Type::Optional(actual)) => {
            infer_type_arguments(expected, actual, substitutions)
        }
        (Type::Optional(expected), actual) => infer_type_arguments(expected, actual, substitutions),
        (Type::Tuple(expected), Type::Tuple(actual)) if expected.len() == actual.len() => expected
            .iter()
            .zip(actual)
            .all(|(expected, actual)| infer_type_arguments(expected, actual, substitutions)),
        (expected, actual) => is_assignable(expected, actual),
    }
}

fn substitute_type(type_: &Type, substitutions: &HashMap<String, Type>) -> Type {
    match type_ {
        Type::TypeParameter(name) => substitutions
            .get(name)
            .cloned()
            .unwrap_or_else(|| type_.clone()),
        Type::Array(inner) => Type::Array(Box::new(substitute_type(inner, substitutions))),
        Type::Optional(inner) => Type::Optional(Box::new(substitute_type(inner, substitutions))),
        Type::Tuple(elements) => Type::Tuple(
            elements
                .iter()
                .map(|element| substitute_type(element, substitutions))
                .collect(),
        ),
        _ => type_.clone(),
    }
}

fn contains_type_parameter(type_: &Type) -> bool {
    match type_ {
        Type::TypeParameter(_) => true,
        Type::Array(inner) | Type::Optional(inner) => contains_type_parameter(inner),
        Type::Tuple(elements) => elements.iter().any(contains_type_parameter),
        _ => false,
    }
}

fn first_type_parameter_name(type_: &Type) -> Option<String> {
    match type_ {
        Type::TypeParameter(name) => Some(name.clone()),
        Type::Array(inner) | Type::Optional(inner) => first_type_parameter_name(inner),
        Type::Tuple(elements) => elements.iter().find_map(first_type_parameter_name),
        _ => None,
    }
}

fn homeomorphically_embeds(older: &Type, newer: &Type) -> bool {
    if older == newer {
        return true;
    }

    let embeds_child = match newer {
        Type::Array(inner) | Type::Optional(inner) => homeomorphically_embeds(older, inner),
        Type::Tuple(elements) => elements
            .iter()
            .any(|element| homeomorphically_embeds(older, element)),
        _ => false,
    };
    if embeds_child {
        return true;
    }

    match (older, newer) {
        (Type::Array(old), Type::Array(new)) | (Type::Optional(old), Type::Optional(new)) => {
            homeomorphically_embeds(old, new)
        }
        (Type::Tuple(old), Type::Tuple(new)) if old.len() == new.len() => old
            .iter()
            .zip(new)
            .all(|(old, new)| homeomorphically_embeds(old, new)),
        _ => false,
    }
}

fn type_arguments_embed(older: &[Type], newer: &[Type]) -> bool {
    fn assign(
        old_index: usize,
        older: &[Type],
        newer: &[Type],
        matched: &mut [Option<usize>],
        visited: &mut [bool],
    ) -> bool {
        for new_index in 0..newer.len() {
            if visited[new_index] || !homeomorphically_embeds(&older[old_index], &newer[new_index])
            {
                continue;
            }
            visited[new_index] = true;
            if matched[new_index].is_none()
                || assign(
                    matched[new_index].expect("matched index is present"),
                    older,
                    newer,
                    matched,
                    visited,
                )
            {
                matched[new_index] = Some(old_index);
                return true;
            }
        }
        false
    }

    if older.len() != newer.len() {
        return false;
    }
    let mut matched = vec![None; newer.len()];
    for old_index in 0..older.len() {
        let mut visited = vec![false; newer.len()];
        if !assign(old_index, older, newer, &mut matched, &mut visited) {
            return false;
        }
    }
    true
}

fn contains_named_type_parameter(type_: &Type, names: &HashSet<String>) -> bool {
    match type_ {
        Type::TypeParameter(name) => names.contains(name),
        Type::Array(inner) | Type::Optional(inner) => contains_named_type_parameter(inner, names),
        Type::Tuple(elements) => elements
            .iter()
            .any(|element| contains_named_type_parameter(element, names)),
        _ => false,
    }
}

fn requires_generic_type_context(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::NilLiteral => true,
        ExpressionKind::ArrayLiteral(elements) => elements.is_empty(),
        _ => false,
    }
}

/// Checks names, supported types, calls, and return values in a parsed program.
pub fn analyze(source: &str, program: &Program) -> Result<Analysis, Vec<SemanticError>> {
    Analyzer::new(source, program).run()
}

#[derive(Clone)]
struct Signature {
    type_parameters: Vec<String>,
    protocol_constraints: BTreeMap<String, Vec<String>>,
    parameter_types: Vec<Option<Type>>,
    argument_labels: Vec<Option<String>>,
    has_return_annotation: bool,
    infer_return_type: bool,
    return_type: Option<Type>,
    throws_type: Option<Type>,
}

#[derive(Clone)]
struct LocalBinding {
    type_: Option<Type>,
    mutable: bool,
    constant_integer: Option<i128>,
}

#[derive(Clone)]
struct Analyzer<'source, 'program> {
    source: &'source str,
    program: &'program Program,
    signatures: HashMap<String, Signature>,
    function_signatures: Vec<Signature>,
    errors: Vec<SemanticError>,
    expression_types: HashMap<Span, Type>,
    constant_integers: HashMap<Span, i64>,
    current_function_throws: Option<Type>,
    current_function_is_generic: bool,
    current_function_name: String,
    loop_depth: usize,
    caught_errors: Vec<Type>,
    try_depth: usize,
    enum_cases: HashMap<String, Vec<String>>,
    enum_payloads: HashMap<(String, String), Vec<Type>>,
    synthetic_enums: Vec<SyntheticEnum>,
    result_enum_names: HashMap<(Type, Type), String>,
    struct_names: HashSet<String>,
    struct_fields: HashMap<String, Vec<(String, Type)>>,
    type_alias_declarations: HashMap<String, TypeAliasDecl>,
    type_aliases: HashMap<String, Type>,
    resolving_type_aliases: HashSet<String>,
    equatable_types: HashSet<String>,
    protocol_names: HashSet<String>,
    protocol_properties: HashMap<String, Vec<(String, Type)>>,
    protocol_conformances: HashSet<(String, String)>,
    current_type_parameters: HashSet<String>,
    current_equatable_parameters: HashSet<String>,
    current_protocol_constraints: BTreeMap<String, Vec<String>>,
    generic_instances: Vec<GenericInstance>,
    generic_call_targets: HashMap<Span, String>,
    generic_call_templates: HashMap<(String, Span), GenericCallTarget>,
    specialized_generic_call_targets: HashMap<(String, Span), String>,
}

impl<'source, 'program> Analyzer<'source, 'program> {
    fn new(source: &'source str, program: &'program Program) -> Self {
        Self {
            source,
            program,
            signatures: HashMap::new(),
            function_signatures: Vec::new(),
            errors: Vec::new(),
            expression_types: HashMap::new(),
            constant_integers: HashMap::new(),
            current_function_throws: None,
            current_function_is_generic: false,
            current_function_name: String::new(),
            loop_depth: 0,
            caught_errors: Vec::new(),
            try_depth: 0,
            enum_cases: HashMap::from([(
                "ArithmeticError".to_owned(),
                vec!["overflow".to_owned(), "divisionByZero".to_owned()],
            )]),
            enum_payloads: HashMap::new(),
            synthetic_enums: vec![SyntheticEnum {
                name: "ArithmeticError".to_owned(),
                cases: vec![
                    SyntheticEnumCase {
                        name: "overflow".to_owned(),
                        payload_types: Vec::new(),
                    },
                    SyntheticEnumCase {
                        name: "divisionByZero".to_owned(),
                        payload_types: Vec::new(),
                    },
                ],
            }],
            result_enum_names: HashMap::new(),
            struct_names: HashSet::new(),
            struct_fields: HashMap::new(),
            type_alias_declarations: HashMap::new(),
            type_aliases: HashMap::new(),
            resolving_type_aliases: HashSet::new(),
            equatable_types: HashSet::new(),
            protocol_names: HashSet::new(),
            protocol_properties: HashMap::new(),
            protocol_conformances: HashSet::new(),
            current_type_parameters: HashSet::new(),
            current_equatable_parameters: HashSet::new(),
            current_protocol_constraints: BTreeMap::new(),
            generic_instances: Vec::new(),
            generic_call_targets: HashMap::new(),
            generic_call_templates: HashMap::new(),
            specialized_generic_call_targets: HashMap::new(),
        }
    }

    fn run(mut self) -> Result<Analysis, Vec<SemanticError>> {
        self.collect_protocols();
        self.collect_enums();
        self.collect_struct_names();
        self.collect_type_aliases();
        self.collect_struct_fields();
        self.collect_enum_payloads();
        self.collect_protocol_properties();
        self.collect_type_conformances();
        self.validate_value_type_layouts();
        self.collect_signatures();
        self.infer_expression_body_returns();
        self.validate_entry_point();
        for (function, signature) in self
            .program
            .functions
            .iter()
            .zip(self.function_signatures.clone())
        {
            self.check_function(function, &signature);
        }

        if self.errors.is_empty() {
            self.expand_generic_instances();
        }

        if self.errors.is_empty() {
            Ok(Analysis {
                expression_types: self.expression_types,
                constant_integers: self.constant_integers,
                type_aliases: self.type_aliases,
                enum_payloads: self.enum_payloads,
                synthetic_enums: self.synthetic_enums,
                struct_fields: self.struct_fields,
                generic_instances: self.generic_instances,
                generic_call_targets: self.generic_call_targets,
                specialized_generic_call_targets: self.specialized_generic_call_targets,
                inferred_function_returns: self
                    .program
                    .functions
                    .iter()
                    .filter(|function| function.expression_body)
                    .filter_map(|function| {
                        self.signatures
                            .get(&function.name)
                            .and_then(|signature| signature.return_type.clone())
                            .map(|return_type| (function.name.clone(), return_type))
                    })
                    .collect(),
            })
        } else {
            Err(self.errors)
        }
    }

    fn collect_protocols(&mut self) {
        for protocol in &self.program.protocols {
            if protocol.name == "Equatable" {
                self.error(
                    SemanticErrorKind::UnsupportedProtocol(protocol.name.clone()),
                    protocol.span,
                );
            } else if !self.protocol_names.insert(protocol.name.clone()) {
                self.error(
                    SemanticErrorKind::DuplicateProtocolDeclaration(protocol.name.clone()),
                    protocol.span,
                );
            }
        }
    }

    fn collect_protocol_properties(&mut self) {
        let protocols = self.program.protocols.clone();
        for protocol in &protocols {
            if !self.protocol_names.contains(&protocol.name) {
                continue;
            }
            let mut names = HashSet::new();
            let mut properties = Vec::new();
            for property in &protocol.properties {
                if !names.insert(property.name.as_str()) {
                    self.error(
                        SemanticErrorKind::DuplicateProtocolProperty(property.name.clone()),
                        property.span,
                    );
                    continue;
                }
                if let Some(type_) = self.resolve_type(&property.type_name) {
                    properties.push((property.name.clone(), type_));
                }
            }
            self.protocol_properties
                .insert(protocol.name.clone(), properties);
        }
    }

    fn collect_enums(&mut self) {
        let builtin_names = [
            "Int",
            "Float",
            "Float64",
            "Bool",
            "Char",
            "String",
            "Array",
            "OverflowError",
            "DivisionError",
            "ConversionError",
            "BoundsError",
            "ArithmeticError",
            "Result",
            "Error",
            "Unit",
        ];
        for enum_decl in &self.program.enums {
            if builtin_names.contains(&enum_decl.name.as_str())
                || self.enum_cases.contains_key(&enum_decl.name)
            {
                self.error(
                    SemanticErrorKind::DuplicateEnum(enum_decl.name.clone()),
                    enum_decl.span,
                );
                continue;
            }
            let mut cases = Vec::new();
            for case in &enum_decl.cases {
                if cases.contains(&case.name) {
                    self.error(
                        SemanticErrorKind::DuplicateEnumCase(case.name.clone()),
                        case.span,
                    );
                } else {
                    cases.push(case.name.clone());
                }
            }
            self.enum_cases.insert(enum_decl.name.clone(), cases);
        }
    }

    fn collect_struct_names(&mut self) {
        let builtin_names = [
            "Int",
            "Float",
            "Float64",
            "Bool",
            "Char",
            "String",
            "Array",
            "OverflowError",
            "DivisionError",
            "ConversionError",
            "BoundsError",
            "ArithmeticError",
            "Result",
            "Error",
            "Unit",
        ];
        for declaration in &self.program.structs {
            if builtin_names.contains(&declaration.name.as_str())
                || self.enum_cases.contains_key(&declaration.name)
                || !self.struct_names.insert(declaration.name.clone())
            {
                self.error(
                    SemanticErrorKind::DuplicateStruct(declaration.name.clone()),
                    declaration.span,
                );
            }
        }
    }

    fn collect_type_aliases(&mut self) {
        let builtin_names = [
            "Int",
            "Float",
            "Float64",
            "Bool",
            "Char",
            "String",
            "Array",
            "OverflowError",
            "DivisionError",
            "ConversionError",
            "BoundsError",
            "ArithmeticError",
            "Result",
            "Error",
            "Unit",
        ];
        for declaration in &self.program.type_aliases {
            let name = &declaration.name;
            if builtin_names.contains(&name.as_str())
                || self.enum_cases.contains_key(name)
                || self.struct_names.contains(name)
                || self.protocol_names.contains(name)
                || self.type_alias_declarations.contains_key(name)
            {
                self.error(
                    SemanticErrorKind::DuplicateTypeAlias(name.clone()),
                    declaration.span,
                );
                continue;
            }
            self.type_alias_declarations
                .insert(name.clone(), declaration.clone());
        }
        let names = self
            .program
            .type_aliases
            .iter()
            .filter(|declaration| self.type_alias_declarations.contains_key(&declaration.name))
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>();
        for name in names {
            self.resolve_type_alias(&name);
        }
    }

    fn resolve_type_alias(&mut self, name: &str) -> Option<Type> {
        if let Some(type_) = self.type_aliases.get(name) {
            return Some(type_.clone());
        }
        let declaration = self.type_alias_declarations.get(name).cloned()?;
        if !self.resolving_type_aliases.insert(name.to_owned()) {
            self.error(
                SemanticErrorKind::RecursiveTypeAlias(name.to_owned()),
                declaration.span,
            );
            return None;
        }
        let type_ = self.resolve_type(&declaration.type_name);
        self.resolving_type_aliases.remove(name);
        if let Some(type_) = &type_ {
            self.type_aliases.insert(name.to_owned(), type_.clone());
        }
        type_
    }

    fn collect_struct_fields(&mut self) {
        for declaration in &self.program.structs {
            if !self.struct_names.contains(&declaration.name) {
                continue;
            }
            let mut field_names = HashSet::new();
            let mut fields = Vec::new();
            for field in &declaration.fields {
                if !field_names.insert(field.name.clone()) {
                    self.error(
                        SemanticErrorKind::DuplicateStructField(field.name.clone()),
                        field.span,
                    );
                    continue;
                }
                if let Some(type_) = self.resolve_type(&field.type_name) {
                    fields.push((field.name.clone(), type_));
                }
            }
            self.struct_fields.insert(declaration.name.clone(), fields);
        }
    }

    fn collect_type_conformances(&mut self) {
        for (name, conformances, span, type_) in self
            .program
            .structs
            .iter()
            .map(|declaration| {
                (
                    declaration.name.as_str(),
                    &declaration.conformances,
                    declaration.span,
                    Type::Struct(declaration.name.clone()),
                )
            })
            .chain(self.program.enums.iter().map(|declaration| {
                (
                    declaration.name.as_str(),
                    &declaration.conformances,
                    declaration.span,
                    Type::Enum(declaration.name.clone()),
                )
            }))
        {
            let mut seen = HashSet::new();
            for protocol in conformances {
                if !seen.insert(protocol) {
                    self.error(
                        SemanticErrorKind::DuplicateProtocolConformance(protocol.clone()),
                        span,
                    );
                    continue;
                }
                if protocol != "Equatable" && !self.protocol_names.contains(protocol) {
                    self.error(
                        SemanticErrorKind::UnsupportedProtocol(protocol.clone()),
                        span,
                    );
                    continue;
                }
                if protocol != "Equatable" {
                    let requirements = self
                        .protocol_properties
                        .get(protocol)
                        .cloned()
                        .unwrap_or_default();
                    let properties_match = match &type_ {
                        Type::Struct(struct_name) => {
                            self.struct_fields.get(struct_name).is_some_and(|fields| {
                                requirements.iter().all(|(required_name, required_type)| {
                                    fields.iter().any(|(field_name, field_type)| {
                                        field_name == required_name && field_type == required_type
                                    })
                                })
                            })
                        }
                        Type::Enum(_) => requirements.is_empty(),
                        _ => false,
                    };
                    if !properties_match {
                        self.error(
                            SemanticErrorKind::TypeDoesNotConform {
                                type_: type_.clone(),
                                protocol: protocol.clone(),
                            },
                            span,
                        );
                        continue;
                    }
                }
                if protocol == "Equatable" && !self.is_comparable_type(&type_) {
                    self.error(
                        SemanticErrorKind::TypeDoesNotConform {
                            type_: type_.clone(),
                            protocol: protocol.clone(),
                        },
                        span,
                    );
                    continue;
                }
                if protocol == "Equatable" {
                    self.equatable_types.insert(name.to_owned());
                }
                self.protocol_conformances
                    .insert((name.to_owned(), protocol.clone()));
            }
        }
    }

    fn collect_enum_payloads(&mut self) {
        for declaration in &self.program.enums {
            for case in &declaration.cases {
                let payload_types = case
                    .payload_types
                    .iter()
                    .filter_map(|type_name| self.resolve_type(type_name))
                    .collect::<Vec<_>>();
                self.enum_payloads
                    .insert((declaration.name.clone(), case.name.clone()), payload_types);
            }
        }
    }

    fn validate_value_type_layouts(&mut self) {
        let mut roots = self
            .struct_names
            .iter()
            .cloned()
            .chain(self.enum_cases.keys().cloned())
            .collect::<Vec<_>>();
        roots.sort();
        let mut reported = HashSet::new();
        for name in roots {
            let mut visiting = Vec::new();
            if let Some(cycle_member) = self.value_type_cycle(&name, &mut visiting)
                && reported.insert(cycle_member.clone())
            {
                let span = self
                    .program
                    .structs
                    .iter()
                    .find(|candidate| candidate.name == cycle_member)
                    .map(|candidate| candidate.span)
                    .or_else(|| {
                        self.program
                            .enums
                            .iter()
                            .find(|candidate| candidate.name == cycle_member)
                            .map(|candidate| candidate.span)
                    })
                    .unwrap_or(self.program.span);
                let kind = if self.struct_names.contains(&cycle_member) {
                    SemanticErrorKind::RecursiveStruct(cycle_member)
                } else {
                    SemanticErrorKind::RecursiveValueType(cycle_member)
                };
                self.error(kind, span);
            }
        }
    }

    fn value_type_cycle(&self, name: &str, visiting: &mut Vec<String>) -> Option<String> {
        if visiting.iter().any(|visited| visited == name) {
            return Some(name.to_owned());
        }
        visiting.push(name.to_owned());
        let struct_fields = self
            .struct_fields
            .get(name)
            .into_iter()
            .flatten()
            .map(|(_, type_)| type_);
        let enum_payloads = self
            .enum_payloads
            .iter()
            .filter(|((enum_name, _), _)| enum_name == name)
            .flat_map(|(_, payload_types)| payload_types.iter());
        for type_ in struct_fields.chain(enum_payloads) {
            for nested in inline_value_types(type_) {
                if let Some(cycle) = self.value_type_cycle(&nested, visiting) {
                    return Some(cycle);
                }
            }
        }
        visiting.pop();
        None
    }

    fn validate_entry_point(&mut self) {
        let entry_points = self
            .program
            .functions
            .iter()
            .filter(|function| function.name == "main")
            .collect::<Vec<_>>();
        match entry_points.as_slice() {
            [] => self.error(SemanticErrorKind::MissingEntryPoint, self.program.span),
            [main] => {
                if !main.type_parameters.is_empty() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint(
                            "`main` must not declare generic type parameters",
                        ),
                        main.span,
                    );
                }
                if !main.parameters.is_empty() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` must not declare parameters"),
                        main.span,
                    );
                }
                if main.return_type.is_some() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint(
                            "`main` must not declare a return type",
                        ),
                        main.span,
                    );
                }
                if main.expression_body
                    && self
                        .signatures
                        .get("main")
                        .and_then(|signature| signature.return_type.as_ref())
                        .is_some_and(|return_type| *return_type != Type::Unit)
                {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` must not return a value"),
                        main.span,
                    );
                }
                if main.throws_type.is_some() {
                    self.error(
                        SemanticErrorKind::InvalidEntryPoint("`main` cannot throw errors"),
                        main.span,
                    );
                }
            }
            // Duplicate function diagnostics are emitted while collecting signatures.
            _ => {}
        }
    }

    fn collect_signatures(&mut self) {
        for function in &self.program.functions {
            let mut type_parameters = Vec::new();
            let mut protocol_constraints = BTreeMap::new();
            self.current_type_parameters.clear();
            for parameter in &function.type_parameters {
                if !self.current_type_parameters.insert(parameter.name.clone()) {
                    self.error(
                        SemanticErrorKind::DuplicateTypeParameter(parameter.name.clone()),
                        parameter.span,
                    );
                } else {
                    type_parameters.push(parameter.name.clone());
                    let mut seen_constraints = HashSet::new();
                    let mut supported_constraints = Vec::new();
                    for constraint in &parameter.constraints {
                        if !seen_constraints.insert(constraint) {
                            self.error(
                                SemanticErrorKind::DuplicateProtocolConstraint(constraint.clone()),
                                parameter.span,
                            );
                        } else if constraint == "Equatable"
                            || self.protocol_names.contains(constraint)
                        {
                            supported_constraints.push(constraint.clone());
                        } else {
                            self.error(
                                SemanticErrorKind::UnsupportedTypeParameterConstraint(
                                    constraint.clone(),
                                ),
                                parameter.span,
                            );
                        }
                    }
                    if !supported_constraints.is_empty() {
                        protocol_constraints.insert(parameter.name.clone(), supported_constraints);
                    }
                }
            }
            let parameter_types = function
                .parameters
                .iter()
                .map(|parameter| self.resolve_type(&parameter.type_name))
                .collect();
            let return_type = function
                .return_type
                .as_ref()
                .and_then(|type_name| self.resolve_type(type_name));
            let throws_type = function
                .throws_type
                .as_ref()
                .and_then(|type_name| self.resolve_type(type_name));
            let throws_type = match throws_type {
                Some(Type::OverflowError) => Some(Type::OverflowError),
                Some(Type::DivisionError) => Some(Type::DivisionError),
                Some(Type::ConversionError) => Some(Type::ConversionError),
                Some(Type::BoundsError) => Some(Type::BoundsError),
                Some(type_ @ Type::Enum(_)) => Some(type_),
                Some(type_) => {
                    self.error(
                        SemanticErrorKind::UnsupportedThrownType(type_),
                        function.span,
                    );
                    None
                }
                None => None,
            };
            let signature = Signature {
                type_parameters,
                protocol_constraints,
                parameter_types,
                argument_labels: function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.external_label.clone())
                    .collect(),
                has_return_annotation: function.return_type.is_some(),
                infer_return_type: function.expression_body,
                return_type,
                throws_type,
            };

            if self.signatures.contains_key(&function.name) {
                self.error(
                    SemanticErrorKind::DuplicateFunction(function.name.clone()),
                    function.span,
                );
            } else {
                self.signatures
                    .insert(function.name.clone(), signature.clone());
            }
            self.function_signatures.push(signature);
        }
        self.current_type_parameters.clear();
    }

    fn infer_expression_body_returns(&mut self) {
        let functions = self
            .program
            .functions
            .iter()
            .filter(|function| function.expression_body)
            .collect::<Vec<_>>();
        let mut unresolved_without_other_errors = HashSet::new();

        // Revisit inferred bodies so a function can call a later declaration whose
        // inferred return type becomes available in an earlier pass.
        for _ in 0..=functions.len() {
            let mut inferred = Vec::new();
            for function in &functions {
                let Some(signature) = self.signatures.get(&function.name).cloned() else {
                    continue;
                };
                if signature.return_type.is_some() {
                    continue;
                }
                let Some(Statement::Return {
                    value: Some(expression),
                    ..
                }) = function.body.statements.first()
                else {
                    continue;
                };

                let mut probe = self.clone();
                probe.errors.clear();
                probe.expression_types.clear();
                probe.constant_integers.clear();
                probe.current_function_throws = signature.throws_type.clone();
                probe.current_function_is_generic = !signature.type_parameters.is_empty();
                probe.current_function_name.clone_from(&function.name);
                probe.current_type_parameters = signature.type_parameters.iter().cloned().collect();
                probe.current_equatable_parameters = signature
                    .protocol_constraints
                    .iter()
                    .filter_map(|(name, protocols)| {
                        protocols
                            .iter()
                            .any(|protocol| protocol == "Equatable")
                            .then_some(name.clone())
                    })
                    .collect();
                probe.current_protocol_constraints = signature.protocol_constraints.clone();
                let symbols = function
                    .parameters
                    .iter()
                    .zip(&signature.parameter_types)
                    .map(|(parameter, type_)| {
                        (
                            parameter.name.clone(),
                            LocalBinding {
                                type_: type_.clone(),
                                mutable: false,
                                constant_integer: None,
                            },
                        )
                    })
                    .collect();
                if let Some(return_type) = probe.expression_type(expression, &symbols) {
                    unresolved_without_other_errors.remove(&function.name);
                    inferred.push((function.name.clone(), return_type));
                } else if probe.errors.is_empty() {
                    unresolved_without_other_errors.insert(function.name.clone());
                } else {
                    unresolved_without_other_errors.remove(&function.name);
                }
            }

            if inferred.is_empty() {
                break;
            }
            for (name, return_type) in inferred {
                if self
                    .signatures
                    .get(&name)
                    .is_some_and(|signature| signature.return_type.is_none())
                {
                    if let Some(signature) = self.signatures.get_mut(&name) {
                        signature.return_type = Some(return_type.clone());
                    }
                    if let Some(signature) = self
                        .program
                        .functions
                        .iter()
                        .position(|function| function.name == name)
                        .and_then(|index| self.function_signatures.get_mut(index))
                    {
                        signature.return_type = Some(return_type);
                    }
                }
            }
        }

        for function in functions {
            if self
                .signatures
                .get(&function.name)
                .is_some_and(|signature| {
                    signature.infer_return_type && signature.return_type.is_none()
                })
                && unresolved_without_other_errors.contains(&function.name)
            {
                self.error(
                    SemanticErrorKind::CannotInferReturnType(function.name.clone()),
                    function.span,
                );
            }
        }
    }

    fn check_function(&mut self, function: &FunctionDecl, signature: &Signature) {
        self.current_function_throws = signature.throws_type.clone();
        self.current_function_is_generic = !signature.type_parameters.is_empty();
        self.current_function_name.clone_from(&function.name);
        self.current_type_parameters = signature.type_parameters.iter().cloned().collect();
        self.current_equatable_parameters = signature
            .protocol_constraints
            .iter()
            .filter_map(|(name, protocols)| {
                protocols
                    .iter()
                    .any(|protocol| protocol == "Equatable")
                    .then_some(name.clone())
            })
            .collect();
        self.current_protocol_constraints = signature.protocol_constraints.clone();
        let mut symbols = HashMap::new();
        for (parameter, parameter_type) in
            function.parameters.iter().zip(&signature.parameter_types)
        {
            if symbols.contains_key(&parameter.name) {
                self.error(
                    SemanticErrorKind::DuplicateName(parameter.name.clone()),
                    parameter.span,
                );
            } else {
                symbols.insert(
                    parameter.name.clone(),
                    LocalBinding {
                        type_: parameter_type.clone(),
                        mutable: false,
                        constant_integer: None,
                    },
                );
            }
        }

        for statement in &function.body.statements {
            self.check_statement(statement, &mut symbols, signature);
        }

        if signature.has_return_annotation
            && signature.return_type.is_some()
            && !block_definitely_returns(&function.body)
        {
            self.error(SemanticErrorKind::MissingReturn, function.body.span);
        }
        self.current_type_parameters.clear();
        self.current_equatable_parameters.clear();
        self.current_protocol_constraints.clear();
        self.current_function_is_generic = false;
        self.current_function_name.clear();
    }

    fn check_assignment(
        &mut self,
        assignment: &ashe_ast::Assignment,
        symbols: &mut HashMap<String, LocalBinding>,
    ) {
        if assignment.is_try {
            self.try_depth += 1;
        }
        let target_type = self.expression_type(&assignment.target, symbols);
        let supported_target = match &assignment.target.kind {
            ExpressionKind::Identifier(_) => true,
            ExpressionKind::Subscript { target, .. } => {
                matches!(
                    self.expression_types.get(&target.span),
                    Some(Type::Array(_))
                ) && matches!(target.kind, ExpressionKind::Identifier(_))
            }
            ExpressionKind::MemberAccess { .. } => {
                assignment_root_name(&assignment.target).is_some()
                    && self.is_aggregate_member_assignment_target(&assignment.target)
            }
            _ => false,
        };
        if !supported_target && target_type.is_some() {
            self.error(
                SemanticErrorKind::InvalidAssignmentTarget,
                assignment.target.span,
            );
        }

        self.check_constant_overflows(&assignment.value, symbols);
        let actual_type =
            self.expression_type_expected(&assignment.value, symbols, target_type.as_ref());
        if assignment.is_try
            && self.error_type_of_expression(&assignment.target).is_none()
            && self.error_type_of_expression(&assignment.value).is_none()
        {
            self.error(SemanticErrorKind::UnnecessaryTry, assignment.span);
        }
        if assignment.is_try {
            self.try_depth -= 1;
        }
        if let (Some(expected), Some(actual)) = (target_type.as_ref(), actual_type)
            && !is_assignable(expected, &actual)
        {
            self.error(
                SemanticErrorKind::TypeMismatch {
                    expected: expected.clone(),
                    actual,
                },
                assignment.value.span,
            );
        }

        let Some(root_name) = assignment_root_name(&assignment.target) else {
            return;
        };
        let Some(binding) = symbols.get(root_name).cloned() else {
            // Name resolution already reports the unknown root.
            return;
        };
        if target_type.is_some() && supported_target && !binding.mutable {
            self.error(
                SemanticErrorKind::ImmutableAssignment(root_name.to_owned()),
                assignment.target.span,
            );
        }
        if matches!(&assignment.target.kind, ExpressionKind::Identifier(_))
            && binding.mutable
            && binding.type_ == Some(Type::Int)
        {
            let constant_integer = const_integer_value(&assignment.value, symbols)
                .ok()
                .flatten();
            if let Some(updated) = symbols.get_mut(root_name) {
                updated.constant_integer = constant_integer;
            }
        }
    }

    fn is_aggregate_member_assignment_target(&self, target: &Expression) -> bool {
        let ExpressionKind::MemberAccess { target: parent, .. } = &target.kind else {
            return false;
        };
        matches!(
            self.expression_types.get(&parent.span),
            Some(Type::Struct(_) | Type::Tuple(_))
        ) && match &parent.kind {
            ExpressionKind::MemberAccess { .. } => {
                self.is_aggregate_member_assignment_target(parent)
            }
            ExpressionKind::Identifier(_) => true,
            _ => false,
        }
    }

    fn check_statement(
        &mut self,
        statement: &Statement,
        symbols: &mut HashMap<String, LocalBinding>,
        signature: &Signature,
    ) {
        match statement {
            Statement::Binding(binding) => {
                let declared = binding
                    .type_annotation
                    .as_ref()
                    .and_then(|type_name| self.resolve_type(type_name));
                let inferred =
                    self.expression_type_expected(&binding.initializer, symbols, declared.as_ref());
                self.check_constant_overflows(&binding.initializer, symbols);
                let binding_type = match (declared, inferred) {
                    (Some(expected), Some(actual)) => {
                        if !is_assignable(&expected, &actual) {
                            self.error(
                                SemanticErrorKind::TypeMismatch {
                                    expected: expected.clone(),
                                    actual,
                                },
                                binding.initializer.span,
                            );
                        }
                        Some(expected)
                    }
                    (Some(expected), None) => Some(expected),
                    (None, Some(actual)) if binding.type_annotation.is_none() => Some(actual),
                    (None, _) => None,
                };

                match &binding.pattern {
                    BindingPattern::Tuple { .. } => {
                        self.bind_pattern(
                            &binding.pattern,
                            binding_type.as_ref(),
                            binding.mutable,
                            symbols,
                        );
                    }
                    BindingPattern::Name { name, .. } => {
                        if symbols.contains_key(name) {
                            self.error(
                                SemanticErrorKind::DuplicateName(name.clone()),
                                binding.span,
                            );
                        } else {
                            let constant_integer = if binding_type == Some(Type::Int) {
                                const_integer_value(&binding.initializer, symbols)
                                    .ok()
                                    .flatten()
                            } else {
                                None
                            };
                            // Keep invalidly typed bindings in scope to avoid cascaded unknown-name errors.
                            symbols.insert(
                                name.clone(),
                                LocalBinding {
                                    type_: binding_type,
                                    mutable: binding.mutable,
                                    constant_integer,
                                },
                            );
                        }
                    }
                    BindingPattern::Discard { .. } => {}
                }
            }
            Statement::Assignment(assignment) => {
                self.check_assignment(assignment, symbols);
            }
            Statement::Return { value, span } => match value {
                Some(expression) => {
                    let actual = self.expression_type_expected(
                        expression,
                        symbols,
                        signature.return_type.as_ref(),
                    );
                    self.check_constant_overflows(expression, symbols);
                    if !signature.has_return_annotation && !signature.infer_return_type {
                        self.error(SemanticErrorKind::ReturnTypeRequired, expression.span);
                    } else if let (Some(expected), Some(actual)) =
                        (signature.return_type.clone(), actual)
                        && !is_assignable(&expected, &actual)
                    {
                        self.error(
                            SemanticErrorKind::TypeMismatch { expected, actual },
                            expression.span,
                        );
                    }
                }
                None if signature.return_type.is_some() => {
                    self.error(SemanticErrorKind::MissingReturnValue, *span);
                }
                None => {}
            },
            Statement::Throw { value, .. } => {
                if let Some(error_type) = self.expression_type(value, symbols) {
                    if !matches!(error_type, Type::Enum(_)) {
                        self.error(
                            SemanticErrorKind::UnsupportedThrownType(error_type),
                            value.span,
                        );
                    } else if self.current_function_throws.as_ref() != Some(&error_type)
                        && !self.caught_errors.contains(&error_type)
                    {
                        self.error(SemanticErrorKind::UnhandledError(error_type), value.span);
                    }
                }
            }
            Statement::If {
                condition,
                then_block,
                else_block,
                ..
            } => {
                self.check_condition(condition, symbols);
                let mut then_symbols = symbols.clone();
                for statement in &then_block.statements {
                    self.check_statement(statement, &mut then_symbols, signature);
                }
                if let Some(block) = else_block {
                    let mut else_symbols = symbols.clone();
                    for statement in &block.statements {
                        self.check_statement(statement, &mut else_symbols, signature);
                    }
                }
                clear_mutable_constants(symbols);
            }
            Statement::IfLet {
                name,
                target_span: _,
                value,
                then_block,
                else_block,
                ..
            } => {
                let value_type = self.expression_type(value, symbols);
                self.check_constant_overflows(value, symbols);
                let unwrapped = match value_type {
                    Some(Type::Optional(inner)) => Some(*inner),
                    Some(actual) => {
                        self.error(SemanticErrorKind::ExpectedOptional, value.span);
                        let _ = actual;
                        None
                    }
                    None => None,
                };
                let mut then_symbols = symbols.clone();
                then_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        type_: unwrapped,
                        mutable: false,
                        constant_integer: None,
                    },
                );
                for statement in &then_block.statements {
                    self.check_statement(statement, &mut then_symbols, signature);
                }
                if let Some(block) = else_block {
                    let mut else_symbols = symbols.clone();
                    for statement in &block.statements {
                        self.check_statement(statement, &mut else_symbols, signature);
                    }
                }
                clear_mutable_constants(symbols);
            }
            Statement::While {
                condition, body, ..
            } => {
                // A loop condition may be re-evaluated after any mutable value changes.
                clear_mutable_constants(symbols);
                self.check_condition(condition, symbols);
                let mut body_symbols = symbols.clone();
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
            }
            Statement::DoWhile {
                body, condition, ..
            } => {
                let mut body_symbols = symbols.clone();
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
                self.check_condition(condition, symbols);
                clear_mutable_constants(symbols);
            }
            Statement::ForInRange {
                name,
                start,
                end,
                body,
                ..
            } => {
                for endpoint in [start, end] {
                    let endpoint_type = self.expression_type(endpoint, symbols);
                    self.check_constant_overflows(endpoint, symbols);
                    if let Some(actual) = endpoint_type
                        && actual != Type::Int
                    {
                        self.error(
                            SemanticErrorKind::TypeMismatch {
                                expected: Type::Int,
                                actual,
                            },
                            endpoint.span,
                        );
                    }
                }
                let mut body_symbols = symbols.clone();
                body_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        type_: Some(Type::Int),
                        mutable: false,
                        constant_integer: None,
                    },
                );
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
            }
            Statement::ForInCollection {
                name,
                collection,
                body,
                ..
            } => {
                let collection_type = self.expression_type(collection, symbols);
                let Some(collection_type) = collection_type else {
                    return;
                };
                let element_type = match collection_type {
                    Type::Array(element_type) => *element_type,
                    Type::String => Type::Char,
                    other => {
                        self.error(
                            SemanticErrorKind::ForInRequiresIterable(other),
                            collection.span,
                        );
                        return;
                    }
                };
                let mut body_symbols = symbols.clone();
                body_symbols.insert(
                    name.clone(),
                    LocalBinding {
                        type_: Some(element_type),
                        mutable: false,
                        constant_integer: None,
                    },
                );
                self.loop_depth += 1;
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
                self.loop_depth -= 1;
                clear_mutable_constants(symbols);
            }
            Statement::Break { span } | Statement::Continue { span } => {
                if self.loop_depth == 0 {
                    let keyword = if matches!(statement, Statement::Break { .. }) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        SemanticErrorKind::LoopControlOutsideLoop(keyword.to_owned()),
                        *span,
                    );
                }
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                ..
            } => {
                let caught_depth = self.caught_errors.len();
                self.caught_errors.push(Type::OverflowError);
                self.caught_errors.push(Type::DivisionError);
                self.caught_errors.push(Type::ConversionError);
                self.caught_errors.push(Type::BoundsError);
                self.caught_errors
                    .extend(self.enum_cases.keys().map(|name| Type::Enum(name.clone())));
                let mut do_symbols = symbols.clone();
                for statement in &body.statements {
                    self.check_statement(statement, &mut do_symbols, signature);
                }
                self.caught_errors.truncate(caught_depth);

                let mut catch_symbols = symbols.clone();
                catch_symbols.insert(
                    error_name.clone(),
                    LocalBinding {
                        type_: Some(Type::Error),
                        mutable: false,
                        constant_integer: None,
                    },
                );
                for statement in &catch_body.statements {
                    self.check_statement(statement, &mut catch_symbols, signature);
                }
                clear_mutable_constants(symbols);
            }
            Statement::Switch { value, cases, .. } => {
                let value_type = self.expression_type(value, symbols);
                let Some(Type::Enum(enum_name)) = value_type else {
                    if let Some(actual) = value_type {
                        self.error(SemanticErrorKind::SwitchRequiresEnum(actual), value.span);
                    }
                    return;
                };
                let declared_cases = self.enum_cases.get(&enum_name).cloned().unwrap_or_default();
                let mut seen = Vec::new();
                let mut has_wildcard = false;
                for (index, case) in cases.iter().enumerate() {
                    let wildcard = case.case_name.is_none();
                    let case_name = case.case_name.as_deref().unwrap_or("_");
                    if wildcard && has_wildcard {
                        self.error(
                            SemanticErrorKind::DuplicateSwitchCase("_".to_owned()),
                            case.span,
                        );
                    } else if wildcard {
                        has_wildcard = true;
                    } else if seen.iter().any(|name| name == case_name) {
                        self.error(
                            SemanticErrorKind::DuplicateSwitchCase(case_name.to_owned()),
                            case.span,
                        );
                    } else {
                        seen.push(case_name.to_owned());
                    }
                    if wildcard && index + 1 != cases.len() {
                        self.error(SemanticErrorKind::WildcardSwitchCaseMustBeLast, case.span);
                    }
                    if !wildcard && !declared_cases.iter().any(|name| name == case_name) {
                        self.error(
                            SemanticErrorKind::UnknownEnumCase {
                                enum_name: enum_name.clone(),
                                case_name: case_name.to_owned(),
                            },
                            case.span,
                        );
                    }
                    let mut branch_symbols = symbols.clone();
                    let payload_types = self
                        .enum_payloads
                        .get(&(enum_name.clone(), case_name.to_owned()))
                        .cloned()
                        .unwrap_or_default();
                    if payload_types.len() != case.payload_bindings.len() {
                        self.error(
                            SemanticErrorKind::EnumPayloadArity {
                                enum_name: enum_name.clone(),
                                case_name: case_name.to_owned(),
                                expected: payload_types.len(),
                                actual: case.payload_bindings.len(),
                            },
                            case.span,
                        );
                    }
                    for (pattern, type_) in case.payload_bindings.iter().zip(payload_types) {
                        self.bind_pattern(pattern, Some(&type_), false, &mut branch_symbols);
                    }
                    for statement in &case.body.statements {
                        self.check_statement(statement, &mut branch_symbols, signature);
                    }
                }
                let missing = if has_wildcard {
                    Vec::new()
                } else {
                    declared_cases
                        .into_iter()
                        .filter(|name| !seen.contains(name))
                        .collect::<Vec<_>>()
                };
                if !missing.is_empty() {
                    self.error(SemanticErrorKind::MissingSwitchCases(missing), value.span);
                }
                clear_mutable_constants(symbols);
            }
            Statement::Expression(expression) => {
                self.expression_type(expression, symbols);
                self.check_constant_overflows(expression, symbols);
            }
        }
    }

    fn bind_pattern(
        &mut self,
        pattern: &BindingPattern,
        type_: Option<&Type>,
        mutable: bool,
        symbols: &mut HashMap<String, LocalBinding>,
    ) {
        match pattern {
            BindingPattern::Discard { .. } => {}
            BindingPattern::Name { name, span } => {
                if symbols.contains_key(name) {
                    self.error(SemanticErrorKind::DuplicateName(name.clone()), *span);
                } else {
                    symbols.insert(
                        name.clone(),
                        LocalBinding {
                            type_: type_.cloned(),
                            mutable,
                            constant_integer: None,
                        },
                    );
                }
            }
            BindingPattern::Tuple { elements, span } => match type_ {
                Some(Type::Tuple(types)) if elements.len() == types.len() => {
                    for (element, element_type) in elements.iter().zip(types) {
                        self.bind_pattern(element, Some(element_type), mutable, symbols);
                    }
                }
                Some(Type::Tuple(types)) => self.error(
                    SemanticErrorKind::TuplePatternArity {
                        expected: elements.len(),
                        actual: types.len(),
                    },
                    *span,
                ),
                Some(actual) => self.error(
                    SemanticErrorKind::TuplePatternRequiresTuple(actual.clone()),
                    *span,
                ),
                None => {
                    for element in elements {
                        self.bind_pattern(element, None, mutable, symbols);
                    }
                }
            },
        }
    }

    fn check_condition(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) {
        let actual = self.expression_type(expression, symbols);
        self.check_constant_overflows(expression, symbols);
        if let Some(actual) = actual
            && actual != Type::Bool
        {
            self.error(
                SemanticErrorKind::TypeMismatch {
                    expected: Type::Bool,
                    actual,
                },
                expression.span,
            );
        }
    }

    fn check_constant_overflows(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) {
        match const_integer_value(expression, symbols) {
            Err(ConstIntError::Overflow(span)) => {
                self.error(SemanticErrorKind::IntegerOverflow, span)
            }
            Err(ConstIntError::DivisionByZero(span)) => {
                self.error(SemanticErrorKind::IntegerDivisionByZero, span)
            }
            Ok(Some(value)) if self.expression_types.get(&expression.span) == Some(&Type::Int) => {
                self.constant_integers.insert(expression.span, value as i64);
            }
            Ok(_) => {}
        }
        for child in expression_children(expression) {
            self.check_constant_overflows(child, symbols);
        }
    }

    fn expression_type(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        self.expression_type_expected(expression, symbols, None)
    }

    fn expression_type_expected(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let result = match &expression.kind {
            ExpressionKind::Identifier(name) => match symbols.get(name) {
                Some(binding) => binding.type_.clone(),
                None => {
                    self.error(
                        SemanticErrorKind::UnknownName(name.clone()),
                        expression.span,
                    );
                    None
                }
            },
            ExpressionKind::IntegerLiteral(_) => Some(Type::Int),
            ExpressionKind::FloatLiteral(_) => Some(Type::Float64),
            ExpressionKind::CharacterLiteral(_) => Some(Type::Char),
            ExpressionKind::StringLiteral(_) => Some(Type::String),
            ExpressionKind::StringInterpolation(parts) => {
                for part in parts {
                    if let StringPart::Interpolation(expression) = part {
                        self.expression_type(expression, symbols);
                    }
                }
                Some(Type::String)
            }
            ExpressionKind::BooleanLiteral(_) => Some(Type::Bool),
            ExpressionKind::TupleLiteral(elements) => {
                let expected_tuple = match expected {
                    Some(Type::Tuple(expected)) => Some(expected.as_slice()),
                    _ => None,
                };
                let arity_matches =
                    expected_tuple.is_none_or(|expected| expected.len() == elements.len());
                if let Some(expected) = expected_tuple
                    && !arity_matches
                {
                    self.error(
                        SemanticErrorKind::InvalidOperands {
                            operator: "tuple arity".into(),
                            left: Type::Tuple(expected.to_vec()),
                            right: None,
                        },
                        expression.span,
                    );
                }
                let mut types = Vec::with_capacity(elements.len());
                for (index, element) in elements.iter().enumerate() {
                    let expected_element = expected_tuple.and_then(|expected| expected.get(index));
                    if let Some(actual) =
                        self.expression_type_expected(element, symbols, expected_element)
                    {
                        if let Some(expected) = expected_element
                            && !is_assignable(expected, &actual)
                        {
                            self.error(
                                SemanticErrorKind::TypeMismatch {
                                    expected: expected.clone(),
                                    actual,
                                },
                                element.span,
                            );
                            types.push(expected.clone());
                        } else if actual == Type::Unit {
                            self.error(
                                SemanticErrorKind::InvalidOperands {
                                    operator: "tuple element".into(),
                                    left: Type::Unit,
                                    right: None,
                                },
                                element.span,
                            );
                            types.push(actual);
                        } else if let Some(expected) = expected_element {
                            types.push(expected.clone());
                        } else {
                            types.push(actual);
                        }
                    }
                }
                if !arity_matches {
                    expected.cloned()
                } else if types.len() == elements.len() {
                    Some(Type::Tuple(types))
                } else {
                    None
                }
            }
            ExpressionKind::StructLiteral { name, fields } => {
                let Some(declared_fields) = self.struct_fields.get(name).cloned() else {
                    for field in fields {
                        self.expression_type(&field.value, symbols);
                    }
                    self.error(
                        SemanticErrorKind::UnknownStruct(name.clone()),
                        expression.span,
                    );
                    return None;
                };
                let mut initialized = HashSet::new();
                for field in fields {
                    if !initialized.insert(field.name.clone()) {
                        self.error(
                            SemanticErrorKind::DuplicateStructInitializerField(field.name.clone()),
                            field.span,
                        );
                        self.expression_type(&field.value, symbols);
                        continue;
                    }
                    let Some((_, expected_type)) = declared_fields
                        .iter()
                        .find(|(declared_name, _)| declared_name == &field.name)
                    else {
                        self.error(
                            SemanticErrorKind::UnknownStructField {
                                struct_name: name.clone(),
                                field_name: field.name.clone(),
                            },
                            field.span,
                        );
                        self.expression_type(&field.value, symbols);
                        continue;
                    };
                    if let Some(actual_type) =
                        self.expression_type_expected(&field.value, symbols, Some(expected_type))
                        && !is_assignable(expected_type, &actual_type)
                    {
                        self.error(
                            SemanticErrorKind::TypeMismatch {
                                expected: expected_type.clone(),
                                actual: actual_type,
                            },
                            field.value.span,
                        );
                    }
                }
                let missing = declared_fields
                    .iter()
                    .filter(|(field_name, _)| !initialized.contains(field_name))
                    .map(|(field_name, _)| field_name.clone())
                    .collect::<Vec<_>>();
                if !missing.is_empty() {
                    self.error(
                        SemanticErrorKind::MissingStructFields(missing),
                        expression.span,
                    );
                }
                Some(Type::Struct(name.clone()))
            }
            ExpressionKind::NilLiteral => match expected {
                Some(Type::Optional(inner)) => Some(Type::Optional(inner.clone())),
                _ => {
                    self.error(SemanticErrorKind::CannotInferNil, expression.span);
                    None
                }
            },
            ExpressionKind::Try(inner) => {
                self.try_depth += 1;
                let inner_type = self.expression_type(inner, symbols);
                self.try_depth -= 1;
                match self.error_type_of_expression(inner) {
                    Some(error_type)
                        if self.current_function_throws.as_ref() == Some(&error_type)
                            || self.caught_errors.contains(&error_type) =>
                    {
                        inner_type
                    }
                    Some(error_type) => {
                        self.error(
                            SemanticErrorKind::UnhandledError(error_type),
                            expression.span,
                        );
                        inner_type
                    }
                    None => {
                        self.error(SemanticErrorKind::UnnecessaryTry, expression.span);
                        inner_type
                    }
                }
            }
            ExpressionKind::NilCoalescing { optional, fallback } => {
                let left = self.expression_type(optional, symbols);
                let right = self.expression_type(fallback, symbols);
                match (left, right.clone()) {
                    (Some(Type::Optional(inner)), Some(right)) if *inner == right => Some(right),
                    (Some(actual), _) => {
                        self.error(
                            SemanticErrorKind::InvalidOperands {
                                operator: "??".into(),
                                left: actual,
                                right,
                            },
                            expression.span,
                        );
                        None
                    }
                    _ => None,
                }
            }
            ExpressionKind::Unary { operator, operand } => {
                let operand_type = self.expression_type(operand, symbols)?;
                if *operator == UnaryOperator::Not {
                    if operand_type == Type::Bool {
                        Some(Type::Bool)
                    } else {
                        self.error(
                            SemanticErrorKind::InvalidOperands {
                                operator: unary_name(*operator).to_owned(),
                                left: operand_type,
                                right: None,
                            },
                            expression.span,
                        );
                        None
                    }
                } else if is_numeric(&operand_type) {
                    Some(operand_type)
                } else {
                    self.error(
                        SemanticErrorKind::InvalidOperands {
                            operator: unary_name(*operator).to_owned(),
                            left: operand_type,
                            right: None,
                        },
                        expression.span,
                    );
                    None
                }
            }
            ExpressionKind::Binary {
                left,
                operator,
                right,
            } => {
                let left_type = self.expression_type(left, symbols);
                let right_type = self.expression_type(right, symbols);
                match (left_type, right_type) {
                    (Some(Type::Bool), Some(Type::Bool))
                        if matches!(
                            operator,
                            BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
                        ) =>
                    {
                        Some(Type::Bool)
                    }
                    (Some(left_type), Some(right_type))
                        if left_type == right_type
                            && is_comparison(*operator)
                            && self.is_comparable_type(&left_type) =>
                    {
                        Some(Type::Bool)
                    }
                    (Some(left_type), Some(right_type))
                        if left_type == right_type
                            && is_ordering(*operator)
                            && is_numeric(&left_type) =>
                    {
                        Some(Type::Bool)
                    }
                    (Some(left_type), Some(right_type))
                        if left_type == right_type && is_numeric(&left_type) =>
                    {
                        Some(left_type)
                    }
                    (Some(left_type), Some(right_type)) => {
                        self.error(
                            SemanticErrorKind::InvalidOperands {
                                operator: binary_name(*operator).to_owned(),
                                left: left_type,
                                right: Some(right_type),
                            },
                            expression.span,
                        );
                        None
                    }
                    _ => None,
                }
            }
            ExpressionKind::ArrayLiteral(elements) => {
                let mut element_type = match expected {
                    Some(Type::Array(element)) => Some(element.as_ref().clone()),
                    _ => None,
                };
                for element in elements {
                    if let Some(actual) =
                        self.expression_type_expected(element, symbols, element_type.as_ref())
                    {
                        match &element_type {
                            Some(previous) if !is_assignable(previous, &actual) => self.error(
                                SemanticErrorKind::TypeMismatch {
                                    expected: previous.clone(),
                                    actual,
                                },
                                element.span,
                            ),
                            None => element_type = Some(actual),
                            _ => {}
                        }
                    }
                }
                if element_type.is_none() {
                    self.error(SemanticErrorKind::CannotInferArray, expression.span);
                }
                element_type.map(|element| Type::Array(Box::new(element)))
            }
            ExpressionKind::Subscript { target, index } => {
                let target_type = self.expression_type(target, symbols);
                let index_type = self.expression_type(index, symbols);
                if let Some(actual) = &index_type
                    && *actual != Type::Int
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: Type::Int,
                            actual: actual.clone(),
                        },
                        index.span,
                    );
                }
                match target_type {
                    Some(Type::Array(element)) => Some(*element),
                    Some(actual) => {
                        self.error(
                            SemanticErrorKind::InvalidOperands {
                                operator: "[]".into(),
                                left: actual,
                                right: index_type,
                            },
                            target.span,
                        );
                        None
                    }
                    None => None,
                }
            }
            ExpressionKind::MemberAccess { target, member } => {
                if let ExpressionKind::Identifier(enum_name) = &target.kind
                    && let Some(cases) = self.enum_cases.get(enum_name).cloned()
                {
                    if cases.contains(member) {
                        let payload_count = self
                            .enum_payloads
                            .get(&(enum_name.clone(), member.clone()))
                            .map_or(0, Vec::len);
                        if payload_count != 0 {
                            self.error(
                                SemanticErrorKind::EnumPayloadArity {
                                    enum_name: enum_name.clone(),
                                    case_name: member.clone(),
                                    expected: payload_count,
                                    actual: 0,
                                },
                                expression.span,
                            );
                            None
                        } else {
                            Some(Type::Enum(enum_name.clone()))
                        }
                    } else {
                        self.error(
                            SemanticErrorKind::UnknownEnumCase {
                                enum_name: enum_name.clone(),
                                case_name: member.clone(),
                            },
                            expression.span,
                        );
                        None
                    }
                } else {
                    match self.expression_type(target, symbols) {
                        Some(Type::Array(_)) if member == "count" => Some(Type::Int),
                        Some(Type::Tuple(elements)) => member
                            .parse::<usize>()
                            .ok()
                            .and_then(|index| elements.get(index).cloned())
                            .or_else(|| {
                                self.error(
                                    SemanticErrorKind::InvalidOperands {
                                        operator: format!(".{member}"),
                                        left: Type::Tuple(elements),
                                        right: None,
                                    },
                                    expression.span,
                                );
                                None
                            }),
                        Some(Type::Struct(name)) => self
                            .struct_fields
                            .get(&name)
                            .and_then(|fields| {
                                fields
                                    .iter()
                                    .find(|(field_name, _)| field_name == member)
                                    .map(|(_, field_type)| field_type.clone())
                            })
                            .or_else(|| {
                                self.error(
                                    SemanticErrorKind::UnknownStructField {
                                        struct_name: name,
                                        field_name: member.clone(),
                                    },
                                    expression.span,
                                );
                                None
                            }),
                        Some(Type::TypeParameter(name)) => {
                            self.protocol_property_type(&name, member, expression.span)
                        }
                        Some(actual) => {
                            self.error(
                                SemanticErrorKind::InvalidOperands {
                                    operator: format!(".{member}"),
                                    left: actual,
                                    right: None,
                                },
                                expression.span,
                            );
                            None
                        }
                        None => None,
                    }
                }
            }
            ExpressionKind::Call { callee, arguments } => {
                self.call_type(callee, arguments, None, None, expression.span, symbols)
            }
            ExpressionKind::LabeledCall { callee, arguments } => {
                let labels = arguments
                    .iter()
                    .map(|argument| argument.label.clone())
                    .collect::<Vec<_>>();
                let label_spans = arguments
                    .iter()
                    .map(|argument| argument.span)
                    .collect::<Vec<_>>();
                let values = arguments
                    .iter()
                    .map(|argument| argument.value.clone())
                    .collect::<Vec<_>>();
                self.call_type(
                    callee,
                    &values,
                    Some(&labels),
                    Some(&label_spans),
                    expression.span,
                    symbols,
                )
            }
        };

        if let Some(type_) = &result {
            self.expression_types.insert(expression.span, type_.clone());
        }
        result
    }

    fn call_type(
        &mut self,
        callee: &Expression,
        arguments: &[Expression],
        argument_labels: Option<&[Option<String>]>,
        argument_label_spans: Option<&[Span]>,
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        let name = match &callee.kind {
            ExpressionKind::Identifier(name) => Some(name.as_str()),
            _ => None,
        };
        let signature = name.and_then(|name| self.signatures.get(name)).cloned();
        let actual_labels = argument_labels
            .map(<[Option<String>]>::to_vec)
            .unwrap_or_else(|| vec![None; arguments.len()]);
        if let Some(signature) = &signature {
            for (index, argument) in arguments.iter().enumerate() {
                let expected = signature.argument_labels.get(index).cloned().flatten();
                let actual = actual_labels.get(index).cloned().flatten();
                if expected != actual {
                    self.error(
                        SemanticErrorKind::ArgumentLabel {
                            function: name.unwrap_or_default().to_owned(),
                            index,
                            expected,
                            actual,
                        },
                        argument_label_spans
                            .and_then(|spans| spans.get(index).copied())
                            .unwrap_or(argument.span),
                    );
                }
            }
        } else if argument_labels.is_some() {
            for (index, actual) in actual_labels.iter().enumerate() {
                if let Some(actual) = actual {
                    self.error(
                        SemanticErrorKind::ArgumentLabel {
                            function: name.unwrap_or("call target").to_owned(),
                            index,
                            expected: None,
                            actual: Some(actual.clone()),
                        },
                        argument_label_spans
                            .and_then(|spans| spans.get(index).copied())
                            .unwrap_or(call_span),
                    );
                }
            }
        }
        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && let ExpressionKind::Identifier(enum_name) = &target.kind
            && self.enum_cases.contains_key(enum_name)
        {
            return self
                .enum_case_constructor_type(enum_name, member, arguments, call_span, symbols);
        }

        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && member == "checkedAt"
            && let Some(Type::Array(element_type)) = self.expression_type(target, symbols)
        {
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: "Array.checkedAt".to_owned(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(self.result_enum_type(*element_type, Type::BoundsError));
            }
            if let Some(actual) = self.expression_type(&arguments[0], symbols)
                && actual != Type::Int
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Int,
                        actual,
                    },
                    arguments[0].span,
                );
            }
            return Some(self.result_enum_type(*element_type, Type::BoundsError));
        }

        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && member == "append"
            && let Some(Type::Array(element_type)) = self.expression_type(target, symbols)
        {
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: "Array.append".to_owned(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(Type::Unit);
            }

            let actual =
                self.expression_type_expected(&arguments[0], symbols, Some(element_type.as_ref()));
            if let Some(actual) = actual
                && !is_assignable(element_type.as_ref(), &actual)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: *element_type,
                        actual,
                    },
                    arguments[0].span,
                );
            }

            let ExpressionKind::Identifier(root_name) = &target.kind else {
                self.error(SemanticErrorKind::InvalidAssignmentTarget, target.span);
                return Some(Type::Unit);
            };
            if symbols
                .get(root_name)
                .is_some_and(|binding| !binding.mutable)
            {
                self.error(
                    SemanticErrorKind::ImmutableAssignment(root_name.clone()),
                    target.span,
                );
            }
            return Some(Type::Unit);
        }

        if let ExpressionKind::MemberAccess { target, member } = &callee.kind
            && matches!(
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
            )
        {
            let receiver_type = self.expression_type(target, symbols);
            if arguments.len() != 1 {
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: format!("Int.{member}"),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                return Some(Type::Int);
            }
            let argument_type = self.expression_type(&arguments[0], symbols);
            if receiver_type
                .as_ref()
                .is_some_and(|type_| *type_ != Type::Int)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Int,
                        actual: receiver_type.expect("checked receiver type exists"),
                    },
                    target.span,
                );
            }
            if argument_type
                .as_ref()
                .is_some_and(|type_| *type_ != Type::Int)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: Type::Int,
                        actual: argument_type.expect("checked argument type exists"),
                    },
                    arguments[0].span,
                );
            }
            return if member.starts_with("checked") {
                Some(self.result_enum_type(Type::Int, Type::Enum("ArithmeticError".to_owned())))
            } else {
                Some(Type::Int)
            };
        }

        let ExpressionKind::Identifier(name) = &callee.kind else {
            self.expression_type(callee, symbols);
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(SemanticErrorKind::NotCallable, callee.span);
            return None;
        };

        if symbols.contains_key(name) {
            if symbols
                .get(name)
                .is_some_and(|binding| binding.type_.is_some())
            {
                self.error(SemanticErrorKind::NotCallable, callee.span);
            }
            return None;
        }

        if name == "print" && !self.signatures.contains_key(name) {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            if arguments.len() != 1 {
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: name.clone(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
            }
            return Some(Type::Unit);
        }

        if matches!(name.as_str(), "Int" | "Float" | "Float64")
            && !self.signatures.contains_key(name)
        {
            if arguments.len() != 1 {
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: name.clone(),
                        expected: 1,
                        actual: arguments.len(),
                    },
                    call_span,
                );
                for argument in arguments {
                    self.expression_type(argument, symbols);
                }
                return None;
            }

            let argument_type = self.expression_type(&arguments[0], symbols)?;
            let result = match (name.as_str(), argument_type) {
                ("Int", Type::Float64) => {
                    if self.try_depth == 0 {
                        self.error(SemanticErrorKind::MissingTry, call_span);
                    }
                    Type::Int
                }
                ("Float" | "Float64", Type::Int) => Type::Float64,
                ("Int", Type::Int) => Type::Int,
                ("Float" | "Float64", Type::Float64) => Type::Float64,
                (_, actual) => {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: if name == "Int" {
                                Type::Float64
                            } else {
                                Type::Int
                            },
                            actual,
                        },
                        arguments[0].span,
                    );
                    return None;
                }
            };
            return Some(result);
        }

        let Some(signature) = self.signatures.get(name).cloned() else {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(
                SemanticErrorKind::UnknownFunction(name.clone()),
                callee.span,
            );
            return None;
        };

        if !signature.type_parameters.is_empty() {
            if arguments.len() != signature.parameter_types.len() {
                self.error(
                    SemanticErrorKind::ArgumentCount {
                        function: name.clone(),
                        expected: signature.parameter_types.len(),
                        actual: arguments.len(),
                    },
                    call_span,
                );
            }
            let mut actual_types = Vec::with_capacity(arguments.len());
            for argument in arguments {
                actual_types.push(if requires_generic_type_context(argument) {
                    None
                } else {
                    self.expression_type(argument, symbols)
                });
            }
            let mut substitutions = HashMap::new();
            for ((argument, expected), actual) in arguments
                .iter()
                .zip(&signature.parameter_types)
                .zip(actual_types.iter().cloned())
            {
                let (Some(expected), Some(actual)) = (expected, actual) else {
                    continue;
                };
                if !infer_type_arguments(expected, &actual, &mut substitutions) {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: substitute_type(expected, &substitutions),
                            actual,
                        },
                        argument.span,
                    );
                }
            }
            for parameter in &signature.type_parameters {
                if !substitutions.contains_key(parameter) {
                    self.error(
                        SemanticErrorKind::CannotInferTypeParameter(parameter.clone()),
                        call_span,
                    );
                }
            }
            for (index, (argument, expected)) in
                arguments.iter().zip(&signature.parameter_types).enumerate()
            {
                let Some(expected) = expected else {
                    continue;
                };
                let expected = substitute_type(expected, &substitutions);
                if actual_types[index].is_none() && requires_generic_type_context(argument) {
                    actual_types[index] =
                        self.expression_type_expected(argument, symbols, Some(&expected));
                }
                if let Some(actual) = &actual_types[index]
                    && !is_assignable(&expected, actual)
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected,
                            actual: actual.clone(),
                        },
                        argument.span,
                    );
                }
            }

            for (parameter, protocols) in &signature.protocol_constraints {
                if let Some(actual) = substitutions.get(parameter) {
                    for protocol in protocols {
                        if !self.type_conforms_to_protocol(actual, protocol) {
                            self.error(
                                SemanticErrorKind::TypeDoesNotConform {
                                    type_: actual.clone(),
                                    protocol: protocol.clone(),
                                },
                                call_span,
                            );
                        }
                    }
                }
            }

            let type_arguments = signature
                .type_parameters
                .iter()
                .filter_map(|parameter| substitutions.get(parameter).cloned())
                .collect::<Vec<_>>();
            if self.current_function_is_generic {
                self.generic_call_templates.insert(
                    (self.current_function_name.clone(), call_span),
                    GenericCallTarget {
                        function_name: name.clone(),
                        type_arguments,
                    },
                );
            } else if type_arguments.iter().any(contains_type_parameter) {
                self.error(
                    SemanticErrorKind::CannotInferTypeParameter(
                        signature
                            .type_parameters
                            .iter()
                            .find(|parameter| {
                                substitutions
                                    .get(*parameter)
                                    .is_some_and(contains_type_parameter)
                            })
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    call_span,
                );
            } else {
                let specialized_name = self.register_generic_instance(name, type_arguments);
                self.generic_call_targets
                    .insert(call_span, specialized_name);
            }

            let return_type = signature
                .return_type
                .as_ref()
                .map(|type_| substitute_type(type_, &substitutions));
            if signature.throws_type.is_some() && self.try_depth == 0 {
                self.error(SemanticErrorKind::MissingTry, call_span);
            }
            return if (signature.has_return_annotation || signature.infer_return_type)
                && return_type.is_none()
            {
                None
            } else {
                Some(return_type.unwrap_or(Type::Unit))
            };
        }

        if arguments.len() != signature.parameter_types.len() {
            self.error(
                SemanticErrorKind::ArgumentCount {
                    function: name.clone(),
                    expected: signature.parameter_types.len(),
                    actual: arguments.len(),
                },
                call_span,
            );
        }

        for (argument, expected) in arguments.iter().zip(&signature.parameter_types) {
            let actual = self.expression_type_expected(argument, symbols, expected.as_ref());
            if let (Some(expected), Some(actual)) = (expected, actual)
                && !is_assignable(expected, &actual)
            {
                self.error(
                    SemanticErrorKind::TypeMismatch {
                        expected: expected.clone(),
                        actual,
                    },
                    argument.span,
                );
            }
        }

        if signature.throws_type.is_some() && self.try_depth == 0 {
            self.error(SemanticErrorKind::MissingTry, call_span);
        }

        if (signature.has_return_annotation || signature.infer_return_type)
            && signature.return_type.is_none()
        {
            None
        } else {
            Some(signature.return_type.unwrap_or(Type::Unit))
        }
    }

    fn enum_case_constructor_type(
        &mut self,
        enum_name: &str,
        case_name: &str,
        arguments: &[Expression],
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        let cases = self.enum_cases.get(enum_name)?;
        if !cases.iter().any(|declared| declared == case_name) {
            for argument in arguments {
                self.expression_type(argument, symbols);
            }
            self.error(
                SemanticErrorKind::UnknownEnumCase {
                    enum_name: enum_name.to_owned(),
                    case_name: case_name.to_owned(),
                },
                call_span,
            );
            return None;
        }
        let payload_types = self
            .enum_payloads
            .get(&(enum_name.to_owned(), case_name.to_owned()))
            .cloned()
            .unwrap_or_default();
        if payload_types.len() != arguments.len() {
            self.error(
                SemanticErrorKind::EnumPayloadArity {
                    enum_name: enum_name.to_owned(),
                    case_name: case_name.to_owned(),
                    expected: payload_types.len(),
                    actual: arguments.len(),
                },
                call_span,
            );
        }
        for (index, argument) in arguments.iter().enumerate() {
            if let Some(expected) = payload_types.get(index) {
                if let Some(actual) =
                    self.expression_type_expected(argument, symbols, Some(expected))
                    && !is_assignable(expected, &actual)
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: expected.clone(),
                            actual,
                        },
                        argument.span,
                    );
                }
            } else {
                self.expression_type(argument, symbols);
            }
        }
        Some(Type::Enum(enum_name.to_owned()))
    }

    fn is_comparable_type(&self, type_: &Type) -> bool {
        self.is_comparable_type_with_seen(type_, &mut HashSet::new())
    }

    fn is_comparable_type_with_seen(&self, type_: &Type, seen: &mut HashSet<String>) -> bool {
        match type_ {
            Type::TypeParameter(name) => self.current_equatable_parameters.contains(name),
            Type::Optional(inner) => self.is_comparable_type_with_seen(inner, seen),
            Type::Enum(name) => {
                if !seen.insert(name.clone()) {
                    return false;
                }
                let comparable = self.enum_cases.get(name).is_some_and(|cases| {
                    cases.iter().all(|case| {
                        self.enum_payloads
                            .get(&(name.clone(), case.clone()))
                            .is_some_and(|payloads| {
                                payloads
                                    .iter()
                                    .all(|payload| self.is_comparable_type_with_seen(payload, seen))
                            })
                    })
                });
                seen.remove(name);
                comparable
            }
            Type::Struct(name) => {
                if !seen.insert(name.clone()) {
                    return false;
                }
                let comparable = self.struct_fields.get(name).is_some_and(|fields| {
                    fields
                        .iter()
                        .all(|(_, field_type)| self.is_comparable_type_with_seen(field_type, seen))
                });
                seen.remove(name);
                comparable
            }
            _ => is_comparable(type_),
        }
    }

    fn type_conforms_to_protocol(&self, type_: &Type, protocol: &str) -> bool {
        match protocol {
            "Equatable" => match type_ {
                Type::Optional(inner) => self.type_conforms_to_protocol(inner, protocol),
                Type::TypeParameter(name) => self.current_equatable_parameters.contains(name),
                Type::Struct(name) | Type::Enum(name) => self.equatable_types.contains(name),
                _ => is_comparable(type_),
            },
            _ => match type_ {
                Type::TypeParameter(name) => self
                    .current_protocol_constraints
                    .get(name)
                    .is_some_and(|constraints| constraints.iter().any(|item| item == protocol)),
                Type::Struct(name) | Type::Enum(name) => self
                    .protocol_conformances
                    .contains(&(name.clone(), protocol.to_owned())),
                _ => false,
            },
        }
    }

    fn protocol_property_type(
        &mut self,
        type_parameter: &str,
        property: &str,
        span: Span,
    ) -> Option<Type> {
        let candidates = self
            .current_protocol_constraints
            .get(type_parameter)
            .into_iter()
            .flatten()
            .filter_map(|protocol| {
                self.protocol_properties
                    .get(protocol)
                    .and_then(|properties| {
                        properties
                            .iter()
                            .find(|(name, _)| name == property)
                            .map(|(_, type_)| type_.clone())
                    })
            })
            .collect::<Vec<_>>();

        let Some(type_) = candidates.first().cloned() else {
            self.error(
                SemanticErrorKind::UnknownProtocolProperty {
                    type_parameter: type_parameter.to_owned(),
                    property: property.to_owned(),
                },
                span,
            );
            return None;
        };
        if candidates.iter().any(|candidate| candidate != &type_) {
            self.error(
                SemanticErrorKind::ConflictingProtocolProperty(property.to_owned()),
                span,
            );
            return None;
        }
        Some(type_)
    }

    fn register_generic_instance(
        &mut self,
        function_name: &str,
        type_arguments: Vec<Type>,
    ) -> String {
        if let Some(instance) = self.generic_instances.iter().find(|instance| {
            instance.function_name == function_name && instance.type_arguments == type_arguments
        }) {
            return instance.specialized_name.clone();
        }
        let specialized_name = format!("{function_name}$ashe${}", self.generic_instances.len());
        self.generic_instances.push(GenericInstance {
            function_name: function_name.to_owned(),
            specialized_name: specialized_name.clone(),
            type_arguments,
        });
        specialized_name
    }

    fn expand_generic_instances(&mut self) {
        let mut pending = Vec::new();
        for instance in self.generic_instances.iter().cloned() {
            let path = vec![GenericExpansionPathEntry {
                function_name: instance.function_name.clone(),
                type_arguments: instance.type_arguments.clone(),
            }];
            pending.push((instance, path));
        }
        let mut expanded = HashSet::new();
        let mut next = 0;

        while next < pending.len() && self.errors.is_empty() {
            let (instance, path) = pending[next].clone();
            next += 1;
            let key = (
                instance.function_name.clone(),
                instance.type_arguments.clone(),
            );
            if !expanded.insert(key.clone()) {
                continue;
            }

            let Some(function) = self
                .program
                .functions
                .iter()
                .find(|function| function.name == instance.function_name)
            else {
                continue;
            };
            let substitutions = function
                .type_parameters
                .iter()
                .map(|parameter| parameter.name.clone())
                .zip(instance.type_arguments.iter().cloned())
                .collect::<HashMap<_, _>>();
            let current_type_parameters = function
                .type_parameters
                .iter()
                .map(|parameter| parameter.name.clone())
                .collect::<HashSet<_>>();
            let mut call_sites = self
                .generic_call_templates
                .iter()
                .filter(|((caller, _), _)| caller == &instance.function_name)
                .map(|((_, span), target)| (*span, target.clone()))
                .collect::<Vec<_>>();
            call_sites.sort_unstable_by_key(|(span, _)| (span.start, span.end));

            for (span, target) in call_sites {
                let type_arguments = target
                    .type_arguments
                    .iter()
                    .map(|type_| substitute_type(type_, &substitutions))
                    .collect::<Vec<_>>();
                if let Some(parameter) = type_arguments.iter().find_map(first_type_parameter_name) {
                    self.error(SemanticErrorKind::CannotInferTypeParameter(parameter), span);
                    break;
                }

                let Some(signature) = self.signatures.get(&target.function_name).cloned() else {
                    continue;
                };
                if signature.type_parameters.len() != type_arguments.len() {
                    continue;
                }
                let recursive_call_depends_on_caller = target
                    .type_arguments
                    .iter()
                    .any(|type_| contains_named_type_parameter(type_, &current_type_parameters));
                let previous_arguments_grow = recursive_call_depends_on_caller
                    && path.iter().any(|ancestor| {
                        ancestor.function_name == target.function_name
                            && ancestor.type_arguments != type_arguments
                            && type_arguments_embed(&ancestor.type_arguments, &type_arguments)
                    });
                if previous_arguments_grow {
                    self.error(
                        SemanticErrorKind::RecursiveGenericInstantiation(
                            target.function_name.clone(),
                        ),
                        span,
                    );
                    break;
                }

                let specialized_name =
                    self.register_generic_instance(&target.function_name, type_arguments.clone());
                self.specialized_generic_call_targets.insert(
                    (instance.specialized_name.clone(), span),
                    specialized_name.clone(),
                );
                let next_key = (target.function_name.clone(), type_arguments.clone());
                if !expanded.contains(&next_key) {
                    let specialized = self
                        .generic_instances
                        .iter()
                        .find(|candidate| candidate.specialized_name == specialized_name)
                        .expect("registered generic instance exists")
                        .clone();
                    let mut next_path = path.clone();
                    next_path.push(GenericExpansionPathEntry {
                        function_name: target.function_name.clone(),
                        type_arguments: type_arguments.clone(),
                    });
                    pending.push((specialized, next_path));
                }
            }
        }
    }

    fn error_type_of_expression(&self, expression: &Expression) -> Option<Type> {
        match &expression.kind {
            ExpressionKind::Try(inner) => self.error_type_of_expression(inner),
            ExpressionKind::Call { callee, arguments } => {
                if let ExpressionKind::Identifier(name) = &callee.kind
                    && name == "Int"
                    && arguments.first().is_some_and(|argument| {
                        self.expression_types.get(&argument.span) == Some(&Type::Float64)
                    })
                {
                    return Some(Type::ConversionError);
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
        }
    }

    fn resolve_type(&mut self, type_name: &TypeName) -> Option<Type> {
        let type_ = match &type_name.kind {
            TypeNameKind::Tuple(elements) => elements
                .iter()
                .map(|element| self.resolve_type(element))
                .collect::<Option<Vec<_>>>()
                .map(Type::Tuple),
            TypeNameKind::Named { name, arguments } => {
                let type_ = match name.as_str() {
                    _ if arguments.is_empty() && self.current_type_parameters.contains(name) => {
                        Some(Type::TypeParameter(name.clone()))
                    }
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
                        let success = self.resolve_type(&arguments[0]);
                        let failure = self.resolve_type(&arguments[1]);
                        match (success, failure) {
                            (Some(success), Some(failure)) => {
                                Some(self.result_enum_type(success, failure))
                            }
                            _ => None,
                        }
                    }
                    "Array" if arguments.len() == 1 => self
                        .resolve_type(&arguments[0])
                        .map(|inner| Type::Array(Box::new(inner))),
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

    fn result_enum_type(&mut self, success: Type, failure: Type) -> Type {
        let key = (success.clone(), failure.clone());
        if let Some(name) = self.result_enum_names.get(&key) {
            return Type::Enum(name.clone());
        }

        let name = format!("__AsheResult{}", self.result_enum_names.len());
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

    fn error(&mut self, kind: SemanticErrorKind, span: Span) {
        let prefix = &self.source[..span.start];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .map_or(1, |last_line| last_line.chars().count() + 1);
        self.errors.push(SemanticError {
            kind,
            span,
            line,
            column,
        });
    }
}

#[derive(Clone, Copy)]
enum ConstIntError {
    Overflow(Span),
    DivisionByZero(Span),
}

fn const_integer_value(
    expression: &Expression,
    symbols: &HashMap<String, LocalBinding>,
) -> Result<Option<i128>, ConstIntError> {
    match &expression.kind {
        ExpressionKind::Try(expression) => const_integer_value(expression, symbols),
        ExpressionKind::IntegerLiteral(value) => {
            let value = value
                .parse::<i128>()
                .map_err(|_| ConstIntError::Overflow(expression.span))?;
            if fits_int(value) {
                Ok(Some(value))
            } else {
                Err(ConstIntError::Overflow(expression.span))
            }
        }
        ExpressionKind::Identifier(name) => Ok(symbols.get(name).and_then(|binding| {
            (binding.type_ == Some(Type::Int))
                .then_some(binding.constant_integer)
                .flatten()
        })),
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
                    const_integer_value(operand, symbols)?
                }
            } else {
                const_integer_value(operand, symbols)?
            };
            let Some(value) = value else {
                return Ok(None);
            };
            let value = match operator {
                UnaryOperator::Positive => value,
                UnaryOperator::Negative => value
                    .checked_neg()
                    .ok_or(ConstIntError::Overflow(expression.span))?,
                UnaryOperator::Not => return Ok(None),
            };
            if fits_int(value) {
                Ok(Some(value))
            } else {
                Err(ConstIntError::Overflow(expression.span))
            }
        }
        ExpressionKind::Binary {
            left,
            operator,
            right,
        } => {
            let Some(left) = const_integer_value(left, symbols)? else {
                return Ok(None);
            };
            let Some(right) = const_integer_value(right, symbols)? else {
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
                BinaryOperator::Add => left.checked_add(right),
                BinaryOperator::Subtract => left.checked_sub(right),
                BinaryOperator::Multiply => left.checked_mul(right),
                BinaryOperator::Divide if right == 0 => {
                    return Err(ConstIntError::DivisionByZero(expression.span));
                }
                BinaryOperator::Divide => left.checked_div(right),
            }
            .ok_or(ConstIntError::Overflow(expression.span))?;
            if fits_int(value) {
                Ok(Some(value))
            } else {
                Err(ConstIntError::Overflow(expression.span))
            }
        }
        _ => Ok(None),
    }
}

fn fits_int(value: i128) -> bool {
    (i64::MIN as i128..=i64::MAX as i128).contains(&value)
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

fn clear_mutable_constants(symbols: &mut HashMap<String, LocalBinding>) {
    for binding in symbols.values_mut().filter(|binding| binding.mutable) {
        binding.constant_integer = None;
    }
}

fn is_numeric(type_: &Type) -> bool {
    matches!(type_, Type::Int | Type::Float64)
}

fn is_comparison(operator: BinaryOperator) -> bool {
    matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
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
        Type::Int | Type::Float64 | Type::Bool | Type::Char | Type::String | Type::Enum(_)
    )
}

fn block_definitely_returns(block: &ashe_ast::Block) -> bool {
    block.statements.iter().any(statement_definitely_returns)
}

fn statement_definitely_returns(statement: &Statement) -> bool {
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
        } => block_definitely_returns(then_block) && block_definitely_returns(else_block),
        Statement::DoCatch {
            body, catch_body, ..
        } => block_definitely_returns(body) && block_definitely_returns(catch_body),
        Statement::DoWhile { body, .. } => block_definitely_returns(body),
        Statement::Switch { cases, .. } => {
            !cases.is_empty()
                && cases
                    .iter()
                    .all(|case| block_definitely_returns(&case.body))
        }
        Statement::Binding(_)
        | Statement::Assignment(_)
        | Statement::If { .. }
        | Statement::IfLet { .. }
        | Statement::While { .. }
        | Statement::ForInRange { .. }
        | Statement::ForInCollection { .. }
        | Statement::Break { .. }
        | Statement::Continue { .. }
        | Statement::Expression(_) => false,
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
        BinaryOperator::Add => "+",
        BinaryOperator::Subtract => "-",
        BinaryOperator::Multiply => "*",
        BinaryOperator::Divide => "/",
    }
}

#[cfg(test)]
mod tests {
    use ashe_ast::{ExpressionKind, Statement};
    use ashe_parser::parse;

    use super::{SemanticErrorKind, Type, analyze};

    fn analyze_source(source: &str) -> Result<super::Analysis, Vec<super::SemanticError>> {
        let program = parse(source).expect("test source should parse");
        analyze(source, &program)
    }

    #[test]
    fn checks_and_infers_the_initial_program() {
        let source = "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\(language)!\")\n    print(version)\n}";
        let program = parse(source).expect("sample should parse");
        let analysis = analyze(source, &program).expect("sample should type check");
        let Statement::Binding(language) = &program.functions[0].body.statements[0] else {
            panic!("expected language binding");
        };
        assert_eq!(analysis.type_of(&language.initializer), Some(Type::String));
    }

    #[test]
    fn checks_file_level_type_aliases_as_transparent_types() {
        let source = "typealias UserKey = Key typealias Key = Int typealias Keys = Array<UserKey> typealias MaybeKey = UserKey? typealias KeyLabel = (UserKey, String) struct User { key: UserKey } fn identity(value: UserKey) -> UserKey { return value } fn select(value: MaybeKey) -> Key { return value otherwise 0 } fn main() { const user = User(key: identity(42)) const keys: Keys = [user.key] const label: KeyLabel = (user.key, \"id\") const same: UserKey = keys[0] print(select(nil)) print(label.1) print(same) }";
        let program = parse(source).expect("type alias program should parse");
        let analysis =
            analyze(source, &program).expect("type aliases should resolve transparently");
        assert_eq!(analysis.type_aliases.get("UserKey"), Some(&Type::Int));
        assert_eq!(
            analysis.type_aliases.get("Keys"),
            Some(&Type::Array(Box::new(Type::Int)))
        );
        assert_eq!(
            analysis.type_aliases.get("MaybeKey"),
            Some(&Type::Optional(Box::new(Type::Int)))
        );
        assert_eq!(
            analysis.type_aliases.get("KeyLabel"),
            Some(&Type::Tuple(vec![Type::Int, Type::String]))
        );
    }

    #[test]
    fn rejects_recursive_and_duplicate_type_aliases() {
        for source in [
            "typealias Loop = Loop fn main() {}",
            "typealias Left = Right typealias Right = Left fn main() {}",
        ] {
            let errors = analyze_source(source).expect_err("recursive aliases should be rejected");
            assert!(
                errors.iter().any(|error| {
                    matches!(error.kind, SemanticErrorKind::RecursiveTypeAlias(_))
                })
            );
        }

        for source in [
            "typealias Value = Int typealias Value = String fn main() {}",
            "typealias Int = String fn main() {}",
            "struct User { id: Int } typealias User = Int fn main() {}",
            "protocol Identifiable {} typealias Identifiable = Int fn main() {}",
        ] {
            let errors =
                analyze_source(source).expect_err("duplicate type names should be rejected");
            assert!(
                errors.iter().any(|error| {
                    matches!(error.kind, SemanticErrorKind::DuplicateTypeAlias(_))
                })
            );
        }
    }

    #[test]
    fn infers_expression_body_return_types_through_forward_and_generic_calls() {
        let source = "fn forward(value: Int) = later(value) fn later(value: Int) = value fn identity<T>(value: T) = value fn wrapped<U>(value: U) = identity(value) fn main() { const number: Int = forward(4) const text: String = wrapped(\"Ashe\") print(number) print(text) }";
        let analysis = analyze_source(source).expect("expression body types should infer");
        assert_eq!(
            analysis.inferred_function_returns.get("forward"),
            Some(&Type::Int)
        );
        assert_eq!(
            analysis.inferred_function_returns.get("identity"),
            Some(&Type::TypeParameter("T".into()))
        );
        assert_eq!(
            analysis.inferred_function_returns.get("wrapped"),
            Some(&Type::TypeParameter("U".into()))
        );
        assert_eq!(analysis.generic_instances.len(), 2);
    }

    #[test]
    fn requires_annotations_when_expression_return_type_cannot_be_inferred() {
        let errors = analyze_source("fn unresolved() = unresolved() fn main() {}")
            .expect_err("recursive inference must be diagnosed");
        assert!(errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::CannotInferReturnType(name) if name == "unresolved"
        )));

        let errors = analyze_source("fn value() = missing fn main() {}")
            .expect_err("unknown names should retain their direct diagnostic");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
        );
        assert!(
            !errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::CannotInferReturnType(_)))
        );

        let errors =
            analyze_source("fn main() = 1").expect_err("the entry point cannot return a value");
        assert!(errors.iter().any(|error| matches!(
            &error.kind,
            SemanticErrorKind::InvalidEntryPoint(reason) if *reason == "`main` must not return a value"
        )));

        let errors = analyze_source("fn value() { return 1 } fn main() {}")
            .expect_err("block bodies retain explicit return annotation requirements");
        assert!(
            errors
                .iter()
                .any(|error| error.kind == SemanticErrorKind::ReturnTypeRequired)
        );
    }

    #[test]
    fn infers_and_records_concrete_generic_function_instances() {
        let source = "fn identity<T>(value: T) -> T { return value } fn main() { const first: Int = identity(42) const second: Int = identity(7) const text: String = identity(\"Ashe\") print(first) print(second) print(text) }";
        let analysis = analyze_source(source).expect("generic calls should type check");
        assert_eq!(analysis.generic_instances.len(), 2);
        assert_eq!(
            analysis.generic_instances[0].type_arguments,
            vec![Type::Int]
        );
        assert_eq!(
            analysis.generic_instances[1].type_arguments,
            vec![Type::String]
        );
        assert!(
            analysis
                .generic_call_targets
                .values()
                .any(|name| { name == &analysis.generic_instances[0].specialized_name })
        );
    }

    #[test]
    fn checks_equatable_constraints_in_generic_bodies_and_calls() {
        let source = "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn alsoSame<U: Equatable>(left: U, right: U) -> Bool { return same(left, right) } fn main() { const scalar = alsoSame(1, 2) const text = same(\"a\", \"b\") }";
        let analysis = analyze_source(source)
            .expect("Equatable-constrained generic functions should specialize");
        assert_eq!(analysis.generic_instances.len(), 3);

        let errors = analyze_source(
            "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() { const result = same([1], [1]) }",
        )
        .expect_err("arrays do not currently support equality");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
                if protocol == "Equatable"
        )));

        let errors = analyze_source(
            "fn same<T: Printable>(left: T, right: T) -> Bool { return true } fn main() {}",
        )
        .expect_err("unknown protocol constraints must not be silently accepted");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::UnsupportedTypeParameterConstraint(ref name)
                if name == "Printable"
        )));
    }

    #[test]
    fn requires_explicit_equatable_conformance_for_user_types_in_generics() {
        analyze_source(
            "struct Point: Equatable { x: Int } fn same<T: Equatable>(a: T, b: T) -> Bool { return a == b } fn main() { const result = same(Point(x: 1), Point(x: 1)) }",
        )
        .expect("an explicitly Equatable struct should satisfy a generic constraint");

        let errors = analyze_source(
            "struct Point { x: Int } fn same<T: Equatable>(a: T, b: T) -> Bool { return a == b } fn main() { const result = same(Point(x: 1), Point(x: 1)) }",
        )
        .expect_err("structural equality alone must not imply protocol conformance");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform {
                type_: Type::Struct(ref name),
                ref protocol,
            } if name == "Point" && protocol == "Equatable"
        )));

        let errors = analyze_source("struct Box: Equatable { value: Array<Int> } fn main() {}")
            .expect_err("a type with a non-comparable field cannot conform to Equatable");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform {
                type_: Type::Struct(ref name),
                ref protocol,
            } if name == "Box" && protocol == "Equatable"
        )));
    }

    #[test]
    fn checks_user_defined_marker_protocol_conformance_and_generic_constraints() {
        analyze_source(
            "protocol PacketMarker {} struct Message: PacketMarker { text: String } fn forward<T: PacketMarker>(value: T) -> T { return value } fn nested<U: PacketMarker>(value: U) -> U { return forward(value) } fn main() { const message = nested(Message(text: \"ok\")) }",
        )
        .expect("declared marker protocol should constrain generic functions");

        let errors = analyze_source(
            "protocol PacketMarker {} struct Message { text: String } fn forward<T: PacketMarker>(value: T) -> T { return value } fn main() { const message = forward(Message(text: \"ok\")) }",
        )
        .expect_err("nominal types must explicitly conform to marker protocols");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
                if protocol == "PacketMarker"
        )));

        let errors =
            analyze_source("protocol PacketMarker {} protocol PacketMarker {} fn main() {}")
                .expect_err("protocol declarations must be unique");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::DuplicateProtocolDeclaration(ref name) if name == "PacketMarker"
        )));
    }

    #[test]
    fn checks_every_constraint_in_a_protocol_composition() {
        analyze_source(
            "protocol Marker {} struct Point: Equatable, Marker { x: Int } fn same<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn forward<U: Equatable & Marker>(left: U, right: U) -> Bool { return same(left, right) } fn main() { const result = forward(Point(x: 1), Point(x: 1)) }",
        )
        .expect("a type satisfying every composed constraint should be accepted");

        let errors = analyze_source(
            "protocol Marker {} struct Point: Equatable { x: Int } fn accept<T: Equatable & Marker>(value: T) -> T { return value } fn main() { const value = accept(Point(x: 1)) }",
        )
        .expect_err("missing one composed conformance must be rejected");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
                if protocol == "Marker"
        )));

        let errors = analyze_source(
            "protocol Marker {} fn same<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn onlyEquatable<U: Equatable>(value: U) -> Bool { return same(value, value) } fn main() {}",
        )
        .expect_err("a generic caller must carry every callee constraint");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
                if protocol == "Marker"
        )));

        let errors = analyze_source(
            "protocol Marker {} fn accept<T: Marker & Marker>(value: T) -> T { return value } fn main() {}",
        )
        .expect_err("duplicate constraints must be rejected");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::DuplicateProtocolConstraint(ref name) if name == "Marker"
        )));
    }

    #[test]
    fn checks_protocol_property_requirements_and_generic_reads() {
        analyze_source(
            "protocol Identifiable { var id: Int { get } } struct User: Identifiable { id: Int } fn getID<T: Identifiable>(value: T) -> Int { return value.id } fn main() { const id = getID(User(id: 7)) }",
        )
        .expect("matching stored fields should satisfy get-only protocol requirements");

        for source in [
            "protocol Identifiable { var id: Int { get } } struct User: Identifiable { name: String } fn main() {}",
            "protocol Identifiable { var id: Int { get } } enum User: Identifiable { case empty } fn main() {}",
        ] {
            let errors = analyze_source(source)
                .expect_err("missing protocol properties must reject conformance");
            assert!(errors.iter().any(|error| matches!(
                error.kind,
                SemanticErrorKind::TypeDoesNotConform { ref protocol, .. }
                    if protocol == "Identifiable"
            )));
        }

        let errors = analyze_source(
            "protocol Identifiable { var id: Int { get } } fn getID<T: Identifiable>(value: T) -> String { return value.id } fn main() {}",
        )
        .expect_err("generic property reads must preserve the required type");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeMismatch {
                expected: Type::String,
                actual: Type::Int
            }
        )));

        let errors = analyze_source(
            "protocol Identifiable { var id: Int { get } } fn read<T: Identifiable>(value: T) -> Int { return value.name } fn main() {}",
        )
        .expect_err("generic code cannot read an undeclared protocol property");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::UnknownProtocolProperty { ref property, .. }
                if property == "name"
        )));

        let errors = analyze_source(
            "protocol Left { var value: Int { get } } protocol Right { var value: String { get } } fn read<T: Left & Right>(item: T) -> Int { return item.value } fn main() {}",
        )
        .expect_err("composed protocols cannot require conflicting property types");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::ConflictingProtocolProperty(ref property) if property == "value"
        )));

        let errors = analyze_source(
            "protocol Identifiable { var id: Int { get } var id: Int { get } } fn main() {}",
        )
        .expect_err("a protocol cannot repeat a property requirement");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::DuplicateProtocolProperty(ref property) if property == "id"
        )));
    }

    #[test]
    fn rejects_ambiguous_or_incompatible_generic_arguments() {
        let ambiguous =
            analyze_source("fn make<T>() -> T { return nil } fn main() { const value = make() }")
                .expect_err("unused generic type parameter cannot be inferred");
        assert!(ambiguous.iter().any(|error| {
            error.kind == SemanticErrorKind::CannotInferTypeParameter("T".into())
        }));

        let incompatible = analyze_source(
            "fn same<T>(left: T, right: T) -> T { return left } fn main() { const value = same(1, \"two\") }",
        )
        .expect_err("one type parameter cannot infer two different types");
        assert!(
            incompatible
                .iter()
                .any(|error| { matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }) })
        );

        let nested = analyze_source(
            "fn identity<T>(value: T) -> T { return value } fn wrap<U>(value: U) -> U { return identity(value) } fn main() { const value = wrap(42) }",
        )
        .expect("generic calls should expand through concrete instantiations");
        assert_eq!(nested.generic_instances.len(), 2);
        let wrapper = nested
            .generic_instances
            .iter()
            .find(|instance| instance.function_name == "wrap")
            .expect("wrapper specialization exists");
        let identity = nested
            .generic_instances
            .iter()
            .find(|instance| instance.function_name == "identity")
            .expect("nested identity specialization exists");
        assert_eq!(
            nested.specialized_generic_call_targets.values().next(),
            Some(&identity.specialized_name)
        );
        assert_ne!(wrapper.specialized_name, identity.specialized_name);

        let repeated =
            analyze_source("fn repeat<T>(value: T) { repeat(value) } fn main() { repeat(1) }")
                .expect("same-type recursive specialization is finite");
        assert_eq!(repeated.generic_instances.len(), 1);
        assert_eq!(
            repeated.specialized_generic_call_targets.values().next(),
            Some(&repeated.generic_instances[0].specialized_name)
        );

        let finite_change =
            analyze_source("fn reset<T>(value: T) { reset(0) } fn main() { reset(\"start\") }")
                .expect("a type-changing recursion that reaches a fixed type is finite");
        assert_eq!(finite_change.generic_instances.len(), 2);
        assert_eq!(
            finite_change
                .generic_instances
                .iter()
                .map(|instance| instance.type_arguments.clone())
                .collect::<Vec<_>>(),
            [vec![Type::String], vec![Type::Int]]
        );

        let finite_aggregate_change =
            analyze_source("fn fixed<T>(value: T) { fixed([0]) } fn main() { fixed(1) }")
                .expect("constant aggregate recursion reaches a finite specialization");
        assert_eq!(finite_aggregate_change.generic_instances.len(), 2);

        let changing =
            analyze_source(
                "fn grow<T>(value: T) { advance(value) } fn advance<U>(value: U) { grow((value, 0)) } fn main() { grow(1) }",
            )
            .expect_err("mutual type-growing recursion cannot be monomorphized finitely");
        assert!(changing.iter().any(|error| {
            error.kind == SemanticErrorKind::RecursiveGenericInstantiation("grow".into())
        }));
    }

    #[test]
    fn expands_nested_generic_calls_deterministically_in_source_order() {
        let source = "fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn wrap<U>(value: U) -> U { const first = identity(value) const second = pair(first, 0) return identity(second.0) } fn main() { print(wrap(\"Ashe\")) }";
        let first = analyze_source(source).expect("generic call graph should specialize");
        let second = analyze_source(source).expect("repeated analysis should specialize");

        assert_eq!(first.generic_instances, second.generic_instances);
        assert_eq!(first.generic_instances.len(), 3);
        assert_eq!(
            first
                .generic_instances
                .iter()
                .map(|instance| instance.function_name.as_str())
                .collect::<Vec<_>>(),
            ["wrap", "identity", "pair"]
        );
    }

    #[test]
    fn checks_struct_fields_initialization_and_member_types() {
        let source = "struct Point { x: Int, y: Int } struct Box { point: Point } fn echo(point: Point) -> Point { return point } fn main() { const point = Point(y: 2, x: 1) const copied = echo(point) const x: Int = copied.x var mutablePoint = Point(x: 3, y: 4) mutablePoint.x = 5 var box = Box(point: mutablePoint) box.point.y = 6 }";
        let program = parse(source).expect("struct program should parse");
        let analysis = analyze(source, &program).expect("struct program should type check");
        let Statement::Binding(point) = &program.functions[1].body.statements[0] else {
            panic!("expected point binding");
        };
        assert_eq!(
            analysis.type_of(&point.initializer),
            Some(Type::Struct("Point".into()))
        );
        let Statement::Binding(copied) = &program.functions[1].body.statements[1] else {
            panic!("expected returned struct binding");
        };
        let Statement::Binding(x) = &program.functions[1].body.statements[2] else {
            panic!("expected field binding");
        };
        assert_eq!(
            analysis.type_of(&copied.initializer),
            Some(Type::Struct("Point".into()))
        );
        assert_eq!(analysis.type_of(&x.initializer), Some(Type::Int));
    }

    #[test]
    fn compares_structs_when_all_fields_are_comparable() {
        analyze_source(
            "enum Direction { case north case south } struct Point { x: Int, label: String } struct Place { point: Point, direction: Direction } fn main() { const a = Place(point: Point(x: 1, label: \"home\"), direction: Direction.north) const b = a == a }",
        )
        .expect("comparable fields and nested structs should support equality");

        let errors = analyze_source(
            "struct Box { values: Array<Int> } fn main() { const a = Box(values: [1]) const same = a == a }",
        )
        .expect_err("a struct with a non-comparable field must remain non-comparable");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );

        analyze_source(
            "enum Outcome { case success(String, Int) case failure(Int) } fn main() { const first = Outcome.success(\"ok\", 1) const second = Outcome.failure(1) const same = first == first const different = first != second }",
        )
        .expect("enums with comparable payloads should support equality");

        let errors = analyze_source(
            "enum Batch { case values(Array<Int>) case empty } fn main() { const first = Batch.values([1]) const same = first == first }",
        )
        .expect_err("enum payloads must all be comparable before equality is allowed");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );

        analyze_source(
            "fn main() { const first: Int? = nil const second: Int? = 1 const same: Int? = 1 const equal = first == first const samePayload = second == same }",
        )
        .expect("optionals of comparable values should support equality");

        let errors = analyze_source(
            "fn main() { const first: Array<Int>? = nil const second: Array<Int>? = nil const equal = first == second }",
        )
        .expect_err("optionals of non-comparable values must remain non-comparable");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );
    }

    #[test]
    fn enforces_mutable_roots_for_aggregate_member_assignments() {
        let cases = [
            (
                "struct Point { x: Int } fn main() { const point = Point(x: 1) point.x = 2 }",
                SemanticErrorKind::ImmutableAssignment("point".into()),
            ),
            (
                "struct Point { x: Int } fn change(point: Point) { point.x = 2 } fn main() {}",
                SemanticErrorKind::ImmutableAssignment("point".into()),
            ),
            (
                "struct Point { x: Int } fn main() { var point = Point(x: 1) point.x = true }",
                SemanticErrorKind::TypeMismatch {
                    expected: Type::Int,
                    actual: Type::Bool,
                },
            ),
            (
                "fn main() { var values = [1] values.count = 2 }",
                SemanticErrorKind::InvalidAssignmentTarget,
            ),
            (
                "fn main() { const pair = (1, 2) pair.0 = 3 }",
                SemanticErrorKind::ImmutableAssignment("pair".into()),
            ),
            (
                "fn change(pair: (Int, Int)) { pair.0 = 3 } fn main() {}",
                SemanticErrorKind::ImmutableAssignment("pair".into()),
            ),
            (
                "fn main() { var pair = (1, 2) pair.0 = true }",
                SemanticErrorKind::TypeMismatch {
                    expected: Type::Int,
                    actual: Type::Bool,
                },
            ),
            (
                "struct Point { x: Int } fn main() { Point(x: 1).x = 2 }",
                SemanticErrorKind::InvalidAssignmentTarget,
            ),
        ];
        for (source, expected) in cases {
            let errors = analyze_source(source).expect_err("invalid assignment should fail");
            assert!(
                errors.iter().any(|error| error.kind == expected),
                "{source}"
            );
        }
    }

    #[test]
    fn checks_tuple_member_assignment_types_and_nested_aggregate_paths() {
        analyze_source(
            "struct Point { x: Int } struct Box { point: Point, pair: (Int, Int) } fn main() { var pair = ((1, 2), 3) pair.0.1 = 4 var box = Box(point: Point(x: 5), pair: (6, 7)) box.pair.0 = 8 var values = (box, Point(x: 9)) values.0.point.x = 10 values.1.x = 11 }",
        )
        .expect("tuple and struct paths rooted in mutable bindings should type check");
    }

    #[test]
    fn tuple_patterns_bind_mutability_and_suppress_cascading_inference_errors() {
        analyze_source(
            "fn main() { var (left, (middle, right)) = (1, (2, 3)) left = 4 middle = 5 right = 6 print((left, (middle, right))) }",
        )
        .expect("all names in a mutable tuple pattern should be mutable");

        let errors = analyze_source("fn main() { const (left, right) = nil print(left) }")
            .expect_err("nil needs an explicit optional type");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].kind, SemanticErrorKind::CannotInferNil);
    }

    #[test]
    fn rejects_invalid_struct_definitions_and_initializers() {
        let cases = [
            (
                "struct Point { x: Int, x: Int } fn main() {}",
                SemanticErrorKind::DuplicateStructField("x".into()),
            ),
            (
                "struct Point { x: Int } fn main() { const p = Point(x: 1, x: 2) }",
                SemanticErrorKind::DuplicateStructInitializerField("x".into()),
            ),
            (
                "struct Point { x: Int, y: Int } fn main() { const p = Point(x: 1) }",
                SemanticErrorKind::MissingStructFields(vec!["y".into()]),
            ),
            (
                "struct Point { x: Int } fn main() { const p = Point(z: 1) }",
                SemanticErrorKind::UnknownStructField {
                    struct_name: "Point".into(),
                    field_name: "z".into(),
                },
            ),
            (
                "struct Point { x: Int } fn main() { const p = Point(x: true) }",
                SemanticErrorKind::TypeMismatch {
                    expected: Type::Int,
                    actual: Type::Bool,
                },
            ),
            (
                "struct Node { next: Node? } fn main() {}",
                SemanticErrorKind::RecursiveStruct("Node".into()),
            ),
            (
                "struct Point { x: Int } struct Point { y: Int } fn main() {}",
                SemanticErrorKind::DuplicateStruct("Point".into()),
            ),
        ];
        for (source, expected) in cases {
            let errors = analyze_source(source).expect_err("invalid struct should fail");
            assert!(
                errors.iter().any(|error| error.kind == expected),
                "{source}"
            );
        }
    }

    #[test]
    fn checks_function_arguments_and_return_types() {
        let source = "fn add(left: Int, right: Int) -> Int { return left + right }\nfn main() { const sum = add(1, 2) print(sum) }";
        let program = parse(source).expect("program should parse");
        let analysis = analyze(source, &program).expect("program should type check");
        let Statement::Binding(sum) = &program.functions[1].body.statements[0] else {
            panic!("expected sum binding in do block");
        };
        assert_eq!(analysis.type_of(&sum.initializer), Some(Type::Int));
    }

    #[test]
    fn diagnoses_constant_integer_overflow_and_tracks_const_values() {
        let source = format!(
            "fn main() {{ const limit = {} const overflow = limit + 1 }}",
            i64::MAX
        );
        let errors = analyze_source(&source).expect_err("constant addition should overflow");
        assert_eq!(
            errors
                .iter()
                .filter(|error| error.kind == SemanticErrorKind::IntegerOverflow)
                .count(),
            1
        );
    }

    #[test]
    fn checks_literal_and_operation_overflow_but_accepts_int_min() {
        let literal = format!("fn main() {{ const tooLarge = {} }}", i64::MAX as i128 + 1);
        let errors = analyze_source(&literal).expect_err("literal does not fit Int");
        assert!(
            errors
                .iter()
                .any(|error| { error.kind == SemanticErrorKind::IntegerOverflow })
        );

        let multiplication = format!("fn main() {{ const product = {} * 2 }}", i64::MAX);
        let errors = analyze_source(&multiplication).expect_err("constant product should overflow");
        assert!(
            errors
                .iter()
                .any(|error| { error.kind == SemanticErrorKind::IntegerOverflow })
        );

        for (source, operation) in [
            (
                "fn main() { const minimum = -9223372036854775808 const underflow = minimum - 1 }",
                "constant subtraction",
            ),
            (
                "fn main() { const minimum = -9223372036854775808 const overflow = -minimum }",
                "constant unary negation",
            ),
        ] {
            let errors = analyze_source(source).expect_err(operation);
            assert!(
                errors
                    .iter()
                    .any(|error| error.kind == SemanticErrorKind::IntegerOverflow),
                "{operation} should report integer overflow: {errors:?}"
            );
        }

        let minimum = format!(
            "fn main() {{ const minimum: Int = -{} }}",
            i64::MAX as i128 + 1
        );
        analyze_source(&minimum).expect("the minimum signed Int value is valid");
    }

    #[test]
    fn invalidates_mutable_constant_facts_after_assignments_and_branches() {
        let assigned = format!(
            "fn main() {{ var value = {} value = 0 const next = value + 1 }}",
            i64::MAX
        );
        analyze_source(&assigned).expect("assignment updates the tracked value");

        let branched = format!(
            "fn main() {{ var value = {} if true {{ value = 0 }} const next = value + 1 }}",
            i64::MAX
        );
        analyze_source(&branched).expect("branch mutation invalidates the old value");
    }

    #[test]
    fn ordinary_dynamic_integer_arithmetic_needs_no_error_annotation() {
        analyze_source("fn increment(value: Int) -> Int { return value + 1 } fn main() {}")
            .expect("ordinary arithmetic traps safely without `try` or `throws`");

        let unhandled = analyze_source(
            "fn increment(value: Int) throws OverflowError -> Int { return try value + 1 } fn main() {}",
        )
        .expect_err("ordinary arithmetic cannot be made throwing with `try`");
        assert!(
            unhandled
                .iter()
                .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
        );
    }

    #[test]
    fn checks_user_enum_errors_for_throw_propagation_and_catch() {
        analyze_source(
            "enum Failure { case invalid(Int) } fn fail() throws Failure -> Int { throw Failure.invalid(42) } fn relay() throws Failure -> Int { return try fail() } fn main() { do { const value = try relay() print(value) } catch error { print(error) } }",
        )
        .expect("enum errors should be thrown, propagated, and caught by type");

        let mismatch = analyze_source(
            "enum First { case failed } enum Second { case failed } fn fail() throws First { throw Second.failed } fn main() {}",
        )
        .expect_err("a function cannot throw an undeclared error type");
        assert!(mismatch.iter().any(|error| {
            error.kind == SemanticErrorKind::UnhandledError(Type::Enum("Second".into()))
        }));

        let non_enum = analyze_source(
            "fn fail() throws BoundsError { throw \"not an error enum\" } fn main() {}",
        )
        .expect_err("only enum values are valid user-thrown errors");
        assert!(
            non_enum.iter().any(|error| {
                error.kind == SemanticErrorKind::UnsupportedThrownType(Type::String)
            })
        );

        let leaked_catch = analyze_source(
            "fn fail() throws DivisionError -> Int { return try (1 / 0) } fn main() { do { const value = try fail() } catch error {} const value = try fail() }",
        )
        .expect_err("a catch must not handle errors outside its block");
        assert!(
            leaked_catch.iter().any(|error| {
                error.kind == SemanticErrorKind::UnhandledError(Type::DivisionError)
            })
        );
    }

    #[test]
    fn rejects_unnecessary_try_and_errors_in_the_entry_point_signature() {
        let unnecessary = analyze_source("fn main() { const value = try 1 }")
            .expect_err("try should mark a fallible expression");
        assert!(
            unnecessary
                .iter()
                .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
        );

        let throwing_main = analyze_source("fn main() throws OverflowError {}")
            .expect_err("main cannot propagate errors");
        assert!(throwing_main.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::InvalidEntryPoint("`main` cannot throw errors")
        )));

        let unsupported = analyze_source("fn operation() throws String {} fn main() {}")
            .expect_err("the first runtime slice supports only its built-in errors");
        assert!(
            unsupported.iter().any(|error| {
                error.kind == SemanticErrorKind::UnsupportedThrownType(Type::String)
            })
        );
    }

    #[test]
    fn numeric_conversions_require_try_for_float_to_int() {
        let missing_try = analyze_source(
            "fn toInt(value: Float64) throws ConversionError -> Int { return Int(value) } fn main() {}",
        )
        .expect_err("Float64-to-Int conversion can fail");
        assert!(
            missing_try
                .iter()
                .any(|error| error.kind == SemanticErrorKind::MissingTry)
        );

        analyze_source(
            "fn toInt(value: Float64) throws ConversionError -> Int { return try Int(value) } fn main() { do { const result = try toInt(2.0) } catch error { print(error) } }",
        )
        .expect("conversion errors can be declared, propagated, and caught");

        analyze_source(
            "fn asFloat(value: Int) -> Float { return Float(value) } fn main() { const value: Float64 = Float(0.5) }",
        )
        .expect("Float is a constructor alias for Float64");
    }

    #[test]
    fn integer_division_traps_by_default_and_reports_constant_failures() {
        let division_try = analyze_source(
            "fn divide(left: Int, right: Int) throws DivisionError -> Int { return try left / right } fn main() {}",
        )
        .expect_err("ordinary division cannot be made throwing with `try`");
        assert!(
            division_try
                .iter()
                .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
        );

        analyze_source(
            "fn divide(left: Int, right: Int) -> Int { return left / right } fn main() {}",
        )
        .expect("ordinary division traps safely without `try` or `throws`");

        let wrong_error = analyze_source(
            "fn divide(left: Int, right: Int) throws OverflowError -> Int { return try left / right } fn main() {}",
        )
        .expect_err("division error cannot be propagated as overflow error");
        assert!(
            wrong_error
                .iter()
                .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
        );

        let zero = analyze_source("fn main() { const result = 1 / 0 }")
            .expect_err("constant division by zero is a compile-time error");
        assert!(
            zero.iter()
                .any(|error| { error.kind == SemanticErrorKind::IntegerDivisionByZero })
        );

        let overflow = analyze_source("fn main() { const result = -9223372036854775808 / -1 }")
            .expect_err("constant division overflow is a compile-time error");
        assert!(
            overflow
                .iter()
                .any(|error| error.kind == SemanticErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn type_checks_interpolation_expressions() {
        let errors = analyze_source(r#"fn main() { print("Hello, \(missing)!") }"#)
            .expect_err("unknown names inside interpolation must be checked");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::UnknownName(ref name) if name == "missing"
        )));
    }

    #[test]
    fn requires_the_confirmed_main_entry_point_shape() {
        let missing = analyze_source("fn helper() {}").expect_err("main is required");
        assert!(
            missing
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::MissingEntryPoint))
        );

        let parameterized =
            analyze_source("fn main(value: Int) {}").expect_err("main cannot take parameters");
        assert!(parameterized.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::InvalidEntryPoint("`main` must not declare parameters")
        )));

        let returning = analyze_source("fn main() -> Int { return 0 }")
            .expect_err("main cannot return a value");
        assert!(returning.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::InvalidEntryPoint("`main` must not declare a return type")
        )));
    }

    #[test]
    fn checks_optional_binding_coalescing_and_control_flow_scopes() {
        let source = "fn main() { const maybe: String? = nil const label = maybe ?? \"guest\" const wordLabel = maybe otherwise \"guest\" if const name = maybe { print(name) } else { print(label) } while false { const local = 1 } }";
        let program = parse(source).expect("program parses");
        analyze(source, &program).expect("optionals and control flow type check");
    }

    #[test]
    fn allows_safe_wrapping_from_a_value_to_its_optional_type() {
        let source = "fn accept(value: Int?) -> Int? { var current: Int? = 1 current = 2 return 3 } fn main() { const maybe: Int? = accept(4) }";
        let program = parse(source).expect("program parses");
        analyze(source, &program).expect("safe optional injection is accepted");
    }

    #[test]
    fn rejects_non_bool_conditions_and_non_optional_if_let_values() {
        let errors = analyze_source("fn main() { if 1 { } if const name = true { } }")
            .expect_err("invalid conditions");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeMismatch {
                expected: Type::Bool,
                ..
            }
        )));
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::ExpectedOptional))
        );
    }

    #[test]
    fn limits_optional_binding_name_to_true_branch() {
        let errors = analyze_source("fn main() { const maybe: String? = nil if const value = maybe { print(value) } print(value) }").expect_err("binding should be scoped to branch");
        assert!(errors.iter().any(
            |error| matches!(error.kind, SemanticErrorKind::UnknownName(ref name) if name == "value")
        ));
    }

    #[test]
    fn locates_a_missing_return_value_at_the_return_statement() {
        let source = "fn value() -> Int {\n  return\n}\nfn main() {}";
        let errors = analyze_source(source).expect_err("return requires a value");
        let error = errors
            .iter()
            .find(|error| matches!(error.kind, SemanticErrorKind::MissingReturnValue))
            .expect("missing value diagnostic");
        assert_eq!((error.line, error.column), (2, 3));
    }

    #[test]
    fn accepts_functions_that_return_from_every_if_branch() {
        analyze_source(
            "fn describe(value: Int) -> String { if value > 0 { return \"positive\" } else { return \"zero or negative\" } } fn main() {}",
        )
        .expect("both if branches return a value");

        analyze_source(
            "fn unwrap(value: String?) -> String { if const text = value { return text } else { return \"missing\" } } fn main() {}",
        )
        .expect("both optional binding branches return a value");
    }

    #[test]
    fn requires_returns_on_every_path_and_does_not_assume_loops_run() {
        for source in [
            "fn value(flag: Bool) -> Int { if flag { return 1 } } fn main() {}",
            "fn value() -> Int { while true { return 1 } } fn main() {}",
        ] {
            let errors = analyze_source(source).expect_err("a path can fall through");
            assert!(
                errors
                    .iter()
                    .any(|error| { error.kind == SemanticErrorKind::MissingReturn })
            );
        }
    }

    #[test]
    fn avoids_cascading_unknown_name_errors_after_an_unknown_type() {
        let errors = analyze_source("fn main() { const value: Custom = 1 print(value) }")
            .expect_err("unknown type should fail");
        assert_eq!(errors.len(), 1);
        assert!(matches!(errors[0].kind, SemanticErrorKind::UnknownType(_)));
    }

    #[test]
    fn diagnoses_calls_on_local_values_as_not_callable() {
        let errors = analyze_source("fn main() { const value = 1 value() }")
            .expect_err("integer value is not callable");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::NotCallable))
        );
        assert!(
            !errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::UnknownFunction(_)))
        );
    }

    #[test]
    fn checks_call_arity_and_argument_types() {
        let errors = analyze_source(
            "fn take(value: Int) -> Int { return value }\nfn main() { take() take(\"wrong\") }",
        )
        .expect_err("wrong calls should fail");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::ArgumentCount { .. }))
        );
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeMismatch {
                expected: Type::Int,
                actual: Type::String
            }
        )));
    }

    #[test]
    fn checks_mixed_argument_labels_before_generic_type_inference() {
        let valid = "fn same<T: Equatable>(lhs left: T, _ right: T) -> Bool { return left == right } fn main() { print(same(lhs: 1, 1)) }";
        analyze_source(valid).expect("labeled generic calls should infer types");

        let invalid = "fn same<T: Equatable>(lhs left: T, rhs right: T) -> Bool { return left == right } fn main() { print(same(1, rhs: 1)) }";
        let errors = analyze_source(invalid).expect_err("required label should be diagnosed");
        let label_error = errors
            .iter()
            .find(|error| matches!(error.kind, SemanticErrorKind::ArgumentLabel { .. }))
            .expect("missing argument label diagnostic");
        assert!(matches!(
            label_error.kind,
            SemanticErrorKind::ArgumentLabel {
                index: 0,
                expected: Some(ref expected),
                actual: None,
                ..
            } if expected == "lhs"
        ));
        assert_eq!(label_error.column, invalid.find("same(1").unwrap() + 6);

        let out_of_order = "fn place(from source: Int, to destination: Int) {} fn main() { place(to: 1, from: 2) }";
        let errors =
            analyze_source(out_of_order).expect_err("labels must follow declaration order");
        assert_eq!(
            errors
                .iter()
                .filter(|error| matches!(error.kind, SemanticErrorKind::ArgumentLabel { .. }))
                .count(),
            2
        );

        let unexpected = analyze_source("fn show(value: Int) {} fn main() { show(named: 1) }")
            .expect_err("unlabeled parameters reject external labels");
        assert!(unexpected.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::ArgumentLabel {
                expected: None,
                actual: Some(ref actual),
                ..
            } if actual == "named"
        )));
    }

    #[test]
    fn requires_value_return_for_annotated_functions() {
        let errors = analyze_source("fn value() -> Int { const result = 1 }\nfn main() {}")
            .expect_err("annotated function has no return");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::MissingReturn))
        );
    }

    #[test]
    fn validates_assignment_mutability_and_type() {
        let source = "fn main() { const fixed = 1 var attempts = 0 attempts = attempts + 1 fixed = 2 attempts = \"bad\" missing = 3 }";
        let errors = analyze_source(source).expect_err("invalid assignments should fail");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::ImmutableAssignment(_)))
        );
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeMismatch {
                expected: Type::Int,
                actual: Type::String
            }
        )));
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
        );
    }

    #[test]
    fn reports_unknown_names_and_type_mismatches() {
        let source = "fn main() { const value: Int = \"no\" print(missing) }";
        let errors = analyze_source(source).expect_err("invalid program should fail");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }))
        );
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::UnknownName(_)))
        );
        assert!(errors.iter().all(|error| error.line == 1));
    }

    #[test]
    fn enforces_numeric_operand_types_and_return_annotations() {
        let errors = analyze_source("fn bad() { return 1 }\nfn main() { const value = true + 2 }")
            .expect_err("invalid returns and operands should fail");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::ReturnTypeRequired))
        );
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );
    }

    #[test]
    fn does_not_confuse_literal_values_with_expression_nodes() {
        let source = "fn main() { const value = 7 }";
        let program = parse(source).expect("program should parse");
        let analysis = analyze(source, &program).expect("program should type check");
        let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
            panic!("expected binding");
        };
        assert!(matches!(
            binding.initializer.kind,
            ExpressionKind::IntegerLiteral(_)
        ));
        assert_eq!(analysis.type_of(&binding.initializer), Some(Type::Int));
    }

    #[test]
    fn checks_array_elements_access_without_catchable_bounds_errors() {
        let source = "fn read(values: Array<Int>, index: Int) -> Int { return values[index] } fn main() { const values: Array<Int> = [10, 20] print(values.count) print(read(values, 1)) }";
        analyze_source(source).expect("ordinary array access should type check without `try`");

        analyze_source("fn main() { const values = [10] const result = values.checkedAt(4) }")
            .expect("checked access returns Result without throws or try");

        for source in [
            "fn main() { const values = [1, true] }",
            "fn main() { const values = [] }",
            "fn main() { const values = [1] print(values[true]) }",
        ] {
            let errors = analyze_source(source).expect_err("invalid array use should fail");
            assert!(!errors.is_empty());
        }
        analyze_source("fn main() { const values = [1] print(values[0]) }")
            .expect("ordinary array access must not require try");

        let unnecessary_try =
            analyze_source("fn main() { const values = [1] const result = try values[0] }")
                .expect_err("ordinary subscripting cannot be made recoverable with `try`");
        assert!(
            unnecessary_try
                .iter()
                .any(|error| error.kind == SemanticErrorKind::UnnecessaryTry)
        );
    }

    #[test]
    fn checks_array_append_types_and_mutable_roots() {
        analyze_source(
            "fn main() { var values: Array<Int> = [] values.append(1) values.append(2) }",
        )
        .expect("append should accept matching values on a mutable array root");

        for (source, expected) in [
            (
                "fn main() { const values = [1] values.append(2) }",
                SemanticErrorKind::ImmutableAssignment("values".into()),
            ),
            (
                "fn main() { var values = [1] values.append(true) }",
                SemanticErrorKind::TypeMismatch {
                    expected: Type::Int,
                    actual: Type::Bool,
                },
            ),
            (
                "fn change(values: Array<Int>) { values.append(2) } fn main() {}",
                SemanticErrorKind::ImmutableAssignment("values".into()),
            ),
            (
                "fn main() { var values = [1] values.append() }",
                SemanticErrorKind::ArgumentCount {
                    function: "Array.append".into(),
                    expected: 1,
                    actual: 0,
                },
            ),
        ] {
            let errors = analyze_source(source).expect_err("invalid append should be rejected");
            assert!(
                errors.iter().any(|error| error.kind == expected),
                "expected {expected:?} in {errors:?}"
            );
        }
    }

    #[test]
    fn allows_array_values_to_escape_stack_frames_in_return_types() {
        analyze_source(
            "enum Packet { case values(Array<Int>) } fn values() -> Array<Int> { return [1] } fn forward() -> Array<Int> { return values() } fn grouped() -> (String, Array<Int>, Packet) { return (\"ok\", forward(), Packet.values(values())) } fn identity<T>(value: T) -> T { return value } fn generic() -> Array<Int> { return identity(values()) } fn main() { const direct = values() const tuple = grouped() const genericValue = generic() }",
        )
        .expect("heap-backed arrays may be returned directly or in compound types");
    }

    #[test]
    fn comparisons_are_bool_and_reject_incompatible_operands() {
        analyze_source(
            "fn main() { if 1 + 2 * 3 >= 7 { print(\"ok\") } if \"same\" == \"same\" { print(true) } if 'a' != 'b' { print(true) } }",
        )
        .expect("supported comparisons should type check");
        let errors = analyze_source("fn main() { const invalid = true < false }")
            .expect_err("ordering bools should be rejected");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
        );
    }

    #[test]
    fn logical_operators_require_bool_operands() {
        analyze_source("fn main() { const result = true && !false || 1 < 2 const wordResult = true && !false or 1 < 2 }")
            .expect("logical operators should compose Bool expressions");

        for source in [
            "fn main() { const result = true && 1 }",
            "fn main() { const result = true or 1 }",
            "fn main() { const result = !1 }",
            "fn main() { const maybe: Bool? = nil const result = maybe or false }",
        ] {
            let errors = analyze_source(source).expect_err("logical operators require Bool");
            assert!(
                errors
                    .iter()
                    .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
            );
        }
    }

    #[test]
    fn nil_coalescing_accepts_otherwise_and_requires_an_optional_left_operand() {
        analyze_source(
            "fn main() { const maybe: Int? = nil const value = maybe otherwise 1 const alsoValue = maybe ?? 2 }",
        )
        .expect("both nil-coalescing spellings should type check");

        for source in [
            "fn main() { const value = 1 otherwise 2 }",
            "fn main() { const maybe: Int? = nil const value = maybe otherwise false }",
        ] {
            let errors = analyze_source(source).expect_err("invalid coalescing operands");
            assert!(
                errors
                    .iter()
                    .any(|error| matches!(error.kind, SemanticErrorKind::InvalidOperands { .. }))
            );
        }
    }

    #[test]
    fn types_parenthesized_comparison_operands_in_logical_expressions() {
        let source = "fn main() { const result = (1 < 2) && (2 < 3) || false }";
        let program = parse(source).expect("logical expression should parse");
        let analysis = analyze(source, &program).expect("logical expression should type check");
        let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
            panic!("expected binding");
        };
        let ExpressionKind::Binary { left, .. } = &binding.initializer.kind else {
            panic!("expected top-level logical expression");
        };
        let ExpressionKind::Binary { left, .. } = &left.kind else {
            panic!("expected conjunction");
        };
        assert_eq!(analysis.type_of(left), Some(Type::Bool));
    }

    #[test]
    fn range_loop_variables_are_immutable_and_scoped() {
        analyze_source("fn main() { for index in 0..<3 { print(index) } }")
            .expect("Int range loop should type check");
        let reassigned = analyze_source("fn main() { for index in 0..<3 { index = 4 } }")
            .expect_err("range loop variable should be immutable");
        assert!(reassigned.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::ImmutableAssignment(ref name) if name == "index"
        )));
        let escaped = analyze_source("fn main() { for index in 0..<1 {} print(index) }")
            .expect_err("loop variable must not escape its body");
        assert!(escaped.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::UnknownName(ref name) if name == "index"
        )));
        let invalid = analyze_source("fn main() { for index in 0.0..<2 {} }")
            .expect_err("range endpoints must be Int");
        assert!(invalid.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeMismatch {
                expected: Type::Int,
                ..
            }
        )));
    }

    #[test]
    fn collection_loop_variables_are_typed_immutable_and_scoped() {
        analyze_source("fn main() { const values = [1, 2] for value in values { print(value) } }")
            .expect("array elements should be available in the loop body");
        analyze_source("fn main() { for character in \"é🙂\" { print(character) } }")
            .expect("string iteration should expose Char values in the loop body");

        for (source, expected) in [
            (
                "fn main() { const values = [1] for value in values { value = 2 } }",
                SemanticErrorKind::ImmutableAssignment("value".into()),
            ),
            (
                "fn main() { for character in \"A\" { character = 'B' } }",
                SemanticErrorKind::ImmutableAssignment("character".into()),
            ),
            (
                "fn main() { for value in 1 { print(value) } }",
                SemanticErrorKind::ForInRequiresIterable(Type::Int),
            ),
            (
                "fn main() { const values = [1] for value in values { print(value) } print(value) }",
                SemanticErrorKind::UnknownName("value".into()),
            ),
            (
                "fn main() { for character in \"A\" { print(character) } print(character) }",
                SemanticErrorKind::UnknownName("character".into()),
            ),
        ] {
            let errors =
                analyze_source(source).expect_err("invalid collection iteration should fail");
            assert!(
                errors.iter().any(|error| error.kind == expected),
                "expected {expected:?} in {errors:?}"
            );
        }
    }

    #[test]
    fn loop_control_is_scoped_to_enclosing_loops() {
        analyze_source(
            "fn main() { while true { for index in 0..<3 { if index == 1 { continue } break } } }",
        )
        .expect("break and continue should be allowed inside loops");
        let errors = analyze_source("fn main() { break continue }")
            .expect_err("loop control outside a loop should fail");
        assert_eq!(
            errors
                .iter()
                .filter(|error| matches!(error.kind, SemanticErrorKind::LoopControlOutsideLoop(_)))
                .count(),
            2
        );
    }

    #[test]
    fn do_while_checks_its_condition_after_the_body() {
        analyze_source("fn main() { do { continue } while true }")
            .expect("do-while should accept a Bool condition and loop control");
        let errors = analyze_source("fn main() { do {} while 1 }")
            .expect_err("do-while condition must be Bool");
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::TypeMismatch {
                expected: Type::Bool,
                actual: Type::Int
            }
        )));
    }

    #[test]
    fn checks_enum_construction_and_switch_exhaustiveness() {
        analyze_source("enum Direction { case north case south } fn direction() -> Direction { switch Direction.north { case .north { return Direction.south } case .south { return Direction.north } } } fn main() { const selected: Direction = Direction.north switch selected { case .north {} case .south {} } }")
            .expect("valid exhaustive enum switches should type check");

        let missing = analyze_source("enum Direction { case north case south } fn main() { switch Direction.north { case .north {} } }")
            .expect_err("switch must cover each enum case");
        assert!(missing.iter().any(|error| matches!(error.kind, SemanticErrorKind::MissingSwitchCases(ref cases) if cases == &["south"])), "{missing:?}");

        let duplicate = analyze_source("enum Direction { case north case south } fn main() { switch Direction.north { case .north {} case .north {} case .south {} } }")
            .expect_err("duplicate branches should be rejected");
        assert!(duplicate.iter().any(|error| matches!(error.kind, SemanticErrorKind::DuplicateSwitchCase(ref name) if name == "north")));

        let wrong_type = analyze_source("fn main() { switch 1 { case .north {} } }")
            .expect_err("switch should require enum values");
        assert!(
            wrong_type.iter().any(|error| matches!(
                error.kind,
                SemanticErrorKind::SwitchRequiresEnum(Type::Int)
            ))
        );

        let unknown_case = analyze_source(
            "enum Direction { case north } fn main() { const direction = Direction.west }",
        )
        .expect_err("enum construction should reject unknown cases");
        assert!(unknown_case.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::UnknownEnumCase { ref enum_name, ref case_name }
                if enum_name == "Direction" && case_name == "west"
        )));

        let duplicate_declaration =
            analyze_source("enum Direction { case north case north } fn main() {}")
                .expect_err("duplicate enum cases should be rejected");
        assert!(duplicate_declaration.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::DuplicateEnumCase(ref name) if name == "north"
        )));
    }

    #[test]
    fn checks_associated_enum_payload_types_bindings_and_layout() {
        analyze_source(
            "enum Outcome { case success(String) case failed(Int) case idle } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case .failed(code) { print(code) } case .idle {} } }",
        )
        .expect("payload values and switch bindings should type check");

        let wrong_type = analyze_source(
            "enum Outcome { case success(String) } fn main() { const result = Outcome.success(1) }",
        )
        .expect_err("payload types should be checked");
        assert!(
            wrong_type
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }))
        );

        let wrong_arity = analyze_source(
            "enum Outcome { case success(String, Int) } fn main() { const result = Outcome.success(\"ok\") }",
        )
        .expect_err("constructor payload arity should be checked");
        assert!(
            wrong_arity
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::EnumPayloadArity { .. }))
        );

        let missing_binding = analyze_source(
            "enum Outcome { case success(String) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success {} } }",
        )
        .expect_err("payload patterns should bind each associated value");
        assert!(
            missing_binding
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::EnumPayloadArity { .. }))
        );

        analyze_source(
            "enum Outcome { case success(String, Int) } fn main() { const result = Outcome.success(\"ok\", 200) switch result { case .success(_, status) { print(status) } } }",
        )
        .expect("wildcard payload pattern should discard exactly one value");

        analyze_source(
            "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))) { print(name) print(count) } case .empty {} } }",
        )
        .expect("nested tuple payload patterns should bind immutable values");

        let wrong_tuple_arity = analyze_source(
            "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, flag, other))) {} case .empty {} } }",
        )
        .expect_err("nested tuple patterns must match their payload type");
        assert!(
            wrong_tuple_arity
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::TuplePatternArity { .. }))
        );

        analyze_source("fn main() { const (_, retained) = (false, 7) print(retained) }")
            .expect("tuple binding wildcards should discard a value without binding a name");

        let immutable_binding = analyze_source(
            "enum Outcome { case success(Int) } fn main() { const result = Outcome.success(1) switch result { case .success(value) { value = 2 } } }",
        )
        .expect_err("enum payload bindings should be immutable");
        assert!(
            immutable_binding
                .iter()
                .any(|error| matches!(error.kind, SemanticErrorKind::ImmutableAssignment(_)))
        );

        let immutable_nested_binding = analyze_source(
            "enum Event { case record((String, (Int, Bool))) } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))) { count = 4 } } }",
        )
        .expect_err("nested tuple payload bindings should be immutable");
        assert!(immutable_nested_binding.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::ImmutableAssignment(ref name) if name == "count"
        )));

        let recursive_enum = analyze_source("enum Node { case end case next(Node) } fn main() {}")
            .expect_err("inline recursive enums should be rejected");
        assert!(recursive_enum.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::RecursiveValueType(ref name) if name == "Node"
        )));

        let recursive_struct_enum = analyze_source(
            "struct Box { item: Maybe } enum Maybe { case value(Box) } fn main() {}",
        )
        .expect_err("indirect enum and struct recursion should be rejected");
        assert!(recursive_struct_enum.iter().any(|error| matches!(
            error.kind,
            SemanticErrorKind::RecursiveStruct(ref name) if name == "Box"
        )));

        analyze_source(
            "enum Container { case values(Array<Int>) } fn make() -> Container { return Container.values([1]) } fn main() {}",
        )
        .expect("heap-backed array payloads may escape in enum values");
    }
}
