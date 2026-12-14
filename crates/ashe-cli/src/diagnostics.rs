use std::fmt::Write as _;
use std::path::Path;

use ashe_codegen_llvm::{CodegenError, CodegenErrorKind};
use ashe_ir::{LoweringError, LoweringErrorKind};
use ashe_lexer::LexErrorKind;
use ashe_parser::{FrontendError, ParseErrorKind};
use ashe_semantics::{SemanticError, SemanticErrorKind};

#[derive(Debug)]
pub struct Diagnostic {
    code: String,
    message: String,
    file: String,
    range: Option<(usize, usize)>,
    location: Option<(usize, usize)>,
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

pub fn semantics(path: &Path, errors: &[SemanticError]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let code = match &error.kind {
                SemanticErrorKind::MissingEntryPoint => "semantic.missing_entry_point",
                SemanticErrorKind::InvalidEntryPoint(_) => "semantic.invalid_entry_point",
                SemanticErrorKind::UnknownType(_) => "semantic.unknown_type",
                SemanticErrorKind::DuplicateFunction(_) => "semantic.duplicate_function",
                SemanticErrorKind::DuplicateName(_) => "semantic.duplicate_name",
                SemanticErrorKind::TuplePatternRequiresTuple(_)
                | SemanticErrorKind::TuplePatternArity { .. } => "semantic.invalid_tuple_pattern",
                SemanticErrorKind::ForInRequiresArray(_) => "semantic.for_in_requires_array",
                SemanticErrorKind::UnknownName(_) => "semantic.unknown_name",
                SemanticErrorKind::UnknownFunction(_) => "semantic.unknown_function",
                SemanticErrorKind::ArgumentCount { .. } => "semantic.argument_count",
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
                SemanticErrorKind::MissingTry => "semantic.missing_try",
                SemanticErrorKind::UnnecessaryTry => "semantic.unnecessary_try",
                SemanticErrorKind::UnhandledError(_) => "semantic.unhandled_error",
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
                SemanticErrorKind::DuplicateStructInitializerField(_) => {
                    "semantic.duplicate_struct_initializer_field"
                }
                SemanticErrorKind::MissingStructFields(_) => "semantic.missing_struct_fields",
                SemanticErrorKind::RecursiveStruct(_) => "semantic.recursive_struct",
                SemanticErrorKind::DuplicateTypeParameter(_) => "semantic.duplicate_type_parameter",
                SemanticErrorKind::CannotInferTypeParameter(_) => {
                    "semantic.cannot_infer_type_parameter"
                }
                SemanticErrorKind::RecursiveGenericInstantiation(_) => {
                    "semantic.recursive_generic_instantiation"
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

pub fn lowering(path: &Path, source: &str, errors: &[LoweringError]) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|error| {
            let code = match &error.kind {
                LoweringErrorKind::MissingExpressionType => "ir.missing_expression_type",
                LoweringErrorKind::UnsupportedType(_) => "ir.unsupported_type",
                LoweringErrorKind::UnsupportedCallee => "ir.unsupported_callee",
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
                CodegenErrorKind::UnsupportedExpression(_) => "codegen.unsupported_expression",
                CodegenErrorKind::UnsupportedStatement(_) => "codegen.unsupported_statement",
                CodegenErrorKind::InvalidLiteral(_) => "codegen.invalid_literal",
            };
            diagnostic(
                code,
                format!("code generation error: {:?}", error.kind),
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
    use super::push_json_string;

    #[test]
    fn escapes_json_strings_and_preserves_unicode() {
        let mut output = String::new();
        push_json_string(&mut output, "quote: \" slash: \\ newline:\n \u{0001} ñ");
        assert_eq!(output, r#""quote: \" slash: \\ newline:\n \u0001 ñ""#);
    }
}
