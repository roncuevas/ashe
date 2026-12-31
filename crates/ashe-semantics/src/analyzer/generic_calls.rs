use super::expressions::is_literal_like;
use super::generic_inference::bind_expected_shape;
use super::*;

/// The parameters of one inference: the declared parameter types of a call or the declared
/// field types of a constructor, with the type parameters they may mention.
pub(super) struct InferenceSite<'a> {
    pub(super) parameter_types: &'a [Option<Type>],
    pub(super) type_parameters: &'a [String],
    /// The return type a call or constructor gives its expected type against.
    pub(super) return_type: Option<&'a Type>,
    pub(super) span: Span,
}

/// How a conflict between two sources of evidence is reported. A call reports the argument as a
/// type mismatch. A constructor names the field whose value disagrees with an earlier binding,
/// since its fields, not its arguments, are the sources of evidence.
pub(super) enum ConflictStyle {
    Arguments,
    /// The field name of each argument, by argument index.
    Fields(Vec<String>),
}

impl ConflictStyle {
    fn field(&self, index: usize) -> Option<&str> {
        match self {
            ConflictStyle::Arguments => None,
            ConflictStyle::Fields(names) => names.get(index).map(String::as_str),
        }
    }
}

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn generic_call_type(
        &mut self,
        name: &str,
        signature: &Signature,
        arguments: &[Expression],
        call_span: Span,
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
    ) -> Option<Type> {
        self.check_call_borrows(signature, arguments, symbols);
        if arguments.len() != signature.parameter_types.len() {
            self.error(
                SemanticErrorKind::ArgumentCount {
                    function: name.to_owned(),
                    expected: signature.parameter_types.len(),
                    actual: arguments.len(),
                },
                call_span,
            );
        }
        let site = InferenceSite {
            parameter_types: &signature.parameter_types,
            type_parameters: &signature.type_parameters,
            // Async calls return a handle, so the return type gives no hint for the arguments.
            return_type: signature
                .return_type
                .as_ref()
                .filter(|_| !signature.is_async),
            span: call_span,
        };
        let argument_refs: Vec<&Expression> = arguments.iter().collect();
        let substitutions = self.infer_generic_substitutions(
            &site,
            &argument_refs,
            symbols,
            expected,
            ConflictStyle::Arguments,
        )?;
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
                    function_name: name.to_owned(),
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
            match self.register_generic_instance(name, type_arguments) {
                Ok(specialized_name) => {
                    self.generic_call_targets
                        .insert(call_span, specialized_name);
                }
                Err(kind) => self.error(kind, call_span),
            }
        }

        let return_type = signature
            .return_type
            .as_ref()
            .map(|type_| substitute_type(type_, &substitutions));
        if signature.throws_type.is_some() && !signature.is_async && self.try_depth == 0 {
            self.error(SemanticErrorKind::MissingTry, call_span);
        }
        if (signature.has_return_annotation || signature.infer_return_type) && return_type.is_none()
        {
            None
        } else {
            let result = return_type.unwrap_or(Type::Unit);
            Some(if signature.is_async {
                Type::Future(
                    Box::new(result),
                    signature.throws_type.clone().map(Box::new),
                )
            } else {
                result
            })
        }
    }

    /// Infers the type parameters of a generic call or constructor from its arguments and the
    /// expected type, and checks each argument against the substituted parameter. Returns the
    /// substitutions, or `None` when an argument failed (its own diagnostic is the report).
    /// Callers check protocol constraints and register instances; this core only infers.
    pub(super) fn infer_generic_substitutions(
        &mut self,
        site: &InferenceSite<'_>,
        arguments: &[&Expression],
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
        style: ConflictStyle,
    ) -> Option<HashMap<String, Type>> {
        // Arguments whose type does not depend on the call are typed once, in source order.
        // The rest wait until their parameter type is known (see below).
        let contextual: Vec<bool> = arguments
            .iter()
            .map(|argument| self.requires_contextual_type(argument))
            .collect();
        let callee_parameters: HashSet<String> = site.type_parameters.iter().cloned().collect();
        let mut conflicted = vec![false; arguments.len()];
        let mut actual_types: Vec<Option<Type>> = Vec::with_capacity(arguments.len());
        for (index, (argument, &is_contextual)) in arguments.iter().zip(&contextual).enumerate() {
            actual_types.push(if is_contextual {
                None
            } else {
                // A concrete aggregate takes its declared type as context, so its literals take
                // the element types of the parameter. Other arguments keep their own type.
                let context = site
                    .parameter_types
                    .get(index)
                    .and_then(Option::as_ref)
                    .filter(|declared| !contains_named_type_parameter(declared, &callee_parameters))
                    .and_then(|declared| aggregate_context(argument, declared));
                self.expression_type_expected(argument, symbols, context.as_ref())
            });
        }

        let mut substitutions = HashMap::new();
        for (index, actual) in actual_types.iter().enumerate() {
            let (Some(actual), Some(Some(declared))) = (actual, site.parameter_types.get(index))
            else {
                continue;
            };
            if !self.infer_argument(
                arguments[index],
                declared,
                actual,
                &mut substitutions,
                style.field(index),
            ) {
                conflicted[index] = true;
            }
        }

        // The expected type of the call only supplies hints for arguments that are still
        // pending. It is never evidence, so it cannot override an established argument type
        // and no conversion is implied.
        let mut hints = HashMap::new();
        if let (Some(expected), Some(return_type)) = (expected, site.return_type) {
            bind_expected_shape(return_type, expected, site.type_parameters, &mut hints);
        }

        // Pending arguments are typed in declaration order, repeatedly, until no further
        // parameter becomes known. Evidence only grows, so the result does not depend on
        // the order of the arguments in the source.
        let mut pending: Vec<usize> = (0..arguments.len())
            .filter(|&index| contextual[index])
            .collect();
        // A pending argument that fails has already reported its own diagnostic. Its parameter
        // is then not reported again as uninferable, and the call has no result type.
        let mut failed_pending = false;
        // An argument whose evidence conflicts is reported once, as a conflict; it is not then
        // checked again against the binding it conflicts with.
        while !pending.is_empty() {
            let mut waiting = Vec::new();
            let mut progressed = false;
            for index in std::mem::take(&mut pending) {
                let declared = site.parameter_types.get(index).and_then(Option::as_ref);
                let argument_expected = declared
                    .map(|declared| substitute_type(declared, &with_hints(&substitutions, &hints)));
                if argument_expected.as_ref().is_some_and(|expected| {
                    contains_named_type_parameter(expected, &callee_parameters)
                }) {
                    waiting.push(index);
                    continue;
                }
                let actual = self.expression_type_expected(
                    arguments[index],
                    symbols,
                    argument_context(arguments[index], argument_expected).as_ref(),
                );
                if let (Some(declared), Some(actual)) = (declared, actual.as_ref())
                    && !self.infer_argument(
                        arguments[index],
                        declared,
                        actual,
                        &mut substitutions,
                        style.field(index),
                    )
                {
                    conflicted[index] = true;
                }
                failed_pending |= actual.is_none();
                actual_types[index] = actual;
                progressed = true;
            }
            pending = waiting;
            // Stalled: exactly one pending argument types itself. Arguments with their own type
            // (literal defaults) go before `nil` and empty arrays, which only accept a type that
            // is already known, so the outcome does not depend on the order of the arguments
            // within the group.
            if !progressed && !pending.is_empty() {
                // Function arguments are positional, so the argument index is the parameter
                // declaration index. Constructors (CORE-3c-3.2) order by field declaration.
                let chosen = pending
                    .iter()
                    .copied()
                    .min_by_key(|&index| (self.default_rank(arguments[index]), index))
                    .expect("a stalled round has a pending argument");
                pending.retain(|&index| index != chosen);
                let index = chosen;
                let declared = site.parameter_types.get(index).and_then(Option::as_ref);
                // A generic call is typed without context: its own arguments resolve its own
                // parameters, and its result is evidence for this one. `nil` and empty arrays
                // keep the declared context, so their uninferable diagnostic is unchanged.
                let own_type = self.default_rank(arguments[index]) < 2
                    || self.is_generic_call(arguments[index]);
                let context = if own_type {
                    None
                } else {
                    declared.map(|declared| {
                        substitute_type(declared, &with_hints(&substitutions, &hints))
                    })
                };
                let actual = self.expression_type_expected(
                    arguments[index],
                    symbols,
                    argument_context(arguments[index], context).as_ref(),
                );
                if own_type
                    && let (Some(declared), Some(actual)) = (declared, actual.as_ref())
                    && !self.infer_argument(
                        arguments[index],
                        declared,
                        actual,
                        &mut substitutions,
                        style.field(index),
                    )
                {
                    conflicted[index] = true;
                }
                failed_pending |= actual.is_none();
                actual_types[index] = actual;
            }
        }

        // A parameter that no argument determines may take its value from the expected type: that
        // is the approved use of the context. The value then takes part in the return check below.
        for parameter in site.type_parameters {
            if !failed_pending
                && !substitutions.contains_key(parameter)
                && let Some(hint) = hints.get(parameter)
            {
                substitutions.insert(parameter.clone(), hint.clone());
            }
        }
        for parameter in site.type_parameters {
            if !failed_pending && !substitutions.contains_key(parameter) {
                self.error(
                    SemanticErrorKind::CannotInferTypeParameter(parameter.clone()),
                    site.span,
                );
            }
        }
        for (index, (argument, expected)) in arguments.iter().zip(site.parameter_types).enumerate()
        {
            let Some(expected) = expected else {
                continue;
            };
            let expected = substitute_type(expected, &substitutions);
            if let Some(actual) = &actual_types[index]
                && !conflicted[index]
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

        if failed_pending {
            return None;
        }
        Some(substitutions)
    }

    fn infer_argument(
        &mut self,
        argument: &Expression,
        declared: &Type,
        actual: &Type,
        substitutions: &mut HashMap<String, Type>,
        field: Option<&str>,
    ) -> bool {
        let inference_started = self.profile.start();
        let inferred = infer_type_arguments(declared, actual, substitutions);
        self.profile
            .record("generic_type_inference", inference_started);
        if inferred {
            return true;
        }
        match (
            field,
            conflicting_parameter(declared, actual, substitutions),
        ) {
            (Some(field), Some(parameter)) => {
                let established = substitutions[&parameter].clone();
                self.error(
                    SemanticErrorKind::ConflictingTypeEvidence {
                        parameter,
                        field: field.to_owned(),
                        established,
                        actual: actual.clone(),
                    },
                    argument.span,
                );
            }
            _ => self.error(
                SemanticErrorKind::TypeMismatch {
                    expected: substitute_type(declared, substitutions),
                    actual: actual.clone(),
                },
                argument.span,
            ),
        }
        false
    }

    /// Whether the argument must wait for its parameter type: `nil`, an empty array,
    /// a literal, or a call to a generic function (whose own result depends on context).
    fn requires_contextual_type(&self, expression: &Expression) -> bool {
        match &expression.kind {
            ExpressionKind::NilLiteral => true,
            ExpressionKind::ArrayLiteral(elements) => elements.is_empty(),
            _ => is_literal_like(expression) || self.is_generic_call(expression),
        }
    }

    /// How much an argument depends on defaults or context when it is typed alone:
    /// 0 if its type is fixed by its own values; 1 if it contains a literal whose type would be a
    /// default; 2 for a generic call whose own arguments need context, which can still resolve
    /// its own parameters from its siblings; 3 for a bare `nil` or empty array, which has no
    /// type of its own. A stalled round types the lowest rank first, so a bare `nil` can wait for
    /// evidence that a nested call supplies.
    fn default_rank(&self, expression: &Expression) -> u8 {
        if is_literal_like(expression) {
            return 1;
        }
        match &expression.kind {
            ExpressionKind::NilLiteral => 3,
            ExpressionKind::ArrayLiteral(elements) if elements.is_empty() => 3,
            ExpressionKind::Call { arguments, .. } => arguments
                .iter()
                .map(|argument| self.default_rank(argument))
                .max()
                .unwrap_or(0)
                .min(2),
            ExpressionKind::LabeledCall { arguments, .. } => arguments
                .iter()
                .map(|argument| self.default_rank(&argument.value))
                .max()
                .unwrap_or(0)
                .min(2),
            // A generic struct literal ranks by its field values, like a generic call.
            ExpressionKind::StructLiteral { name, fields }
                if self.generic_structs.is_declared(name) =>
            {
                fields
                    .iter()
                    .map(|field| self.default_rank(&field.value))
                    .max()
                    .unwrap_or(0)
                    .min(2)
            }
            _ => 0,
        }
    }

    /// Whether the expression is a call to a generic function or a literal of a generic struct.
    /// Either one is typed without context in a stalled round, because its own arguments resolve
    /// its parameters.
    fn is_generic_call(&self, expression: &Expression) -> bool {
        if let ExpressionKind::StructLiteral { name, .. } = &expression.kind {
            return self.generic_structs.is_declared(name);
        }
        let (ExpressionKind::Call { callee, .. } | ExpressionKind::LabeledCall { callee, .. }) =
            &expression.kind
        else {
            return false;
        };
        matches!(
            &callee.kind,
            ExpressionKind::Identifier(name)
                if self
                    .signatures
                    .get(name)
                    .is_some_and(|signature| !signature.type_parameters.is_empty())
        )
    }
}

/// Parameter bindings with the call's known parameters first, then the hints.
/// Inferred bindings take precedence over hints.
fn with_hints(
    substitutions: &HashMap<String, Type>,
    hints: &HashMap<String, Type>,
) -> HashMap<String, Type> {
    let mut merged = hints.clone();
    merged.extend(substitutions.clone());
    merged
}

/// The context an argument is typed with. An empty array takes the element type of an optional
/// context (`identity([])` into `Array<Int8>?`), because the call's parameter may itself be the
/// optional. This is scoped to generic call arguments: the non-generic `const v: Array<Int8>? = []`
/// is still rejected, and changing it is a language decision.
fn argument_context(argument: &Expression, context: Option<Type>) -> Option<Type> {
    match (&argument.kind, context) {
        (ExpressionKind::ArrayLiteral(elements), Some(Type::Optional(inner)))
            if elements.is_empty() && matches!(inner.as_ref(), Type::Array(_)) =>
        {
            Some(*inner)
        }
        (_, context) => context,
    }
}

/// The declared type a concrete aggregate argument is typed against in the first pass: a
/// non-empty array takes an array parameter type and a tuple takes a tuple of the same arity, so
/// its literals take the element types (`[1]` into `Array<Int8>`). Any other pairing keeps the
/// aggregate's own type, and the argument check reports it as before. Optional parameters are
/// not unwrapped here: a binding `const o: Array<Int8>? = [1]` is still rejected, and the
/// argument must agree with it. Empty arrays are contextual and are typed later (see
/// `argument_context`).
fn aggregate_context(argument: &Expression, declared: &Type) -> Option<Type> {
    match (&argument.kind, declared) {
        (ExpressionKind::ArrayLiteral(elements), Type::Array(_)) if !elements.is_empty() => {
            Some(declared.clone())
        }
        (ExpressionKind::TupleLiteral(elements), Type::Tuple(types))
            if elements.len() == types.len() =>
        {
            Some(declared.clone())
        }
        _ => None,
    }
}

/// The type parameter whose established binding disagrees with `actual`, if one does. A parameter
/// is at fault only when `actual` fails against its binding alone: the other parameters of `type_`
/// are unbound in that check, so they cannot fail it. Parameters are tried in source order.
fn conflicting_parameter(
    declared: &Type,
    actual: &Type,
    substitutions: &HashMap<String, Type>,
) -> Option<String> {
    let mut names = Vec::new();
    collect_parameter_names(declared, &mut names);
    names.into_iter().find(|name| {
        substitutions.get(name).is_some_and(|binding| {
            let mut alone = HashMap::from([(name.clone(), binding.clone())]);
            !infer_type_arguments(declared, actual, &mut alone)
        })
    })
}

fn collect_parameter_names(type_: &Type, names: &mut Vec<String>) {
    match type_ {
        Type::TypeParameter(name) => names.push(name.clone()),
        Type::Optional(inner) | Type::Array(inner) => collect_parameter_names(inner, names),
        Type::Tuple(elements) => {
            for element in elements {
                collect_parameter_names(element, names);
            }
        }
        Type::GenericStruct(application) => {
            for argument in &application.arguments {
                collect_parameter_names(argument, names);
            }
        }
        Type::Future(value, error) => {
            collect_parameter_names(value, names);
            if let Some(error) = error {
                collect_parameter_names(error, names);
            }
        }
        _ => {}
    }
}
