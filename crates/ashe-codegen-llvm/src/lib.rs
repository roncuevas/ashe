//! LLVM IR text emission for the initial native compilation slice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use ashe_ir::Span;
use ashe_ir::{
    AssignmentTarget, BinaryOperator, BindingPattern, DropBinding, Enum, Expression,
    ExpressionKind, Function, ParameterOwnership, Program, Statement, StringPart, Struct, Type,
    UnaryOperator, ValueOwnership,
};

mod debug;
mod function_aggregates;
mod function_array_access;
mod function_array_append;
mod function_arrays;
mod function_calls;
mod function_checked_arithmetic;
mod function_comparisons;
mod function_conditionals;
mod function_core;
mod function_errors;
mod function_expressions;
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
use function_temporaries::{TemporaryCleanupScope, TemporaryDisposition, TemporaryId};
use runtime::*;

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
    let mut functions = Vec::new();
    for function in &program.functions {
        functions.push(FunctionEmitter::new(function, &mut module, debug_info).emit());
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
    if !program.enums.is_empty() || !program.structs.is_empty() {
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
    output.push('\n');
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
    for function in functions {
        output.push_str(&function);
        output.push('\n');
    }
    output.push_str(CHAR_PRINT_RUNTIME);
    // The C headers export the `stdout` pointer as `__stdoutp` on Darwin and
    // `stdout` on Linux; `ashe` currently targets the host platform.
    let stdout_global = if cfg!(target_os = "macos") {
        "__stdoutp"
    } else {
        "stdout"
    };
    let _ = writeln!(output, "@{stdout_global} = external global ptr");
    let _ = writeln!(
        output,
        "define i32 @main() {{\nentry:\n  call void @ashe_main()\n  %stdout.stream = load ptr, ptr @{stdout_global}\n  %stdout.flush.status = call i32 @fflush(ptr %stdout.stream)\n  %stdout.error.status = call i32 @ferror(ptr %stdout.stream)\n  %stdout.flush.failed = icmp ne i32 %stdout.flush.status, 0\n  %stdout.error.failed = icmp ne i32 %stdout.error.status, 0\n  %stdout.failed = or i1 %stdout.flush.failed, %stdout.error.failed\n  %exit.status = zext i1 %stdout.failed to i32"
    );
    output.push_str("  ret i32 %exit.status\n}\n");
    if let Some(debug_info) = debug_info {
        output.push_str(&debug_info.llvm_metadata());
    }
    Ok(output)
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
    enums: HashMap<String, Enum>,
    structs: HashMap<String, Struct>,
    errors: Vec<CodegenError>,
    track_allocations: bool,
    uses_char_strings: bool,
    uses_array_streams: bool,
    uses_string_iteration: bool,
    drop_glue: HashMap<Type, String>,
    retain_glue: HashMap<Type, String>,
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
}

#[derive(Clone)]
struct LoopTarget {
    break_label: String,
    continue_label: String,
}

struct FunctionEmitter<'function, 'module, 'debug> {
    function: &'function Function,
    module: &'module mut ModuleEmitter,
    debug_info: Option<&'debug DebugMetadata>,
    function_id: Option<usize>,
    function_location_id: Option<usize>,
    output: String,
    allocas: Vec<(String, String)>,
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
    owned_flags: HashMap<(String, Span), String>,
    requires_drop_flags: HashSet<String>,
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

fn aggregate_member_path_type(
    structs: &HashMap<String, Struct>,
    root_type: &Type,
    path: &[String],
) -> Option<Type> {
    let (member, remaining) = path.split_first()?;
    let (_, member_type) = aggregate_member(structs, root_type, member)?;
    if remaining.is_empty() {
        Some(member_type)
    } else {
        aggregate_member_path_type(structs, &member_type, remaining)
    }
}

fn function_return_type(function: &Function) -> String {
    callable_return_type(&function.return_type, &function.throws_type)
}

fn callable_return_type(return_type: &Type, throws_type: &Option<Type>) -> String {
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

fn decode_string_literal(raw: &str) -> Option<String> {
    if !raw.starts_with('"') {
        return Some(raw.to_owned());
    }
    let content = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut output = String::new();
    let mut chars = content.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match chars.next()? {
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            '\\' => output.push('\\'),
            '"' => output.push('"'),
            // Interpolation must be parsed and type-checked before it can be emitted.
            '(' => return None,
            _ => return None,
        }
    }
    Some(output)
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
