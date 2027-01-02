use super::*;
use crate::IntegerKind;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn check_constant_overflows(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) {
        match const_integer_value(expression, symbols, &self.signatures) {
            Err(ConstIntError::Overflow(span)) => {
                self.error(SemanticErrorKind::IntegerOverflow, span)
            }
            Err(ConstIntError::DivisionByZero(span)) => {
                self.error(SemanticErrorKind::IntegerDivisionByZero, span)
            }
            // Each node is checked against its own integer kind, so a value
            // that is representable in `Int` but not in `UInt8` is rejected.
            Ok(Some(value)) => match self.expression_types.get(&expression.span) {
                Some(Type::Integer(kind)) if kind.contains(value) => {
                    self.constant_integers.insert(expression.span, value);
                }
                Some(Type::Integer(_)) => {
                    self.error(SemanticErrorKind::IntegerOverflow, expression.span)
                }
                _ => {}
            },
            Ok(None) => {}
        }
        for child in expression_children(expression) {
            self.check_constant_overflows(child, symbols);
        }
    }

    /// Types an integer literal from its context. A literal takes the integer
    /// kind it is expected to have when that kind can represent it; otherwise
    /// it defaults to `Int`. `negative` marks a literal written directly under
    /// unary minus, so that `-128` is representable as `Int8`.
    fn integer_literal_type(
        &mut self,
        expression: &Expression,
        digits: &str,
        negative: bool,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let value = digits
            .parse::<i128>()
            .ok()
            .map(|magnitude| if negative { -magnitude } else { magnitude });
        // An optional context (`UInt8?`) types the literal by its wrapped type.
        let expected = match expected {
            Some(Type::Optional(inner)) => Some(inner.as_ref()),
            other => other,
        };
        match expected {
            Some(Type::Integer(kind)) => {
                if value.is_some_and(|value| kind.contains(value)) {
                    Some(Type::Integer(*kind))
                } else {
                    let literal = if negative {
                        format!("-{digits}")
                    } else {
                        digits.to_owned()
                    };
                    self.error(
                        SemanticErrorKind::IntegerLiteralOutOfRange {
                            literal,
                            kind: *kind,
                        },
                        expression.span,
                    );
                    None
                }
            }
            _ => Some(Type::Integer(IntegerKind::INT)),
        }
    }

    /// Types a floating-point literal from its context. A literal takes
    /// `Float32` when expected to be one and otherwise is `Float64`, the
    /// default. Each is parsed directly to its own width (never through
    /// `Float64`), and rounding to infinity is a located error (D18).
    fn float_literal_type(
        &mut self,
        expression: &Expression,
        digits: &str,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let expected = match expected {
            Some(Type::Optional(inner)) => Some(inner.as_ref()),
            other => other,
        };
        let type_ = if expected == Some(&Type::Float32) {
            Type::Float32
        } else {
            Type::Float64
        };
        let finite = match type_ {
            Type::Float32 => digits.parse::<f32>().is_ok_and(f32::is_finite),
            _ => digits.parse::<f64>().is_ok_and(f64::is_finite),
        };
        if finite {
            return Some(type_);
        }
        self.error(
            SemanticErrorKind::FloatLiteralOutOfRange {
                literal: digits.to_owned(),
                kind: type_,
            },
            expression.span,
        );
        None
    }

    /// Types both operands of a binary operator. A literal-like operand takes
    /// its type from the other operand, so `x + 1` with `x: UInt8` types the
    /// `1` as `UInt8`.
    fn binary_operand_types(
        &mut self,
        left: &Expression,
        right: &Expression,
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
    ) -> (Option<Type>, Option<Type>) {
        match (is_literal_like(left), is_literal_like(right)) {
            (true, false) => {
                let right_type = self.expression_type_expected(right, symbols, expected);
                let left_expected = right_type.as_ref().or(expected);
                let left_type = self.expression_type_expected(left, symbols, left_expected);
                (left_type, right_type)
            }
            (false, true) => {
                let left_type = self.expression_type_expected(left, symbols, expected);
                let right_expected = left_type.as_ref().or(expected);
                let right_type = self.expression_type_expected(right, symbols, right_expected);
                (left_type, right_type)
            }
            _ => {
                let left_type = self.expression_type_expected(left, symbols, expected);
                let right_type = self.expression_type_expected(right, symbols, expected);
                (left_type, right_type)
            }
        }
    }

    /// Types `left << right` and `left >> right`. The result has the left
    /// operand's integer kind; the count is always `Int` and never supplies the
    /// left operand's type, so `x << 1` with `x: UInt8` counts with `Int`.
    fn shift_type(
        &mut self,
        expression: &Expression,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let int = Type::Integer(IntegerKind::INT);
        let left_type = self.expression_type_expected(left, symbols, expected);
        let count_type = self.expression_type_expected(right, symbols, Some(&int));
        match left_type {
            Some(Type::Integer(kind)) => {
                if let Some(actual) = count_type
                    && actual != int
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: int,
                            actual,
                        },
                        right.span,
                    );
                }
                Some(Type::Integer(kind))
            }
            Some(actual) => {
                self.error(
                    SemanticErrorKind::InvalidOperands {
                        operator: binary_name(operator).to_owned(),
                        left: actual,
                        right: count_type,
                    },
                    expression.span,
                );
                None
            }
            None => None,
        }
    }

    pub(super) fn expression_type(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
    ) -> Option<Type> {
        self.expression_type_expected(expression, symbols, None)
    }

    pub(super) fn expression_type_expected(
        &mut self,
        expression: &Expression,
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let result = match &expression.kind {
            ExpressionKind::Identifier(name) => match symbols.get(name) {
                Some(binding) => {
                    self.record_use(expression.span, binding.definition);
                    binding.type_.clone()
                }
                None => {
                    let capture = self
                        .task_capture_contexts
                        .last()
                        .and_then(|context| context.available.get(name))
                        .cloned();
                    match capture {
                        Some(binding) if binding.mutable => {
                            self.error(
                                SemanticErrorKind::TaskMutableCapture(name.clone()),
                                expression.span,
                            );
                            None
                        }
                        Some(binding) if binding.copyable => {
                            self.record_use(expression.span, binding.definition);
                            let type_ = binding
                                .type_
                                .expect("a proven Copyable capture has a resolved type");
                            self.task_capture_contexts
                                .last_mut()
                                .expect("capture lookup requires an active task context")
                                .used
                                .entry(name.clone())
                                .or_insert_with(|| super::super::TaskCapture {
                                    name: name.clone(),
                                    type_: type_.clone(),
                                    copyable: true,
                                    span: expression.span,
                                });
                            Some(type_)
                        }
                        Some(binding) => {
                            self.record_use(expression.span, binding.definition);
                            let type_ = binding
                                .type_
                                .expect("a capture has a resolved type after name lookup");
                            self.task_capture_contexts
                                .last_mut()
                                .expect("capture lookup requires an active task context")
                                .used
                                .entry(name.clone())
                                .or_insert_with(|| super::super::TaskCapture {
                                    name: name.clone(),
                                    type_: type_.clone(),
                                    copyable: false,
                                    span: expression.span,
                                });
                            Some(type_)
                        }
                        None => {
                            self.error(
                                SemanticErrorKind::UnknownName(name.clone()),
                                expression.span,
                            );
                            None
                        }
                    }
                }
            },
            ExpressionKind::IntegerLiteral(digits) => {
                self.integer_literal_type(expression, digits, false, expected)
            }
            ExpressionKind::FloatLiteral(digits) => {
                self.float_literal_type(expression, digits, expected)
            }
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
            ExpressionKind::UnsafeBlock(block) => {
                let signature = self.signatures.get(&self.current_function_name).cloned()?;
                let mut block_symbols = symbols.clone();
                let last_statement = block.statements.len().checked_sub(1);
                let mut block_type = Some(Type::Unit);
                self.unsafe_depth += 1;
                for (index, statement) in block.statements.iter().enumerate() {
                    if Some(index) == last_statement {
                        if let Statement::Expression(value) = statement {
                            block_type = self.expression_type(value, &block_symbols);
                            self.check_constant_overflows(value, &block_symbols);
                        } else {
                            self.check_statement(statement, &mut block_symbols, &signature);
                            block_type = Some(Type::Unit);
                        }
                    } else {
                        self.check_statement(statement, &mut block_symbols, &signature);
                    }
                }
                self.unsafe_depth -= 1;
                block_type
            }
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
            ExpressionKind::StructLiteral { name, fields }
                if self.generic_structs.is_declared(name) =>
            {
                self.generic_struct_literal_type(expression.span, name, fields, symbols, expected)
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
                    let label = Span {
                        start: field.span.start,
                        end: field.value.span.start,
                    };
                    self.record_member(label, MemberKind::Field, name, &field.name);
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
            ExpressionKind::Await(operation) => {
                let operation_type = self.expression_type(operation, symbols);
                if !self.current_function_is_async && self.taskgroup_depth == 0 {
                    self.error(
                        SemanticErrorKind::AwaitOutsideAsyncFunction,
                        expression.span,
                    );
                    None
                } else {
                    match operation_type {
                        Some(Type::Future(result_type, failure_type)) => {
                            if failure_type.is_some() && self.try_depth == 0 {
                                self.error(SemanticErrorKind::MissingTry, expression.span);
                            }
                            Some(*result_type)
                        }
                        Some(actual) => {
                            self.error(
                                SemanticErrorKind::AwaitRequiresFuture(actual),
                                operation.span,
                            );
                            None
                        }
                        None => None,
                    }
                }
            }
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
                        if !self.record_task_error_type(error_type.clone(), expression.span) {
                            self.error(
                                SemanticErrorKind::UnhandledError(error_type),
                                expression.span,
                            );
                        }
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
                // The fallback is typed by the optional's wrapped type, so `x ?? 0`
                // with `x: UInt8?` makes `0` a `UInt8`.
                let fallback_expected = match &left {
                    Some(Type::Optional(inner)) => Some((**inner).clone()),
                    _ => None,
                };
                let right =
                    self.expression_type_expected(fallback, symbols, fallback_expected.as_ref());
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
                let operand_type = match (operator, &operand.kind) {
                    (UnaryOperator::Negative, ExpressionKind::IntegerLiteral(digits)) => {
                        let literal_type =
                            self.integer_literal_type(operand, digits, true, expected)?;
                        self.expression_types
                            .insert(operand.span, literal_type.clone());
                        literal_type
                    }
                    (UnaryOperator::Not, _) => self.expression_type(operand, symbols)?,
                    _ => self.expression_type_expected(operand, symbols, expected)?,
                };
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
                } else if unary_accepts(*operator, &operand_type) {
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
                operator: operator @ (BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight),
                right,
            } => self.shift_type(expression, left, *operator, right, symbols, expected),
            ExpressionKind::Binary {
                left,
                operator,
                right,
            } => {
                // Comparisons and logical operators do not pass their result type
                // to operands; arithmetic operands share the expected type.
                let operand_expected = match operator {
                    BinaryOperator::Equal
                    | BinaryOperator::NotEqual
                    | BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual
                    | BinaryOperator::LogicalAnd
                    | BinaryOperator::LogicalOr => None,
                    _ => expected,
                };
                let (left_type, right_type) =
                    self.binary_operand_types(left, right, symbols, operand_expected);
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
                        if left_type == right_type
                            && is_bitwise(*operator)
                            && matches!(left_type, Type::Integer(_)) =>
                    {
                        Some(left_type)
                    }
                    // Bitwise operators are integer-only, so they never reach the
                    // numeric arm, which would accept two `Float64` operands.
                    // `%` is integer-only: floating-point remainder is not part of
                    // CORE-2B-2, so the numeric arm must not accept it.
                    (Some(left_type), Some(right_type))
                        if left_type == right_type
                            && *operator == BinaryOperator::Remainder
                            && matches!(left_type, Type::Integer(_)) =>
                    {
                        Some(left_type)
                    }
                    (Some(left_type), Some(right_type))
                        if left_type == right_type
                            && !is_bitwise(*operator)
                            && *operator != BinaryOperator::Remainder
                            && is_numeric(&left_type) =>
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
                    && *actual != Type::Integer(IntegerKind::INT)
                {
                    self.error(
                        SemanticErrorKind::TypeMismatch {
                            expected: Type::Integer(IntegerKind::INT),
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
                        let name_span = member_name_span(target, expression);
                        self.record_member(name_span, MemberKind::Case, enum_name, member);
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
                        Some(Type::Array(_)) if member == "count" => {
                            Some(Type::Integer(IntegerKind::INT))
                        }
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
                        Some(Type::Struct(name)) => {
                            let name_span = member_name_span(target, expression);
                            self.record_member(name_span, MemberKind::Field, &name, member);
                            self.struct_fields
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
                                })
                        }
                        Some(Type::TypeParameter(name)) => {
                            let name_span = member_name_span(target, expression);
                            self.protocol_property_type(&name, member, expression.span, name_span)
                        }
                        Some(Type::GenericStruct(application)) => {
                            // Recorded like a concrete read, so the member index links the
                            // read to the generic declaration's field (CORE-3c-3.3 review).
                            let name_span = member_name_span(target, expression);
                            self.record_member(
                                name_span,
                                MemberKind::Field,
                                &application.declaration,
                                member,
                            );
                            self.generic_instance_field_type(*application, member, expression.span)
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
                self.call_type(callee, arguments, None, expression.span, symbols, expected)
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
                    Some((&labels, &label_spans)),
                    expression.span,
                    symbols,
                    expected,
                )
            }
        };

        self.check_value_operands(expression);

        if let Some(type_) = &result {
            let previous = self.expression_types.insert(expression.span, type_.clone());
            self.retyped |= previous.is_some();
            if type_.holds_future() {
                self.future_value_expressions.insert(expression.span);
            }
            if matches!(type_, Type::Future(..)) && !self.is_repeatable_future_type(type_) {
                self.single_use_future_expressions.insert(expression.span);
            }
        }
        result
    }
}

/// Whether an expression's integer type comes from its context: an integer
/// literal, or arithmetic and unary signs applied only to such literals.
pub(super) fn is_literal_like(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::IntegerLiteral(_) | ExpressionKind::FloatLiteral(_) => true,
        ExpressionKind::Unary {
            operator: UnaryOperator::Positive | UnaryOperator::Negative | UnaryOperator::BitwiseNot,
            operand,
        } => is_literal_like(operand),
        // The count of a shift is always `Int`, so only the shifted value is context-typed.
        ExpressionKind::Binary {
            left,
            operator: BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight,
            ..
        } => is_literal_like(left),
        ExpressionKind::Binary {
            left,
            operator:
                BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder
                | BinaryOperator::BitwiseOr
                | BinaryOperator::BitwiseXor
                | BinaryOperator::BitwiseAnd,
            right,
        } => is_literal_like(left) && is_literal_like(right),
        _ => false,
    }
}

/// Whether a numeric operand accepts a prefix `+`, `-`, or `~`.
fn unary_accepts(operator: UnaryOperator, type_: &Type) -> bool {
    match (operator, type_) {
        (UnaryOperator::BitwiseNot, _) => matches!(type_, Type::Integer(_)),
        (UnaryOperator::Negative, Type::Integer(kind)) => kind.signed,
        (UnaryOperator::Positive | UnaryOperator::Negative, _) => is_numeric(type_),
        (UnaryOperator::Not, _) => false,
    }
}

/// The text after a member access's receiver, which holds the member's name.
pub(super) fn member_name_span(target: &Expression, access: &Expression) -> Span {
    Span {
        start: target.span.end,
        end: access.span.end,
    }
}
