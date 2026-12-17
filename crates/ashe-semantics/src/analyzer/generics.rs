use super::*;

// Small generic programs benefit from linear lookup without allocating a hash
// table. Promote once specialization reuse is large enough to amortize it.
const GENERIC_INSTANCE_INDEX_THRESHOLD: usize = 64;

impl<'source, 'program> Analyzer<'source, 'program> {
    pub(super) fn register_generic_instance(
        &mut self,
        function_name: &str,
        type_arguments: Vec<Type>,
    ) -> String {
        if let Some(indices) = &self.generic_instance_indices {
            let key = (function_name.to_owned(), type_arguments);
            if let Some(index) = indices.get(&key) {
                return self.generic_instances[*index].specialized_name.clone();
            }
            let specialized_name = format!("{function_name}$ashe${}", self.generic_instances.len());
            let index = self.generic_instances.len();
            self.generic_instances.push(GenericInstance {
                function_name: key.0.clone(),
                specialized_name: specialized_name.clone(),
                type_arguments: key.1.clone(),
            });
            self.generic_instance_indices
                .as_mut()
                .expect("specialization index remains initialized")
                .insert(key, index);
            return specialized_name;
        }
        if let Some(instance) = self.generic_instances.iter().find(|instance| {
            instance.function_name == function_name && instance.type_arguments == type_arguments
        }) {
            return instance.specialized_name.clone();
        }
        let specialized_name = format!("{function_name}$ashe${}", self.generic_instances.len());
        self.generic_instances.push(GenericInstance {
            function_name: function_name.to_owned(),
            specialized_name: specialized_name.clone(),
            type_arguments,
        });
        if self.generic_instances.len() > GENERIC_INSTANCE_INDEX_THRESHOLD {
            self.generic_instance_indices = Some(
                self.generic_instances
                    .iter()
                    .enumerate()
                    .map(|(index, instance)| {
                        (
                            (
                                instance.function_name.clone(),
                                instance.type_arguments.clone(),
                            ),
                            index,
                        )
                    })
                    .collect(),
            );
        }
        specialized_name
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

                let specialized_name =
                    self.register_generic_instance(&target.function_name, type_arguments.clone());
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
