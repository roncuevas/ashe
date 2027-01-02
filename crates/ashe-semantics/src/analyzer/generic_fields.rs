//! Field reads on generic struct instances (CORE-3c-3.3). Design:
//! `docs/CORE_3C3_DESIGN.md` §6.
//!
//! A read of `instance.field` has the type of the field after substitution. It is
//! enabled only for scalar fields of concrete instances. Every other read reports
//! `semantic.generic_field_unsupported`, which is temporary and is removed with the
//! instance layout and ownership (CORE-3c-4).
//!
//! A read never changes the registry or the instantiation budget of an instance that
//! is already resolved. Only the first resolution of an unregistered instance validates
//! and registers it, as any other use does.

use super::generic_structs::{InstanceState, MAX_SUBSTITUTION_WORK, source_name};
use super::*;
use crate::GenericStructApplication;

/// Scalars that a read of an instance field may copy: integers of every width and
/// signedness (aliases are already resolved), floats, `Bool` and `Char`. Decided by the
/// resolved type, not by the spelling in the source.
fn is_enabled_scalar(type_: &Type) -> bool {
    matches!(
        type_,
        Type::Integer(_) | Type::Float32 | Type::Float64 | Type::Bool | Type::Char
    )
}

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Types `instance.member` where `instance` has the generic application `application`.
    /// Returns `None` after reporting the error, or silently when the instance is already
    /// known to be invalid (its error was reported when it was resolved).
    pub(super) fn generic_instance_field_type(
        &mut self,
        application: GenericStructApplication,
        member: &str,
        span: Span,
    ) -> Option<Type> {
        let declaration = application.declaration.clone();
        let fields = self.generic_structs.fields.get(&declaration)?.clone();
        let Some((_, declared)) = fields.iter().find(|(name, _)| name == member) else {
            self.error(
                SemanticErrorKind::UnknownStructField {
                    struct_name: source_name(&declaration),
                    field_name: member.to_owned(),
                },
                span,
            );
            return None;
        };

        let receiver = Type::GenericStruct(Box::new(application.clone()));
        // A template: its arguments still contain type parameters of a generic body, which
        // have no layout or ownership yet. Reads from templates are blocked (§7.1).
        if contains_type_parameter(&receiver) {
            return self.blocked_generic_field(receiver, member, span);
        }
        self.resolve_instance(&receiver, span)?;

        // Substituted under a private budget of one full expansion. The instance already fit
        // in that budget when it was expanded, and the read must not consume the budget of
        // the context (§6.1). The cost is linear in the size of the receiver, which is
        // bounded by its source and its charged arguments (§9.2, measured later).
        let substitutions: HashMap<String, Type> = self
            .generic_structs
            .declarations
            .get(&declaration)?
            .parameters
            .iter()
            .cloned()
            .zip(application.arguments.iter().cloned())
            .collect();
        let mut budget = MAX_SUBSTITUTION_WORK;
        let Some(field_type) = substitute_type_within(declared, &substitutions, &mut budget, self)
        else {
            self.report_limit(
                &declaration,
                span,
                InstantiationLimit::SubstitutionWork(MAX_SUBSTITUTION_WORK),
            );
            return None;
        };
        if !is_enabled_scalar(&field_type) {
            return self.blocked_generic_field(receiver, member, span);
        }
        Some(field_type)
    }

    /// Makes the instance known before its fields are read. An instance that is already
    /// complete is not revisited, so a read costs no budget. A failed instance stays silent:
    /// its error was reported when it was resolved. An unregistered instance is validated
    /// and registered once, by the same path as any other application.
    fn resolve_instance(&mut self, receiver: &Type, span: Span) -> Option<()> {
        let key = self.instance_key(std::slice::from_ref(receiver));
        match self.generic_structs.instances.get(&key) {
            Some(InstanceState::Complete) => Some(()),
            Some(InstanceState::InProgress | InstanceState::Failed) => None,
            None => self
                .check_applications(receiver.clone(), span, true)
                .then_some(()),
        }
    }

    fn blocked_generic_field(&mut self, type_: Type, member: &str, span: Span) -> Option<Type> {
        self.error(
            SemanticErrorKind::GenericFieldUnsupported {
                type_,
                field_name: member.to_owned(),
            },
            span,
        );
        None
    }
}
