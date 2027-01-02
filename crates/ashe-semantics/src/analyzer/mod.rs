use super::*;

mod specialization_identity;

use specialization_identity::{canonical_key, mangled_name};

/// Test hook: analyzes with a smaller limit on the instances of one generic
/// declaration, to exercise `semantic.instantiation_limit_exceeded`.
#[cfg(test)]
pub(crate) fn analyze_with_unique_instance_limit(
    source: &str,
    program: &Program,
    limit: usize,
) -> Result<Analysis, Vec<SemanticError>> {
    let mut analyzer = Analyzer::new(source, program, true);
    analyzer.generic_structs.unique_instance_limit = limit;
    analyzer.run()
}

/// Test hook: analyzes with a substitution budget of `limit` units in every context, to
/// measure how much substitution work a program needs. Production never calls it.
#[cfg(test)]
pub(crate) fn analyze_with_substitution_work_limit(
    source: &str,
    program: &Program,
    limit: usize,
) -> Result<Analysis, Vec<SemanticError>> {
    let mut analyzer = Analyzer::new(source, program, true);
    analyzer.generic_structs.substitution_work_limit = limit;
    analyzer.run()
}

/// Test hook: analyzes with a replacement specialization digest, to force
/// name collisions. Production code never calls it.
#[cfg(test)]
pub(crate) fn analyze_with_specialization_digest(
    source: &str,
    program: &Program,
    digest: specialization_identity::DigestFn,
) -> Result<Analysis, Vec<SemanticError>> {
    let mut analyzer = Analyzer::new(source, program, true);
    analyzer.specialization_digest = digest;
    analyzer.run()
}

/// What a synthetic `Result` holds, recorded once when it is created.
#[derive(Clone, Copy, Default)]
pub(super) struct SyntheticResultInfo {
    /// A component contains a generic struct instance.
    pub(super) generic_instance: bool,
    /// A component contains a type parameter.
    pub(super) template: bool,
    /// Levels of nesting, counting the `Result` itself.
    pub(super) depth: usize,
}

#[derive(Clone)]
pub(super) struct Analyzer<'source, 'program> {
    source: &'source str,
    line_index: Option<super::source_position::SourceLineIndex>,
    program: &'program Program,
    signatures: HashMap<String, Signature>,
    function_signatures: Vec<Signature>,
    errors: Vec<SemanticError>,
    expression_types: HashMap<Span, Type>,
    /// Whether one span was typed more than once. Recovery from an error may
    /// do it; a program that checks must not.
    retyped: bool,
    single_use_future_expressions: HashSet<Span>,
    future_value_expressions: HashSet<Span>,
    exact_integer_conversions: HashSet<Span>,
    constant_integers: HashMap<Span, i128>,
    current_function_throws: Option<Type>,
    current_function_is_async: bool,
    taskgroup_depth: usize,
    current_function_is_generic: bool,
    current_function_name: String,
    task_capture_contexts: Vec<TaskCaptureContext>,
    task_error_contexts: Vec<TaskErrorContext>,
    task_captures: HashMap<Span, Vec<super::TaskCapture>>,
    task_error_types: HashMap<Span, Type>,
    loop_depth: usize,
    caught_errors: Vec<Type>,
    try_depth: usize,
    enum_cases: HashMap<String, Vec<String>>,
    enum_payloads: HashMap<(String, String), Vec<Type>>,
    synthetic_enums: Vec<SyntheticEnum>,
    result_enum_names: HashMap<(Type, Type), String>,
    /// Inverse of `result_enum_names`: components by synthetic name, for
    /// constant-time canonical identity of Result arguments.
    result_enum_components: HashMap<String, (Type, Type)>,
    /// Per synthetic `Result`, fixed when it is created. Predicates over a shared `Result` read
    /// these instead of walking its components again.
    result_enum_info: HashMap<String, SyntheticResultInfo>,
    struct_names: HashSet<String>,
    struct_fields: HashMap<String, Vec<(String, Type)>>,
    type_alias_declarations: HashMap<String, TypeAliasDecl>,
    type_aliases: HashMap<String, Type>,
    resolving_type_aliases: HashSet<String>,
    equatable_types: HashSet<String>,
    protocol_names: HashSet<String>,
    protocol_properties: HashMap<String, Vec<(String, Type)>>,
    protocol_conformances: HashSet<(String, String)>,
    current_type_parameters: HashSet<String>,
    current_equatable_parameters: HashSet<String>,
    current_protocol_constraints: BTreeMap<String, Vec<String>>,
    generic_structs: generic_structs::GenericStructs,
    /// Spans that already hold a `semantic.generic_position_unsupported` report, so one use
    /// is reported once even when two checks reach it (CORE-3c-3.4).
    generic_position_spans: HashSet<(usize, usize)>,
    /// Template instances whose bound violation was reported in a function, keyed by that
    /// function and the instance key. Within one function the bounds are fixed, so a repeated
    /// use is silent; another function has its own bounds and reports its own violation.
    reported_template_failures: HashSet<(String, Vec<u8>)>,
    generic_instances: Vec<GenericInstance>,
    generic_instance_indices: Option<HashMap<(String, Vec<u8>), usize>>,
    /// Canonical key of every registered specialization name. Detects a name
    /// shared by two distinct keys in constant time, at every instance count.
    specialized_name_keys: HashMap<String, Vec<u8>>,
    /// Names specializations from their canonical key. Tests replace it to
    /// force a collision; production uses `specialization_identity::default_digest`.
    specialization_digest: specialization_identity::DigestFn,
    generic_call_targets: HashMap<Span, String>,
    generic_call_templates: HashMap<(String, Span), GenericCallTarget>,
    specialized_generic_call_targets: HashMap<(String, Span), String>,
    profile: crate::profile::Profile,
    require_entry_point: bool,
    unsafe_depth: usize,
    foreign_functions: HashMap<String, super::ForeignFunctionInfo>,
    exported_functions: HashMap<String, String>,
    /// `None` unless the caller asked for references.
    recorder: Option<Recorder>,
}

#[derive(Clone, Default)]
struct TaskCaptureContext {
    available: HashMap<String, TaskCaptureBinding>,
    used: BTreeMap<String, super::TaskCapture>,
}

#[derive(Clone, Default)]
struct TaskErrorContext {
    failure_types: Vec<Type>,
    conflict_reported: bool,
}

#[derive(Clone)]
struct TaskCaptureBinding {
    type_: Option<Type>,
    mutable: bool,
    copyable: bool,
    definition: DefinitionId,
}

mod builtins;
mod calls;
mod declarations;
mod expressions;
mod ffi;
mod generic_calls;
mod generic_expansion;
mod generic_fields;
mod generic_positions;
mod generic_struct_literals;
mod generic_structs;
mod generics;
mod protocols;
mod signatures;
mod statement_bindings;
mod statements;
mod types;

pub use ffi::is_valid_portable_c_identifier;

impl<'source, 'program> Analyzer<'source, 'program> {
    fn record_task_error_type(&mut self, error_type: Type, span: Span) -> bool {
        let Some(context) = self.task_error_contexts.last_mut() else {
            return false;
        };
        if context.failure_types.contains(&error_type) {
            return true;
        }
        if let Some(first) = context.failure_types.first().cloned() {
            let should_report = !context.conflict_reported;
            context.conflict_reported = true;
            context.failure_types.push(error_type.clone());
            if should_report {
                self.error(
                    super::SemanticErrorKind::TaskBlockMultipleErrorTypes {
                        first,
                        second: error_type,
                    },
                    span,
                );
            }
            return true;
        }
        context.failure_types.push(error_type);
        true
    }

    pub(super) fn record_references(&mut self) {
        self.recorder = Some(Recorder::new(self.program));
    }

    fn record_member(&mut self, span: Span, kind: MemberKind, owner: &str, name: &str) {
        if let Some(recorder) = &mut self.recorder {
            recorder.record_member(span, kind, owner, name);
        }
    }

    /// The id for a new binding: zero, and no work, unless recording.
    fn define(&mut self, name: &str, parameter: bool, span: Span) -> DefinitionId {
        self.recorder
            .as_mut()
            .map_or(0, |recorder| recorder.define(name, parameter, span))
    }

    fn record_use(&mut self, span: Span, definition: DefinitionId) {
        if let Some(recorder) = &mut self.recorder {
            recorder.record_use(span, definition);
        }
    }

    pub(super) fn new(
        source: &'source str,
        program: &'program Program,
        require_entry_point: bool,
    ) -> Self {
        // Payload-free synthetic cases are registered so `Copyable` can be
        // checked per case, exactly as for any user-declared enum.
        let synthetic_enums = vec![
            SyntheticEnum {
                name: "ArithmeticError".to_owned(),
                cases: vec![
                    SyntheticEnumCase {
                        name: "overflow".to_owned(),
                        payload_types: Vec::new(),
                    },
                    SyntheticEnumCase {
                        name: "divisionByZero".to_owned(),
                        payload_types: Vec::new(),
                    },
                ],
            },
            SyntheticEnum {
                name: "ConversionError".to_owned(),
                cases: ["outOfRange", "fractional", "nonFinite"]
                    .into_iter()
                    .map(|name| SyntheticEnumCase {
                        name: name.to_owned(),
                        payload_types: Vec::new(),
                    })
                    .collect(),
            },
        ];
        let enum_payloads = synthetic_enums
            .iter()
            .flat_map(|enum_| {
                enum_.cases.iter().map(move |case| {
                    (
                        (enum_.name.clone(), case.name.clone()),
                        case.payload_types.clone(),
                    )
                })
            })
            .collect();
        Self {
            source,
            line_index: None,
            program,
            signatures: HashMap::new(),
            function_signatures: Vec::new(),
            errors: Vec::new(),
            expression_types: HashMap::new(),
            retyped: false,
            single_use_future_expressions: HashSet::new(),
            future_value_expressions: HashSet::new(),
            exact_integer_conversions: HashSet::new(),
            constant_integers: HashMap::new(),
            current_function_throws: None,
            current_function_is_async: false,
            taskgroup_depth: 0,
            current_function_is_generic: false,
            current_function_name: String::new(),
            task_capture_contexts: Vec::new(),
            task_error_contexts: Vec::new(),
            task_captures: HashMap::new(),
            task_error_types: HashMap::new(),
            loop_depth: 0,
            caught_errors: Vec::new(),
            try_depth: 0,
            enum_cases: HashMap::from([
                (
                    "ArithmeticError".to_owned(),
                    vec!["overflow".to_owned(), "divisionByZero".to_owned()],
                ),
                (
                    "ConversionError".to_owned(),
                    vec![
                        "outOfRange".to_owned(),
                        "fractional".to_owned(),
                        "nonFinite".to_owned(),
                    ],
                ),
            ]),
            enum_payloads,
            synthetic_enums,
            result_enum_names: HashMap::new(),
            result_enum_components: HashMap::new(),
            result_enum_info: HashMap::new(),
            struct_names: HashSet::new(),
            struct_fields: HashMap::new(),
            type_alias_declarations: HashMap::new(),
            type_aliases: HashMap::new(),
            resolving_type_aliases: HashSet::new(),
            equatable_types: HashSet::new(),
            protocol_names: HashSet::new(),
            protocol_properties: HashMap::new(),
            protocol_conformances: HashSet::new(),
            current_type_parameters: HashSet::new(),
            current_equatable_parameters: HashSet::new(),
            current_protocol_constraints: BTreeMap::new(),
            generic_structs: generic_structs::GenericStructs::default(),
            generic_position_spans: HashSet::new(),
            reported_template_failures: HashSet::new(),
            generic_instances: Vec::new(),
            generic_instance_indices: None,
            specialized_name_keys: HashMap::new(),
            specialization_digest: specialization_identity::default_digest,
            generic_call_targets: HashMap::new(),
            generic_call_templates: HashMap::new(),
            specialized_generic_call_targets: HashMap::new(),
            profile: crate::profile::Profile::new(),
            require_entry_point,
            recorder: None,
            unsafe_depth: 0,
            foreign_functions: HashMap::new(),
            exported_functions: HashMap::new(),
        }
    }

    pub(super) fn run(self) -> Result<Analysis, Vec<SemanticError>> {
        self.run_recording().map(|(analysis, _)| analysis)
    }

    pub(super) fn run_recording(mut self) -> Result<(Analysis, Recorded), Vec<SemanticError>> {
        self.collect_protocols();
        self.collect_enums();
        self.collect_struct_names();
        self.collect_type_aliases();
        self.collect_struct_fields();
        self.collect_enum_payloads();
        self.collect_protocol_properties();
        self.collect_type_conformances();
        // Generic structs are validated after the concrete types they may constrain are
        // collected, so constraint checks see their conformances and fields (CORE-3c-2).
        self.resolve_generic_struct_fields();
        self.validate_generic_struct_declarations();
        self.check_concrete_applications();
        // Temporary CORE-3b boundary: no instance reaches lowering. The declarations are rejected
        // here, but the rest of the program is still checked, so that real errors in bodies and in
        // constructors are reported with their own diagnostics (CORE-3c-3.2). The reported
        // boundary makes the result an error, so no instance is expanded.
        self.reject_generic_declarations();
        self.validate_value_type_layouts();
        self.collect_signatures();
        self.collect_foreign_signatures();
        self.infer_expression_body_returns();
        self.collect_export_signatures();
        if self.require_entry_point {
            self.validate_entry_point();
        }
        for (function, signature) in self
            .program
            .functions
            .iter()
            .zip(self.function_signatures.clone())
        {
            self.generic_structs.begin_function_context();
            self.check_function(function, &signature);
        }

        let ownership_started = self.profile.start();
        let (ownership_transfers, move_errors) = super::move_analysis::analyze(
            self.source,
            self.line_index.clone(),
            self.program,
            std::mem::take(&mut self.single_use_future_expressions),
            std::mem::take(&mut self.future_value_expressions),
            &self.task_captures,
            self.task_error_types
                .keys()
                .copied()
                .chain(
                    self.expression_types
                        .iter()
                        .filter(|(_, type_)| matches!(type_, Type::Future(_, Some(_))))
                        .map(|(span, _)| *span),
                )
                .collect(),
        );
        self.profile.record("ownership_analysis", ownership_started);
        self.errors.extend(move_errors);

        if self.errors.is_empty() {
            let monomorphization_started = self.profile.start();
            self.expand_generic_instances();
            self.profile
                .record("monomorphization", monomorphization_started);
        }

        self.profile.report();
        if self.errors.is_empty() {
            let references = self
                .recorder
                .take()
                .map(Recorder::finish)
                .unwrap_or_default();
            // `ashe types` reports this map, so a span must name one type.
            debug_assert!(!self.retyped, "one expression was typed twice");
            let analysis = Analysis {
                expression_types: self.expression_types,
                constant_integers: self.constant_integers,
                type_aliases: self.type_aliases,
                enum_payloads: self.enum_payloads,
                synthetic_enums: self.synthetic_enums,
                struct_fields: self.struct_fields,
                generic_instances: self.generic_instances,
                generic_call_targets: self.generic_call_targets,
                specialized_generic_call_targets: self.specialized_generic_call_targets,
                inferred_function_returns: self
                    .program
                    .functions
                    .iter()
                    .filter(|function| function.expression_body)
                    .filter_map(|function| {
                        self.signatures
                            .get(&function.name)
                            .and_then(|signature| signature.return_type.clone())
                            .map(|return_type| (function.name.clone(), return_type))
                    })
                    .collect(),
                ownership_transfers,
                exact_integer_conversions: self.exact_integer_conversions,
                task_captures: self.task_captures,
                task_error_types: self.task_error_types,
                foreign_functions: self.foreign_functions,
                exported_functions: self.exported_functions,
                library_mode: !self.require_entry_point,
            };
            Ok((analysis, references))
        } else {
            Err(self.errors)
        }
    }
}
