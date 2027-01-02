//! Constructors of generic structs (CORE-3c-3.2). `Box(value: 42)` infers the declaration's type
//! parameters from its field values and the expected type, with the same inference as generic
//! function calls, then registers the instance through the CORE-3c-2 registry.

use super::generic_calls::{ConflictStyle, InferenceSite};
use super::*;
use ashe_ast::StructFieldValue;

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Types a literal of the generic struct `name`. Returns `None` when the literal has an error;
    /// the error is already reported, and no instance is registered from it.
    pub(super) fn generic_struct_literal_type(
        &mut self,
        span: Span,
        name: &str,
        fields: &[StructFieldValue],
        symbols: &HashMap<String, LocalBinding>,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let parameters = self
            .generic_structs
            .declarations
            .get(name)?
            .parameters
            .clone();
        let declared = self.generic_structs.fields.get(name)?.clone();

        // Labels are checked as for concrete structs: each field once, and each name declared.
        let mut initialized = HashSet::new();
        let mut provided: Vec<Option<&StructFieldValue>> = vec![None; declared.len()];
        let mut unknown = false;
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
            match declared
                .iter()
                .position(|(declared_name, _)| declared_name == &field.name)
            {
                Some(index) => provided[index] = Some(field),
                None => {
                    unknown = true;
                    self.error(
                        SemanticErrorKind::UnknownStructField {
                            struct_name: name.to_owned(),
                            field_name: field.name.clone(),
                        },
                        field.span,
                    );
                    self.expression_type(&field.value, symbols);
                }
            }
        }
        let missing = declared
            .iter()
            .filter(|(field_name, _)| !initialized.contains(field_name))
            .map(|(field_name, _)| field_name.clone())
            .collect::<Vec<_>>();
        if unknown || !missing.is_empty() {
            // An incomplete literal infers nothing. The values it gives are typed for their own
            // diagnostics, and only once: the duplicate and unknown ones were typed above.
            if !missing.is_empty() {
                self.error(SemanticErrorKind::MissingStructFields(missing), span);
            }
            for field in provided.iter().flatten() {
                self.expression_type(&field.value, symbols);
            }
            return None;
        }

        // Evidence is taken in declaration order of the fields, whatever the order of the labels.
        let mut arguments: Vec<&Expression> = Vec::with_capacity(declared.len());
        let mut parameter_types: Vec<Option<Type>> = Vec::with_capacity(declared.len());
        let mut field_names = Vec::with_capacity(declared.len());
        for (index, field) in provided.iter().enumerate() {
            let Some(field) = field else { continue };
            arguments.push(&field.value);
            parameter_types.push(Some(declared[index].1.clone()));
            field_names.push(declared[index].0.clone());
        }

        let shape = Type::GenericStruct(Box::new(GenericStructApplication {
            declaration: name.to_owned(),
            arguments: parameters
                .iter()
                .map(|parameter| Type::TypeParameter(parameter.clone()))
                .collect(),
        }));
        let site = InferenceSite {
            parameter_types: &parameter_types,
            type_parameters: &parameters,
            return_type: Some(&shape),
            span,
        };
        let substitutions = self.infer_generic_substitutions(
            &site,
            &arguments,
            symbols,
            expected,
            ConflictStyle::Fields(field_names),
        )?;
        let resolved = parameters
            .iter()
            .map(|parameter| substitutions.get(parameter).cloned())
            .collect::<Option<Vec<_>>>()?;
        let result = Type::GenericStruct(Box::new(GenericStructApplication {
            declaration: name.to_owned(),
            arguments: resolved.clone(),
        }));
        // A failed instance was reported at its first use, so this use stays silent.
        if self.is_failed_instance(&result) || self.template_failure_reported(&result) {
            return None;
        }
        if !self.check_generic_arguments(name, &resolved, span) {
            self.record_failed_instance(&result);
            return None;
        }
        // Blocked in async bodies and task bodies, which share `current_function_is_async`
        // (CORE-3c-3.4, P3). The value stays typed, so its uses do not cascade.
        if self.current_function_is_async {
            self.block_generic_position(
                crate::GenericPosition::AsyncOrTaskBody,
                result.clone(),
                span,
            );
        }
        // A constructed value is a whole instance, so it is expanded (and deduplicated) as such.
        if !self.check_applications(result.clone(), span, true) {
            return None;
        }
        Some(result)
    }
}
