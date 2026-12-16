//! Typed, backend-independent core representation for Ashe programs.

use std::fmt;

pub use ashe_ast::Span;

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

mod lower;
mod ownership;
pub use lower::lower;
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
