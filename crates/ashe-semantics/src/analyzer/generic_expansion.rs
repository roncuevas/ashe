//! Iterative expansion of generic struct applications (CORE-3c-2). Design:
//! `docs/CORE_3C_GENERICS_DESIGN.md`; budgets and the registry live in
//! `generic_structs.rs`.
//!
//! The walk keeps its own stack of pending work. It never recurses through
//! instances or through the tuples of a field, so the native stack does not grow
//! with the length of a chain of declarations. The only recursion left is over a
//! single type, bounded by the argument depth and by the source nesting.
//!
//! Accounting happens before work, not after:
//! - the nesting and the nodes of an application's arguments are charged before
//!   they are cloned, keyed or walked (`charge_arguments`);
//! - every pending item that can lead to another instance is charged when it is
//!   pushed, so the stack is bounded by the substitution budget.
//!
//! Failures are counted, not propagated. Every path that reports `false` increments
//! `failures`. An instance is `Complete` only when no failure and no error occurred
//! while its fields were checked. This is the conjunction the recursive walk
//! computed, and the diagnostics come out in the same order.

use std::rc::Rc;

use super::generic_structs::{InstanceState, MAX_SUBSTITUTION_WORK, source_name};
use super::*;
use crate::GenericStructApplication;

/// One pending step of the expansion. Items are popped last-in, first-out, so
/// children are pushed in reverse to be visited in source order.
enum Work {
    /// Checks the applications of one type. `inline` applications are instantiated.
    Check { type_: Type, inline: bool },
    /// Checks the constraints of a non-inline application, after its arguments.
    Constraints {
        declaration: String,
        arguments: Vec<Type>,
    },
    /// Registers and expands an inline application, after its arguments.
    Instantiate {
        declaration: String,
        arguments: Vec<Type>,
    },
    /// Substitutes and checks field `index` of an instance being expanded.
    Field {
        declaration: Rc<str>,
        substitutions: Rc<HashMap<String, Type>>,
        fields: Rc<Vec<(String, Type)>>,
        index: usize,
    },
    /// Settles an instance once its fields have been checked.
    Finish {
        key: Vec<u8>,
        errors_before: usize,
        failures_before: usize,
    },
}

impl Work {
    /// The declaration that charges this item against the budget, if any. Items that
    /// can start an instance or walk substituted fields are charged; plain children
    /// of a type are not, because they are already part of a charged type.
    fn charged_declaration(&self) -> Option<&str> {
        match self {
            Work::Check {
                type_: Type::GenericStruct(application),
                ..
            } => Some(application.declaration.as_str()),
            Work::Instantiate { declaration, .. } => Some(declaration.as_str()),
            Work::Field { declaration, .. } => Some(declaration),
            _ => None,
        }
    }
}

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Whether `instance` is registered as failed, so that its repeated uses stay silent.
    pub(super) fn is_failed_instance(&self, instance: &Type) -> bool {
        let key = self.instance_key(std::slice::from_ref(instance));
        matches!(
            self.generic_structs.instances.get(&key),
            Some(InstanceState::Failed)
        )
    }

    /// Whether `type_` mentions a type parameter, looking through synthetic `Result` components.
    /// The plain `contains_type_parameter` cannot see inside them.
    pub(super) fn is_template_type(&self, type_: &Type) -> bool {
        match type_ {
            Type::TypeParameter(_) => true,
            Type::Array(inner) | Type::Optional(inner) => self.is_template_type(inner),
            Type::Future(output, error) => {
                self.is_template_type(output)
                    || error
                        .as_deref()
                        .is_some_and(|error| self.is_template_type(error))
            }
            Type::Tuple(elements) => elements
                .iter()
                .any(|element| self.is_template_type(element)),
            Type::GenericStruct(application) => application
                .arguments
                .iter()
                .any(|argument| self.is_template_type(argument)),
            Type::Enum(name) => self.synthetic_result_info(name).template,
            _ => false,
        }
    }

    /// Whether a bound violation of this template instance was already reported in the
    /// current function, where its bounds are fixed.
    pub(super) fn template_failure_reported(&self, instance: &Type) -> bool {
        let key = self.instance_key(std::slice::from_ref(instance));
        self.reported_template_failures
            .contains(&(self.current_function_name.clone(), key))
    }

    /// Records a violated bound. A concrete instance becomes `Failed` in the registry, so that
    /// every later use is silent. A template instance is recorded for the current function
    /// only, because its bounds belong to that function.
    pub(super) fn record_failed_instance(&mut self, instance: &Type) {
        let key = self.instance_key(std::slice::from_ref(instance));
        if self.is_template_type(instance) {
            self.reported_template_failures
                .insert((self.current_function_name.clone(), key));
        } else {
            self.generic_structs
                .instances
                .insert(key, InstanceState::Failed);
        }
    }

    /// Checks every application in `type_`, expanding the ones reached `inline`.
    /// Returns whether no failure was reported while checking it.
    pub(super) fn check_applications(&mut self, type_: Type, span: Span, inline: bool) -> bool {
        let failures_before = self.generic_structs.failures;
        let mut pending = Vec::new();
        let mut visited_results = HashSet::new();
        self.schedule(&mut pending, Work::Check { type_, inline }, span);
        while let Some(work) = pending.pop() {
            match work {
                Work::Check { type_, inline } => {
                    self.visit(type_, inline, span, &mut pending, &mut visited_results);
                }
                Work::Constraints {
                    declaration,
                    arguments,
                } => {
                    self.check_constraints(declaration, arguments, span);
                }
                Work::Instantiate {
                    declaration,
                    arguments,
                } => {
                    self.instantiate(declaration, arguments, span, &mut pending);
                }
                Work::Field {
                    declaration,
                    substitutions,
                    fields,
                    index,
                } => {
                    self.expand_field(
                        declaration,
                        substitutions,
                        fields,
                        index,
                        span,
                        &mut pending,
                    );
                }
                Work::Finish {
                    key,
                    errors_before,
                    failures_before,
                } => {
                    let complete = self.generic_structs.failures == failures_before
                        && self.errors.len() == errors_before;
                    let state = if complete {
                        InstanceState::Complete
                    } else {
                        InstanceState::Failed
                    };
                    self.generic_structs.instances.insert(key, state);
                }
            }
        }
        self.generic_structs.failures == failures_before
    }

    /// Pushes `work`, charging one unit of the substitution budget when it can start
    /// an instance. A refused item is counted as a failure and is not run.
    fn schedule(&mut self, pending: &mut Vec<Work>, work: Work, span: Span) {
        if let Some(declaration) = work.charged_declaration() {
            let budget = &mut self.generic_structs.substitution_budget;
            match budget.checked_sub(1) {
                Some(rest) => *budget = rest,
                None => {
                    let declaration = declaration.to_owned();
                    self.report_limit(
                        &declaration,
                        span,
                        InstantiationLimit::SubstitutionWork(MAX_SUBSTITUTION_WORK),
                    );
                    return;
                }
            }
        }
        pending.push(work);
    }

    /// Visits one type: the applications under it are scheduled, the others are
    /// skipped. Arguments of an application are charged before anything else.
    fn visit(
        &mut self,
        type_: Type,
        inline: bool,
        span: Span,
        pending: &mut Vec<Work>,
        visited_results: &mut HashSet<(String, bool)>,
    ) {
        match type_ {
            Type::GenericStruct(application) => {
                let GenericStructApplication {
                    declaration,
                    arguments,
                } = *application;
                if self.generic_structs.exhausted {
                    self.generic_structs.failures += 1;
                    return;
                }
                if !self.charge_arguments(&declaration, &arguments, span) {
                    return;
                }
                // Pushed bottom to top: the step after the arguments, then the arguments.
                let after = if inline {
                    Work::Instantiate {
                        declaration: declaration.clone(),
                        arguments: arguments.clone(),
                    }
                } else {
                    Work::Constraints {
                        declaration,
                        arguments: arguments.clone(),
                    }
                };
                self.schedule(pending, after, span);
                for argument in arguments.into_iter().rev() {
                    self.schedule(
                        pending,
                        Work::Check {
                            type_: argument,
                            inline: false,
                        },
                        span,
                    );
                }
            }
            Type::Optional(inner) => {
                self.schedule(
                    pending,
                    Work::Check {
                        type_: *inner,
                        inline,
                    },
                    span,
                );
            }
            Type::Enum(name) => {
                // A synthetic `Result` holds its components: their applications are checked too.
                // Results are shared by name, so each is walked once per validation and mode:
                // an unshared walk doubles with every level of a chain of aliases.
                if !visited_results.insert((name.clone(), inline)) {
                    return;
                }
                if let Some((success, failure)) = self.synthetic_result_components(&name) {
                    self.schedule(
                        pending,
                        Work::Check {
                            type_: failure,
                            inline,
                        },
                        span,
                    );
                    self.schedule(
                        pending,
                        Work::Check {
                            type_: success,
                            inline,
                        },
                        span,
                    );
                }
            }
            Type::Tuple(elements) => {
                for element in elements.into_iter().rev() {
                    self.schedule(
                        pending,
                        Work::Check {
                            type_: element,
                            inline,
                        },
                        span,
                    );
                }
            }
            Type::Array(inner) => {
                self.schedule(
                    pending,
                    Work::Check {
                        type_: *inner,
                        inline: false,
                    },
                    span,
                );
            }
            Type::Future(output, error) => {
                if let Some(error) = error {
                    self.schedule(
                        pending,
                        Work::Check {
                            type_: *error,
                            inline: false,
                        },
                        span,
                    );
                }
                self.schedule(
                    pending,
                    Work::Check {
                        type_: *output,
                        inline: false,
                    },
                    span,
                );
            }
            _ => {}
        }
    }

    /// Checks the bounds of one application that is not expanded, once per instance: a
    /// concrete instance that already failed is silent, and a template failure is reported once
    /// per function, as in `instantiate` (CORE-3c-3.4).
    fn check_constraints(&mut self, declaration: String, arguments: Vec<Type>, span: Span) {
        let templated = arguments
            .iter()
            .any(|argument| self.is_template_type(argument));
        if templated {
            let application = Type::GenericStruct(Box::new(GenericStructApplication {
                declaration: declaration.clone(),
                arguments: arguments.clone(),
            }));
            if self.template_failure_reported(&application) {
                return;
            }
            if !self.check_generic_arguments(&declaration, &arguments, span) {
                self.record_failed_instance(&application);
            }
            return;
        }
        let key = self.instance_key(&arguments);
        if matches!(
            self.generic_structs.instances.get(&key),
            Some(InstanceState::Failed)
        ) {
            self.generic_structs.failures += 1;
            return;
        }
        if !self.check_generic_arguments(&declaration, &arguments, span) {
            self.generic_structs
                .instances
                .insert(key, InstanceState::Failed);
        }
    }

    /// Registers one instance, once, and schedules its expansion. The arguments were
    /// charged when the application was visited.
    fn instantiate(
        &mut self,
        declaration: String,
        arguments: Vec<Type>,
        span: Span,
        pending: &mut Vec<Work>,
    ) {
        let instance = Type::GenericStruct(Box::new(GenericStructApplication {
            declaration,
            arguments,
        }));
        let key = self.instance_key(std::slice::from_ref(&instance));
        let (declaration, arguments) = match instance {
            Type::GenericStruct(application) => {
                let GenericStructApplication {
                    declaration,
                    arguments,
                } = *application;
                (declaration, arguments)
            }
            _ => return,
        };
        // A template instance (its arguments mention a type parameter) checks its bounds on
        // every use: its bounds belong to the declaring function, so a cached state from
        // another function with other bounds must not decide it (CORE-3c-3.4).
        let templated = arguments
            .iter()
            .any(|argument| self.is_template_type(argument));
        if templated {
            let application = Type::GenericStruct(Box::new(GenericStructApplication {
                declaration: declaration.clone(),
                arguments: arguments.clone(),
            }));
            if self.template_failure_reported(&application) {
                return;
            }
            if !self.check_generic_arguments(&declaration, &arguments, span) {
                self.record_failed_instance(&application);
                return;
            }
        }
        match self.generic_structs.instances.get(&key) {
            Some(InstanceState::InProgress) => {
                self.error(
                    SemanticErrorKind::RecursiveStruct(source_name(&declaration)),
                    span,
                );
                self.generic_structs.failures += 1;
                return;
            }
            Some(InstanceState::Complete) => return,
            Some(InstanceState::Failed) => {
                self.generic_structs.failures += 1;
                return;
            }
            None => {}
        }
        if !templated && !self.check_generic_arguments(&declaration, &arguments, span) {
            // A concrete instance that violates a bound is Failed, so a later use is silent.
            self.generic_structs
                .instances
                .insert(key, InstanceState::Failed);
            return;
        }
        if self.generic_structs.context_instances >= self.generic_structs.unique_instance_limit {
            let limit = self.generic_structs.unique_instance_limit;
            self.report_limit(
                &declaration,
                span,
                InstantiationLimit::UniqueInstances(limit),
            );
            return;
        }

        let errors_before = self.errors.len();
        let failures_before = self.generic_structs.failures;
        self.generic_structs.context_instances += 1;
        self.generic_structs
            .instances
            .insert(key.clone(), InstanceState::InProgress);
        self.schedule(
            pending,
            Work::Finish {
                key,
                errors_before,
                failures_before,
            },
            span,
        );

        let Some(parameters) = self
            .generic_structs
            .declarations
            .get(&declaration)
            .map(|declared| declared.parameters.clone())
        else {
            return;
        };
        let fields = self
            .generic_structs
            .fields
            .get(&declaration)
            .cloned()
            .unwrap_or_default();
        let substitutions: HashMap<String, Type> = parameters.into_iter().zip(arguments).collect();
        let declaration: Rc<str> = Rc::from(declaration.as_str());
        self.schedule(
            pending,
            Work::Field {
                declaration,
                substitutions: Rc::new(substitutions),
                fields,
                index: 0,
            },
            span,
        );
    }

    /// Substitutes field `index` and schedules its check, then the next field. A
    /// field that cannot be substituted stops the instance, as in the recursive walk.
    fn expand_field(
        &mut self,
        declaration: Rc<str>,
        substitutions: Rc<HashMap<String, Type>>,
        fields: Rc<Vec<(String, Type)>>,
        index: usize,
        span: Span,
        pending: &mut Vec<Work>,
    ) {
        let Some((_, field_type)) = fields.get(index) else {
            return;
        };
        if self.generic_structs.exhausted {
            self.generic_structs.failures += 1;
            return;
        }
        // The budget is moved out of the registry while the analyzer rebuilds any synthetic
        // `Result` in the field, because both borrow `self`.
        let mut budget = self.generic_structs.substitution_budget;
        let substituted = substitute_type_within(field_type, &substitutions, &mut budget, self);
        self.generic_structs.substitution_budget = budget;
        let Some(substituted) = substituted else {
            self.report_limit(
                &declaration,
                span,
                InstantiationLimit::SubstitutionWork(MAX_SUBSTITUTION_WORK),
            );
            return;
        };
        if index + 1 < fields.len() {
            self.schedule(
                pending,
                Work::Field {
                    declaration: declaration.clone(),
                    substitutions,
                    fields,
                    index: index + 1,
                },
                span,
            );
        }
        self.schedule(
            pending,
            Work::Check {
                type_: substituted,
                inline: true,
            },
            span,
        );
    }
}
