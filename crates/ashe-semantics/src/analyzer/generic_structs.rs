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
use crate::GenericStructApplication;

/// Provisional instantiation budget (CORE-3c-2). These are initial values, not
/// gates, until a reproducible measurement replaces them (design §3 and §5).
const MAX_ARGUMENT_DEPTH: usize = 64;
const MAX_UNIQUE_INSTANCES: usize = 1024;
const MAX_SUBSTITUTION_WORK: usize = 250_000;

#[derive(Clone)]
struct GenericStructDeclaration {
    parameters: Vec<String>,
    span: Span,
    constraints: BTreeMap<String, Vec<String>>,
}

/// Registry state of one instance. Instances are registered as soon as they
/// are entered (depth first), so a re-entry while in progress is an inline cycle.
#[derive(Clone, Copy, Eq, PartialEq)]
enum InstanceState {
    InProgress,
    Complete,
    Failed,
}

/// Generic declarations, their resolved fields and the instance registry of the
/// declaration being validated. The registry is cleared per declaration, so the
/// states of one declaration never depend on the constraints of another.
#[derive(Clone)]
pub(super) struct GenericStructs {
    declarations: HashMap<String, GenericStructDeclaration>,
    fields: HashMap<String, Vec<(String, Type)>>,
    instances: HashMap<Vec<u8>, InstanceState>,
    substitution_budget: usize,
    /// Test hook: production uses [`MAX_UNIQUE_INSTANCES`].
    pub(super) unique_instance_limit: usize,
}

impl Default for GenericStructs {
    fn default() -> Self {
        Self {
            declarations: HashMap::new(),
            fields: HashMap::new(),
            instances: HashMap::new(),
            substitution_budget: MAX_SUBSTITUTION_WORK,
            unique_instance_limit: MAX_UNIQUE_INSTANCES,
        }
    }
}

impl GenericStructs {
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
fn source_name(declaration: &str) -> String {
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
                .insert(declaration.name.clone(), fields);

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
            self.generic_structs.instances.clear();
            self.generic_structs.substitution_budget = MAX_SUBSTITUTION_WORK;
            self.instantiate_generic_struct(&declaration.name, &arguments, declaration.span);
            self.leave_generic_declaration();
        }
    }

    /// Checks the generic applications of concrete declarations that are resolved
    /// before the boundary: struct fields and enum payloads. Each declaration gets
    /// its own registry and budget, as for generic declarations. Function signatures
    /// and bodies are resolved after the boundary and are checked from CORE-3c-3.
    pub(super) fn check_concrete_applications(&mut self) {
        let program = self.program;
        for declaration in &program.structs {
            if !declaration.type_parameters.is_empty() {
                continue;
            }
            let Some(fields) = self.struct_fields.get(&declaration.name).cloned() else {
                continue;
            };
            self.generic_structs.instances.clear();
            self.generic_structs.substitution_budget = MAX_SUBSTITUTION_WORK;
            for (name, type_) in &fields {
                let span = declaration
                    .fields
                    .iter()
                    .find(|field| &field.name == name)
                    .map_or(declaration.span, |field| field.span);
                self.check_applications(type_, span, true);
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
                self.generic_structs.instances.clear();
                self.generic_structs.substitution_budget = MAX_SUBSTITUTION_WORK;
                for payload in &payloads {
                    self.check_applications(payload, case.span, true);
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

    /// Registers and expands one instance, once. Returns whether it is well formed.
    fn instantiate_generic_struct(
        &mut self,
        declaration: &str,
        arguments: &[Type],
        span: Span,
    ) -> bool {
        let instance = Type::GenericStruct(Box::new(GenericStructApplication {
            declaration: declaration.to_owned(),
            arguments: arguments.to_vec(),
        }));
        let key = self.instance_key(std::slice::from_ref(&instance));
        match self.generic_structs.instances.get(&key) {
            Some(InstanceState::InProgress) => {
                self.error(
                    SemanticErrorKind::RecursiveStruct(source_name(declaration)),
                    span,
                );
                return false;
            }
            Some(InstanceState::Complete) => return true,
            Some(InstanceState::Failed) => return false,
            None => {}
        }
        if !self.check_generic_arguments(declaration, arguments, span) {
            return false;
        }
        if self.generic_structs.instances.len() >= self.generic_structs.unique_instance_limit {
            self.error(
                SemanticErrorKind::InstantiationLimitExceeded {
                    declaration: source_name(declaration),
                    limit: InstantiationLimit::UniqueInstances(
                        self.generic_structs.unique_instance_limit,
                    ),
                },
                span,
            );
            return false;
        }

        let errors_before = self.errors.len();
        self.generic_structs
            .instances
            .insert(key.clone(), InstanceState::InProgress);
        let ok = self.expand_generic_fields(declaration, arguments, span);
        let state = if ok && self.errors.len() == errors_before {
            InstanceState::Complete
        } else {
            InstanceState::Failed
        };
        self.generic_structs.instances.insert(key, state);
        ok
    }

    /// Substitutes the resolved fields of `declaration` and checks each result,
    /// expanding the applications reached inline.
    fn expand_generic_fields(&mut self, declaration: &str, arguments: &[Type], span: Span) -> bool {
        let Some(declared) = self.generic_structs.declarations.get(declaration) else {
            return true;
        };
        let substitutions: HashMap<String, Type> = declared
            .parameters
            .iter()
            .cloned()
            .zip(arguments.iter().cloned())
            .collect();
        let fields = self
            .generic_structs
            .fields
            .get(declaration)
            .cloned()
            .unwrap_or_default();
        let mut ok = true;
        for (_, field_type) in &fields {
            let substituted = substitute_type_within(
                field_type,
                &substitutions,
                &mut self.generic_structs.substitution_budget,
            );
            let Some(substituted) = substituted else {
                self.error(
                    SemanticErrorKind::InstantiationLimitExceeded {
                        declaration: source_name(declaration),
                        limit: InstantiationLimit::SubstitutionWork(MAX_SUBSTITUTION_WORK),
                    },
                    span,
                );
                return false;
            };
            ok &= self.check_applications(&substituted, span, true);
        }
        ok
    }

    /// Checks the arguments of one application: nesting depth, the work to walk
    /// them, and the constraints of the declaration's parameters. The depth is
    /// checked before the walk, so the walk recursion is bounded by the depth.
    fn check_generic_arguments(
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

        if !arguments
            .iter()
            .all(|argument| nesting_within(argument, MAX_ARGUMENT_DEPTH))
        {
            self.error(
                SemanticErrorKind::InstantiationLimitExceeded {
                    declaration: source_name(declaration),
                    limit: InstantiationLimit::ArgumentDepth(MAX_ARGUMENT_DEPTH),
                },
                span,
            );
            return false;
        }
        for argument in arguments {
            let charged =
                charge_type_nodes(argument, &mut self.generic_structs.substitution_budget);
            if charged.is_none() {
                self.error(
                    SemanticErrorKind::InstantiationLimitExceeded {
                        declaration: source_name(declaration),
                        limit: InstantiationLimit::SubstitutionWork(MAX_SUBSTITUTION_WORK),
                    },
                    span,
                );
                return false;
            }
        }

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
                    ok = false;
                }
            }
        }
        ok
    }

    /// Checks every application in `type_`. Applications reached `inline` are
    /// instantiated; the others (under `Array` or `Future`) only check their
    /// arguments and constraints.
    fn check_applications(&mut self, type_: &Type, span: Span, inline: bool) -> bool {
        match type_ {
            Type::GenericStruct(application) => {
                let (declaration, arguments) = (&application.declaration, &application.arguments);
                let mut ok = true;
                for argument in arguments {
                    ok &= self.check_applications(argument, span, false);
                }
                let applied = if inline {
                    self.instantiate_generic_struct(declaration, arguments, span)
                } else {
                    self.check_generic_arguments(declaration, arguments, span)
                };
                ok && applied
            }
            Type::Optional(inner) => self.check_applications(inner, span, inline),
            Type::Tuple(elements) => {
                let mut ok = true;
                for element in elements {
                    ok &= self.check_applications(element, span, inline);
                }
                ok
            }
            Type::Array(inner) => self.check_applications(inner, span, false),
            Type::Future(output, error) => {
                let mut ok = self.check_applications(output, span, false);
                if let Some(error) = error {
                    ok &= self.check_applications(error, span, false);
                }
                ok
            }
            _ => true,
        }
    }
}
