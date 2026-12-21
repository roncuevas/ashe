//! LLVM IR text emission for the initial native compilation slice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

mod async_runtime;
use async_runtime::*;

use ashe_ir::Span;
use ashe_ir::{
    AssignmentTarget, BinaryOperator, BindingPattern, DropBinding, Enum, Expression,
    ExpressionKind, ForeignAbi, Function, ParameterOwnership, Program, Statement, StringPart,
    Struct, Type, UnaryOperator, ValueOwnership,
};

mod debug;
mod ffi;
mod ffi_string_runtime;
mod function_aggregates;
mod function_array_access;
mod function_array_append;
mod function_arrays;
mod function_async;
mod function_async_taskgroup;
mod function_calls;
mod function_checked_arithmetic;
mod function_comparisons;
mod function_conditionals;
mod function_core;
mod function_errors;
mod function_expressions;
mod function_ffi;
mod function_loops;
mod function_move_tracking;
mod function_numeric;
mod function_operators;
mod function_statements;
mod function_string_format;
mod function_string_output;
mod function_temporaries;
mod module_emitter;
mod runtime;

use debug::{DebugMetadata, statement_span};
use function_ffi::ForeignFunctionSignature;
use function_temporaries::{TemporaryCleanupScope, TemporaryDisposition, TemporaryId};
use runtime::*;

const COROUTINE_INTRINSICS: &str = r#"declare token @llvm.coro.id(i32, ptr, ptr, ptr)
declare i64 @llvm.coro.size.i64()
declare ptr @llvm.coro.begin(token, ptr)
declare i8 @llvm.coro.suspend(token, i1)
declare void @llvm.coro.end(ptr, i1, token)
declare ptr @llvm.coro.free(token, ptr)
declare ptr @llvm.coro.promise(ptr, i32, i1)
declare i1 @llvm.coro.done(ptr)
declare void @llvm.coro.resume(ptr)
declare void @llvm.coro.destroy(ptr)
"#;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodegenError {
    pub kind: CodegenErrorKind,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CodegenErrorKind {
    UnsupportedType(Type),
    TypeLayoutTooLarge(Type),
    UnsupportedExpression(&'static str),
    UnsupportedStatement(&'static str),
    InvalidLiteral(&'static str),
    OwnershipInvariant(&'static str),
    UnsupportedAsyncSyntax,
    FfiSymbolConflict(String),
}

/// Emits an LLVM module for the currently supported native subset.
pub fn emit(program: &Program) -> Result<String, Vec<CodegenError>> {
    emit_module(program, None, false)
}

/// Emits an instrumented module for compiler ownership tests.
///
/// This keeps allocation bookkeeping out of ordinary generated programs while
/// letting sanitizer tests assert that every tracked allocation was released.
#[doc(hidden)]
pub fn emit_with_allocation_tracking(program: &Program) -> Result<String, Vec<CodegenError>> {
    emit_module(program, None, true)
}

/// Emits an LLVM module with source locations for functions and statements.
pub fn emit_with_debug_info(
    program: &Program,
    filename: &str,
    directory: &str,
    source: &str,
    optimized: bool,
) -> Result<String, Vec<CodegenError>> {
    let debug_info = DebugMetadata::new(program, filename, directory, source, optimized);
    emit_module(program, Some(&debug_info), false)
}

fn emit_module(
    program: &Program,
    debug_info: Option<&DebugMetadata>,
    track_allocations: bool,
) -> Result<String, Vec<CodegenError>> {
    if let Some(error) = ffi::symbol_conflict(program) {
        return Err(vec![error]);
    }
    if let Some(span) = program.functions.iter().find_map(unsupported_async_span) {
        return Err(vec![CodegenError {
            kind: CodegenErrorKind::UnsupportedAsyncSyntax,
            span,
        }]);
    }
    let mut module = ModuleEmitter {
        functions: program
            .functions
            .iter()
            .map(|function| {
                (
                    function.name.clone(),
                    FunctionSignature {
                        parameters: function
                            .parameters
                            .iter()
                            .map(|parameter| parameter.type_.clone())
                            .collect(),
                        parameter_ownership: function
                            .parameters
                            .iter()
                            .map(|parameter| parameter.ownership)
                            .collect(),
                        return_type: function.return_type.clone(),
                        throws_type: function.throws_type.clone(),
                    },
                )
            })
            .collect(),
        foreign_functions: program
            .foreign_functions
            .iter()
            .map(|function| {
                (
                    function.name.clone(),
                    ForeignFunctionSignature {
                        symbol: function.symbol.clone(),
                        abi: function.abi,
                        status_errors: function.status_errors.clone(),
                        unknown_status_error: function.unknown_status_error.clone(),
                        signature: FunctionSignature {
                            parameters: function
                                .parameters
                                .iter()
                                .map(|parameter| parameter.type_.clone())
                                .collect(),
                            parameter_ownership: function
                                .parameters
                                .iter()
                                .map(|parameter| parameter.ownership)
                                .collect(),
                            return_type: function.return_type.clone(),
                            throws_type: function.throws_type.clone(),
                        },
                    },
                )
            })
            .collect(),
        library_mode: program.library_mode,
        enums: program
            .enums
            .iter()
            .map(|enum_| (enum_.name.clone(), enum_.clone()))
            .collect(),
        structs: program
            .structs
            .iter()
            .map(|structure| (structure.name.clone(), structure.clone()))
            .collect(),
        track_allocations,
        ..ModuleEmitter::default()
    };
    let async_main = program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .is_some_and(|function| contains_taskgroup(&function.body));
    let mut functions = Vec::new();
    for function in &program.functions {
        if async_main && function.name == "main" {
            let mut coroutine_main = function.clone();
            coroutine_main.return_type = Type::Future(Box::new(Type::Unit), None);
            functions.push(FunctionEmitter::new(&coroutine_main, &mut module, debug_info).emit());
        } else {
            functions.push(FunctionEmitter::new(function, &mut module, debug_info).emit());
        }
    }

    if !module.errors.is_empty() {
        return Err(module.errors);
    }

    let mut output = String::from("; Ashe LLVM IR\nsource_filename = \"ashe\"\n\n");
    for enum_ in &program.enums {
        let cases = enum_
            .cases
            .iter()
            .map(|case| {
                if case.payload_types.is_empty() {
                    Some("i8".to_owned())
                } else {
                    case.payload_types
                        .iter()
                        .map(llvm_type)
                        .collect::<Option<Vec<_>>>()
                        .map(|types| format!("{{ {} }}", types.join(", ")))
                }
            })
            .collect::<Option<Vec<_>>>();
        let Some(cases) = cases else {
            return Err(vec![CodegenError {
                kind: CodegenErrorKind::UnsupportedType(Type::Enum(enum_.name.clone())),
                span: Span { start: 0, end: 0 },
            }]);
        };
        let _ = writeln!(
            output,
            "%ashe.enum.{} = type {{ i32, {{ {} }} }}",
            enum_.name,
            cases.join(", ")
        );
    }
    for structure in &program.structs {
        let fields = structure
            .fields
            .iter()
            .filter_map(|field| llvm_type(&field.type_))
            .collect::<Vec<_>>();
        if fields.len() != structure.fields.len() {
            return Err(vec![CodegenError {
                kind: CodegenErrorKind::UnsupportedType(Type::Struct(structure.name.clone())),
                span: Span { start: 0, end: 0 },
            }]);
        }
        let _ = writeln!(
            output,
            "%ashe.struct.{} = type {{ {} }}",
            structure.name,
            fields.join(", ")
        );
    }
    let mut async_output_types = program
        .functions
        .iter()
        .filter_map(|function| match &function.return_type {
            Type::Future(output, _) => Some(output.as_ref().clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if async_main {
        async_output_types.push(Type::Unit);
    }
    async_output_types.sort_by_key(mangle_type);
    async_output_types.dedup();
    for output_type in &async_output_types {
        let promise_type = future_promise_type(output_type);
        let value_type = async_promise_value_type(output_type);
        let _ = writeln!(
            output,
            "{promise_type} = type {{ i1, i1, i1, {value_type}, ptr, i1, i1 }}"
        );
    }
    if !program.enums.is_empty() || !program.structs.is_empty() || !async_output_types.is_empty() {
        output.push('\n');
    }
    output.push_str("declare i32 @printf(ptr, ...)\n\n");
    output.push_str("declare i32 @fflush(ptr)\n");
    output.push_str("declare i32 @ferror(ptr)\n");
    output.push_str("declare i32 @putchar(i32)\n\n");
    output.push_str("declare void @llvm.trap()\n");
    output.push_str("declare i32 @memcmp(ptr, ptr, i64)\n");
    output.push_str("declare i64 @strlen(ptr)\n");
    output.push_str("declare i64 @fwrite(ptr, i64, i64, ptr)\n");
    ffi::append_foreign_declarations(&mut output, &program.foreign_functions);
    output.push('\n');
    if !async_output_types.is_empty() {
        output.push_str(COROUTINE_INTRINSICS);
        output.push('\n');
        async_runtime::emit_interface(&mut output);
    }
    output.push_str("declare { i64, i1 } @llvm.uadd.with.overflow.i64(i64, i64)\n");
    output.push_str("declare { i64, i1 } @llvm.umul.with.overflow.i64(i64, i64)\n");
    output.push_str("declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)\n");
    output.push_str("declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)\n");
    output.push_str("declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)\n\n");
    if module.uses_array_streams {
        output.push_str("declare ptr @open_memstream(ptr, ptr)\n");
        output.push_str("declare i32 @fclose(ptr)\n\n");
    }
    for (value, name) in &module.strings {
        let bytes_name = format!("{name}.bytes");
        let _ = writeln!(
            output,
            "@{bytes_name} = private unnamed_addr constant [{} x i8] c\"{}\", align 1",
            value.len() + 1,
            llvm_bytes(value)
        );
        let _ = writeln!(
            output,
            "@{name} = private unnamed_addr constant {{ i64, ptr, i64 }} {{ i64 {}, ptr getelementptr ([{} x i8], ptr @{bytes_name}, i64 0, i64 0), i64 -1 }}, align 8",
            value.len(),
            value.len() + 1
        );
    }
    if !module.strings.is_empty() {
        output.push('\n');
    }
    append_runtime(&mut output, HEAP_ALLOCATION_RUNTIME, track_allocations);
    append_runtime(&mut output, STRING_RUNTIME, track_allocations);
    if ffi::uses_string_bridge(program) {
        output.push_str(ffi_string_runtime::UTF8_VALIDATOR_RUNTIME);
    }
    if track_allocations {
        output.push_str(ALLOCATION_TRACKING_RUNTIME);
    }
    if module.uses_string_iteration {
        output.push_str(STRING_ITERATION_RUNTIME);
    }
    if module.uses_char_strings {
        append_runtime(&mut output, CHAR_STRING_RUNTIME, track_allocations);
    }
    for definition in &module.value_glue_definitions {
        output.push_str(definition);
        output.push('\n');
    }
    for rendered in functions {
        if program.library_mode {
            output.push_str(&rendered.replacen("define ", "define internal ", 1));
        } else {
            output.push_str(&rendered);
        }
        output.push('\n');
    }
    ffi::append_export_wrappers(&mut output, program);
    output.push_str(CHAR_PRINT_RUNTIME);
    // The C headers export the `stdout` pointer as `__stdoutp` on Darwin and
    // `stdout` on Linux; `ashe` currently targets the host platform.
    let stdout_global = if cfg!(target_os = "macos") {
        "__stdoutp"
    } else {
        "stdout"
    };
    let _ = writeln!(output, "@{stdout_global} = external global ptr");
    if !program.library_mode {
        if async_main {
            let _ = writeln!(
                output,
                "define i32 @main() {{\nentry:\n  %ashe.main.frame = call ptr @ashe_main()\n  br label %ashe.main.poll\nashe.main.poll:\n  %ashe.main.done = call i1 {FUTURE_IS_COMPLETE}(ptr %ashe.main.frame)\n  br i1 %ashe.main.done, label %ashe.main.cleanup, label %ashe.main.wait\nashe.main.wait:\n  %ashe.main.ready = call i32 @ashe_io_wait_root()\n  br label %ashe.main.resume\nashe.main.resume:\n  call void {FUTURE_RESUME}(ptr %ashe.main.frame)\n  br label %ashe.main.poll\nashe.main.cleanup:\n  call void {FUTURE_DESTROY}(ptr %ashe.main.frame)"
            );
        } else {
            output.push_str("define i32 @main() {\nentry:\n  call void @ashe_main()\n");
        }
        let _ = writeln!(
            output,
            "  %stdout.stream = load ptr, ptr @{stdout_global}\n  %stdout.flush.status = call i32 @fflush(ptr %stdout.stream)\n  %stdout.error.status = call i32 @ferror(ptr %stdout.stream)\n  %stdout.flush.failed = icmp ne i32 %stdout.flush.status, 0\n  %stdout.error.failed = icmp ne i32 %stdout.error.status, 0\n  %stdout.failed = or i1 %stdout.flush.failed, %stdout.error.failed\n  %exit.status = zext i1 %stdout.failed to i32"
        );
        output.push_str("  ret i32 %exit.status\n}\n");
    }
    if let Some(debug_info) = debug_info {
        output.push_str(&debug_info.llvm_metadata());
    }
    Ok(output)
}

fn unsupported_async_span(function: &Function) -> Option<Span> {
    unsupported_async_statements(&function.body, function, false, false)
}

fn unsupported_async_statements(
    statements: &[Statement],
    function: &Function,
    in_taskgroup: bool,
    error_handled: bool,
) -> Option<Span> {
    for statement in statements {
        match statement {
            Statement::Binding {
                async_child: true,
                span,
                ..
            } if !in_taskgroup => return Some(*span),
            Statement::TaskGroup { body, span } => {
                if !in_taskgroup
                    && !matches!(function.return_type, Type::Future(..))
                    && function.name != "main"
                {
                    return Some(*span);
                }
                if let Some(span) = unsupported_taskgroup_body(
                    body,
                    error_handled || function.throws_type.is_some(),
                ) {
                    return Some(span);
                }
                if let Some(span) =
                    unsupported_async_statements(body, function, true, error_handled)
                {
                    return Some(span);
                }
            }
            Statement::Binding { .. } => {}
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                if let Some(span) =
                    unsupported_async_statements(then_body, function, in_taskgroup, error_handled)
                        .or_else(|| {
                            else_body.as_deref().and_then(|body| {
                                unsupported_async_statements(
                                    body,
                                    function,
                                    in_taskgroup,
                                    error_handled,
                                )
                            })
                        })
                {
                    return Some(span);
                }
            }
            Statement::IfLet {
                then_body,
                else_body,
                ..
            } => {
                if let Some(span) =
                    unsupported_async_statements(then_body, function, in_taskgroup, error_handled)
                        .or_else(|| {
                            else_body.as_deref().and_then(|body| {
                                unsupported_async_statements(
                                    body,
                                    function,
                                    in_taskgroup,
                                    error_handled,
                                )
                            })
                        })
                {
                    return Some(span);
                }
            }
            Statement::While { body, .. }
            | Statement::DoWhile { body, .. }
            | Statement::ForInRange { body, .. }
            | Statement::ForInCollection { body, .. } => {
                if let Some(span) =
                    unsupported_async_statements(body, function, in_taskgroup, error_handled)
                {
                    return Some(span);
                }
            }
            Statement::DoCatch {
                body, catch_body, ..
            } => {
                if let Some(span) = unsupported_async_statements(body, function, in_taskgroup, true)
                    .or_else(|| {
                        unsupported_async_statements(
                            catch_body,
                            function,
                            in_taskgroup,
                            error_handled,
                        )
                    })
                {
                    return Some(span);
                }
            }
            Statement::Switch { cases, .. } => {
                for case in cases {
                    if let Some(span) = unsupported_async_statements(
                        &case.body,
                        function,
                        in_taskgroup,
                        error_handled,
                    ) {
                        return Some(span);
                    }
                }
            }
            Statement::TupleBinding { .. }
            | Statement::Assignment { .. }
            | Statement::Return { .. }
            | Statement::Throw { .. }
            | Statement::Break { .. }
            | Statement::Continue { .. }
            | Statement::Drop { .. }
            | Statement::Expression(_) => {}
        }
    }
    None
}

fn unsupported_taskgroup_body(body: &[Statement], error_handled: bool) -> Option<Span> {
    fn contains_unsafe_exit(statements: &[Statement], caught: bool) -> Option<Span> {
        for statement in statements {
            let unsupported = match statement {
                Statement::Return { .. } => None,
                Statement::Throw { span, .. } => {
                    if caught {
                        None
                    } else {
                        return Some(*span);
                    }
                }
                Statement::Break { .. } | Statement::Continue { .. } => None,
                Statement::If {
                    then_body,
                    else_body,
                    ..
                } => contains_unsafe_exit(then_body, caught).or_else(|| {
                    else_body
                        .as_deref()
                        .and_then(|body| contains_unsafe_exit(body, caught))
                }),
                Statement::IfLet {
                    then_body,
                    else_body,
                    ..
                } => contains_unsafe_exit(then_body, caught).or_else(|| {
                    else_body
                        .as_deref()
                        .and_then(|body| contains_unsafe_exit(body, caught))
                }),
                Statement::While { body, .. }
                | Statement::DoWhile { body, .. }
                | Statement::ForInRange { body, .. }
                | Statement::ForInCollection { body, .. }
                | Statement::TaskGroup { body, .. } => contains_unsafe_exit(body, caught),
                Statement::DoCatch {
                    body, catch_body, ..
                } => contains_unsafe_exit(body, true)
                    .or_else(|| contains_unsafe_exit(catch_body, caught)),
                Statement::Switch { cases, .. } => {
                    for case in cases {
                        if let Some(span) = contains_unsafe_exit(&case.body, caught) {
                            return Some(span);
                        }
                    }
                    None
                }
                _ => None,
            };
            if unsupported.is_some() {
                return unsupported;
            }
        }
        None
    }

    fn async_child_span(statements: &[Statement], direct: bool) -> Option<Span> {
        for statement in statements {
            let unsupported = match statement {
                Statement::Binding {
                    async_child: true,
                    span,
                    ..
                } if !direct => return Some(*span),
                Statement::If {
                    then_body,
                    else_body,
                    ..
                } => async_child_span(then_body, false).or_else(|| {
                    else_body
                        .as_deref()
                        .and_then(|body| async_child_span(body, false))
                }),
                Statement::IfLet {
                    then_body,
                    else_body,
                    ..
                } => async_child_span(then_body, false).or_else(|| {
                    else_body
                        .as_deref()
                        .and_then(|body| async_child_span(body, false))
                }),
                Statement::While { body, .. }
                | Statement::DoWhile { body, .. }
                | Statement::ForInRange { body, .. }
                | Statement::ForInCollection { body, .. }
                | Statement::DoCatch { body, .. }
                | Statement::TaskGroup { body, .. } => async_child_span(body, false),
                Statement::Switch { cases, .. } => {
                    for case in cases {
                        if let Some(span) = async_child_span(&case.body, false) {
                            return Some(span);
                        }
                    }
                    None
                }
                _ => None,
            };
            if unsupported.is_some() {
                return unsupported;
            }
        }
        None
    }

    contains_unsafe_exit(body, error_handled).or_else(|| async_child_span(body, true))
}

fn contains_taskgroup(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::TaskGroup { .. } => true,
        Statement::Binding { value, .. }
        | Statement::TupleBinding { value, .. }
        | Statement::Expression(value) => expression_contains_taskgroup(value),
        Statement::Assignment { target, value, .. } => {
            expression_contains_taskgroup(value)
                || matches!(target, AssignmentTarget::ArrayElement { index, .. } if expression_contains_taskgroup(index))
        }
        Statement::Throw { value, .. } => expression_contains_taskgroup(value),
        Statement::Return { value, .. } => {
            value.as_ref().is_some_and(expression_contains_taskgroup)
        }
        Statement::If {
            condition,
            then_body,
            else_body,
            ..
        }
        | Statement::IfLet {
            optional: condition,
            then_body,
            else_body,
            ..
        } => {
            expression_contains_taskgroup(condition)
                || contains_taskgroup(then_body)
                || else_body.as_deref().is_some_and(contains_taskgroup)
        }
        Statement::While {
            condition, body, ..
        } => expression_contains_taskgroup(condition) || contains_taskgroup(body),
        Statement::DoWhile {
            body, condition, ..
        } => contains_taskgroup(body) || expression_contains_taskgroup(condition),
        Statement::ForInRange {
            start, end, body, ..
        } => {
            expression_contains_taskgroup(start)
                || expression_contains_taskgroup(end)
                || contains_taskgroup(body)
        }
        Statement::ForInCollection {
            collection, body, ..
        } => expression_contains_taskgroup(collection) || contains_taskgroup(body),
        Statement::DoCatch {
            body, catch_body, ..
        } => contains_taskgroup(body) || contains_taskgroup(catch_body),
        Statement::Switch { value, cases, .. } => {
            expression_contains_taskgroup(value)
                || cases.iter().any(|case| contains_taskgroup(&case.body))
        }
        _ => false,
    })
}

fn expression_contains_taskgroup(expression: &Expression) -> bool {
    match &expression.kind {
        ExpressionKind::Move(value)
        | ExpressionKind::OptionalSome(value)
        | ExpressionKind::Retain(value)
        | ExpressionKind::Try {
            expression: value, ..
        }
        | ExpressionKind::Await(value)
        | ExpressionKind::ArrayAppend { value, .. } => expression_contains_taskgroup(value),
        ExpressionKind::NilCoalescing { optional, fallback } => {
            expression_contains_taskgroup(optional) || expression_contains_taskgroup(fallback)
        }
        ExpressionKind::StructLiteral { fields, .. } => fields
            .iter()
            .any(|(_, value)| expression_contains_taskgroup(value)),
        ExpressionKind::Unary { operand, .. } => expression_contains_taskgroup(operand),
        ExpressionKind::Binary { left, right, .. }
        | ExpressionKind::Subscript {
            target: left,
            index: right,
        } => expression_contains_taskgroup(left) || expression_contains_taskgroup(right),
        ExpressionKind::Call { arguments, .. }
        | ExpressionKind::ArrayLiteral(arguments)
        | ExpressionKind::TupleLiteral(arguments) => {
            arguments.iter().any(expression_contains_taskgroup)
        }
        ExpressionKind::UnsafeBlock { body, value, .. } => {
            contains_taskgroup(body) || value.as_deref().is_some_and(expression_contains_taskgroup)
        }
        ExpressionKind::EnumCase { payloads, .. } => {
            payloads.iter().any(expression_contains_taskgroup)
        }
        ExpressionKind::StringInterpolation(parts) => parts.iter().any(|part| match part {
            StringPart::Text(_) => false,
            StringPart::Interpolation(value) => expression_contains_taskgroup(value),
        }),
        ExpressionKind::MemberAccess { target, .. } => expression_contains_taskgroup(target),
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral => false,
    }
}

fn append_runtime(output: &mut String, source: &str, track_allocations: bool) {
    let tracking_instructions = [
        (
            ";@ASHE_TRACK_ARRAY_HEADER@",
            "  call void @ashe_track_allocation(ptr %header)",
        ),
        (
            ";@ASHE_UNTRACK_ARRAY_HEADER@",
            "  call void @ashe_untrack_allocation(ptr %header)",
        ),
        (
            ";@ASHE_UNTRACK_STRING_DATA@",
            "  call void @ashe_untrack_allocation(ptr %data)",
        ),
        (
            ";@ASHE_UNTRACK_STRING_DESCRIPTOR@",
            "  call void @ashe_untrack_allocation(ptr %string)",
        ),
        (
            ";@ASHE_TRACK_STRING_DATA@",
            "  call void @ashe_track_allocation(ptr %data)",
        ),
        (
            ";@ASHE_TRACK_STRING_DESCRIPTOR@",
            "  call void @ashe_track_allocation(ptr %descriptor)",
        ),
        (
            ";@ASHE_TRACK_CHAR_BUFFER@",
            "  call void @ashe_track_allocation(ptr %buffer)",
        ),
    ];
    let rendered =
        tracking_instructions
            .iter()
            .fold(source.to_owned(), |rendered, (marker, instruction)| {
                rendered.replace(marker, if track_allocations { instruction } else { "" })
            });
    output.push_str(&rendered);
}

#[derive(Default)]
struct ModuleEmitter {
    strings: BTreeMap<String, String>,
    functions: HashMap<String, FunctionSignature>,
    foreign_functions: HashMap<String, ForeignFunctionSignature>,
    library_mode: bool,
    enums: HashMap<String, Enum>,
    structs: HashMap<String, Struct>,
    errors: Vec<CodegenError>,
    track_allocations: bool,
    uses_char_strings: bool,
    uses_array_streams: bool,
    uses_string_iteration: bool,
    drop_glue: HashMap<Type, String>,
    retain_glue: HashMap<Type, String>,
    owned_storage_visiting: HashSet<Type>,
    value_glue_definitions: Vec<String>,
    next_drop_glue: usize,
    next_retain_glue: usize,
}

#[derive(Clone)]
struct FunctionSignature {
    parameters: Vec<Type>,
    parameter_ownership: Vec<ParameterOwnership>,
    return_type: Type,
    throws_type: Option<Type>,
}

// These are the ABI layouts used by the supported 64-bit macOS and Linux
// targets. LLVM's default layouts agree for the scalar types emitted here.
// Keep this in sync with `llvm_type` and the named aggregate declarations.
fn layout_struct(fields: &[(u128, u128)]) -> Option<(u128, u128)> {
    let mut size = 0_u128;
    let mut alignment = 1_u128;
    for &(field_size, field_alignment) in fields {
        if field_alignment == 0 || !field_alignment.is_power_of_two() {
            return None;
        }
        size = size.saturating_add(field_alignment - 1) & !(field_alignment - 1);
        size = size.saturating_add(field_size);
        alignment = alignment.max(field_alignment);
    }
    size = size.saturating_add(alignment - 1) & !(alignment - 1);
    Some((size, alignment))
}

#[derive(Clone)]
struct Local {
    type_: Type,
    pointer: String,
}

#[derive(Clone)]
struct Value {
    type_: Type,
    operand: String,
}

struct StringValue {
    operand: String,
    owned: bool,
}

#[derive(Clone)]
struct CatchTarget {
    label: String,
    error_slot: String,
    taskgroup_depth: usize,
}

#[derive(Clone)]
struct LoopTarget {
    break_label: String,
    continue_label: String,
    taskgroup_depth: usize,
}

#[derive(Clone)]
struct ActiveTaskGroup {
    children: Vec<(String, Span)>,
    queue: Option<String>,
}

struct FunctionEmitter<'function, 'module, 'debug> {
    function: &'function Function,
    module: &'module mut ModuleEmitter,
    debug_info: Option<&'debug DebugMetadata>,
    function_id: Option<usize>,
    function_location_id: Option<usize>,
    output: String,
    allocas: Vec<(String, String)>,
    entry_initializations: Vec<String>,
    locals: HashMap<String, Local>,
    binding_locals: HashMap<(String, Span), Local>,
    next_value: usize,
    next_label: usize,
    current_label: String,
    terminated: bool,
    catch_targets: Vec<CatchTarget>,
    loop_targets: Vec<LoopTarget>,
    current_error_drops: Vec<DropBinding>,
    temporary_cleanup_scopes: Vec<TemporaryCleanupScope>,
    active_taskgroups: Vec<ActiveTaskGroup>,
    owned_flags: HashMap<(String, Span), String>,
    owned_binding_order: Vec<(String, Span)>,
    requires_drop_flags: HashSet<String>,
    async_group_children: HashSet<(String, Span)>,
    is_async: bool,
    coroutine_id: Option<String>,
    coroutine_handle: Option<String>,
    coroutine_final_label: Option<String>,
    coroutine_cleanup_label: Option<String>,
    coroutine_end_label: Option<String>,
    promise_type: Option<String>,
    promise_alignment: Option<u128>,
}

fn llvm_type(type_: &Type) -> Option<String> {
    match type_ {
        Type::Int => Some("i64".to_owned()),
        Type::Float64 => Some("double".to_owned()),
        Type::Bool => Some("i1".to_owned()),
        Type::Char => Some("i32".to_owned()),
        Type::String => Some("ptr".to_owned()),
        Type::Enum(name) => Some(format!("%ashe.enum.{name}")),
        Type::OverflowError
        | Type::DivisionError
        | Type::ConversionError
        | Type::BoundsError
        | Type::Error => Some("ptr".to_owned()),
        Type::Array(_) => Some("{ ptr, i64 }".to_owned()),
        Type::Tuple(elements) => Some(format!(
            "{{ {} }}",
            elements
                .iter()
                .map(llvm_type)
                .collect::<Option<Vec<_>>>()?
                .join(", ")
        )),
        Type::Struct(name) => Some(format!("%ashe.struct.{name}")),
        Type::TypeParameter(_) => None,
        Type::Unit => Some("void".to_owned()),
        Type::Optional(inner) => Some(format!("{{ i1, {} }}", llvm_type(inner)?)),
        Type::Future(..) => Some("ptr".to_owned()),
    }
}

fn aggregate_member(
    structs: &HashMap<String, Struct>,
    aggregate_type: &Type,
    member: &str,
) -> Option<(usize, Type)> {
    match aggregate_type {
        Type::Struct(struct_name) => structs
            .get(struct_name)?
            .fields
            .iter()
            .enumerate()
            .find(|(_, field)| field.name == member)
            .map(|(index, field)| (index, field.type_.clone())),
        Type::Tuple(elements) => {
            let index = member.parse::<usize>().ok()?;
            Some((index, elements.get(index)?.clone()))
        }
        _ => None,
    }
}

fn function_return_type(function: &Function) -> String {
    if matches!(function.return_type, Type::Future(..)) {
        return "ptr".to_owned();
    }
    callable_return_type(&function.return_type, &function.throws_type)
}

fn callable_return_type(return_type: &Type, throws_type: &Option<Type>) -> String {
    if matches!(return_type, Type::Future(..)) {
        return "ptr".to_owned();
    }
    if throws_type.is_some() {
        format!("{{ i1, ptr, {} }}", abi_value_type(return_type))
    } else {
        llvm_type(return_type).unwrap_or_else(|| "void".to_owned())
    }
}

fn abi_value_type(type_: &Type) -> String {
    if type_ == &Type::Unit {
        "i8".to_owned()
    } else {
        llvm_type(type_).unwrap_or_else(|| "i8".to_owned())
    }
}

fn future_promise_type(output: &Type) -> String {
    format!("%ashe.promise.{}", mangle_type(output))
}

fn async_promise_value_type(output: &Type) -> String {
    if output == &Type::Unit {
        "i8".to_owned()
    } else {
        llvm_type(output).unwrap_or_else(|| "i8".to_owned())
    }
}

fn async_promise_alignment(output: &Type, module: &ModuleEmitter) -> Option<u128> {
    let value_alignment = if output == &Type::Unit {
        1
    } else {
        module.type_layout(output)?.1
    };
    Some(value_alignment.max(8))
}

fn mangle_type(type_: &Type) -> String {
    match type_ {
        Type::Int => "i".to_owned(),
        Type::Float64 => "f".to_owned(),
        Type::Bool => "b".to_owned(),
        Type::Char => "c".to_owned(),
        Type::String => "s".to_owned(),
        Type::Unit => "u".to_owned(),
        Type::Optional(inner) => mangle_children('o', [inner.as_ref()]),
        Type::Array(inner) => mangle_children('a', [inner.as_ref()]),
        Type::Tuple(elements) => {
            format!(
                "t{}{}",
                elements.len(),
                mangle_children_list(elements.iter())
            )
        }
        Type::Future(output, error) => format!(
            "q{}{}",
            mangle_type(output).len(),
            error.as_deref().map_or_else(
                || "n".to_owned(),
                |ty| {
                    let mangle = mangle_type(ty);
                    format!("{}{}", mangle.len(), mangle)
                }
            )
        ),
        Type::OverflowError => "oe".to_owned(),
        Type::DivisionError => "de".to_owned(),
        Type::ConversionError => "ce".to_owned(),
        Type::BoundsError => "be".to_owned(),
        Type::Error => "e".to_owned(),
        Type::TypeParameter(name) => mangle_name('p', name),
        Type::Enum(name) => mangle_name('e', name),
        Type::Struct(name) => mangle_name('r', name),
    }
}

fn mangle_name(prefix: char, name: &str) -> String {
    let name = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("{prefix}{}_{name}", name.len())
}

fn mangle_children<'a>(prefix: char, children: impl IntoIterator<Item = &'a Type>) -> String {
    format!("{prefix}{}{}", 1, mangle_children_list(children))
}

fn mangle_children_list<'a>(children: impl IntoIterator<Item = &'a Type>) -> String {
    children
        .into_iter()
        .map(mangle_type)
        .map(|mangle| format!("{}_{mangle}", mangle.len()))
        .collect()
}

fn llvm_bytes(bytes: &str) -> String {
    let mut output = String::new();
    for byte in bytes.bytes().chain(std::iter::once(0)) {
        if (0x20..=0x7e).contains(&byte) && byte != b'"' && byte != b'\\' {
            output.push(byte as char);
        } else {
            let _ = write!(output, "\\{byte:02X}");
        }
    }
    output
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
