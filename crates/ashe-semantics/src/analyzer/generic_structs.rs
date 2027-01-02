//! Generic `struct` declarations (CORE-3c-2): opaque validation, the instance
//! registry and budgeted substitution. Design: `docs/CORE_3C_GENERICS_DESIGN.md`.
//!
//! Each generic declaration goes through three steps:
//! 1. `resolve_generic_struct_fields` resolves its fields with its own type
//!    parameters as opaque types, checking names, arity and conformance names.
//! 2. `validate_generic_struct_declarations` instantiates the declaration with
//!    its own parameters as opaque arguments. Substitution and the expansion of
//!    the applications reached inline run here, under the budgets below.
//! 3. `reject_generic_declarations` (the CORE-3b boundary) still stops analysis,
//!    so no instance reaches IR or the backend.
//!
//! Applications in array or future positions check arity and constraints but do
//! not expand fields: `Array` breaks inline layout cycles, as in
//! `inline_value_types`.

use ashe_ast::TypeParameter;

use super::builtins::BuiltinProtocol;
use super::*;
use std::rc::Rc;

use crate::GenericStructApplication;

/// Provisional instantiation budget (CORE-3c-2). These are initial values, not
/// gates, until a reproducible measurement replaces them (design §3 and §5).
pub(super) const MAX_ARGUMENT_DEPTH: usize = 64;
pub(super) const MAX_UNIQUE_INSTANCES: usize = 1024;
pub(super) const MAX_SUBSTITUTION_WORK: usize = 250_000;

#[derive(Clone)]
pub(super) struct GenericStructDeclaration {
    pub(super) parameters: Vec<String>,
    span: Span,
    pub(super) constraints: BTreeMap<String, Vec<String>>,
}

/// Iterative twin of `nesting_within` for source type names. Walks the tree with an
/// explicit stack, so the depth is checked without recursion. Leaves are never
/// counted, and a node with children counts as one level, as in `nesting_within`.
fn source_nesting_within(arguments: &[TypeName], levels: usize) -> bool {
    let mut pending: Vec<(&TypeName, usize)> = arguments
        .iter()
        .map(|argument| (argument, levels))
        .collect();
    while let Some((type_name, remaining)) = pending.pop() {
        let children: &[TypeName] = match &type_name.kind {
            TypeNameKind::Named { arguments, .. } => arguments,
            TypeNameKind::Tuple(elements) => elements,
        };
        if children.is_empty() {
            continue;
        }
        if remaining == 0 {
            return false;
        }
        pending.extend(children.iter().map(|child| (child, remaining - 1)));
    }
    true
}

/// Registry state of one instance. Instances are registered as soon as they
/// are entered (depth first), so a re-entry while in progress is an inline cycle.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum InstanceState {
    InProgress,
    Complete,
    Failed,
}

/// Generic declarations, their resolved fields and the instance registry of the
/// declaration being validated. The registry is cleared per declaration, so the
/// states of one declaration never depend on the constraints of another.
#[derive(Clone)]
pub(super) struct GenericStructs {
    pub(super) declarations: HashMap<String, GenericStructDeclaration>,
    /// Shared with the expansion stack, so an instance does not copy its fields.
    pub(super) fields: HashMap<String, Rc<Vec<(String, Type)>>>,
    /// Every instance known to the analysis. Shared by all contexts, so deduplication and
    /// failed states persist across functions.
    pub(super) instances: HashMap<Vec<u8>, InstanceState>,
    /// New instances registered by the current context (a declaration or a function
    /// body). The unique-instance limit counts these, not the shared registry.
    pub(super) context_instances: usize,
    pub(super) substitution_budget: usize,
    /// Set by the first exceeded budget of the declaration being checked. Later
    /// work is skipped, so one exceeded limit produces one diagnostic and no
    /// further walks, clones or keys of the same type.
    pub(super) exhausted: bool,
    /// Counts every check that reported `false`. An instance is settled by comparing
    /// this count before and after its fields, instead of propagating each result.
    pub(super) failures: usize,
    /// Test hook: production uses [`MAX_UNIQUE_INSTANCES`].
    pub(super) unique_instance_limit: usize,
    /// Test hook: production uses [`MAX_SUBSTITUTION_WORK`] for every context.
    pub(super) substitution_work_limit: usize,
}

impl Default for GenericStructs {
    fn default() -> Self {
        Self {
            declarations: HashMap::new(),
            fields: HashMap::new(),
            instances: HashMap::new(),
            context_instances: 0,
            substitution_budget: MAX_SUBSTITUTION_WORK,
            exhausted: false,
            failures: 0,
            unique_instance_limit: MAX_UNIQUE_INSTANCES,
            substitution_work_limit: MAX_SUBSTITUTION_WORK,
        }
    }
}

impl GenericStructs {
    /// Starts a new declaration: clears its registry, then restores its budget.
    pub(super) fn begin_declaration(&mut self) {
        self.instances.clear();
        self.begin_context();
    }

    /// Starts a new function body. Its budget is its own, so exhausting it does not
    /// refuse the next body. The registry is kept: `Complete` instances are reused,
    /// and a `Failed` instance stays failed instead of becoming valid again.
    pub(super) fn begin_function_context(&mut self) {
        self.begin_context();
    }

    fn begin_context(&mut self) {
        self.context_instances = 0;
        self.substitution_budget = self.substitution_work_limit;
        self.exhausted = false;
    }

    pub(super) fn is_declared(&self, name: &str) -> bool {
        self.declarations.contains_key(name)
    }

    pub(super) fn register(&mut self, name: &str, parameters: Vec<String>, span: Span) {
        self.declarations.insert(
            name.to_owned(),
            GenericStructDeclaration {
                parameters,
                span,
                constraints: BTreeMap::new(),
            },
        );
    }

    /// Whether `name` is a generic declaration registered at exactly `span`. A
    /// duplicate declaration of the same name is not registered there.
    pub(super) fn is_registered_at(&self, name: &str, span: Span) -> bool {
        self.declarations
            .get(name)
            .is_some_and(|declaration| declaration.span == span)
    }

    pub(super) fn arity(&self, name: &str) -> Option<usize> {
        self.declarations
            .get(name)
            .map(|declaration| declaration.parameters.len())
    }
}

/// The source name of a canonical declaration name: identifiers contain no dots.
pub(super) fn source_name(declaration: &str) -> String {
    declaration
        .rsplit('.')
        .next()
        .unwrap_or(declaration)
        .to_owned()
}

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Step 1: resolves the fields of each registered generic declaration with its
    /// own type parameters as opaque types, and checks its conformance names.
    pub(super) fn resolve_generic_struct_fields(&mut self) {
        let program = self.program;
        for declaration in &program.structs {
            if declaration.type_parameters.is_empty()
                || !self
                    .generic_structs
                    .is_registered_at(&declaration.name, declaration.span)
            {
                continue;
            }
            let mut constraints = BTreeMap::new();
            for parameter in &declaration.type_parameters {
                let supported = self.supported_type_parameter_constraints(parameter);
                if !supported.is_empty() {
                    constraints.insert(parameter.name.clone(), supported);
                }
            }
            if let Some(registered) = self.generic_structs.declarations.get_mut(&declaration.name) {
                registered.constraints.clone_from(&constraints);
            }

            self.enter_generic_declaration(&declaration.type_parameters, &constraints);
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
            self.leave_generic_declaration();
            self.generic_structs
                .fields
                .insert(declaration.name.clone(), Rc::new(fields));

            for protocol in &declaration.conformances {
                if BuiltinProtocol::from_name(protocol).is_none()
                    && !self.protocol_names.contains(protocol)
                {
                    self.error(
                        SemanticErrorKind::UnsupportedProtocol(protocol.clone()),
                        declaration.span,
                    );
                }
            }
        }
    }

    /// Step 2: instantiates each registered generic declaration with its own type
    /// parameters as opaque arguments. This validates the declaration once, even if
    /// it is never instantiated with concrete types.
    pub(super) fn validate_generic_struct_declarations(&mut self) {
        let program = self.program;
        for declaration in &program.structs {
            if declaration.type_parameters.is_empty()
                || !self
                    .generic_structs
                    .is_registered_at(&declaration.name, declaration.span)
            {
                continue;
            }
            let Some(registered) = self.generic_structs.declarations.get(&declaration.name) else {
                continue;
            };
            let constraints = registered.constraints.clone();
            let arguments: Vec<Type> = declaration
                .type_parameters
                .iter()
                .map(|parameter| Type::TypeParameter(parameter.name.clone()))
                .collect();

            self.enter_generic_declaration(&declaration.type_parameters, &constraints);
            self.generic_structs.begin_declaration();
            self.check_applications(
                Type::GenericStruct(Box::new(GenericStructApplication {
                    declaration: declaration.name.clone(),
                    arguments,
                })),
                declaration.span,
                true,
            );
            self.leave_generic_declaration();
        }
    }

    /// Checks the generic applications of concrete declarations that are resolved
    /// before the boundary: struct fields and enum payloads. Each declaration gets
    /// its own registry and budget, as for generic declarations. Function signatures
    /// and bodies are resolved after the boundary and are checked from CORE-3c-3.
    pub(super) fn check_concrete_applications(&mut self) {
        // Programs without generic declarations pay nothing: no field is cloned.
        if self.generic_structs.declarations.is_empty() {
            return;
        }
        let program = self.program;
        for declaration in &program.structs {
            if !declaration.type_parameters.is_empty() {
                continue;
            }
            let Some(fields) = self.struct_fields.get(&declaration.name).cloned() else {
                continue;
            };
            self.generic_structs.begin_declaration();
            for (name, type_) in &fields {
                let span = declaration
                    .fields
                    .iter()
                    .find(|field| &field.name == name)
                    .map_or(declaration.span, |field| field.span);
                self.check_applications(type_.clone(), span, true);
            }
        }
        for declaration in &program.enums {
            if !declaration.type_parameters.is_empty() {
                continue;
            }
            for case in &declaration.cases {
                let key = (declaration.name.clone(), case.name.clone());
                let Some(payloads) = self.enum_payloads.get(&key).cloned() else {
                    continue;
                };
                self.generic_structs.begin_declaration();
                for payload in &payloads {
                    self.check_applications(payload.clone(), case.span, true);
                }
            }
        }
    }

    /// Resolves `Name<Arguments>` for a generic declaration, checking its arity.
    pub(super) fn resolve_generic_application(
        &mut self,
        name: &str,
        arguments: &[TypeName],
        span: Span,
    ) -> Option<Type> {
        let expected = self.generic_structs.arity(name)?;
        // Checked on the source tree before the resolver recurses into the arguments,
        // so a deep source application cannot exhaust the stack first.
        if !source_nesting_within(arguments, MAX_ARGUMENT_DEPTH) {
            self.report_limit(
                name,
                span,
                InstantiationLimit::ArgumentDepth(MAX_ARGUMENT_DEPTH),
            );
            return None;
        }
        if arguments.len() != expected {
            self.error(
                SemanticErrorKind::GenericArgumentCount {
                    declaration: source_name(name),
                    expected,
                    actual: arguments.len(),
                },
                span,
            );
            return None;
        }
        let resolved = arguments
            .iter()
            .map(|argument| self.resolve_type_inner(argument))
            .collect::<Option<Vec<_>>>()?;
        Some(Type::GenericStruct(Box::new(GenericStructApplication {
            declaration: name.to_owned(),
            arguments: resolved,
        })))
    }

    fn enter_generic_declaration(
        &mut self,
        parameters: &[TypeParameter],
        constraints: &BTreeMap<String, Vec<String>>,
    ) {
        self.current_type_parameters = parameters.iter().map(|item| item.name.clone()).collect();
        self.current_equatable_parameters = constraints
            .iter()
            .filter(|(_, protocols)| {
                protocols.iter().any(|protocol| {
                    BuiltinProtocol::from_name(protocol) == Some(BuiltinProtocol::Equatable)
                })
            })
            .map(|(name, _)| name.clone())
            .collect();
        self.current_protocol_constraints = constraints.clone();
    }

    fn leave_generic_declaration(&mut self) {
        self.current_type_parameters.clear();
        self.current_equatable_parameters.clear();
        self.current_protocol_constraints.clear();
    }

    /// Charges the nodes of `arguments` before any walk, clone or key of them. The
    /// nesting is checked first, so every such operation is bounded by
    /// `MAX_ARGUMENT_DEPTH`. Returns `false` and counts a failure when the arguments
    /// are too deep, the budget is spent, or the context is already exhausted.
    pub(super) fn charge_arguments(
        &mut self,
        declaration: &str,
        arguments: &[Type],
        span: Span,
    ) -> bool {
        if self.generic_structs.exhausted {
            self.generic_structs.failures += 1;
            return false;
        }
        if !arguments.iter().all(|argument| {
            nesting_within(argument, MAX_ARGUMENT_DEPTH, &|name| {
                self.synthetic_result_depth(name)
            })
        }) {
            self.report_limit(
                declaration,
                span,
                InstantiationLimit::ArgumentDepth(MAX_ARGUMENT_DEPTH),
            );
            return false;
        }
        for argument in arguments {
            let charged =
                charge_type_nodes(argument, &mut self.generic_structs.substitution_budget);
            if charged.is_none() {
                self.report_limit(
                    declaration,
                    span,
                    InstantiationLimit::SubstitutionWork(MAX_SUBSTITUTION_WORK),
                );
                return false;
            }
        }
        true
    }

    /// Reports an exceeded budget once for the declaration being checked, and counts
    /// the failure. `exhausted` is set only here, together with the diagnostic, so an
    /// exhausted context has always reported its limit.
    pub(super) fn report_limit(
        &mut self,
        declaration: &str,
        span: Span,
        limit: InstantiationLimit,
    ) {
        self.generic_structs.failures += 1;
        if self.generic_structs.exhausted {
            return;
        }
        self.generic_structs.exhausted = true;
        self.error(
            SemanticErrorKind::InstantiationLimitExceeded {
                declaration: source_name(declaration),
                limit,
            },
            span,
        );
    }

    /// Checks the constraints of the declaration's parameters against `arguments`.
    /// The nesting and the work are checked by `charge_arguments` before this runs.
    pub(super) fn check_generic_arguments(
        &mut self,
        declaration: &str,
        arguments: &[Type],
        span: Span,
    ) -> bool {
        let Some(declared) = self.generic_structs.declarations.get(declaration) else {
            return true;
        };
        let parameters = declared.parameters.clone();
        let constraints = declared.constraints.clone();

        let mut ok = true;
        for (parameter, argument) in parameters.iter().zip(arguments) {
            for protocol in constraints.get(parameter).into_iter().flatten() {
                if !self.type_conforms_to_protocol(argument, protocol) {
                    self.error(
                        SemanticErrorKind::TypeDoesNotConform {
                            type_: argument.clone(),
                            protocol: protocol.clone(),
                        },
                        span,
                    );
                    self.generic_structs.failures += 1;
                    ok = false;
                }
            }
        }
        ok
    }
}
