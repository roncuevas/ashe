//! Provisional name and type checking for the initial Ashe syntax slice.

use std::collections::HashMap;
use std::fmt;

use ashe_ast::{
    BinaryOperator, Expression, ExpressionKind, FunctionDecl, Program, Span, Statement, TypeName,
    UnaryOperator,
};

/// The primitive types checked in the current v0.1 implementation slice.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Type {
    Int,
    Float64,
    Bool,
    Char,
    String,
    Optional(Box<Type>),
    Unit,
}

/// Results needed by later compiler stages.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Analysis {
    pub expression_types: HashMap<Span, Type>,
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
    UnknownType(String),
    DuplicateFunction(String),
    DuplicateName(String),
    UnknownName(String),
    UnknownFunction(String),
    ArgumentCount {
        function: String,
        expected: usize,
        actual: usize,
    },
    TypeMismatch {
        expected: Type,
        actual: Type,
    },
    ImmutableAssignment(String),
    InvalidOperands {
        operator: String,
        left: Type,
        right: Option<Type>,
    },
    CannotInferNil,
    ExpectedOptional,
    ReturnTypeRequired,
    MissingReturnValue,
    MissingReturn,
    NotCallable,
}

impl fmt::Display for SemanticError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}: semantic error: {:?}",
            self.line, self.column, self.kind
        )
    }
}

impl std::error::Error for SemanticError {}

/// Checks names, supported types, calls, and return values in a parsed program.
pub fn analyze(source: &str, program: &Program) -> Result<Analysis, Vec<SemanticError>> {
    Analyzer::new(source, program).run()
}

#[derive(Clone)]
struct Signature {
    parameter_types: Vec<Option<Type>>,
    has_return_annotation: bool,
    return_type: Option<Type>,
}

#[derive(Clone)]
struct LocalBinding {
    type_: Option<Type>,
    mutable: bool,
}

struct Analyzer<'source, 'program> {
    source: &'source str,
    program: &'program Program,
    signatures: HashMap<String, Signature>,
    function_signatures: Vec<Signature>,
    errors: Vec<SemanticError>,
    expression_types: HashMap<Span, Type>,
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
        }
    }

    fn run(mut self) -> Result<Analysis, Vec<SemanticError>> {
        self.collect_signatures();
        for (function, signature) in self
            .program
            .functions
            .iter()
            .zip(self.function_signatures.clone())
        {
            self.check_function(function, &signature);
        }

        if self.errors.is_empty() {
            Ok(Analysis {
                expression_types: self.expression_types,
            })
        } else {
            Err(self.errors)
        }
    }

    fn collect_signatures(&mut self) {
        for function in &self.program.functions {
            let parameter_types = function
                .parameters
                .iter()
                .map(|parameter| self.resolve_type(&parameter.type_name))
                .collect();
            let return_type = function
                .return_type
                .as_ref()
                .and_then(|type_name| self.resolve_type(type_name));
            let signature = Signature {
                parameter_types,
                has_return_annotation: function.return_type.is_some(),
                return_type,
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
    }

    fn check_function(&mut self, function: &FunctionDecl, signature: &Signature) {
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
                    },
                );
            }
        }

        for statement in &function.body.statements {
            self.check_statement(statement, &mut symbols, signature);
        }

        if signature.has_return_annotation
            && signature.return_type.is_some()
            && !matches!(
                function.body.statements.last(),
                Some(Statement::Return { value: Some(_), .. })
            )
        {
            self.error(SemanticErrorKind::MissingReturn, function.body.span);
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
                let binding_type = match (declared, inferred) {
                    (Some(expected), Some(actual)) => {
                        if expected != actual {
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

                if symbols.contains_key(&binding.name) {
                    self.error(
                        SemanticErrorKind::DuplicateName(binding.name.clone()),
                        binding.span,
                    );
                } else {
                    // Keep a name with an invalid type in scope to avoid noisy
                    // unknown-name errors after its original type error.
                    symbols.insert(
                        binding.name.clone(),
                        LocalBinding {
                            type_: binding_type,
                            mutable: binding.mutable,
                        },
                    );
                }
            }
            Statement::Assignment(assignment) => {
                let actual = self.expression_type(&assignment.value, symbols);
                match symbols.get(&assignment.name).cloned() {
                    Some(binding) => {
                        if !binding.mutable {
                            self.error(
                                SemanticErrorKind::ImmutableAssignment(assignment.name.clone()),
                                assignment.target_span,
                            );
                        }
                        if let (Some(expected), Some(actual)) = (binding.type_, actual)
                            && expected != actual
                        {
                            self.error(
                                SemanticErrorKind::TypeMismatch { expected, actual },
                                assignment.value.span,
                            );
                        }
                    }
                    None => self.error(
                        SemanticErrorKind::UnknownName(assignment.name.clone()),
                        assignment.target_span,
                    ),
                }
            }
            Statement::Return { value, span } => match value {
                Some(expression) => {
                    let actual = self.expression_type_expected(
                        expression,
                        symbols,
                        signature.return_type.as_ref(),
                    );
                    if !signature.has_return_annotation {
                        self.error(SemanticErrorKind::ReturnTypeRequired, expression.span);
                    } else if let (Some(expected), Some(actual)) =
                        (signature.return_type.clone(), actual)
                        && expected != actual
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
            }
            Statement::While {
                condition, body, ..
            } => {
                self.check_condition(condition, symbols);
                let mut body_symbols = symbols.clone();
                for statement in &body.statements {
                    self.check_statement(statement, &mut body_symbols, signature);
                }
            }
            Statement::Expression(expression) => {
                self.expression_type(expression, symbols);
            }
        }
    }

    fn check_condition(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) {
        if let Some(actual) = self.expression_type(expression, symbols)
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
            ExpressionKind::StringLiteral(_) => Some(Type::String),
            ExpressionKind::BooleanLiteral(_) => Some(Type::Bool),
            ExpressionKind::NilLiteral => match expected {
                Some(Type::Optional(inner)) => Some(Type::Optional(inner.clone())),
                _ => {
                    self.error(SemanticErrorKind::CannotInferNil, expression.span);
                    None
                }
            },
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
                if is_numeric(&operand_type) {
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
            ExpressionKind::Call { callee, arguments } => {
                self.call_type(callee, arguments, expression.span, symbols)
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
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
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
                && expected != &actual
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

        if signature.has_return_annotation && signature.return_type.is_none() {
            None
        } else {
            Some(signature.return_type.unwrap_or(Type::Unit))
        }
    }

    fn resolve_type(&mut self, type_name: &TypeName) -> Option<Type> {
        let type_ = match type_name.name.as_str() {
            "Int" => Some(Type::Int),
            "Float" | "Float64" => Some(Type::Float64),
            "Bool" => Some(Type::Bool),
            "Char" => Some(Type::Char),
            "String" => Some(Type::String),
            _ => None,
        };
        if type_.is_none() {
            self.error(
                SemanticErrorKind::UnknownType(type_name.name.clone()),
                type_name.span,
            );
        }
        type_.map(|type_| {
            if type_name.optional {
                Type::Optional(Box::new(type_))
            } else {
                type_
            }
        })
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

fn is_numeric(type_: &Type) -> bool {
    matches!(type_, Type::Int | Type::Float64)
}

fn unary_name(operator: UnaryOperator) -> &'static str {
    match operator {
        UnaryOperator::Positive => "+",
        UnaryOperator::Negative => "-",
    }
}

fn binary_name(operator: BinaryOperator) -> &'static str {
    match operator {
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
        let source = "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\\\(language)!\")\n    print(version)\n}";
        let program = parse(source).expect("sample should parse");
        let analysis = analyze(source, &program).expect("sample should type check");
        let Statement::Binding(language) = &program.functions[0].body.statements[0] else {
            panic!("expected language binding");
        };
        assert_eq!(analysis.type_of(&language.initializer), Some(Type::String));
    }

    #[test]
    fn checks_function_arguments_and_return_types() {
        let source = "fn add(left: Int, right: Int) -> Int { return left + right }\nfn main() { const sum = add(1, 2) print(sum) }";
        let program = parse(source).expect("program should parse");
        let analysis = analyze(source, &program).expect("program should type check");
        let Statement::Binding(sum) = &program.functions[1].body.statements[0] else {
            panic!("expected sum binding");
        };
        assert_eq!(analysis.type_of(&sum.initializer), Some(Type::Int));
    }

    #[test]
    fn checks_optional_binding_coalescing_and_control_flow_scopes() {
        let source = "fn main() { const maybe: String? = nil const label = maybe ?? \"guest\" if let name = maybe { print(name) } else { print(label) } while false { const local = 1 } }";
        let program = parse(source).expect("program parses");
        analyze(source, &program).expect("optionals and control flow type check");
    }

    #[test]
    fn rejects_non_bool_conditions_and_non_optional_if_let_values() {
        let errors = analyze_source("fn main() { if 1 { } if let name = true { } }")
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
        let errors = analyze_source("fn main() { const maybe: String? = nil if let value = maybe { print(value) } print(value) }").expect_err("binding should be scoped to branch");
        assert!(errors.iter().any(
            |error| matches!(error.kind, SemanticErrorKind::UnknownName(ref name) if name == "value")
        ));
    }

    #[test]
    fn locates_a_missing_return_value_at_the_return_statement() {
        let source = "fn value() -> Int {\n  return\n}";
        let errors = analyze_source(source).expect_err("return requires a value");
        let error = errors
            .iter()
            .find(|error| matches!(error.kind, SemanticErrorKind::MissingReturnValue))
            .expect("missing value diagnostic");
        assert_eq!((error.line, error.column), (2, 3));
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
    fn requires_value_return_for_annotated_functions() {
        let errors = analyze_source("fn value() -> Int { const result = 1 }")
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
}
