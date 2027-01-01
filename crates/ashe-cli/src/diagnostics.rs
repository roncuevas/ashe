use std::fmt::Write as _;
use std::path::Path;

use ashe_codegen_llvm::{CodegenError, CodegenErrorKind};
use ashe_ir::{LoweringError, LoweringErrorKind};
use ashe_lexer::LexErrorKind;
use ashe_modules::{ModuleError, ModuleErrorKind, ModuleSource, SourceFile};
use ashe_parser::{FrontendError, ParseErrorKind};
use ashe_semantics::{SemanticError, SemanticErrorKind};

#[derive(Debug)]
pub struct Diagnostic {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) file: String,
    pub(crate) range: Option<(usize, usize)>,
    pub(crate) location: Option<(usize, usize)>,
    /// Ids to choose among; written only when present.
    pub(crate) candidates: Vec<String>,
}

pub fn file_error(path: &Path, action: &str, error: &std::io::Error) -> Diagnostic {
    diagnostic(
        "io.source_file",
        format!("error {action}: {error}"),
        path,
        None,
        None,
    )
}

pub fn invalid_source_encoding(
    path: &Path,
    bytes: &[u8],
    valid_up_to: usize,
    error_len: Option<usize>,
) -> Diagnostic {
    let valid_prefix = std::str::from_utf8(&bytes[..valid_up_to])
        .expect("UTF-8 error offset ends at a valid prefix");
    let end = error_len.map_or(bytes.len(), |length| valid_up_to.saturating_add(length));
    diagnostic(
        "source.invalid_utf8",
        format!("source file is not valid UTF-8 at byte {valid_up_to}"),
        path,
        Some((valid_up_to, end)),
        Some(position(valid_prefix, valid_prefix.len())),
    )
}

pub fn frontend(path: &Path, error: &FrontendError) -> Vec<Diagnostic> {
    match error {
        FrontendError::Lexical(errors) => errors
            .iter()
            .map(|error| {
                let code = match &error.kind {
                    LexErrorKind::UnexpectedCharacter(_) => "lexer.unexpected_character",
                    LexErrorKind::UnterminatedString => "lexer.unterminated_string",
                    LexErrorKind::UnterminatedCharacter => "lexer.unterminated_character",
                };
                diagnostic(
                    code,
                    format!("lexical error: {:?}", error.kind),
                    path,
                    Some((error.span.start, error.span.end)),
                    Some((error.line, error.column)),
                )
            })
            .collect(),
        FrontendError::Syntax(error) => {
            let code = match &error.kind {
                ParseErrorKind::UnexpectedToken { .. } => "parser.unexpected_token",
                ParseErrorKind::ExpectedExpression { .. } => "parser.expected_expression",
                ParseErrorKind::InvalidStringEscape(_) => "parser.invalid_string_escape",
                ParseErrorKind::InvalidCharacterLiteral => "parser.invalid_character_literal",
                ParseErrorKind::InvalidInterpolation => "parser.invalid_interpolation",
                ParseErrorKind::NestedInterpolation => "parser.nested_interpolation",
                ParseErrorKind::ExpectedAsyncCall => "parser.expected_async_call",
                ParseErrorKind::ImportAfterDeclaration => "parser.import_after_declaration",
                ParseErrorKind::VisibilityWithoutDeclaration => {
                    "parser.visibility_without_declaration"
                }
            };
            vec![diagnostic(
                code,
                error.to_string(),
                path,
                Some((error.span.start, error.span.end)),
                Some((error.line, error.column)),
            )]
        }
    }
}

pub fn modules(errors: &[ModuleError], sources: &[ModuleSource]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let source = sources.iter().find(|source| source.id == error.module);
            let path = source.map_or_else(
                || std::path::PathBuf::from(error.module.display_path()),
                |source| std::path::PathBuf::from(&source.display_path),
            );
            let (range, location) = source.map_or((None, None), |source| {
                (
                    Some((error.span.start, error.span.end)),
                    Some(position(&source.source, error.span.start)),
                )
            });
            let mut message = error.to_string();
            if let Some(related) = &error.related
                && let Some(source) = sources.iter().find(|source| source.id == related.module)
            {
                let (line, column) = position(&source.source, related.span.start);
                let _ = write!(
                    message,
                    "; related declaration at {}:{line}:{column}",
                    source.display_path
                );
            }
            let code = match &error.kind {
                ModuleErrorKind::InvalidModuleIdentity(_) => "module.invalid_identity",
                ModuleErrorKind::DuplicateModule(_) => "module.duplicate_module",
                ModuleErrorKind::CaseInsensitiveModuleCollision { .. } => {
                    "module.case_insensitive_collision"
                }
                ModuleErrorKind::DuplicateDeclaration { .. } => "module.duplicate_declaration",
                ModuleErrorKind::UnknownModule(_) => "module.unknown_import",
                ModuleErrorKind::DuplicateImport(_) => "module.duplicate_import",
                ModuleErrorKind::ImportCycle(_) => "module.import_cycle",
                ModuleErrorKind::AmbiguousImport { .. } => "module.ambiguous_import",
                ModuleErrorKind::InaccessibleSymbol { .. } => "module.inaccessible_symbol",
                ModuleErrorKind::PrivateTypeInPublicInterface { .. } => {
                    "module.private_type_in_public_interface"
                }
            };
            diagnostic(code, message, &path, range, location)
        })
        .collect()
}

pub fn semantics(path: &Path, errors: &[SemanticError]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let code = match &error.kind {
                SemanticErrorKind::MissingEntryPoint => "semantic.missing_entry_point",
                SemanticErrorKind::InvalidEntryPoint(_) => "semantic.invalid_entry_point",
                SemanticErrorKind::AwaitOutsideAsyncFunction => {
                    "semantic.await_outside_async_function"
                }
                SemanticErrorKind::AwaitRequiresFuture(_) => "semantic.await_requires_future",
                SemanticErrorKind::AsyncFunctionRequiresOwnedParameters => {
                    "semantic.async_borrowed_parameter"
                }
                SemanticErrorKind::AsyncConstOutsideTaskGroup => {
                    "semantic.async_const_outside_taskgroup"
                }
                SemanticErrorKind::AsyncConstRequiresAsyncCall(_) => {
                    "semantic.async_const_requires_async_call"
                }
                SemanticErrorKind::TaskOutsideTaskGroup => "semantic.task_outside_taskgroup",
                SemanticErrorKind::TaskMutableCapture(_) => "semantic.task_mutable_capture",
                SemanticErrorKind::UnknownType(_) => "semantic.unknown_type",
                SemanticErrorKind::DuplicateTypeAlias(_) => "semantic.duplicate_type_alias",
                SemanticErrorKind::RecursiveTypeAlias(_) => "semantic.recursive_type_alias",
                SemanticErrorKind::DuplicateFunction(_) => "semantic.duplicate_function",
                SemanticErrorKind::UnsupportedForeignDeclaration(_) => {
                    "semantic.unsupported_foreign_declaration"
                }
                SemanticErrorKind::UnsafeCallRequired(_) => "semantic.unsafe_call_required",
                SemanticErrorKind::DuplicateForeignSymbol(_) => "semantic.duplicate_foreign_symbol",
                SemanticErrorKind::InvalidExport(_) => "semantic.invalid_export",
                SemanticErrorKind::DuplicateExportSymbol(_) => "semantic.duplicate_export_symbol",
                SemanticErrorKind::DuplicateName(_) => "semantic.duplicate_name",
                SemanticErrorKind::TuplePatternRequiresTuple(_)
                | SemanticErrorKind::TuplePatternArity { .. } => "semantic.invalid_tuple_pattern",
                SemanticErrorKind::ForInRequiresIterable(_) => "semantic.for_in_requires_iterable",
                SemanticErrorKind::UnknownName(_) => "semantic.unknown_name",
                SemanticErrorKind::UnknownFunction(_) => "semantic.unknown_function",
                SemanticErrorKind::UnsupportedParameterOwnership(_) => {
                    "semantic.unsupported_parameter_ownership"
                }
                SemanticErrorKind::MutableBorrowRequiresMutableBinding => {
                    "semantic.mutable_borrow_requires_mutable_binding"
                }
                SemanticErrorKind::MutableBorrowRequiresWholeBinding => {
                    "semantic.mutable_borrow_requires_whole_binding"
                }
                SemanticErrorKind::OverlappingMutableBorrow(_) => {
                    "semantic.overlapping_mutable_borrow"
                }
                SemanticErrorKind::MoveWhileBorrowed(_) => "semantic.move_while_borrowed",
                SemanticErrorKind::MutationWhileBorrowed(_) => "semantic.mutation_while_borrowed",
                SemanticErrorKind::UseAfterMove(_)
                | SemanticErrorKind::FutureHandleMoved { .. } => "semantic.use_after_move",
                SemanticErrorKind::TaskHandleEscape { .. } => "semantic.task_handle_escape",
                SemanticErrorKind::MaybeMoved(_) => "semantic.maybe_moved",
                SemanticErrorKind::PartialMoveUnsupported => "semantic.partial_move_unsupported",
                SemanticErrorKind::CannotMoveBorrowed(_) => "semantic.cannot_move_borrowed",
                SemanticErrorKind::ArgumentCount { .. } => "semantic.argument_count",
                SemanticErrorKind::ArgumentLabel { .. } => "semantic.argument_label",
                SemanticErrorKind::TypeMismatch { .. } => "semantic.type_mismatch",
                SemanticErrorKind::ImmutableAssignment(_) => "semantic.immutable_assignment",
                SemanticErrorKind::InvalidAssignmentTarget => "semantic.invalid_assignment_target",
                SemanticErrorKind::InvalidOperands { .. } => "semantic.invalid_operands",
                SemanticErrorKind::CannotInferNil => "semantic.cannot_infer_nil",
                SemanticErrorKind::CannotInferArray => "semantic.cannot_infer_array",
                SemanticErrorKind::ExpectedOptional => "semantic.expected_optional",
                SemanticErrorKind::ReturnTypeRequired => "semantic.return_type_required",
                SemanticErrorKind::CannotInferReturnType(_) => "semantic.cannot_infer_return_type",
                SemanticErrorKind::MissingReturnValue => "semantic.missing_return_value",
                SemanticErrorKind::MissingReturn => "semantic.missing_return",
                SemanticErrorKind::NotCallable => "semantic.not_callable",
                SemanticErrorKind::IntegerOverflow => "semantic.integer_overflow",
                SemanticErrorKind::IntegerDivisionByZero => "semantic.integer_division_by_zero",
                SemanticErrorKind::IntegerLiteralOutOfRange { .. } => {
                    "semantic.integer_literal_out_of_range"
                }
                SemanticErrorKind::FloatLiteralOutOfRange { .. } => {
                    "semantic.float_literal_out_of_range"
                }
                SemanticErrorKind::MissingTry => "semantic.missing_try",
                SemanticErrorKind::UnnecessaryTry => "semantic.unnecessary_try",
                SemanticErrorKind::UnhandledError(_) => "semantic.unhandled_error",
                SemanticErrorKind::TaskBlockMultipleErrorTypes { .. } => {
                    "semantic.task_multiple_error_types"
                }
                SemanticErrorKind::UnsupportedThrownType(_) => "semantic.unsupported_thrown_type",
                SemanticErrorKind::DuplicateEnum(_) => "semantic.duplicate_enum",
                SemanticErrorKind::DuplicateEnumCase(_) => "semantic.duplicate_enum_case",
                SemanticErrorKind::UnknownEnumCase { .. } => "semantic.unknown_enum_case",
                SemanticErrorKind::SwitchRequiresEnum(_) => "semantic.switch_requires_enum",
                SemanticErrorKind::DuplicateSwitchCase(_) => "semantic.duplicate_switch_case",
                SemanticErrorKind::WildcardSwitchCaseMustBeLast => {
                    "semantic.wildcard_switch_case_must_be_last"
                }
                SemanticErrorKind::LoopControlOutsideLoop(_) => {
                    "semantic.loop_control_outside_loop"
                }
                SemanticErrorKind::MissingSwitchCases(_) => "semantic.missing_switch_cases",
                SemanticErrorKind::EnumPayloadArity { .. } => "semantic.enum_payload_arity",
                SemanticErrorKind::RecursiveValueType(_) => "semantic.recursive_value_type",
                SemanticErrorKind::DuplicateStruct(_) => "semantic.duplicate_struct",
                SemanticErrorKind::DuplicateStructField(_) => "semantic.duplicate_struct_field",
                SemanticErrorKind::UnknownStruct(_) => "semantic.unknown_struct",
                SemanticErrorKind::UnknownStructField { .. } => "semantic.unknown_struct_field",
                SemanticErrorKind::GenericFieldUnsupported { .. } => {
                    "semantic.generic_field_unsupported"
                }
                SemanticErrorKind::DuplicateStructInitializerField(_) => {
                    "semantic.duplicate_struct_initializer_field"
                }
                SemanticErrorKind::MissingStructFields(_) => "semantic.missing_struct_fields",
                SemanticErrorKind::RecursiveStruct(_) => "semantic.recursive_struct",
                // Wrong number of type arguments is an argument-count error, as for functions.
                SemanticErrorKind::GenericArgumentCount { .. } => "semantic.argument_count",
                SemanticErrorKind::InstantiationLimitExceeded { .. } => {
                    "semantic.instantiation_limit_exceeded"
                }
                SemanticErrorKind::DuplicateTypeParameter(_) => "semantic.duplicate_type_parameter",
                SemanticErrorKind::UnsupportedGenericDeclaration { .. } => {
                    "semantic.generic_declaration_unsupported"
                }
                SemanticErrorKind::DuplicateProtocolConstraint(_) => {
                    "semantic.duplicate_protocol_constraint"
                }
                SemanticErrorKind::UnsupportedTypeParameterConstraint(_) => {
                    "semantic.unsupported_type_parameter_constraint"
                }
                SemanticErrorKind::TypeDoesNotConform { .. } => "semantic.type_does_not_conform",
                SemanticErrorKind::ConflictingTypeEvidence { .. } => {
                    "semantic.conflicting_type_evidence"
                }
                SemanticErrorKind::CannotInferTypeParameter(_) => {
                    "semantic.cannot_infer_type_parameter"
                }
                SemanticErrorKind::RecursiveGenericInstantiation(_) => {
                    "semantic.recursive_generic_instantiation"
                }
                SemanticErrorKind::SpecializationNameCollision(_) => {
                    "semantic.specialization_name_collision"
                }
                SemanticErrorKind::UnsupportedProtocol(_) => "semantic.unsupported_protocol",
                SemanticErrorKind::UnsupportedIntegerConversion(_) => {
                    "semantic.unsupported_integer_conversion"
                }
                SemanticErrorKind::UnsupportedFloatConversion(_) => {
                    "semantic.unsupported_float_conversion"
                }
                SemanticErrorKind::DuplicateProtocolConformance(_) => {
                    "semantic.duplicate_protocol_conformance"
                }
                SemanticErrorKind::DuplicateProtocolDeclaration(_) => {
                    "semantic.duplicate_protocol_declaration"
                }
                SemanticErrorKind::DuplicateProtocolProperty(_) => {
                    "semantic.duplicate_protocol_property"
                }
                SemanticErrorKind::UnknownProtocolProperty { .. } => {
                    "semantic.unknown_protocol_property"
                }
                SemanticErrorKind::ConflictingProtocolProperty(_) => {
                    "semantic.conflicting_protocol_property"
                }
            };
            diagnostic(
                code,
                error.message(),
                path,
                Some((error.span.start, error.span.end)),
                Some((error.line, error.column)),
            )
        })
        .collect()
}

pub fn semantics_from_files(errors: &[SemanticError], files: &[SourceFile]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let Some(file) = source_file_for_span(files, error.span.start) else {
                return diagnostic(
                    "semantic.error",
                    error.message(),
                    Path::new("<source>"),
                    Some((error.span.start, error.span.end)),
                    Some((error.line, error.column)),
                );
            };
            let start = file.local_offset(error.span.start).unwrap_or_default();
            let end = file
                .local_offset(error.span.end)
                .unwrap_or(file.source.len());
            let mut diagnostic =
                semantics(Path::new(&file.display_path), std::slice::from_ref(error))
                    .pop()
                    .expect("one semantic error yields one diagnostic");
            diagnostic.range = Some((start, end));
            diagnostic.location = Some(position(&file.source, start));
            diagnostic
        })
        .collect()
}

pub fn lowering_from_files(errors: &[LoweringError], files: &[SourceFile]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let Some(file) = source_file_for_span(files, error.span.start) else {
                return diagnostic(
                    "ir.lowering_error",
                    format!("IR lowering error: {:?}", error.kind),
                    Path::new("<source>"),
                    Some((error.span.start, error.span.end)),
                    None,
                );
            };
            let start = file.local_offset(error.span.start).unwrap_or_default();
            let end = file
                .local_offset(error.span.end)
                .unwrap_or(file.source.len());
            let mut diagnostic = lowering(
                Path::new(&file.display_path),
                &file.source,
                std::slice::from_ref(error),
            )
            .pop()
            .expect("one lowering error yields one diagnostic");
            diagnostic.range = Some((start, end));
            diagnostic.location = Some(position(&file.source, start));
            diagnostic
        })
        .collect()
}

pub fn codegen_from_files(errors: &[CodegenError], files: &[SourceFile]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let Some(file) = source_file_for_span(files, error.span.start) else {
                return diagnostic(
                    "codegen.error",
                    format!("code generation error: {:?}", error.kind),
                    Path::new("<source>"),
                    Some((error.span.start, error.span.end)),
                    None,
                );
            };
            let start = file.local_offset(error.span.start).unwrap_or_default();
            let end = file
                .local_offset(error.span.end)
                .unwrap_or(file.source.len());
            let mut diagnostic = codegen(
                Path::new(&file.display_path),
                &file.source,
                std::slice::from_ref(error),
            )
            .pop()
            .expect("one codegen error yields one diagnostic");
            diagnostic.range = Some((start, end));
            diagnostic.location = Some(position(&file.source, start));
            diagnostic
        })
        .collect()
}

fn source_file_for_span(files: &[SourceFile], offset: usize) -> Option<&SourceFile> {
    files
        .iter()
        .find(|file| (file.global_start..file.global_end).contains(&offset))
        .or_else(|| files.last().filter(|file| offset == file.global_end))
}

pub fn lowering(path: &Path, source: &str, errors: &[LoweringError]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let code = match &error.kind {
                LoweringErrorKind::MissingExpressionType => "ir.missing_expression_type",
                LoweringErrorKind::UnsupportedType(_) => "ir.unsupported_type",
                LoweringErrorKind::UnsupportedCallee => "ir.unsupported_callee",
                LoweringErrorKind::UnsupportedAsyncSyntax => "ir.unsupported_async_syntax",
            };
            diagnostic(
                code,
                format!("IR lowering error: {:?}", error.kind),
                path,
                Some((error.span.start, error.span.end)),
                Some(position(source, error.span.start)),
            )
        })
        .collect()
}

pub fn codegen(path: &Path, source: &str, errors: &[CodegenError]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let code = match &error.kind {
                CodegenErrorKind::UnsupportedType(_) => "codegen.unsupported_type",
                CodegenErrorKind::TypeLayoutTooLarge(_) => "codegen.type_layout_too_large",
                CodegenErrorKind::UnsupportedAsyncSyntax => "codegen.unsupported_async_syntax",
                CodegenErrorKind::UnsupportedExpression(_) => "codegen.unsupported_expression",
                CodegenErrorKind::UnsupportedStatement(_) => "codegen.unsupported_statement",
                CodegenErrorKind::InvalidLiteral(_) => "codegen.invalid_literal",
                CodegenErrorKind::OwnershipInvariant(_) => "codegen.ownership_invariant",
                CodegenErrorKind::FfiSymbolConflict(_) => "codegen.ffi_symbol_conflict",
            };
            let message = match &error.kind {
                CodegenErrorKind::TypeLayoutTooLarge(type_) => format!(
                    "array element type {type_:?} exceeds the maximum supported target object size"
                ),
                CodegenErrorKind::OwnershipInvariant(detail) => {
                    format!("internal ownership verification failed: {detail}")
                }
                CodegenErrorKind::FfiSymbolConflict(symbol) => format!(
                    "C ABI export symbol `{symbol}` conflicts with a generated runtime symbol"
                ),
                CodegenErrorKind::UnsupportedAsyncSyntax => {
                    "task groups and async child execution are not implemented in the native backend"
                        .to_owned()
                }
                _ => format!("code generation error: {:?}", error.kind),
            };
            diagnostic(
                code,
                message,
                path,
                Some((error.span.start, error.span.end)),
                Some(position(source, error.span.start)),
            )
        })
        .collect()
}

pub fn external_error(path: &Path, code: &str, message: impl Into<String>) -> Diagnostic {
    diagnostic(code, message, path, None, None)
}

pub fn ambiguous(path: &Path, message: String, candidates: Vec<String>) -> Diagnostic {
    Diagnostic {
        candidates,
        ..external_error(path, "query.ambiguous_position", message)
    }
}

pub fn package_error(
    path: &Path,
    message: impl Into<String>,
    span: Option<ashe_lexer::Span>,
    source: Option<&str>,
) -> Diagnostic {
    let (range, location) = match (span, source) {
        (Some(span), Some(source)) => (
            Some((span.start, span.end)),
            Some(position(source, span.start)),
        ),
        _ => (None, None),
    };
    diagnostic("package.error", message, path, range, location)
}

pub fn envelope(command: &str, diagnostics: &[Diagnostic]) -> String {
    let mut output = String::from("{\"schemaVersion\":1,\"command\":");
    push_json_string(&mut output, command);
    let _ = write!(
        output,
        ",\"success\":{},\"diagnostics\":[",
        diagnostics.is_empty()
    );
    for (index, diagnostic) in diagnostics.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push_str("{\"severity\":\"error\",\"code\":");
        push_json_string(&mut output, &diagnostic.code);
        output.push_str(",\"message\":");
        push_json_string(&mut output, &diagnostic.message);
        output.push_str(",\"file\":");
        push_json_string(&mut output, &diagnostic.file);
        output.push_str(",\"range\":");
        if let Some((start, end)) = diagnostic.range {
            let _ = write!(output, "{{\"start\":{start},\"end\":{end}}}");
        } else {
            output.push_str("null");
        }
        output.push_str(",\"location\":");
        if let Some((line, column)) = diagnostic.location {
            let _ = write!(output, "{{\"line\":{line},\"column\":{column}}}");
        } else {
            output.push_str("null");
        }
        if !diagnostic.candidates.is_empty() {
            output.push_str(",\"candidates\":[");
            for (index, candidate) in diagnostic.candidates.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                push_json_string(&mut output, candidate);
            }
            output.push(']');
        }
        output.push('}');
    }
    output.push_str("]}");
    output
}

fn diagnostic(
    code: &str,
    message: impl Into<String>,
    path: &Path,
    range: Option<(usize, usize)>,
    location: Option<(usize, usize)>,
) -> Diagnostic {
    Diagnostic {
        code: code.to_owned(),
        message: message.into(),
        file: path.display().to_string(),
        range,
        location,
        candidates: Vec::new(),
    }
}

fn position(source: &str, offset: usize) -> (usize, usize) {
    let prefix = &source[..offset.min(source.len())];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(1, |line| line.chars().count() + 1);
    (line, column)
}

fn push_json_string(output: &mut String, value: &str) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0C}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character <= '\u{1F}' => {
                let _ = write!(output, "\\u{:04x}", character as u32);
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::{codegen, push_json_string};
    use ashe_codegen_llvm::{CodegenError, CodegenErrorKind};
    use ashe_ir::{Span, Type};
    use std::path::Path;

    #[test]
    fn escapes_json_strings_and_preserves_unicode() {
        let mut output = String::new();
        push_json_string(&mut output, "quote: \" slash: \\ newline:\n \u{0001} ñ");
        assert_eq!(output, r#""quote: \" slash: \\ newline:\n \u0001 ñ""#);
    }

    #[test]
    fn reports_oversized_array_element_layout_with_a_stable_diagnostic() {
        let errors = [CodegenError {
            kind: CodegenErrorKind::TypeLayoutTooLarge(Type::Struct("Huge".to_owned())),
            span: Span { start: 4, end: 9 },
        }];
        let diagnostic = codegen(Path::new("main.ashe"), "let x", &errors)
            .pop()
            .expect("codegen diagnostic");

        assert_eq!(diagnostic.code, "codegen.type_layout_too_large");
        assert!(
            diagnostic
                .message
                .contains("maximum supported target object size")
        );
        assert_eq!(diagnostic.range, Some((4, 9)));
        assert_eq!(diagnostic.location, Some((1, 5)));
    }
}
