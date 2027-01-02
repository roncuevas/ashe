use super::*;

// Small generic programs benefit from linear lookup without allocating a hash
// table. Promote once specialization reuse is large enough to amortize it.
const GENERIC_INSTANCE_INDEX_THRESHOLD: usize = 64;

impl<'source, 'program> Analyzer<'source, 'program> {
    /// Canonical key of a specialization's argument list. Synthetic `Result`
    /// enums are encoded by their components, never by their discovery-order name.
    pub(super) fn instance_key(&self, type_arguments: &[Type]) -> Vec<u8> {
        canonical_key(type_arguments, &|name| {
            self.synthetic_result_components(name)
        })
    }

    pub(super) fn synthetic_result_components(&self, name: &str) -> Option<(Type, Type)> {
        self.result_enum_components.get(name).cloned()
    }

    pub(super) fn synthetic_result_info(&self, name: &str) -> SyntheticResultInfo {
        self.result_enum_info.get(name).copied().unwrap_or_default()
    }

    /// The nesting depth of a synthetic `Result`, or `None` for any other name.
    pub(super) fn synthetic_result_depth(&self, name: &str) -> Option<usize> {
        self.result_enum_info.get(name).map(|info| info.depth)
    }

    /// Returns the deterministic name of the specialization of `function_name`
    /// for `type_arguments`, registering it on first use. Identity is the
    /// canonical key (`specialization_identity`), so an equal argument list
    /// always reuses one instance.
    pub(super) fn register_generic_instance(
        &mut self,
        function_name: &str,
        type_arguments: Vec<Type>,
    ) -> Result<String, SemanticErrorKind> {
        let key = self.instance_key(&type_arguments);
        if let Some(indices) = &self.generic_instance_indices {
            if let Some(index) = indices.get(&(function_name.to_owned(), key.clone())) {
                return Ok(self.generic_instances[*index].specialized_name.clone());
            }
        } else if let Some(instance) = self.generic_instances.iter().find(|instance| {
            instance.function_name == function_name
                && self.instance_key(&instance.type_arguments) == key
        }) {
            return Ok(instance.specialized_name.clone());
        }

        let digest = (self.specialization_digest)(&key);
        let specialized_name = mangled_name(function_name, &digest);
        if self.specialized_name_keys.contains_key(&specialized_name) {
            // Lookup missed, so the existing holder of this name has another key.
            return Err(SemanticErrorKind::SpecializationNameCollision(
                specialized_name,
            ));
        }
        self.specialized_name_keys
            .insert(specialized_name.clone(), key.clone());

        let index = self.generic_instances.len();
        self.generic_instances.push(GenericInstance {
            function_name: function_name.to_owned(),
            specialized_name: specialized_name.clone(),
            type_arguments,
        });
        if let Some(indices) = &mut self.generic_instance_indices {
            indices.insert((function_name.to_owned(), key), index);
        } else if self.generic_instances.len() > GENERIC_INSTANCE_INDEX_THRESHOLD {
            self.generic_instance_indices = Some(
                self.generic_instances
                    .iter()
                    .enumerate()
                    .map(|(index, instance)| {
                        (
                            (
                                instance.function_name.clone(),
                                self.instance_key(&instance.type_arguments),
                            ),
                            index,
                        )
                    })
                    .collect(),
            );
        }
        Ok(specialized_name)
    }

    pub(super) fn expand_generic_instances(&mut self) {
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

                let specialized_name = match self
                    .register_generic_instance(&target.function_name, type_arguments.clone())
                {
                    Ok(name) => name,
                    Err(kind) => {
                        self.error(kind, span);
                        break;
                    }
                };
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
}

impl<'source, 'program> SyntheticResults for Analyzer<'source, 'program> {
    fn result_components(&self, name: &str) -> Option<(Type, Type)> {
        // A Result without a type parameter is the same after any substitution.
        if !self.synthetic_result_info(name).template {
            return None;
        }
        self.synthetic_result_components(name)
    }

    fn result_of(&mut self, success: Type, failure: Type) -> Type {
        self.result_enum_type(success, failure)
    }
}
