//! LLVM IR text emission for the initial native compilation slice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use ashe_ir::Span;
use ashe_ir::{
    AssignmentTarget, BinaryOperator, BindingPattern, DropBinding, Enum, Expression,
    ExpressionKind, Function, Program, Statement, StringPart, Struct, Type, UnaryOperator,
    ValueOwnership,
};

// DWARF reserves this range for user-defined languages; LLVM 22 rejects the symbolic lo_user name.
const ASHE_DWARF_LANGUAGE_ID: u16 = 0x8000;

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
}

/// Emits an LLVM module for the currently supported native subset.
pub fn emit(program: &Program) -> Result<String, Vec<CodegenError>> {
    emit_module(program, None)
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
    emit_module(program, Some(&debug_info))
}

fn emit_module(
    program: &Program,
    debug_info: Option<&DebugMetadata>,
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
    output.push_str(HEAP_ALLOCATION_RUNTIME);
    output.push_str(STRING_RUNTIME);
    if module.uses_string_iteration {
        output.push_str(STRING_ITERATION_RUNTIME);
    }
    if module.uses_char_strings {
        output.push_str(CHAR_STRING_RUNTIME);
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
    if module.uses_heap_allocations {
        output.push_str("  call void @ashe_cleanup_allocations()\n");
    }
    output.push_str("  ret i32 %exit.status\n}\n");
    if let Some(debug_info) = debug_info {
        output.push_str(&debug_info.llvm_metadata());
    }
    Ok(output)
}

struct DebugMetadata {
    nodes: Vec<String>,
    function_ids: HashMap<String, usize>,
    function_locations: HashMap<String, usize>,
    statement_locations: HashMap<(String, Span), usize>,
}

impl DebugMetadata {
    fn new(
        program: &Program,
        filename: &str,
        directory: &str,
        source: &str,
        optimized: bool,
    ) -> Self {
        let mut nodes = vec![
            format!(
                "distinct !DICompileUnit(language: {ASHE_DWARF_LANGUAGE_ID}, file: !3, producer: \"Ashe compiler\", isOptimized: {optimized}, runtimeVersion: 0, emissionKind: FullDebug)"
            ),
            "!{i32 7, !\"Dwarf Version\", i32 5}".to_owned(),
            "!{i32 2, !\"Debug Info Version\", i32 3}".to_owned(),
            format!(
                "!DIFile(filename: {}, directory: {})",
                llvm_metadata_string(filename),
                llvm_metadata_string(directory)
            ),
            "!DISubroutineType(types: !5)".to_owned(),
            "!{}".to_owned(),
        ];
        let mut function_ids = HashMap::new();
        let mut function_locations = HashMap::new();
        let mut statement_locations = HashMap::new();

        for function in &program.functions {
            let (line, _) = source_location(source, function.span.start);
            let function_id = nodes.len();
            function_ids.insert(function.name.clone(), function_id);
            nodes.push(format!(
                "distinct !DISubprogram(name: {}, linkageName: {}, scope: !3, file: !3, line: {line}, type: !4, scopeLine: {line}, spFlags: DISPFlagDefinition, unit: !0)",
                llvm_metadata_string(&function.name),
                llvm_metadata_string(&format!("ashe_{}", function.name))
            ));
            let function_location = nodes.len();
            function_locations.insert(function.name.clone(), function_location);
            nodes.push(location_node(source, function.span.start, function_id));
            for statement in &function.body {
                collect_statement_locations(
                    statement,
                    &function.name,
                    function_id,
                    source,
                    &mut nodes,
                    &mut statement_locations,
                );
            }
        }

        Self {
            nodes,
            function_ids,
            function_locations,
            statement_locations,
        }
    }

    fn llvm_metadata(&self) -> String {
        let mut output = String::from("\n!llvm.dbg.cu = !{!0}\n!llvm.module.flags = !{!1, !2}\n");
        for (id, node) in self.nodes.iter().enumerate() {
            let _ = writeln!(output, "!{id} = {node}");
        }
        output
    }
}

fn collect_statement_locations(
    statement: &Statement,
    function_name: &str,
    scope_id: usize,
    source: &str,
    nodes: &mut Vec<String>,
    locations: &mut HashMap<(String, Span), usize>,
) {
    let span = statement_span(statement);
    let id = nodes.len();
    nodes.push(location_node(source, span.start, scope_id));
    locations.insert((function_name.to_owned(), span), id);
    match statement {
        Statement::If {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_locations(then_body, function_name, scope_id, source, nodes, locations);
            if let Some(body) = else_body {
                collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
            }
        }
        Statement::IfLet {
            then_body,
            else_body,
            ..
        } => {
            collect_nested_locations(then_body, function_name, scope_id, source, nodes, locations);
            if let Some(body) = else_body {
                collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
            }
        }
        Statement::While { body, .. }
        | Statement::DoWhile { body, .. }
        | Statement::ForInRange { body, .. }
        | Statement::ForInCollection { body, .. } => {
            collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
        }
        Statement::DoCatch {
            body, catch_body, ..
        } => {
            collect_nested_locations(body, function_name, scope_id, source, nodes, locations);
            collect_nested_locations(
                catch_body,
                function_name,
                scope_id,
                source,
                nodes,
                locations,
            );
        }
        Statement::Switch { cases, .. } => {
            for case in cases {
                collect_nested_locations(
                    &case.body,
                    function_name,
                    scope_id,
                    source,
                    nodes,
                    locations,
                );
            }
        }
        Statement::Binding { .. }
        | Statement::TupleBinding { .. }
        | Statement::Assignment { .. }
        | Statement::Return { .. }
        | Statement::Throw { .. }
        | Statement::Break { .. }
        | Statement::Continue { .. }
        | Statement::Drop { .. }
        | Statement::Expression(_) => {}
    }
}

fn collect_nested_locations(
    statements: &[Statement],
    function_name: &str,
    scope_id: usize,
    source: &str,
    nodes: &mut Vec<String>,
    locations: &mut HashMap<(String, Span), usize>,
) {
    for statement in statements {
        collect_statement_locations(statement, function_name, scope_id, source, nodes, locations);
    }
}

fn statement_span(statement: &Statement) -> Span {
    match statement {
        Statement::Binding { span, .. }
        | Statement::TupleBinding { span, .. }
        | Statement::Assignment { span, .. }
        | Statement::Return { span, .. }
        | Statement::Throw { span, .. }
        | Statement::If { span, .. }
        | Statement::IfLet { span, .. }
        | Statement::While { span, .. }
        | Statement::DoWhile { span, .. }
        | Statement::ForInRange { span, .. }
        | Statement::ForInCollection { span, .. }
        | Statement::Break { span }
        | Statement::Continue { span }
        | Statement::Drop { span, .. }
        | Statement::DoCatch { span, .. }
        | Statement::Switch { span, .. } => *span,
        Statement::Expression(expression) => expression.span,
    }
}

fn location_node(source: &str, offset: usize, scope_id: usize) -> String {
    let (line, column) = source_location(source, offset);
    format!("!DILocation(line: {line}, column: {column}, scope: !{scope_id})")
}

fn source_location(source: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(source.len());
    let offset = (0..=offset)
        .rev()
        .find(|candidate| source.is_char_boundary(*candidate))
        .unwrap_or(0);
    let prefix = &source[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit_once('\n')
        .map_or(prefix, |(_, trailing)| trailing)
        .chars()
        .count()
        + 1;
    (line, column)
}

fn llvm_metadata_string(value: &str) -> String {
    let mut output = String::from("\"");
    for byte in value.bytes() {
        if (0x20..=0x7e).contains(&byte) && !matches!(byte, b'"' | b'\\') {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "\\{byte:02X}");
        }
    }
    output.push('"');
    output
}

#[derive(Default)]
struct ModuleEmitter {
    strings: BTreeMap<String, String>,
    functions: HashMap<String, FunctionSignature>,
    enums: HashMap<String, Enum>,
    structs: HashMap<String, Struct>,
    errors: Vec<CodegenError>,
    uses_heap_allocations: bool,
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

const CHAR_PRINT_RUNTIME: &str = "define internal void @ashe_print_char(i32 %scalar) {\nentry:\n  %one = icmp ule i32 %scalar, 127\n  br i1 %one, label %onebyte, label %check.two\nonebyte:\n  call i32 @putchar(i32 %scalar)\n  br label %done\ncheck.two:\n  %two = icmp ule i32 %scalar, 2047\n  br i1 %two, label %twobyte, label %check.three\ntwobyte:\n  %two.high = lshr i32 %scalar, 6\n  %two.first = or i32 %two.high, 192\n  call i32 @putchar(i32 %two.first)\n  %two.low = and i32 %scalar, 63\n  %two.second = or i32 %two.low, 128\n  call i32 @putchar(i32 %two.second)\n  br label %done\ncheck.three:\n  %three = icmp ule i32 %scalar, 65535\n  br i1 %three, label %threebyte, label %fourbyte\nthreebyte:\n  %three.high = lshr i32 %scalar, 12\n  %three.first = or i32 %three.high, 224\n  call i32 @putchar(i32 %three.first)\n  %three.mid.raw = lshr i32 %scalar, 6\n  %three.mid = and i32 %three.mid.raw, 63\n  %three.second = or i32 %three.mid, 128\n  call i32 @putchar(i32 %three.second)\n  %three.low = and i32 %scalar, 63\n  %three.third = or i32 %three.low, 128\n  call i32 @putchar(i32 %three.third)\n  br label %done\nfourbyte:\n  %four.high = lshr i32 %scalar, 18\n  %four.first = or i32 %four.high, 240\n  call i32 @putchar(i32 %four.first)\n  %four.high.mid.raw = lshr i32 %scalar, 12\n  %four.high.mid = and i32 %four.high.mid.raw, 63\n  %four.second = or i32 %four.high.mid, 128\n  call i32 @putchar(i32 %four.second)\n  %four.low.mid.raw = lshr i32 %scalar, 6\n  %four.low.mid = and i32 %four.low.mid.raw, 63\n  %four.third = or i32 %four.low.mid, 128\n  call i32 @putchar(i32 %four.third)\n  %four.low = and i32 %scalar, 63\n  %four.fourth = or i32 %four.low, 128\n  call i32 @putchar(i32 %four.fourth)\n  br label %done\ndone:\n  ret void\n}\n\n";

const HEAP_ALLOCATION_RUNTIME: &str = r#"declare ptr @malloc(i64)
declare void @free(ptr)
declare ptr @memcpy(ptr, ptr, i64)
declare void @abort() noreturn
declare i32 @asprintf(ptr, ptr, ...)
@.ashe.allocations = internal global ptr null

define internal void @ashe_track_allocation(ptr %memory) {
entry:
  %node = call ptr @malloc(i64 16)
  %failed = icmp eq ptr %node, null
  br i1 %failed, label %allocation.failed, label %record
allocation.failed:
  call void @free(ptr %memory)
  call void @abort()
  unreachable
record:
  %allocation.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  store ptr %memory, ptr %allocation.slot
  %next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %old.head = load ptr, ptr @.ashe.allocations
  store ptr %old.head, ptr %next.slot
  store ptr %node, ptr @.ashe.allocations
  ret void
}

define internal void @ashe_cleanup_allocations() {
entry:
  %head = load ptr, ptr @.ashe.allocations
  br label %loop
loop:
  %node = phi ptr [ %head, %entry ], [ %next, %release ]
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %done, label %release
release:
  %allocation.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  %allocation = load ptr, ptr %allocation.slot
  %next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %next = load ptr, ptr %next.slot
  call void @free(ptr %allocation)
  call void @free(ptr %node)
  br label %loop
done:
  ret void
}

define internal void @ashe_untrack_allocation(ptr %memory) {
entry:
  br label %loop
loop:
  %previous.slot = phi ptr [ @.ashe.allocations, %entry ], [ %advance.next.slot, %advance ]
  %node = load ptr, ptr %previous.slot
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %done, label %check
check:
  %allocation.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  %allocation = load ptr, ptr %allocation.slot
  %matches = icmp eq ptr %allocation, %memory
  br i1 %matches, label %remove, label %advance
remove:
  %remove.next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %remove.next = load ptr, ptr %remove.next.slot
  store ptr %remove.next, ptr %previous.slot
  call void @free(ptr %node)
  br label %done
advance:
  %advance.next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  br label %loop
done:
  ret void
}

define internal void @ashe_array_retain(ptr %data) {
entry:
  %header = getelementptr i8, ptr %data, i64 -16
  %references = load i64, ptr %header
  %invalid = icmp sle i64 %references, 0
  %overflow = icmp eq i64 %references, 9223372036854775807
  %failed.count = or i1 %invalid, %overflow
  br i1 %failed.count, label %failed, label %retain
failed:
  call void @abort()
  unreachable
retain:
  %updated = add i64 %references, 1
  store i64 %updated, ptr %header
  ret void
}

define internal void @ashe_array_release(ptr %data, i64 %length, i64 %stride, ptr %drop_element) {
entry:
  %header = getelementptr i8, ptr %data, i64 -16
  %references = load i64, ptr %header
  %invalid = icmp sle i64 %references, 0
  br i1 %invalid, label %failed, label %decrement
failed:
  call void @abort()
  unreachable
decrement:
  %updated = sub i64 %references, 1
  store i64 %updated, ptr %header
  %last = icmp eq i64 %updated, 0
  br i1 %last, label %destroy, label %done
destroy:
  call void @ashe_untrack_allocation(ptr %header)
  %has_dropper = icmp ne ptr %drop_element, null
  br i1 %has_dropper, label %loop, label %free
loop:
  %index = phi i64 [ 0, %destroy ], [ %next_index, %drop ]
  %finished = icmp uge i64 %index, %length
  br i1 %finished, label %free, label %drop
drop:
  %offset = mul i64 %index, %stride
  %element = getelementptr i8, ptr %data, i64 %offset
  call void %drop_element(ptr %element)
  %next_index = add i64 %index, 1
  br label %loop
free:
  call void @free(ptr %header)
  br label %done
done:
  ret void
}

"#;

const STRING_RUNTIME: &str = r#"define internal i64 @ashe_string_length(ptr %string) {
entry:
  %length.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 0
  %length = load i64, ptr %length.slot
  ret i64 %length
}

define internal ptr @ashe_string_data(ptr %string) {
entry:
  %data.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 1
  %data = load ptr, ptr %data.slot
  ret ptr %data
}

define internal i32 @ashe_write_string(ptr %string, ptr %stream) {
entry:
  %length = call i64 @ashe_string_length(ptr %string)
  %data = call ptr @ashe_string_data(ptr %string)
  %written = call i64 @fwrite(ptr %data, i64 1, i64 %length, ptr %stream)
  %complete = icmp eq i64 %written, %length
  %status = select i1 %complete, i32 0, i32 -1
  ret i32 %status
}

define internal void @ashe_print_string(ptr %string) {
entry:
  %length = call i64 @ashe_string_length(ptr %string)
  %data = call ptr @ashe_string_data(ptr %string)
  br label %loop
loop:
  %index = phi i64 [ 0, %entry ], [ %next, %body ]
  %finished = icmp uge i64 %index, %length
  br i1 %finished, label %done, label %body
body:
  %byte.pointer = getelementptr i8, ptr %data, i64 %index
  %byte = load i8, ptr %byte.pointer
  %character = zext i8 %byte to i32
  %ignored = call i32 @putchar(i32 %character)
  %next = add i64 %index, 1
  br label %loop
done:
  ret void
}

define internal void @ashe_string_retain(ptr %string) {
entry:
  %references.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 2
  %references = load i64, ptr %references.slot
  %static = icmp eq i64 %references, -1
  br i1 %static, label %done, label %check
check:
  %invalid = icmp sle i64 %references, 0
  %overflow = icmp eq i64 %references, 9223372036854775807
  %failed = or i1 %invalid, %overflow
  br i1 %failed, label %allocation.failed, label %retain
allocation.failed:
  call void @abort()
  unreachable
retain:
  %updated = add i64 %references, 1
  store i64 %updated, ptr %references.slot
  br label %done
done:
  ret void
}

define internal void @ashe_string_release(ptr %string) {
entry:
  %references.slot = getelementptr { i64, ptr, i64 }, ptr %string, i32 0, i32 2
  %references = load i64, ptr %references.slot
  %static = icmp eq i64 %references, -1
  br i1 %static, label %done, label %check
check:
  %invalid = icmp sle i64 %references, 0
  br i1 %invalid, label %allocation.failed, label %decrement
allocation.failed:
  call void @abort()
  unreachable
decrement:
  %updated = sub i64 %references, 1
  store i64 %updated, ptr %references.slot
  %last = icmp eq i64 %updated, 0
  br i1 %last, label %destroy, label %done
destroy:
  %data = call ptr @ashe_string_data(ptr %string)
  call void @ashe_untrack_allocation(ptr %data)
  call void @free(ptr %data)
  call void @ashe_untrack_allocation(ptr %string)
  call void @free(ptr %string)
  br label %done
done:
  ret void
}

define internal ptr @ashe_make_string(ptr %data, i64 %length) {
entry:
  %descriptor = call ptr @malloc(i64 24)
  %failed = icmp eq ptr %descriptor, null
  br i1 %failed, label %allocation.failed, label %record
allocation.failed:
  call void @free(ptr %data)
  call void @abort()
  unreachable
record:
  %length.slot = getelementptr { i64, ptr, i64 }, ptr %descriptor, i32 0, i32 0
  store i64 %length, ptr %length.slot
  %data.slot = getelementptr { i64, ptr, i64 }, ptr %descriptor, i32 0, i32 1
  store ptr %data, ptr %data.slot
  %references.slot = getelementptr { i64, ptr, i64 }, ptr %descriptor, i32 0, i32 2
  store i64 1, ptr %references.slot
  call void @ashe_track_allocation(ptr %data)
  call void @ashe_track_allocation(ptr %descriptor)
  ret ptr %descriptor
}

define internal ptr @ashe_wrap_c_string(ptr %data) {
entry:
  %length = call i64 @strlen(ptr %data)
  %allocation_size = add i64 %length, 1
  %copy = call ptr @malloc(i64 %allocation_size)
  %failed = icmp eq ptr %copy, null
  br i1 %failed, label %allocation.failed, label %copy.data
allocation.failed:
  call void @abort()
  unreachable
copy.data:
  call ptr @memcpy(ptr %copy, ptr %data, i64 %allocation_size)
  %descriptor = call ptr @ashe_make_string(ptr %copy, i64 %length)
  ret ptr %descriptor
}

"#;

const CHAR_STRING_RUNTIME: &str = r#"define internal ptr @ashe_char_string(i32 %scalar) {
entry:
  %buffer = call ptr @malloc(i64 5)
  %failed = icmp eq ptr %buffer, null
  br i1 %failed, label %allocation.failed, label %check.one
allocation.failed:
  call void @abort()
  unreachable
check.one:
  %one = icmp ule i32 %scalar, 127
  br i1 %one, label %onebyte, label %check.two
onebyte:
  %one.byte = trunc i32 %scalar to i8
  %one.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %one.byte, ptr %one.slot
  %one.end = getelementptr i8, ptr %buffer, i64 1
  store i8 0, ptr %one.end
  br label %done
check.two:
  %two = icmp ule i32 %scalar, 2047
  br i1 %two, label %twobyte, label %check.three
twobyte:
  %two.high = lshr i32 %scalar, 6
  %two.first = or i32 %two.high, 192
  %two.first.byte = trunc i32 %two.first to i8
  %two.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %two.first.byte, ptr %two.first.slot
  %two.low = and i32 %scalar, 63
  %two.second = or i32 %two.low, 128
  %two.second.byte = trunc i32 %two.second to i8
  %two.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %two.second.byte, ptr %two.second.slot
  %two.end = getelementptr i8, ptr %buffer, i64 2
  store i8 0, ptr %two.end
  br label %done
check.three:
  %three = icmp ule i32 %scalar, 65535
  br i1 %three, label %threebyte, label %fourbyte
threebyte:
  %three.high = lshr i32 %scalar, 12
  %three.first = or i32 %three.high, 224
  %three.first.byte = trunc i32 %three.first to i8
  %three.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %three.first.byte, ptr %three.first.slot
  %three.mid.raw = lshr i32 %scalar, 6
  %three.mid = and i32 %three.mid.raw, 63
  %three.second = or i32 %three.mid, 128
  %three.second.byte = trunc i32 %three.second to i8
  %three.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %three.second.byte, ptr %three.second.slot
  %three.low = and i32 %scalar, 63
  %three.third = or i32 %three.low, 128
  %three.third.byte = trunc i32 %three.third to i8
  %three.third.slot = getelementptr i8, ptr %buffer, i64 2
  store i8 %three.third.byte, ptr %three.third.slot
  %three.end = getelementptr i8, ptr %buffer, i64 3
  store i8 0, ptr %three.end
  br label %done
fourbyte:
  %four.high = lshr i32 %scalar, 18
  %four.first = or i32 %four.high, 240
  %four.first.byte = trunc i32 %four.first to i8
  %four.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %four.first.byte, ptr %four.first.slot
  %four.high.mid.raw = lshr i32 %scalar, 12
  %four.high.mid = and i32 %four.high.mid.raw, 63
  %four.second = or i32 %four.high.mid, 128
  %four.second.byte = trunc i32 %four.second to i8
  %four.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %four.second.byte, ptr %four.second.slot
  %four.low.mid.raw = lshr i32 %scalar, 6
  %four.low.mid = and i32 %four.low.mid.raw, 63
  %four.third = or i32 %four.low.mid, 128
  %four.third.byte = trunc i32 %four.third to i8
  %four.third.slot = getelementptr i8, ptr %buffer, i64 2
  store i8 %four.third.byte, ptr %four.third.slot
  %four.low = and i32 %scalar, 63
  %four.fourth = or i32 %four.low, 128
  %four.fourth.byte = trunc i32 %four.fourth to i8
  %four.fourth.slot = getelementptr i8, ptr %buffer, i64 3
  store i8 %four.fourth.byte, ptr %four.fourth.slot
  %four.end = getelementptr i8, ptr %buffer, i64 4
  store i8 0, ptr %four.end
  br label %done
done:
  %length = phi i64 [ 1, %onebyte ], [ 2, %twobyte ], [ 3, %threebyte ], [ 4, %fourbyte ]
  %string = call ptr @ashe_make_string(ptr %buffer, i64 %length)
  ret ptr %string
}
"#;

const STRING_ITERATION_RUNTIME: &str = r#"define internal i32 @ashe_utf8_next(ptr %data, ptr %cursor) {
entry:
  %offset = load i64, ptr %cursor
  %first.ptr = getelementptr i8, ptr %data, i64 %offset
  %first.byte = load i8, ptr %first.ptr
  %first = zext i8 %first.byte to i32
  %ascii = icmp ult i32 %first, 128
  br i1 %ascii, label %ascii.value, label %multibyte
ascii.value:
  %ascii.next = add i64 %offset, 1
  store i64 %ascii.next, ptr %cursor
  ret i32 %first
multibyte:
  %two.byte = icmp ult i32 %first, 224
  br i1 %two.byte, label %decode.two, label %three.or.four
decode.two:
  %two.next.offset = add i64 %offset, 1
  %two.next.ptr = getelementptr i8, ptr %data, i64 %two.next.offset
  %two.byte.raw = load i8, ptr %two.next.ptr
  %two.byte.value = zext i8 %two.byte.raw to i32
  %two.head = and i32 %first, 31
  %two.head.shifted = shl i32 %two.head, 6
  %two.tail = and i32 %two.byte.value, 63
  %two.scalar = or i32 %two.head.shifted, %two.tail
  %two.end = add i64 %offset, 2
  store i64 %two.end, ptr %cursor
  ret i32 %two.scalar
three.or.four:
  %three.byte = icmp ult i32 %first, 240
  br i1 %three.byte, label %decode.three, label %decode.four
decode.three:
  %three.next.offset = add i64 %offset, 1
  %three.next.ptr = getelementptr i8, ptr %data, i64 %three.next.offset
  %three.byte.raw = load i8, ptr %three.next.ptr
  %three.byte.value = zext i8 %three.byte.raw to i32
  %three.last.offset = add i64 %offset, 2
  %three.last.ptr = getelementptr i8, ptr %data, i64 %three.last.offset
  %three.last.raw = load i8, ptr %three.last.ptr
  %three.last.value = zext i8 %three.last.raw to i32
  %three.head = and i32 %first, 15
  %three.head.shifted = shl i32 %three.head, 12
  %three.middle = and i32 %three.byte.value, 63
  %three.middle.shifted = shl i32 %three.middle, 6
  %three.tail = and i32 %three.last.value, 63
  %three.parts = or i32 %three.head.shifted, %three.middle.shifted
  %three.scalar = or i32 %three.parts, %three.tail
  %three.end = add i64 %offset, 3
  store i64 %three.end, ptr %cursor
  ret i32 %three.scalar
decode.four:
  %four.next.offset = add i64 %offset, 1
  %four.next.ptr = getelementptr i8, ptr %data, i64 %four.next.offset
  %four.byte.raw = load i8, ptr %four.next.ptr
  %four.byte.value = zext i8 %four.byte.raw to i32
  %four.middle.offset = add i64 %offset, 2
  %four.middle.ptr = getelementptr i8, ptr %data, i64 %four.middle.offset
  %four.middle.raw = load i8, ptr %four.middle.ptr
  %four.middle.value = zext i8 %four.middle.raw to i32
  %four.last.offset = add i64 %offset, 3
  %four.last.ptr = getelementptr i8, ptr %data, i64 %four.last.offset
  %four.last.raw = load i8, ptr %four.last.ptr
  %four.last.value = zext i8 %four.last.raw to i32
  %four.head = and i32 %first, 7
  %four.head.shifted = shl i32 %four.head, 18
  %four.middle.head = and i32 %four.byte.value, 63
  %four.middle.head.shifted = shl i32 %four.middle.head, 12
  %four.middle.tail = and i32 %four.middle.value, 63
  %four.middle.tail.shifted = shl i32 %four.middle.tail, 6
  %four.tail = and i32 %four.last.value, 63
  %four.parts.a = or i32 %four.head.shifted, %four.middle.head.shifted
  %four.parts.b = or i32 %four.middle.tail.shifted, %four.tail
  %four.scalar = or i32 %four.parts.a, %four.parts.b
  %four.end = add i64 %offset, 4
  store i64 %four.end, ptr %cursor
  ret i32 %four.scalar
}

"#;

impl ModuleEmitter {
    fn validate_array_element_layout(&self, type_: &Type) -> Result<(), CodegenErrorKind> {
        match self.type_layout(type_) {
            Some((size, _)) if size <= i64::MAX as u128 => Ok(()),
            Some(_) => Err(CodegenErrorKind::TypeLayoutTooLarge(type_.clone())),
            None => Err(CodegenErrorKind::UnsupportedType(type_.clone())),
        }
    }

    fn type_layout(&self, type_: &Type) -> Option<(u128, u128)> {
        self.type_layout_inner(type_, &mut HashSet::new(), &mut HashMap::new())
    }

    fn type_layout_inner(
        &self,
        type_: &Type,
        visiting: &mut HashSet<Type>,
        cache: &mut HashMap<Type, Option<(u128, u128)>>,
    ) -> Option<(u128, u128)> {
        if let Some(layout) = cache.get(type_) {
            return *layout;
        }
        let layout = match type_ {
            Type::Bool => Some((1, 1)),
            Type::Char => Some((4, 4)),
            Type::Int | Type::Float64 => Some((8, 8)),
            Type::String
            | Type::Error
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::BoundsError => Some((8, 8)),
            Type::Array(_) => Some((16, 8)),
            Type::Optional(inner) => self
                .type_layout_inner(inner, visiting, cache)
                .and_then(|inner| layout_struct(&[(1, 1), inner])),
            Type::Tuple(elements) => {
                let layouts = elements
                    .iter()
                    .map(|element| self.type_layout_inner(element, visiting, cache))
                    .collect::<Option<Vec<_>>>();
                layouts.and_then(|layouts| layout_struct(&layouts))
            }
            Type::Struct(name) => {
                let type_key = type_.clone();
                if !visiting.insert(type_key.clone()) {
                    return None;
                }
                let fields = self.structs.get(name).and_then(|structure| {
                    structure
                        .fields
                        .iter()
                        .map(|field| self.type_layout_inner(&field.type_, visiting, cache))
                        .collect::<Option<Vec<_>>>()
                });
                visiting.remove(&type_key);
                fields.and_then(|fields| layout_struct(&fields))
            }
            Type::Enum(name) => {
                let type_key = type_.clone();
                if !visiting.insert(type_key.clone()) {
                    return None;
                }
                let case_layouts = self.enums.get(name).and_then(|enum_| {
                    enum_
                        .cases
                        .iter()
                        .map(|case| {
                            if case.payload_types.is_empty() {
                                Some((1, 1)) // Payload-free cases use i8 in LLVM IR.
                            } else {
                                let fields = case
                                    .payload_types
                                    .iter()
                                    .map(|payload| self.type_layout_inner(payload, visiting, cache))
                                    .collect::<Option<Vec<_>>>()?;
                                layout_struct(&fields)
                            }
                        })
                        .collect::<Option<Vec<_>>>()
                });
                visiting.remove(&type_key);
                case_layouts.and_then(|case_layouts| {
                    layout_struct(&case_layouts)
                        .and_then(|payload| layout_struct(&[(4, 4), payload]))
                })
            }
            Type::Unit | Type::TypeParameter(_) => None,
        };
        cache.insert(type_.clone(), layout);
        layout
    }

    fn contains_owned_storage(&self, type_: &Type) -> bool {
        self.contains_owned_storage_inner(type_, &mut HashSet::new())
    }

    fn contains_owned_storage_inner(&self, type_: &Type, visiting: &mut HashSet<Type>) -> bool {
        if !visiting.insert(type_.clone()) {
            return false;
        }
        let contains = match type_ {
            Type::Array(_) | Type::String | Type::Error | Type::BoundsError => true,
            Type::Optional(inner) => self.contains_owned_storage_inner(inner, visiting),
            Type::Tuple(elements) => elements
                .iter()
                .any(|element| self.contains_owned_storage_inner(element, visiting)),
            Type::Struct(name) => self.structs.get(name).is_some_and(|structure| {
                structure
                    .fields
                    .iter()
                    .any(|field| self.contains_owned_storage_inner(&field.type_, visiting))
            }),
            Type::Enum(name) => self.enums.get(name).is_some_and(|enum_| {
                enum_.cases.iter().any(|case| {
                    case.payload_types
                        .iter()
                        .any(|payload| self.contains_owned_storage_inner(payload, visiting))
                })
            }),
            _ => false,
        };
        visiting.remove(type_);
        contains
    }

    fn drop_glue_for(&mut self, type_: &Type) -> Option<String> {
        if !self.contains_owned_storage(type_) {
            return None;
        }
        if matches!(type_, Type::Error | Type::BoundsError) {
            self.uses_heap_allocations = true;
        }
        if let Some(name) = self.drop_glue.get(type_) {
            return Some(name.clone());
        }
        let name = format!("@ashe_drop_{}", self.next_drop_glue);
        self.next_drop_glue += 1;
        self.drop_glue.insert(type_.clone(), name.clone());
        let definition = self.emit_drop_glue(type_, &name);
        self.value_glue_definitions.push(definition);
        Some(name)
    }

    fn emit_drop_glue(&mut self, type_: &Type, name: &str) -> String {
        let mut output = format!("define internal void {name}(ptr %value) {{\nentry:\n");
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                output.push_str(
                    "  %string = load ptr, ptr %value\n  call void @ashe_string_release(ptr %string)\n  ret void\n}",
                );
            }
            Type::Array(element_type) => {
                let element_llvm = llvm_type(element_type).expect("array element has LLVM type");
                output.push_str(
                    "  %data.slot = getelementptr { ptr, i64 }, ptr %value, i32 0, i32 0\n  %data = load ptr, ptr %data.slot\n  %length.slot = getelementptr { ptr, i64 }, ptr %value, i32 0, i32 1\n  %length = load i64, ptr %length.slot\n",
                );
                let _ = writeln!(
                    output,
                    "  %end = getelementptr {element_llvm}, ptr null, i64 1"
                );
                output.push_str("  %stride = ptrtoint ptr %end to i64\n");
                let dropper = self
                    .drop_glue_for(element_type)
                    .unwrap_or_else(|| "null".to_owned());
                let _ = writeln!(
                    output,
                    "  call void @ashe_array_release(ptr %data, i64 %length, i64 %stride, ptr {dropper})"
                );
                output.push_str("  ret void\n}");
            }
            Type::Optional(inner) => {
                let optional_llvm = llvm_type(type_).expect("optional has LLVM type");
                let _ = writeln!(
                    output,
                    "  %present.slot = getelementptr {optional_llvm}, ptr %value, i32 0, i32 0"
                );
                output.push_str(
                    "  %present = load i1, ptr %present.slot\n  br i1 %present, label %some, label %done\nsome:\n",
                );
                let _ = writeln!(
                    output,
                    "  %payload = getelementptr {optional_llvm}, ptr %value, i32 0, i32 1"
                );
                let dropper = self
                    .drop_glue_for(inner)
                    .expect("optional contains owned storage");
                let _ = writeln!(output, "  call void {dropper}(ptr %payload)");
                output.push_str("  br label %done\ndone:\n  ret void\n}");
            }
            Type::Tuple(elements) => {
                let tuple_llvm = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    if let Some(dropper) = self.drop_glue_for(element_type) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr {tuple_llvm}, ptr %value, i32 0, i32 {index}"
                        );
                        let _ = writeln!(output, "  call void {dropper}(ptr %field{index})");
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Struct(struct_name) => {
                let fields = self
                    .structs
                    .get(struct_name)
                    .expect("drop glue struct exists")
                    .fields
                    .clone();
                for (index, field) in fields.iter().enumerate() {
                    if let Some(dropper) = self.drop_glue_for(&field.type_) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr %ashe.struct.{struct_name}, ptr %value, i32 0, i32 {index}"
                        );
                        let _ = writeln!(output, "  call void {dropper}(ptr %field{index})");
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Enum(enum_name) => {
                let enum_ = self
                    .enums
                    .get(enum_name)
                    .expect("drop glue enum exists")
                    .clone();
                let _ = writeln!(
                    output,
                    "  %tag.slot = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 0"
                );
                output.push_str(
                    "  %tag = load i32, ptr %tag.slot\n  switch i32 %tag, label %drop.done [",
                );
                let labels = (0..enum_.cases.len())
                    .map(|index| format!("drop.case.{index}"))
                    .collect::<Vec<_>>();
                for (index, label) in labels.iter().enumerate() {
                    let _ = write!(output, " i32 {index}, label %{label}");
                }
                output.push_str(" ]\n");
                for (case_index, (case, label)) in enum_.cases.iter().zip(labels.iter()).enumerate()
                {
                    let _ = writeln!(output, "{label}:");
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        if let Some(dropper) = self.drop_glue_for(payload_type) {
                            let _ = writeln!(
                                output,
                                "  %payload{case_index}_{payload_index} = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 1, i32 {case_index}, i32 {payload_index}"
                            );
                            let _ = writeln!(
                                output,
                                "  call void {dropper}(ptr %payload{case_index}_{payload_index})"
                            );
                        }
                    }
                    output.push_str("  br label %drop.done\n");
                }
                output.push_str("drop.done:\n  ret void\n}");
            }
            _ => unreachable!("drop glue requested for a type without owned storage"),
        }
        output.push('\n');
        output
    }

    fn retain_glue_for(&mut self, type_: &Type) -> Option<String> {
        if !self.contains_owned_storage(type_) {
            return None;
        }
        if matches!(type_, Type::Error | Type::BoundsError) {
            self.uses_heap_allocations = true;
        }
        if let Some(name) = self.retain_glue.get(type_) {
            return Some(name.clone());
        }
        let name = format!("@ashe_retain_{}", self.next_retain_glue);
        self.next_retain_glue += 1;
        self.retain_glue.insert(type_.clone(), name.clone());
        let definition = self.emit_retain_glue(type_, &name);
        self.value_glue_definitions.push(definition);
        Some(name)
    }

    fn emit_retain_glue(&mut self, type_: &Type, name: &str) -> String {
        let mut output = format!("define internal void {name}(ptr %value) {{\nentry:\n");
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                output.push_str(
                    "  %string = load ptr, ptr %value\n  call void @ashe_string_retain(ptr %string)\n  ret void\n}",
                );
            }
            Type::Array(_) => {
                output.push_str(
                    "  %data.slot = getelementptr { ptr, i64 }, ptr %value, i32 0, i32 0\n  %data = load ptr, ptr %data.slot\n  call void @ashe_array_retain(ptr %data)\n  ret void\n}",
                );
            }
            Type::Optional(inner) => {
                let optional_llvm = llvm_type(type_).expect("optional has LLVM type");
                output.push_str(&format!(
                    "  %present.slot = getelementptr {optional_llvm}, ptr %value, i32 0, i32 0\n  %present = load i1, ptr %present.slot\n  br i1 %present, label %some, label %done\nsome:\n"
                ));
                let retain = self
                    .retain_glue_for(inner)
                    .expect("optional contains owned storage");
                let _ = writeln!(
                    output,
                    "  %payload = getelementptr {optional_llvm}, ptr %value, i32 0, i32 1\n  call void {retain}(ptr %payload)\n  br label %done\ndone:\n  ret void\n}}"
                );
            }
            Type::Tuple(elements) => {
                let tuple_llvm = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    if let Some(retain) = self.retain_glue_for(element_type) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr {tuple_llvm}, ptr %value, i32 0, i32 {index}\n  call void {retain}(ptr %field{index})"
                        );
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Struct(struct_name) => {
                let fields = self
                    .structs
                    .get(struct_name)
                    .expect("retain glue struct exists")
                    .fields
                    .clone();
                for (index, field) in fields.iter().enumerate() {
                    if let Some(retain) = self.retain_glue_for(&field.type_) {
                        let _ = writeln!(
                            output,
                            "  %field{index} = getelementptr %ashe.struct.{struct_name}, ptr %value, i32 0, i32 {index}\n  call void {retain}(ptr %field{index})"
                        );
                    }
                }
                output.push_str("  ret void\n}");
            }
            Type::Enum(enum_name) => {
                let enum_ = self
                    .enums
                    .get(enum_name)
                    .expect("retain glue enum exists")
                    .clone();
                let _ = writeln!(
                    output,
                    "  %tag.slot = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 0\n  %tag = load i32, ptr %tag.slot\n  switch i32 %tag, label %retain.done ["
                );
                let labels = (0..enum_.cases.len())
                    .map(|index| format!("retain.case.{index}"))
                    .collect::<Vec<_>>();
                for (index, label) in labels.iter().enumerate() {
                    let _ = write!(output, " i32 {index}, label %{label}");
                }
                output.push_str(" ]\n");
                for (case_index, (case, label)) in enum_.cases.iter().zip(labels.iter()).enumerate()
                {
                    let _ = writeln!(output, "{label}:");
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        if let Some(retain) = self.retain_glue_for(payload_type) {
                            let _ = writeln!(
                                output,
                                "  %payload{case_index}_{payload_index} = getelementptr %ashe.enum.{enum_name}, ptr %value, i32 0, i32 1, i32 {case_index}, i32 {payload_index}\n  call void {retain}(ptr %payload{case_index}_{payload_index})"
                            );
                        }
                    }
                    output.push_str("  br label %retain.done\n");
                }
                output.push_str("retain.done:\n  ret void\n}");
            }
            _ => unreachable!("retain glue requested for a type without owned storage"),
        }
        output.push('\n');
        output
    }

    fn string_pointer(&mut self, value: &str) -> String {
        let name = if let Some(name) = self.strings.get(value) {
            name.clone()
        } else {
            let name = format!(".ashe.str.{}", self.strings.len());
            self.strings.insert(value.to_owned(), name.clone());
            name
        };
        format!("@{name}")
    }

    fn c_string_pointer(&mut self, value: &str) -> String {
        let descriptor = self.string_pointer(value);
        let name = descriptor.trim_start_matches('@');
        format!("@{name}.bytes")
    }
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
    temporary_cleanup_scopes: Vec<Vec<Value>>,
}

impl<'function, 'module, 'debug> FunctionEmitter<'function, 'module, 'debug> {
    fn new(
        function: &'function Function,
        module: &'module mut ModuleEmitter,
        debug_info: Option<&'debug DebugMetadata>,
    ) -> Self {
        let function_id =
            debug_info.and_then(|debug| debug.function_ids.get(&function.name).copied());
        let function_location_id =
            debug_info.and_then(|debug| debug.function_locations.get(&function.name).copied());
        Self {
            function,
            module,
            debug_info,
            function_id,
            function_location_id,
            output: String::new(),
            allocas: Vec::new(),
            locals: HashMap::new(),
            binding_locals: HashMap::new(),
            next_value: 0,
            next_label: 0,
            current_label: "entry".to_owned(),
            terminated: false,
            catch_targets: Vec::new(),
            loop_targets: Vec::new(),
            current_error_drops: Vec::new(),
            temporary_cleanup_scopes: Vec::new(),
        }
    }

    fn emit(mut self) -> String {
        let parameters = self
            .function
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                format!(
                    "{} %arg{index}",
                    llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = function_return_type(self.function);
        let debug_attachment = self
            .function_id
            .map_or_else(String::new, |id| format!(" !dbg !{id}"));
        let _ = writeln!(
            self.output,
            "define {return_type} @ashe_{}({parameters}){debug_attachment} {{\nentry:",
            self.function.name,
        );

        for (index, parameter) in self.function.parameters.iter().enumerate() {
            let ty = llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned());
            let slot = self.stack_slot(&ty);
            let _ = writeln!(self.output, "  store {ty} %arg{index}, ptr {slot}");
            self.locals.insert(
                parameter.name.clone(),
                Local {
                    type_: parameter.type_.clone(),
                    pointer: slot,
                },
            );
        }

        for statement in &self.function.body {
            self.statement(statement);
        }

        if !self.terminated {
            if self.function.return_type == Type::Unit {
                self.emit_success_return(None);
                if let Some(location_id) = self.function_location_id {
                    self.attach_debug_locations(0, location_id);
                }
            } else {
                self.report(
                    CodegenErrorKind::UnsupportedStatement(
                        "function can fall through without returning a value",
                    ),
                    self.function.span,
                );
            }
        }
        self.emit_entry_allocas();
        self.output.push_str("}\n");
        self.output
    }

    fn string_data(&mut self, descriptor: &str) -> String {
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = call ptr @ashe_string_data(ptr {descriptor})"
        );
        data
    }

    fn write_string(&mut self, descriptor: &str, stream: &str) {
        if stream == "@stdout" {
            let _ = writeln!(
                self.output,
                "  call void @ashe_print_string(ptr {descriptor})"
            );
        } else {
            let status = self.temp();
            let _ = writeln!(
                self.output,
                "  {status} = call i32 @ashe_write_string(ptr {descriptor}, ptr {stream})"
            );
        }
    }

    fn statement(&mut self, statement: &Statement) {
        if self.terminated {
            return;
        }
        let output_start = self.output.len();
        let debug_location = self.debug_info.and_then(|debug| {
            debug
                .statement_locations
                .get(&(self.function.name.clone(), statement_span(statement)))
                .copied()
        });
        match statement {
            Statement::Binding {
                name,
                type_,
                value,
                span,
                ..
            } => {
                let Some(ty) = llvm_type(type_) else {
                    self.report(CodegenErrorKind::UnsupportedType(type_.clone()), *span);
                    return;
                };
                let value = self.expression(value);
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} {}, ptr {slot}", value.operand);
                let local = Local {
                    type_: type_.clone(),
                    pointer: slot,
                };
                self.binding_locals
                    .insert((name.clone(), *span), local.clone());
                self.locals.insert(name.clone(), local);
            }
            Statement::TupleBinding {
                pattern,
                value,
                span,
                ..
            } => {
                let ownership = value.ownership;
                let value = self.expression(value);
                self.bind_tuple_pattern(pattern, value, ownership, *span);
            }
            Statement::Assignment {
                target,
                value,
                drops,
                error_drops,
                is_try,
                span,
            } => {
                let previous_error_drops = if *is_try {
                    Some(std::mem::replace(
                        &mut self.current_error_drops,
                        error_drops.clone(),
                    ))
                } else {
                    None
                };
                match target {
                    AssignmentTarget::Binding(name) => {
                        let Some(local) = self.locals.get(name).cloned() else {
                            self.report(
                                CodegenErrorKind::UnsupportedStatement(
                                    "assignment target is unavailable",
                                ),
                                *span,
                            );
                            return;
                        };
                        let value = self.expression(value);
                        let value = match self.coerce(value, &local.type_, *span) {
                            Some(value) => value,
                            None => return,
                        };
                        if value.type_ != local.type_ {
                            self.report(CodegenErrorKind::UnsupportedType(value.type_), *span);
                            return;
                        }
                        for drop in drops {
                            self.emit_drop_binding(drop);
                        }
                        let ty =
                            llvm_type(&local.type_).expect("local type was checked on declaration");
                        let _ = writeln!(
                            self.output,
                            "  store {ty} {}, ptr {}",
                            value.operand, local.pointer
                        );
                    }
                    AssignmentTarget::AggregateMembers { binding, path } => {
                        let value = self.expression(value);
                        self.assign_aggregate_member(binding, path, value, drops, *span);
                    }
                    AssignmentTarget::ArrayElement { binding, index } => {
                        self.assign_array_element(binding, index, value, *span);
                    }
                }
                if let Some(previous_error_drops) = previous_error_drops {
                    self.current_error_drops = previous_error_drops;
                }
            }
            Statement::Return { value, drops, span } => {
                if let Some(value) = value {
                    let value = self.expression(value);
                    let value = match self.coerce(value, &self.function.return_type.clone(), *span)
                    {
                        Some(value) => value,
                        None => return,
                    };
                    for drop in drops {
                        self.emit_drop_binding(drop);
                    }
                    self.emit_success_return(Some(&value));
                } else {
                    for drop in drops {
                        self.emit_drop_binding(drop);
                    }
                    self.emit_success_return(None);
                }
                self.terminated = true;
            }
            Statement::Throw {
                value,
                error_drops,
                span,
            } => {
                let previous_error_drops =
                    std::mem::replace(&mut self.current_error_drops, error_drops.clone());
                let thrown_value = self.expression(value);
                if !self.terminated
                    && let Some(description) = self.string_value(thrown_value.clone(), *span)
                {
                    // The error ABI transfers the owned String descriptor to the caller or catch.
                    let error = description.operand;
                    self.drop_owned_expression_value(value, &thrown_value);
                    self.route_error(&error, *span);
                }
                self.current_error_drops = previous_error_drops;
            }
            Statement::Expression(expression) => {
                let value = self.expression(expression);
                if expression.ownership == ashe_ir::ValueOwnership::Owned {
                    self.emit_drop_value(&value);
                }
            }
            Statement::Drop { name, type_, span } => self.emit_drop_binding(&DropBinding {
                name: name.clone(),
                type_: type_.clone(),
                span: *span,
                path: Vec::new(),
            }),
            Statement::If {
                condition,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if(condition, then_body, else_body.as_deref(), *span);
            }
            Statement::IfLet {
                name,
                optional,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if_let(name, optional, then_body, else_body.as_deref(), *span);
            }
            Statement::While {
                condition,
                body,
                span,
            } => self.emit_while(condition, body, *span),
            Statement::DoWhile {
                body,
                condition,
                span,
            } => self.emit_do_while(body, condition, *span),
            Statement::ForInRange {
                name,
                start,
                end,
                inclusive,
                body,
                span,
            } => self.emit_for_in_range(name, start, end, *inclusive, body, *span),
            Statement::ForInCollection {
                name,
                collection,
                snapshot_binding,
                body,
                span,
            } => self.emit_for_in_collection(name, collection, snapshot_binding, body, *span),
            Statement::Break { span } => {
                if let Some(target) = self.loop_targets.last() {
                    let _ = writeln!(self.output, "  br label %{}", target.break_label);
                    self.terminated = true;
                } else {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement("`break` is outside a loop"),
                        *span,
                    );
                }
            }
            Statement::Continue { span } => {
                if let Some(target) = self.loop_targets.last() {
                    let _ = writeln!(self.output, "  br label %{}", target.continue_label);
                    self.terminated = true;
                } else {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement("`continue` is outside a loop"),
                        *span,
                    );
                }
            }
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => self.emit_do_catch(body, error_name, catch_body, *span),
            Statement::Switch { value, cases, span } => self.emit_switch(value, cases, *span),
        }
        if let Some(location_id) = debug_location {
            self.attach_debug_locations(output_start, location_id);
        }
    }

    fn emit_drop_binding(&mut self, drop: &DropBinding) {
        let Some(local) = self
            .binding_locals
            .get(&(drop.name.clone(), drop.span))
            .cloned()
        else {
            self.report(
                CodegenErrorKind::UnsupportedStatement("drop target is unavailable"),
                drop.span,
            );
            return;
        };
        let mut type_ = local.type_.clone();
        let mut pointer = local.pointer;
        for member in &drop.path {
            let Some((index, member_type)) = aggregate_member(&self.module.structs, &type_, member)
            else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("invalid drop member path"),
                    drop.span,
                );
                return;
            };
            let llvm_type = llvm_type(&type_).expect("drop path aggregate has LLVM type");
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = getelementptr {llvm_type}, ptr {pointer}, i32 0, i32 {index}"
            );
            pointer = next;
            type_ = member_type;
        }
        if type_ != drop.type_ {
            self.report(
                CodegenErrorKind::UnsupportedType(drop.type_.clone()),
                drop.span,
            );
            return;
        }
        let Some(dropper) = self.module.drop_glue_for(&drop.type_) else {
            return;
        };
        let _ = writeln!(self.output, "  call void {dropper}(ptr {pointer})");
    }

    fn emit_drop_value(&mut self, value: &Value) {
        let Some(llvm_type) = llvm_type(&value.type_) else {
            return;
        };
        let Some(dropper) = self.module.drop_glue_for(&value.type_) else {
            return;
        };
        let storage = self.stack_slot(&llvm_type);
        let _ = writeln!(
            self.output,
            "  store {} {}, ptr {storage}",
            llvm_type, value.operand
        );
        let _ = writeln!(self.output, "  call void {dropper}(ptr {storage})");
    }

    fn release_string_value(&mut self, value: &StringValue) {
        if value.owned {
            let _ = writeln!(
                self.output,
                "  call void @ashe_string_release(ptr {})",
                value.operand
            );
        }
    }

    fn drop_owned_expression_value(&mut self, expression: &Expression, value: &Value) {
        if expression.ownership == ashe_ir::ValueOwnership::Owned {
            self.emit_drop_value(value);
        }
    }

    fn emit_error_drops(&mut self) {
        let temporary_values = self
            .temporary_cleanup_scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .collect::<Vec<_>>();
        for value in &temporary_values {
            self.emit_drop_value(value);
        }
        for drop in self.current_error_drops.clone() {
            self.emit_drop_binding(&drop);
        }
    }

    fn track_owned_temporary(&mut self, expression: &Expression, value: &Value) {
        if expression.ownership == ValueOwnership::Owned
            && self.module.contains_owned_storage(&value.type_)
            && let Some(scope) = self.temporary_cleanup_scopes.last_mut()
        {
            scope.push(value.clone());
        }
    }

    fn finish_temporary_cleanup_scope(&mut self) {
        self.temporary_cleanup_scopes
            .pop()
            .expect("temporary cleanup scope was pushed");
    }

    fn attach_debug_locations(&mut self, output_start: usize, location_id: usize) {
        let mut annotated = String::with_capacity(self.output.len() - output_start);
        for line in self.output[output_start..].split_inclusive('\n') {
            if line.starts_with("  ") && !line.contains("!dbg") {
                if let Some(instruction) = line.strip_suffix('\n') {
                    let _ = writeln!(annotated, "{instruction}, !dbg !{location_id}");
                } else {
                    let _ = write!(annotated, "{line}, !dbg !{location_id}");
                }
            } else {
                annotated.push_str(line);
            }
        }
        self.output.truncate(output_start);
        self.output.push_str(&annotated);
    }

    fn bind_tuple_pattern(
        &mut self,
        pattern: &BindingPattern,
        value: Value,
        ownership: ValueOwnership,
        span: Span,
    ) {
        match pattern {
            BindingPattern::Discard => {
                if ownership == ValueOwnership::Owned {
                    self.emit_drop_value(&value);
                }
            }
            BindingPattern::Name(name) => {
                let Some(ty) = llvm_type(&value.type_) else {
                    self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
                    return;
                };
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} {}, ptr {slot}", value.operand);
                let local = Local {
                    type_: value.type_,
                    pointer: slot,
                };
                self.binding_locals
                    .insert((name.clone(), span), local.clone());
                self.locals.insert(name.clone(), local);
            }
            BindingPattern::Tuple(patterns) => {
                let Type::Tuple(types) = &value.type_ else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "tuple binding pattern has a non-tuple value",
                        ),
                        span,
                    );
                    return;
                };
                if patterns.len() != types.len() {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression(
                            "tuple binding pattern has an invalid arity",
                        ),
                        span,
                    );
                    return;
                }
                let aggregate_type = llvm_type(&value.type_).expect("tuple has LLVM type");
                for (index, (pattern, type_)) in patterns.iter().zip(types).enumerate() {
                    let element = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {element} = extractvalue {aggregate_type} {}, {index}",
                        value.operand
                    );
                    self.bind_tuple_pattern(
                        pattern,
                        Value {
                            type_: type_.clone(),
                            operand: element,
                        },
                        ownership,
                        span,
                    );
                }
            }
        }
    }

    fn emit_success_return(&mut self, value: Option<&Value>) {
        if self.function.throws_type.is_none() {
            if let Some(value) = value {
                let ty = llvm_type(&value.type_).expect("return type was semantically checked");
                let _ = writeln!(self.output, "  ret {ty} {}", value.operand);
            } else {
                self.output.push_str("  ret void\n");
            }
            return;
        }

        let result_type = function_return_type(self.function);
        let value_type = abi_value_type(&self.function.return_type);
        let value_operand = value.map_or("0", |value| value.operand.as_str());
        let first = self.temp();
        let _ = writeln!(
            self.output,
            "  {first} = insertvalue {result_type} poison, i1 true, 0"
        );
        let second = self.temp();
        let _ = writeln!(
            self.output,
            "  {second} = insertvalue {result_type} {first}, ptr null, 1"
        );
        let third = self.temp();
        let _ = writeln!(
            self.output,
            "  {third} = insertvalue {result_type} {second}, {value_type} {value_operand}, 2"
        );
        let _ = writeln!(self.output, "  ret {result_type} {third}");
    }

    fn emit_failure_return(&mut self, error: &str) {
        let result_type = function_return_type(self.function);
        let value_type = abi_value_type(&self.function.return_type);
        let first = self.temp();
        let _ = writeln!(
            self.output,
            "  {first} = insertvalue {result_type} poison, i1 false, 0"
        );
        let second = self.temp();
        let _ = writeln!(
            self.output,
            "  {second} = insertvalue {result_type} {first}, ptr {error}, 1"
        );
        let third = self.temp();
        let _ = writeln!(
            self.output,
            "  {third} = insertvalue {result_type} {second}, {value_type} zeroinitializer, 2"
        );
        let _ = writeln!(self.output, "  ret {result_type} {third}");
        self.terminated = true;
    }

    fn route_error(&mut self, error: &str, span: Span) {
        self.emit_error_drops();
        if let Some(target) = self.catch_targets.last().cloned() {
            let _ = writeln!(
                self.output,
                "  store ptr {error}, ptr {}",
                target.error_slot
            );
            let _ = writeln!(self.output, "  br label %{}", target.label);
            self.terminated = true;
        } else if self.function.throws_type.is_some() {
            self.emit_failure_return(error);
        } else {
            self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "throwing operation has no propagation or catch target",
                ),
                span,
            );
            self.output.push_str("  unreachable\n");
            self.terminated = true;
        }
    }

    fn wrap_error_text(&mut self, c_string: &str) -> String {
        self.module.uses_heap_allocations = true;
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_wrap_c_string(ptr {c_string})"
        );
        descriptor
    }

    fn emit_do_catch(
        &mut self,
        body: &[Statement],
        error_name: &str,
        catch_body: &[Statement],
        span: Span,
    ) {
        let error_slot = self.stack_slot("ptr");
        let catch_label = self.label("catch.error");
        let end_label = self.label("catch.end");
        let outer_locals = self.locals.clone();

        self.catch_targets.push(CatchTarget {
            label: catch_label.clone(),
            error_slot: error_slot.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.catch_targets.pop();
        let body_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&catch_label);
        let error_local = Local {
            type_: Type::Error,
            pointer: error_slot,
        };
        self.binding_locals
            .insert((error_name.to_owned(), span), error_local.clone());
        self.locals.insert(error_name.to_owned(), error_local);
        for statement in catch_body {
            self.statement(statement);
        }
        let catch_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if body_terminated && catch_terminated {
            self.terminated = true;
        } else {
            self.start_block(&end_label);
        }
    }

    fn emit_switch(&mut self, value: &Expression, cases: &[ashe_ir::SwitchCase], span: Span) {
        let enum_value = self.expression(value);
        let enum_ownership = value.ownership;
        let Type::Enum(enum_name) = &enum_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedStatement("switch value must be an enum"),
                span,
            );
            return;
        };
        let enum_type = llvm_type(&enum_value.type_).expect("enum has an LLVM representation");
        let tag = self.temp();
        let _ = writeln!(
            self.output,
            "  {tag} = extractvalue {enum_type} {}, 0",
            enum_value.operand
        );
        let case_labels = cases
            .iter()
            .map(|_| self.label("switch.case"))
            .collect::<Vec<_>>();
        let wildcard_index = cases.iter().position(|case| case.tag.is_none());
        let invalid_label = self.label("switch.invalid");
        let default_label = wildcard_index
            .map(|index| case_labels[index].clone())
            .unwrap_or(invalid_label);
        let end_label = self.label("switch.end");
        let _ = write!(self.output, "  switch i32 {tag}, label %{default_label} [");
        for (case, label) in cases.iter().zip(&case_labels) {
            if let Some(case_tag) = case.tag {
                let _ = write!(self.output, " i32 {case_tag}, label %{label}");
            }
        }
        self.output.push_str(" ]\n");
        self.terminated = true;

        let outer_locals = self.locals.clone();
        if wildcard_index.is_none() {
            self.start_block(&default_label);
            self.output.push_str("  unreachable\n");
            self.terminated = true;
        }

        let mut any_fallthrough = false;
        for (case, label) in cases.iter().zip(case_labels) {
            self.locals = outer_locals.clone();
            self.start_block(&label);
            let case_info = case.tag.and_then(|case_tag| {
                self.module
                    .enums
                    .get(enum_name)
                    .and_then(|enum_| enum_.cases.get(case_tag as usize))
                    .cloned()
            });
            if case.tag.is_none() && enum_ownership == ValueOwnership::Owned {
                self.emit_drop_value(&enum_value);
            }
            if let Some(case_info) = case_info {
                if case_info.payload_types.len() != case.payload_bindings.len() {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement(
                            "enum payload binding count does not match its case",
                        ),
                        span,
                    );
                }
                for (index, (pattern, type_)) in case
                    .payload_bindings
                    .iter()
                    .zip(&case_info.payload_types)
                    .enumerate()
                {
                    let value = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {value} = extractvalue {enum_type} {}, 1, {}, {index}",
                        enum_value.operand,
                        case.tag.expect("payload case has a tag")
                    );
                    if llvm_type(type_).is_some() {
                        self.bind_tuple_pattern(
                            pattern,
                            Value {
                                type_: type_.clone(),
                                operand: value,
                            },
                            enum_ownership,
                            span,
                        );
                    } else {
                        self.report(CodegenErrorKind::UnsupportedType(type_.clone()), span);
                    }
                }
            }
            for statement in &case.body {
                self.statement(statement);
            }
            if !self.terminated {
                let _ = writeln!(self.output, "  br label %{end_label}");
                self.terminated = true;
                any_fallthrough = true;
            }
        }
        self.locals = outer_locals;
        if any_fallthrough {
            self.start_block(&end_label);
        } else {
            self.terminated = true;
        }
    }

    fn expression(&mut self, expression: &Expression) -> Value {
        match &expression.kind {
            ExpressionKind::Identifier(name) => {
                let Some(local) = self.locals.get(name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("unresolved identifier"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                let ty = llvm_type(&local.type_).expect("local type was checked on declaration");
                let result = self.temp();
                let _ = writeln!(self.output, "  {result} = load {ty}, ptr {}", local.pointer);
                Value {
                    type_: local.type_,
                    operand: result,
                }
            }
            ExpressionKind::IntegerLiteral(value) => match value.parse::<i64>() {
                Ok(value) => Value {
                    type_: expression.type_.clone(),
                    operand: value.to_string(),
                },
                Err(_) => {
                    self.report(
                        CodegenErrorKind::InvalidLiteral(
                            "integer literal is outside the initial i64 range",
                        ),
                        expression.span,
                    );
                    Value {
                        type_: Type::Int,
                        operand: "0".to_owned(),
                    }
                }
            },
            ExpressionKind::FloatLiteral(value) => match value.parse::<f64>() {
                Ok(value) if value.is_finite() => Value {
                    type_: expression.type_.clone(),
                    operand: format!("0x{:016X}", value.to_bits()),
                },
                _ => {
                    self.report(
                        CodegenErrorKind::InvalidLiteral(
                            "floating-point literal is not finite or valid",
                        ),
                        expression.span,
                    );
                    Value {
                        type_: Type::Float64,
                        operand: "0x0000000000000000".to_owned(),
                    }
                }
            },
            ExpressionKind::CharacterLiteral(value) => Value {
                type_: Type::Char,
                operand: (*value as u32).to_string(),
            },
            ExpressionKind::StringLiteral(raw) => match decode_string_literal(raw) {
                Some(value) => {
                    let pointer = self.module.string_pointer(&value);
                    Value {
                        type_: Type::String,
                        operand: pointer,
                    }
                }
                None => {
                    self.report(CodegenErrorKind::InvalidLiteral("string escapes or interpolation are not supported by this backend slice"), expression.span);
                    Value {
                        type_: Type::String,
                        operand: "null".to_owned(),
                    }
                }
            },
            ExpressionKind::StringInterpolation(parts) => {
                self.interpolation_value(parts, expression.span)
            }
            ExpressionKind::BooleanLiteral(value) => Value {
                type_: Type::Bool,
                operand: if *value { "true" } else { "false" }.to_owned(),
            },
            ExpressionKind::NilLiteral => Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            },
            ExpressionKind::OptionalSome(payload) => {
                let payload = self.expression(payload);
                self.optional_some(payload, &expression.type_)
            }
            ExpressionKind::Retain(value) => {
                let value = self.expression(value);
                self.retain_owned_value(&value.type_, &value.operand);
                Value {
                    type_: value.type_,
                    operand: value.operand,
                }
            }
            ExpressionKind::NilCoalescing { optional, fallback } => {
                self.nil_coalescing(expression, optional, fallback)
            }
            ExpressionKind::StructLiteral { name, fields } => {
                self.struct_literal(expression, name, fields)
            }
            ExpressionKind::Try {
                expression: inner,
                error_drops,
            } => {
                let previous_drops =
                    std::mem::replace(&mut self.current_error_drops, error_drops.clone());
                let value = self.expression(inner);
                self.current_error_drops = previous_drops;
                value
            }
            ExpressionKind::ArrayLiteral(elements) => self.array_literal(expression, elements),
            ExpressionKind::TupleLiteral(elements) => self.tuple_literal(expression, elements),
            ExpressionKind::EnumCase { tag, payloads } => {
                self.enum_case(expression, *tag, payloads)
            }
            ExpressionKind::Subscript { target, index } => {
                self.subscript(expression, target, index)
            }
            ExpressionKind::MemberAccess { target, member } => {
                let base = self.expression(target);
                match &base.type_ {
                    Type::Array(_) if member == "count" => {
                        let aggregate_type =
                            llvm_type(&base.type_).expect("array has an LLVM representation");
                        let count = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {count} = extractvalue {aggregate_type} {}, 1",
                            base.operand
                        );
                        if target.ownership == ashe_ir::ValueOwnership::Owned {
                            self.emit_drop_value(&base);
                        }
                        Value {
                            type_: Type::Int,
                            operand: count,
                        }
                    }
                    Type::Tuple(elements) => {
                        let Some(index) = member
                            .parse::<usize>()
                            .ok()
                            .filter(|index| *index < elements.len())
                        else {
                            self.report(
                                CodegenErrorKind::UnsupportedExpression(
                                    "invalid tuple element index",
                                ),
                                expression.span,
                            );
                            return Value {
                                type_: expression.type_.clone(),
                                operand: "undef".to_owned(),
                            };
                        };
                        let aggregate_type =
                            llvm_type(&base.type_).expect("tuple has an LLVM representation");
                        let element = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {element} = extractvalue {aggregate_type} {}, {index}",
                            base.operand
                        );
                        if target.ownership == ashe_ir::ValueOwnership::Owned {
                            if self.module.contains_owned_storage(&elements[index]) {
                                self.retain_owned_value(&elements[index], &element);
                            }
                            self.emit_drop_value(&base);
                        }
                        Value {
                            type_: elements[index].clone(),
                            operand: element,
                        }
                    }
                    Type::Struct(name) => {
                        let field = self.module.structs.get(name).and_then(|structure| {
                            structure
                                .fields
                                .iter()
                                .enumerate()
                                .find(|(_, field)| field.name == *member)
                                .map(|(index, field)| (index, field.type_.clone()))
                        });
                        let Some((index, field_type)) = field else {
                            self.report(
                                CodegenErrorKind::UnsupportedExpression(
                                    "invalid struct field access",
                                ),
                                expression.span,
                            );
                            return Value {
                                type_: expression.type_.clone(),
                                operand: "undef".to_owned(),
                            };
                        };
                        let aggregate_type = llvm_type(&base.type_).expect("struct has LLVM type");
                        let value = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {value} = extractvalue {aggregate_type} {}, {index}",
                            base.operand
                        );
                        if target.ownership == ashe_ir::ValueOwnership::Owned {
                            if self.module.contains_owned_storage(&field_type) {
                                self.retain_owned_value(&field_type, &value);
                            }
                            self.emit_drop_value(&base);
                        }
                        Value {
                            type_: field_type,
                            operand: value,
                        }
                    }
                    _ => {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("unsupported member access"),
                            expression.span,
                        );
                        Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        }
                    }
                }
            }
            ExpressionKind::Unary { operator, operand } => {
                if *operator == UnaryOperator::Negative
                    && expression.type_ == Type::Int
                    && let Some(value) = self.constant_negated_literal(operand, expression.span)
                {
                    return value;
                }
                let operand = self.expression(operand);
                if *operator == UnaryOperator::Not {
                    if operand.type_ != Type::Bool {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("`!` operand must be Bool"),
                            expression.span,
                        );
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                    let result = self.temp();
                    let _ = writeln!(self.output, "  {result} = xor i1 {}, true", operand.operand);
                    return Value {
                        type_: Type::Bool,
                        operand: result,
                    };
                }
                let ty = llvm_type(&operand.type_).unwrap_or_else(|| "i64".to_owned());
                let result = self.temp();
                let opcode = match (operator, &operand.type_) {
                    (UnaryOperator::Positive, _) => return operand,
                    (UnaryOperator::Negative, Type::Int) => {
                        return self.checked_integer_operation(
                            "llvm.ssub.with.overflow.i64",
                            "0",
                            &operand.operand,
                            expression.span,
                        );
                    }
                    (UnaryOperator::Negative, Type::Float64) => "fneg",
                    _ => {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("unary operand type"),
                            expression.span,
                        );
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                };
                if opcode == "sub" {
                    let _ = writeln!(self.output, "  {result} = sub {ty} 0, {}", operand.operand);
                } else {
                    let _ = writeln!(self.output, "  {result} = fneg {ty} {}", operand.operand);
                }
                Value {
                    type_: expression.type_.clone(),
                    operand: result,
                }
            }
            ExpressionKind::Binary {
                left,
                operator,
                right,
            } => self.binary(expression, left, *operator, right),
            ExpressionKind::Call {
                function,
                arguments,
            } if function.starts_with("__ashe_int_") => {
                if function.starts_with("__ashe_int_checked") {
                    self.checked_integer_method(expression, function, arguments)
                } else {
                    self.integer_wrapping_or_saturating(expression, function, arguments)
                }
            }
            ExpressionKind::Call {
                function,
                arguments,
            } if function == "__ashe_array_checkedAt" => {
                self.checked_array_access(expression, arguments)
            }
            ExpressionKind::Call {
                function,
                arguments,
            } => self.call(expression, function, arguments),
            ExpressionKind::ArrayAppend { binding, value } => {
                self.array_append(expression, binding, value)
            }
        }
    }

    fn array_literal(&mut self, expression: &Expression, elements: &[Expression]) -> Value {
        let Type::Array(element_type) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("array literal has no element type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        };
        let element_llvm = llvm_type(element_type).expect("validated array element type");
        if !elements.is_empty()
            && let Err(error) = self.module.validate_array_element_layout(element_type)
        {
            self.report(error, expression.span);
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        }
        // Evaluate children first so an error cannot expose an array buffer with
        // uninitialized elements to its recursive drop glue.
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut values = Vec::with_capacity(elements.len());
        for element in elements {
            let value = self.expression(element);
            self.track_owned_temporary(element, &value);
            values.push(value);
        }
        self.module.uses_heap_allocations = true;
        let allocation_bytes = if elements.is_empty() {
            "16".to_owned()
        } else {
            let end = self.temp();
            let _ = writeln!(
                self.output,
                "  {end} = getelementptr {element_llvm}, ptr null, i64 1"
            );
            let stride = self.temp();
            let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {end} to i64");
            self.checked_allocation_size(&elements.len().to_string(), &stride, "array.literal")
        };
        let header = self.temp();
        let _ = writeln!(
            self.output,
            "  {header} = call ptr @malloc(i64 {allocation_bytes})"
        );
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {header}, null"
        );
        let failure_label = self.label("array.allocation.failed");
        let success_label = self.label("array.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success_label);
        let storage = self.temp();
        let _ = writeln!(self.output, "  store i64 1, ptr {header}");
        let capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_slot} = getelementptr i8, ptr {header}, i64 8"
        );
        let _ = writeln!(
            self.output,
            "  store i64 {}, ptr {capacity_slot}",
            elements.len()
        );
        let _ = writeln!(
            self.output,
            "  {storage} = getelementptr i8, ptr {header}, i64 16"
        );
        let _ = writeln!(
            self.output,
            "  call void @ashe_track_allocation(ptr {header})"
        );
        for (index, (element, value)) in elements.iter().zip(&values).enumerate() {
            if value.type_ != **element_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(value.type_.clone()),
                    element.span,
                );
                continue;
            }
            let slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {slot} = getelementptr {element_llvm}, ptr {storage}, i64 {index}"
            );
            let _ = writeln!(
                self.output,
                "  store {element_llvm} {}, ptr {slot}",
                value.operand
            );
        }
        let aggregate_type = llvm_type(&expression.type_).expect("array has LLVM representation");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = insertvalue {aggregate_type} poison, ptr {storage}, 0"
        );
        let aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {aggregate_type} {pointer}, i64 {}, 1",
            elements.len()
        );
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    fn checked_allocation_size(&mut self, count: &str, stride: &str, prefix: &str) -> String {
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = call {{ i64, i1 }} @llvm.umul.with.overflow.i64(i64 {count}, i64 {stride})"
        );
        let payload_bytes = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload_bytes} = extractvalue {{ i64, i1 }} {payload}, 0"
        );
        let multiplication_overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {multiplication_overflow} = extractvalue {{ i64, i1 }} {payload}, 1"
        );
        let multiplication_error = self.label(&format!("{prefix}.size.multiplication.overflow"));
        let multiplication_ok = self.label(&format!("{prefix}.size.multiplication.ok"));
        let _ = writeln!(
            self.output,
            "  br i1 {multiplication_overflow}, label %{multiplication_error}, label %{multiplication_ok}"
        );
        self.terminated = true;
        self.start_block(&multiplication_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&multiplication_ok);

        let allocation_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_size} = call {{ i64, i1 }} @llvm.uadd.with.overflow.i64(i64 {payload_bytes}, i64 16)"
        );
        let allocation_bytes = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_bytes} = extractvalue {{ i64, i1 }} {allocation_size}, 0"
        );
        let addition_overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {addition_overflow} = extractvalue {{ i64, i1 }} {allocation_size}, 1"
        );
        let too_large = self.temp();
        let _ = writeln!(
            self.output,
            "  {too_large} = icmp ugt i64 {allocation_bytes}, 9223372036854775807"
        );
        let invalid_size = self.temp();
        let _ = writeln!(
            self.output,
            "  {invalid_size} = or i1 {addition_overflow}, {too_large}"
        );
        let addition_error = self.label(&format!("{prefix}.size.header.overflow"));
        let addition_ok = self.label(&format!("{prefix}.size.header.ok"));
        let _ = writeln!(
            self.output,
            "  br i1 {invalid_size}, label %{addition_error}, label %{addition_ok}"
        );
        self.terminated = true;
        self.start_block(&addition_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&addition_ok);
        allocation_bytes
    }

    fn array_append(
        &mut self,
        expression: &Expression,
        binding: &str,
        value_expression: &Expression,
    ) -> Value {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("array append root is unavailable"),
                expression.span,
            );
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
        let Type::Array(element_type) = &local.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("append target is not an array"),
                expression.span,
            );
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
        let element_type = (**element_type).clone();
        if let Err(error) = self.module.validate_array_element_layout(&element_type) {
            self.report(error, expression.span);
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }
        let element_llvm = llvm_type(&element_type).expect("array element has LLVM type");
        let array_llvm = llvm_type(&local.type_).expect("array local has LLVM type");

        self.temporary_cleanup_scopes.push(Vec::new());
        let value = self.expression(value_expression);
        let Some(value) = self.coerce(value, &element_type, expression.span) else {
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        };
        if value.type_ != element_type {
            self.report(
                CodegenErrorKind::UnsupportedType(value.type_),
                expression.span,
            );
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }

        let old_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_array} = load {array_llvm}, ptr {}",
            local.pointer
        );
        let old_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_data} = extractvalue {array_llvm} {old_array}, 0"
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {array_llvm} {old_array}, 1"
        );
        let references_header = self.temp();
        let _ = writeln!(
            self.output,
            "  {references_header} = getelementptr i8, ptr {old_data}, i64 -16"
        );
        let references = self.temp();
        let _ = writeln!(
            self.output,
            "  {references} = load i64, ptr {references_header}"
        );
        let is_unique = self.temp();
        let _ = writeln!(self.output, "  {is_unique} = icmp eq i64 {references}, 1");
        let capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_slot} = getelementptr i8, ptr {old_data}, i64 -8"
        );
        let capacity = self.temp();
        let _ = writeln!(self.output, "  {capacity} = load i64, ptr {capacity_slot}");
        let stride_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {stride_end} = getelementptr {element_llvm}, ptr null, i64 1"
        );
        let stride = self.temp();
        let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {stride_end} to i64");
        let max_bytes = 9_223_372_036_854_775_791_i64;
        let max_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {max_capacity} = udiv i64 {max_bytes}, {stride}"
        );
        let length_fits = self.temp();
        let _ = writeln!(
            self.output,
            "  {length_fits} = icmp ult i64 {length}, {max_capacity}"
        );
        let length_error = self.label("array.append.capacity.error");
        let length_ok = self.label("array.append.capacity.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {length_fits}, label %{length_ok}, label %{length_error}"
        );
        self.terminated = true;
        self.start_block(&length_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&length_ok);

        let new_length = self.temp();
        let _ = writeln!(self.output, "  {new_length} = add i64 {length}, 1");
        let has_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_capacity} = icmp ult i64 {length}, {capacity}"
        );
        let fast = self.temp();
        let _ = writeln!(self.output, "  {fast} = and i1 {is_unique}, {has_capacity}");
        let fast_label = self.label("array.append.in_place");
        let grow_label = self.label("array.append.grow");
        let join_label = self.label("array.append.done");
        let _ = writeln!(
            self.output,
            "  br i1 {fast}, label %{fast_label}, label %{grow_label}"
        );
        self.terminated = true;

        self.start_block(&fast_label);
        let fast_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {fast_slot} = getelementptr {element_llvm}, ptr {old_data}, i64 {length}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {}, ptr {fast_slot}",
            value.operand
        );
        let fast_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{join_label}");
        self.terminated = true;

        self.start_block(&grow_label);
        let max_half = self.temp();
        let _ = writeln!(self.output, "  {max_half} = udiv i64 {max_capacity}, 2");
        let can_double = self.temp();
        let _ = writeln!(
            self.output,
            "  {can_double} = icmp ule i64 {capacity}, {max_half}"
        );
        let doubled_capacity = self.temp();
        let _ = writeln!(self.output, "  {doubled_capacity} = mul i64 {capacity}, 2");
        let grown_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {grown_capacity} = select i1 {can_double}, i64 {doubled_capacity}, i64 {max_capacity}"
        );
        let has_initial_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_initial_capacity} = icmp uge i64 {max_capacity}, 4"
        );
        let initial_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {initial_capacity} = select i1 {has_initial_capacity}, i64 4, i64 {max_capacity}"
        );
        let capacity_is_zero = self.temp();
        let _ = writeln!(
            self.output,
            "  {capacity_is_zero} = icmp eq i64 {capacity}, 0"
        );
        let first_or_grown = self.temp();
        let _ = writeln!(
            self.output,
            "  {first_or_grown} = select i1 {capacity_is_zero}, i64 {initial_capacity}, i64 {grown_capacity}"
        );
        let new_capacity = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_capacity} = select i1 {has_capacity}, i64 {capacity}, i64 {first_or_grown}"
        );
        let allocation_bytes = self.checked_allocation_size(&new_capacity, &stride, "array.append");
        self.module.uses_heap_allocations = true;
        let new_header = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_header} = call ptr @malloc(i64 {allocation_bytes})"
        );
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {new_header}, null"
        );
        let allocation_error = self.label("array.append.allocation.error");
        let allocation_ok = self.label("array.append.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{allocation_error}, label %{allocation_ok}"
        );
        self.terminated = true;
        self.start_block(&allocation_error);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&allocation_ok);
        let _ = writeln!(self.output, "  store i64 1, ptr {new_header}");
        let new_capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_capacity_slot} = getelementptr i8, ptr {new_header}, i64 8"
        );
        let _ = writeln!(
            self.output,
            "  store i64 {new_capacity}, ptr {new_capacity_slot}"
        );
        let new_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_data} = getelementptr i8, ptr {new_header}, i64 16"
        );
        let _ = writeln!(
            self.output,
            "  call void @ashe_track_allocation(ptr {new_header})"
        );

        let copy_loop = self.label("array.append.copy.loop");
        let copy_body = self.label("array.append.copy.element");
        let copy_retain = self.label("array.append.copy.retain");
        let copy_advance = self.label("array.append.copy.advance");
        let copy_backedge = self.label("array.append.copy.backedge");
        let copy_done = self.label("array.append.copy.done");
        let copy_index = self.temp();
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_loop);
        let copied = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied} = phi i64 [ 0, %{allocation_ok} ], [ {copy_index}, %{copy_backedge} ]"
        );
        let copy_finished = self.temp();
        let _ = writeln!(
            self.output,
            "  {copy_finished} = icmp uge i64 {copied}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {copy_finished}, label %{copy_done}, label %{copy_body}"
        );
        self.terminated = true;
        self.start_block(&copy_body);
        let source_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {source_slot} = getelementptr {element_llvm}, ptr {old_data}, i64 {copied}"
        );
        let copied_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied_value} = load {element_llvm}, ptr {source_slot}"
        );
        let destination_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {destination_slot} = getelementptr {element_llvm}, ptr {new_data}, i64 {copied}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {copied_value}, ptr {destination_slot}"
        );
        if let Some(retain) = self.module.retain_glue_for(&element_type) {
            let shared = self.temp();
            let _ = writeln!(self.output, "  {shared} = icmp ugt i64 {references}, 1");
            let _ = writeln!(
                self.output,
                "  br i1 {shared}, label %{copy_retain}, label %{copy_advance}"
            );
            self.terminated = true;
            self.start_block(&copy_retain);
            let _ = writeln!(self.output, "  call void {retain}(ptr {destination_slot})");
            let _ = writeln!(self.output, "  br label %{copy_advance}");
            self.terminated = true;
            self.start_block(&copy_advance);
        }
        let _ = writeln!(self.output, "  {copy_index} = add i64 {copied}, 1");
        let _ = writeln!(self.output, "  br label %{copy_backedge}");
        self.terminated = true;
        self.start_block(&copy_backedge);
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_done);
        let stride_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {stride_value} = ptrtoint ptr {stride_end} to i64"
        );
        let dropper = self
            .module
            .drop_glue_for(&element_type)
            .unwrap_or_else(|| "null".to_owned());
        let transfer_dropper = self.temp();
        let _ = writeln!(
            self.output,
            "  {transfer_dropper} = select i1 {is_unique}, ptr null, ptr {dropper}"
        );
        let _ = writeln!(
            self.output,
            "  call void @ashe_array_release(ptr {old_data}, i64 {length}, i64 {stride_value}, ptr {transfer_dropper})"
        );
        let grow_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{join_label}");
        self.terminated = true;

        self.start_block(&join_label);
        let mutable_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {mutable_data} = phi ptr [ {old_data}, %{fast_end} ], [ {new_data}, %{grow_end} ]"
        );
        let appended_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {appended_slot} = getelementptr {element_llvm}, ptr {mutable_data}, i64 {length}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {}, ptr {appended_slot}",
            value.operand
        );
        let with_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {with_data} = insertvalue {array_llvm} {old_array}, ptr {mutable_data}, 0"
        );
        let updated_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {updated_array} = insertvalue {array_llvm} {with_data}, i64 {new_length}, 1"
        );
        let _ = writeln!(
            self.output,
            "  store {array_llvm} {updated_array}, ptr {}",
            local.pointer
        );
        self.finish_temporary_cleanup_scope();
        Value {
            type_: Type::Unit,
            operand: String::new(),
        }
    }

    fn retain_owned_value(&mut self, type_: &Type, operand: &str) {
        let Some(llvm_type) = llvm_type(type_) else {
            return;
        };
        let storage = self.stack_slot(&llvm_type);
        let _ = writeln!(self.output, "  store {llvm_type} {operand}, ptr {storage}");
        self.retain_owned_value_at(type_, &storage);
    }

    fn retain_owned_value_at(&mut self, type_: &Type, storage: &str) {
        match type_ {
            Type::String | Type::Error | Type::BoundsError => {
                let string = self.temp();
                let _ = writeln!(self.output, "  {string} = load ptr, ptr {storage}");
                let _ = writeln!(self.output, "  call void @ashe_string_retain(ptr {string})");
            }
            Type::Array(_) => {
                let data_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {data_slot} = getelementptr {{ ptr, i64 }}, ptr {storage}, i32 0, i32 0"
                );
                let data = self.temp();
                let _ = writeln!(self.output, "  {data} = load ptr, ptr {data_slot}");
                let _ = writeln!(self.output, "  call void @ashe_array_retain(ptr {data})");
            }
            Type::Optional(inner) => {
                let optional_type = llvm_type(type_).expect("optional has LLVM type");
                let flag_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {flag_slot} = getelementptr {optional_type}, ptr {storage}, i32 0, i32 0"
                );
                let flag = self.temp();
                let _ = writeln!(self.output, "  {flag} = load i1, ptr {flag_slot}");
                let some_label = self.label("retain.optional.some");
                let merge_label = self.label("retain.optional.end");
                let _ = writeln!(
                    self.output,
                    "  br i1 {flag}, label %{some_label}, label %{merge_label}"
                );
                self.terminated = true;
                self.start_block(&some_label);
                let payload_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {payload_slot} = getelementptr {optional_type}, ptr {storage}, i32 0, i32 1"
                );
                self.retain_owned_value_at(inner, &payload_slot);
                if !self.terminated {
                    let _ = writeln!(self.output, "  br label %{merge_label}");
                    self.terminated = true;
                }
                self.start_block(&merge_label);
            }
            Type::Tuple(elements) => {
                let aggregate_type = llvm_type(type_).expect("tuple has LLVM type");
                for (index, element_type) in elements.iter().enumerate() {
                    let field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {field} = getelementptr {aggregate_type}, ptr {storage}, i32 0, i32 {index}"
                    );
                    self.retain_owned_value_at(element_type, &field);
                }
            }
            Type::Struct(name) => {
                let Some(structure) = self.module.structs.get(name).cloned() else {
                    return;
                };
                for (index, field_type) in structure.fields.iter().enumerate() {
                    let field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {field} = getelementptr %ashe.struct.{name}, ptr {storage}, i32 0, i32 {index}"
                    );
                    self.retain_owned_value_at(&field_type.type_, &field);
                }
            }
            Type::Enum(name) => {
                let Some(enum_) = self.module.enums.get(name).cloned() else {
                    return;
                };
                let tag_slot = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {tag_slot} = getelementptr %ashe.enum.{name}, ptr {storage}, i32 0, i32 0"
                );
                let tag = self.temp();
                let _ = writeln!(self.output, "  {tag} = load i32, ptr {tag_slot}");
                let merge_label = self.label("retain.enum.end");
                let cases = enum_
                    .cases
                    .iter()
                    .enumerate()
                    .map(|(index, _)| {
                        format!("i32 {index}, label %{}", self.label("retain.enum.case"))
                    })
                    .collect::<Vec<_>>();
                let case_labels = cases
                    .iter()
                    .map(|case| {
                        case.split_once("label %")
                            .expect("generated switch case has a label")
                            .1
                            .to_owned()
                    })
                    .collect::<Vec<_>>();
                let _ = writeln!(
                    self.output,
                    "  switch i32 {tag}, label %{merge_label} [ {} ]",
                    cases.join(" ")
                );
                self.terminated = true;
                for (case_index, (case, label)) in enum_.cases.iter().zip(case_labels).enumerate() {
                    self.start_block(&label);
                    for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                        let payload_slot = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {payload_slot} = getelementptr %ashe.enum.{name}, ptr {storage}, i32 0, i32 1, i32 {case_index}, i32 {payload_index}"
                        );
                        self.retain_owned_value_at(payload_type, &payload_slot);
                    }
                    if !self.terminated {
                        let _ = writeln!(self.output, "  br label %{merge_label}");
                        self.terminated = true;
                    }
                }
                self.start_block(&merge_label);
            }
            Type::Int
            | Type::Float64
            | Type::Bool
            | Type::Char
            | Type::Unit
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::TypeParameter(_) => {}
        }
    }

    fn enum_case(&mut self, expression: &Expression, tag: u32, payloads: &[Expression]) -> Value {
        let Type::Enum(enum_name) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("enum case has a non-enum type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let Some(case) = self
            .module
            .enums
            .get(enum_name)
            .and_then(|enum_| enum_.cases.get(tag as usize))
            .cloned()
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("unknown enum case tag"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if payloads.len() != case.payload_types.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("enum payload arity mismatch"),
                expression.span,
            );
        }
        self.temporary_cleanup_scopes.push(Vec::new());
        let enum_type = llvm_type(&expression.type_).expect("enum type has LLVM representation");
        let mut aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {enum_type} undef, i32 {tag}, 0"
        );
        for (index, (payload, expected_type)) in
            payloads.iter().zip(&case.payload_types).enumerate()
        {
            let payload_value = self.expression(payload);
            self.track_owned_temporary(payload, &payload_value);
            if payload_value.type_ != *expected_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(payload_value.type_),
                    payload.span,
                );
                continue;
            }
            let Some(payload_llvm_type) = llvm_type(expected_type) else {
                self.report(
                    CodegenErrorKind::UnsupportedType(expected_type.clone()),
                    payload.span,
                );
                continue;
            };
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {enum_type} {aggregate}, {payload_llvm_type} {}, 1, {}, {index}",
                payload_value.operand, tag
            );
            aggregate = next;
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    fn tuple_literal(&mut self, expression: &Expression, elements: &[Expression]) -> Value {
        let Type::Tuple(element_types) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has no tuple type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if element_types.len() != elements.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has an invalid arity"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let aggregate_type = llvm_type(&expression.type_).expect("tuple has an LLVM type");
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut aggregate = "poison".to_owned();
        for (index, (element, element_type)) in elements.iter().zip(element_types).enumerate() {
            let value = self.expression(element);
            self.track_owned_temporary(element, &value);
            if &value.type_ != element_type {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), element.span);
                continue;
            }
            let next = self.temp();
            let element_llvm_type = llvm_type(element_type).expect("tuple element has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {element_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    fn assign_aggregate_member(
        &mut self,
        binding: &str,
        path: &[String],
        value: Value,
        drops: &[DropBinding],
        span: Span,
    ) {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "aggregate assignment binding is unavailable",
                ),
                span,
            );
            return;
        };
        let Some(target_type) =
            aggregate_member_path_type(&self.module.structs, &local.type_, path)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return;
        };
        let Some(value) = self.coerce(value, &target_type, span) else {
            return;
        };
        if value.type_ != target_type {
            self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
            return;
        }
        for drop in drops {
            self.emit_drop_binding(drop);
        }

        let root_type = llvm_type(&local.type_).expect("local aggregate has LLVM type");
        let old_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_value} = load {root_type}, ptr {}",
            local.pointer
        );
        let Some(updated) =
            self.replace_aggregate_path(&local.type_, &old_value, path, &value, span)
        else {
            return;
        };
        let _ = writeln!(
            self.output,
            "  store {root_type} {updated}, ptr {}",
            local.pointer
        );
    }

    fn assign_array_element(
        &mut self,
        binding: &str,
        index: &Expression,
        replacement: &Expression,
        span: Span,
    ) {
        let Some(local) = self.locals.get(binding).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedStatement("array assignment binding is unavailable"),
                span,
            );
            return;
        };
        let Type::Array(element_type) = &local.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("assignment target is not an array"),
                span,
            );
            return;
        };
        let element_type = (**element_type).clone();
        if let Err(error) = self.module.validate_array_element_layout(&element_type) {
            self.report(error, span);
            return;
        }

        self.temporary_cleanup_scopes.push(Vec::new());
        let index_value = self.expression(index);
        let replacement_value = self.expression(replacement);
        self.track_owned_temporary(replacement, &replacement_value);
        let Some(replacement_value) = self.coerce(replacement_value, &element_type, span) else {
            self.finish_temporary_cleanup_scope();
            return;
        };
        if replacement_value.type_ != element_type {
            self.report(
                CodegenErrorKind::UnsupportedType(replacement_value.type_),
                span,
            );
            self.finish_temporary_cleanup_scope();
            return;
        }

        let array_llvm = llvm_type(&local.type_).expect("array local has LLVM type");
        let old_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_array} = load {array_llvm}, ptr {}",
            local.pointer
        );
        let old_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_data} = extractvalue {array_llvm} {old_array}, 0"
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {array_llvm} {old_array}, 1"
        );
        let nonnegative = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0",
            index_value.operand
        );
        let below_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_end} = icmp slt i64 {}, {length}",
            index_value.operand
        );
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_bounds} = and i1 {nonnegative}, {below_end}"
        );
        let error_label = self.label("array.write.bounds.error");
        let success_label = self.label("array.write.bounds.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{error_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        self.emit_integer_trap();
        self.start_block(&success_label);

        let header = self.temp();
        let _ = writeln!(
            self.output,
            "  {header} = getelementptr i8, ptr {old_data}, i64 -16"
        );
        let references = self.temp();
        let _ = writeln!(self.output, "  {references} = load i64, ptr {header}");
        let is_unique = self.temp();
        let _ = writeln!(self.output, "  {is_unique} = icmp eq i64 {references}, 1");
        let unique_label = self.label("array.write.unique");
        let detach_label = self.label("array.write.detach");
        let write_label = self.label("array.write.mutate");
        let _ = writeln!(
            self.output,
            "  br i1 {is_unique}, label %{unique_label}, label %{detach_label}"
        );
        self.terminated = true;

        self.start_block(&unique_label);
        let unique_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{write_label}");
        self.terminated = true;

        self.start_block(&detach_label);
        self.module.uses_heap_allocations = true;
        let element_llvm = llvm_type(&element_type).expect("array element has LLVM type");
        let end = self.temp();
        let _ = writeln!(
            self.output,
            "  {end} = getelementptr {element_llvm}, ptr null, i64 1"
        );
        let stride = self.temp();
        let _ = writeln!(self.output, "  {stride} = ptrtoint ptr {end} to i64");
        let allocation_bytes = self.checked_allocation_size(&length, &stride, "array.write");
        let new_header = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_header} = call ptr @malloc(i64 {allocation_bytes})"
        );
        let allocation_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {allocation_failed} = icmp eq ptr {new_header}, null"
        );
        let allocation_failure_label = self.label("array.write.allocation.failed");
        let allocation_success_label = self.label("array.write.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {allocation_failed}, label %{allocation_failure_label}, label %{allocation_success_label}"
        );
        self.terminated = true;
        self.start_block(&allocation_failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&allocation_success_label);
        let _ = writeln!(self.output, "  store i64 1, ptr {new_header}");
        let new_capacity_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_capacity_slot} = getelementptr i8, ptr {new_header}, i64 8"
        );
        let _ = writeln!(self.output, "  store i64 {length}, ptr {new_capacity_slot}");
        let new_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {new_data} = getelementptr i8, ptr {new_header}, i64 16"
        );
        let _ = writeln!(
            self.output,
            "  call void @ashe_track_allocation(ptr {new_header})"
        );

        let copy_loop = self.label("array.write.copy.loop");
        let copy_body = self.label("array.write.copy.element");
        let copy_backedge = self.label("array.write.copy.backedge");
        let copy_done = self.label("array.write.copy.done");
        let next = self.temp();
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_loop);
        let copied = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied} = phi i64 [ 0, %{allocation_success_label} ], [ {next}, %{copy_backedge} ]"
        );
        let finished = self.temp();
        let _ = writeln!(
            self.output,
            "  {finished} = icmp uge i64 {copied}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {finished}, label %{copy_done}, label %{copy_body}"
        );
        self.terminated = true;
        self.start_block(&copy_body);
        let source_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {source_slot} = getelementptr {element_llvm}, ptr {old_data}, i64 {copied}"
        );
        let copied_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {copied_value} = load {element_llvm}, ptr {source_slot}"
        );
        let destination_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {destination_slot} = getelementptr {element_llvm}, ptr {new_data}, i64 {copied}"
        );
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {copied_value}, ptr {destination_slot}"
        );
        if let Some(retain) = self.module.retain_glue_for(&element_type) {
            let _ = writeln!(self.output, "  call void {retain}(ptr {destination_slot})");
        }
        let _ = writeln!(self.output, "  {next} = add i64 {copied}, 1");
        let _ = writeln!(self.output, "  br label %{copy_backedge}");
        self.terminated = true;
        self.start_block(&copy_backedge);
        let _ = writeln!(self.output, "  br label %{copy_loop}");
        self.terminated = true;
        self.start_block(&copy_done);
        let old_value = Value {
            type_: local.type_.clone(),
            operand: old_array.clone(),
        };
        self.emit_drop_value(&old_value);
        let clone_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{write_label}");
        self.terminated = true;

        self.start_block(&write_label);
        let mutable_data = self.temp();
        let _ = writeln!(
            self.output,
            "  {mutable_data} = phi ptr [ {old_data}, %{unique_predecessor} ], [ {new_data}, %{clone_predecessor} ]"
        );
        let updated_array = self.temp();
        let _ = writeln!(
            self.output,
            "  {updated_array} = insertvalue {array_llvm} {old_array}, ptr {mutable_data}, 0"
        );
        let _ = writeln!(
            self.output,
            "  store {array_llvm} {updated_array}, ptr {}",
            local.pointer
        );
        let element_slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_slot} = getelementptr {element_llvm}, ptr {mutable_data}, i64 {}",
            index_value.operand
        );
        let old_element = self.temp();
        let _ = writeln!(
            self.output,
            "  {old_element} = load {element_llvm}, ptr {element_slot}"
        );
        if let Some(dropper) = self.module.drop_glue_for(&element_type) {
            let old_element_slot = self.stack_slot(&element_llvm);
            let _ = writeln!(
                self.output,
                "  store {element_llvm} {old_element}, ptr {old_element_slot}\n  call void {dropper}(ptr {old_element_slot})"
            );
        }
        let _ = writeln!(
            self.output,
            "  store {element_llvm} {}, ptr {element_slot}",
            replacement_value.operand
        );
        self.finish_temporary_cleanup_scope();
    }

    fn replace_aggregate_path(
        &mut self,
        aggregate_type: &Type,
        aggregate: &str,
        path: &[String],
        replacement: &Value,
        span: Span,
    ) -> Option<String> {
        let Some((member, remaining)) = path.split_first() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return None;
        };
        let Some((index, member_type)) =
            aggregate_member(&self.module.structs, aggregate_type, member)
        else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("invalid aggregate member assignment path"),
                span,
            );
            return None;
        };
        let llvm_aggregate_type = llvm_type(aggregate_type).expect("aggregate has LLVM type");
        if remaining.is_empty() {
            if replacement.type_ != member_type {
                self.report(
                    CodegenErrorKind::UnsupportedType(replacement.type_.clone()),
                    span,
                );
                return None;
            }
            let next = self.temp();
            let member_llvm_type = llvm_type(&member_type).expect("aggregate member has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {llvm_aggregate_type} {aggregate}, {member_llvm_type} {}, {index}",
                replacement.operand
            );
            return Some(next);
        }

        let child = self.temp();
        let _ = writeln!(
            self.output,
            "  {child} = extractvalue {llvm_aggregate_type} {aggregate}, {index}"
        );
        let updated_child =
            self.replace_aggregate_path(&member_type, &child, remaining, replacement, span)?;
        let next = self.temp();
        let member_llvm_type =
            llvm_type(&member_type).expect("nested aggregate member has LLVM type");
        let _ = writeln!(
            self.output,
            "  {next} = insertvalue {llvm_aggregate_type} {aggregate}, {member_llvm_type} {updated_child}, {index}"
        );
        Some(next)
    }

    fn struct_literal(
        &mut self,
        expression: &Expression,
        name: &str,
        values: &[(String, Expression)],
    ) -> Value {
        let Some(structure) = self.module.structs.get(name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("struct type is unavailable"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let aggregate_type = llvm_type(&expression.type_).expect("struct literal has LLVM type");
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut evaluated = Vec::with_capacity(values.len());
        for (field_name, source) in values {
            let value = self.expression(source);
            let field_type = structure
                .fields
                .iter()
                .find(|field| field.name == *field_name)
                .map(|field| field.type_.clone())
                .expect("semantic analysis validated struct field names");
            let Some(value) = self.coerce(value, &field_type, source.span) else {
                self.finish_temporary_cleanup_scope();
                return Value {
                    type_: expression.type_.clone(),
                    operand: "poison".to_owned(),
                };
            };
            self.track_owned_temporary(source, &value);
            evaluated.push((field_name, value));
        }
        let mut aggregate = "poison".to_owned();
        for (index, field) in structure.fields.iter().enumerate() {
            let Some((_, value)) = evaluated
                .iter()
                .find(|(field_name, _)| **field_name == field.name)
            else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("struct field value is unavailable"),
                    expression.span,
                );
                continue;
            };
            if value.type_ != field.type_ {
                self.report(
                    CodegenErrorKind::UnsupportedType(value.type_.clone()),
                    expression.span,
                );
                continue;
            }
            let next = self.temp();
            let field_llvm_type = llvm_type(&field.type_).expect("validated struct field type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {field_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        self.finish_temporary_cleanup_scope();
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    fn subscript(
        &mut self,
        expression: &Expression,
        target: &Expression,
        index: &Expression,
    ) -> Value {
        self.temporary_cleanup_scopes.push(Vec::new());
        let array = self.expression(target);
        self.track_owned_temporary(target, &array);
        let subscript = self.expression(index);
        let Type::Array(element_type) = &array.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("subscript target is not an array"),
                target.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let aggregate_type = llvm_type(&array.type_).expect("array has LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {aggregate_type} {}, 0",
            array.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {aggregate_type} {}, 1",
            array.operand
        );
        let nonnegative = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0",
            subscript.operand
        );
        let below_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_end} = icmp slt i64 {}, {length}",
            subscript.operand
        );
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_bounds} = and i1 {nonnegative}, {below_end}"
        );
        let error_label = self.label("bounds.error");
        let success_label = self.label("bounds.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{error_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        self.emit_integer_trap();
        self.start_block(&success_label);
        let element_llvm = llvm_type(element_type).expect("array element has LLVM representation");
        let slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {slot} = getelementptr {element_llvm}, ptr {data}, i64 {}",
            subscript.operand
        );
        let value = self.temp();
        let _ = writeln!(self.output, "  {value} = load {element_llvm}, ptr {slot}");
        if target.ownership == ValueOwnership::Owned
            && self.module.contains_owned_storage(element_type)
        {
            self.retain_owned_value(element_type, &value);
        }
        let owned_array_temporaries = self
            .temporary_cleanup_scopes
            .pop()
            .expect("subscript cleanup scope was pushed");
        for temporary in owned_array_temporaries.iter().rev() {
            self.emit_drop_value(temporary);
        }
        Value {
            type_: (**element_type).clone(),
            operand: value,
        }
    }

    fn binary(
        &mut self,
        expression: &Expression,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
    ) -> Value {
        if matches!(
            operator,
            BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
        ) {
            return self.logical(expression, left, operator, right);
        }
        self.temporary_cleanup_scopes.push(Vec::new());
        let left_value = self.expression(left);
        self.track_owned_temporary(left, &left_value);
        let right_value = self.expression(right);
        self.track_owned_temporary(right, &right_value);
        if left_value.type_ != right_value.type_ {
            self.report(
                CodegenErrorKind::UnsupportedExpression("mixed-type arithmetic"),
                expression.span,
            );
            self.drop_owned_expression_value(right, &right_value);
            self.drop_owned_expression_value(left, &left_value);
            self.finish_temporary_cleanup_scope();
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        if matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
        ) {
            let result = self.comparison(
                expression,
                operator,
                left_value.clone(),
                right_value.clone(),
            );
            self.drop_owned_expression_value(right, &right_value);
            self.drop_owned_expression_value(left, &left_value);
            self.finish_temporary_cleanup_scope();
            return result;
        }
        self.finish_temporary_cleanup_scope();
        if left_value.type_ == Type::Int {
            let intrinsic = match operator {
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual => unreachable!("comparisons returned above"),
                BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr => {
                    unreachable!("logical operators use short-circuit lowering")
                }
                BinaryOperator::Add => "llvm.sadd.with.overflow.i64",
                BinaryOperator::Subtract => "llvm.ssub.with.overflow.i64",
                BinaryOperator::Multiply => "llvm.smul.with.overflow.i64",
                BinaryOperator::Divide => {
                    return self.checked_integer_division(
                        &left_value.operand,
                        &right_value.operand,
                        expression.span,
                    );
                }
            };
            return self.checked_integer_operation(
                intrinsic,
                &left_value.operand,
                &right_value.operand,
                expression.span,
            );
        }
        let (ty, opcode) = match (&left_value.type_, operator) {
            (Type::Float64, BinaryOperator::Add) => ("double", "fadd"),
            (Type::Float64, BinaryOperator::Subtract) => ("double", "fsub"),
            (Type::Float64, BinaryOperator::Multiply) => ("double", "fmul"),
            (Type::Float64, BinaryOperator::Divide) => ("double", "fdiv"),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("arithmetic operand type"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = {opcode} {ty} {}, {}",
            left_value.operand, right_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    fn logical(
        &mut self,
        _expression: &Expression,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
    ) -> Value {
        let left_value = self.expression(left);
        if left_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("logical operand must be Bool"),
                left.span,
            );
            return Value {
                type_: Type::Bool,
                operand: "false".to_owned(),
            };
        }

        let right_label = self.label("logical.rhs");
        let merge_label = self.label("logical.end");
        let short_block = self.current_label.clone();
        let (true_label, false_label, short_value) = match operator {
            BinaryOperator::LogicalAnd => (right_label.clone(), merge_label.clone(), "false"),
            BinaryOperator::LogicalOr => (merge_label.clone(), right_label.clone(), "true"),
            _ => unreachable!("logical emitter received a non-logical operator"),
        };
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{true_label}, label %{false_label}",
            left_value.operand
        );
        self.terminated = true;

        self.start_block(&right_label);
        let right_value = self.expression(right);
        if right_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("logical operand must be Bool"),
                right.span,
            );
        }
        let right_block = self.current_label.clone();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi i1 [ {}, %{right_block} ], [ {short_value}, %{short_block} ]",
            right_value.operand
        );
        Value {
            type_: Type::Bool,
            operand: result,
        }
    }

    fn comparison(
        &mut self,
        expression: &Expression,
        operator: BinaryOperator,
        left: Value,
        right: Value,
    ) -> Value {
        let predicate = match operator {
            BinaryOperator::Equal => "eq",
            BinaryOperator::NotEqual => "ne",
            BinaryOperator::Less => "slt",
            BinaryOperator::LessEqual => "sle",
            BinaryOperator::Greater => "sgt",
            BinaryOperator::GreaterEqual => "sge",
            _ => unreachable!("only comparison operators reach this function"),
        };
        let result = self.temp();
        match left.type_.clone() {
            Type::Int | Type::Bool | Type::Char => {
                let ty = llvm_type(&left.type_).expect("comparable primitive type");
                let _ = writeln!(
                    self.output,
                    "  {result} = icmp {predicate} {ty} {}, {}",
                    left.operand, right.operand
                );
            }
            Type::Enum(name)
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                self.enum_comparison(expression, operator, &name, left, right, &result);
            }
            Type::Struct(name)
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let Some(structure) = self.module.structs.get(&name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedType(Type::Struct(name)),
                        expression.span,
                    );
                    return Value {
                        type_: Type::Bool,
                        operand: "false".to_owned(),
                    };
                };
                let structure_type = llvm_type(&Type::Struct(name)).expect("struct LLVM type");
                let mut equal_fields = Vec::with_capacity(structure.fields.len());
                for (index, field) in structure.fields.iter().enumerate() {
                    let left_field = self.temp();
                    let right_field = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {left_field} = extractvalue {structure_type} {}, {index}",
                        left.operand
                    );
                    let _ = writeln!(
                        self.output,
                        "  {right_field} = extractvalue {structure_type} {}, {index}",
                        right.operand
                    );
                    let field_equal = self.comparison(
                        expression,
                        BinaryOperator::Equal,
                        Value {
                            type_: field.type_.clone(),
                            operand: left_field,
                        },
                        Value {
                            type_: field.type_.clone(),
                            operand: right_field,
                        },
                    );
                    equal_fields.push(field_equal.operand);
                }
                let equal = if let Some(first) = equal_fields.first() {
                    equal_fields
                        .iter()
                        .skip(1)
                        .fold(first.clone(), |combined, field| {
                            let next = self.temp();
                            let _ = writeln!(self.output, "  {next} = and i1 {combined}, {field}");
                            next
                        })
                } else {
                    "true".to_owned()
                };
                if operator == BinaryOperator::Equal {
                    let _ = writeln!(self.output, "  {result} = or i1 {equal}, false");
                } else {
                    let _ = writeln!(self.output, "  {result} = xor i1 {equal}, true");
                }
            }
            Type::Optional(inner_type)
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let optional_type = llvm_type(&Type::Optional(inner_type.clone()))
                    .expect("comparable optional has LLVM type");
                let left_has_value = self.temp();
                let right_has_value = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_has_value} = extractvalue {optional_type} {}, 0",
                    left.operand
                );
                let _ = writeln!(
                    self.output,
                    "  {right_has_value} = extractvalue {optional_type} {}, 0",
                    right.operand
                );
                let both_have_values = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {both_have_values} = and i1 {left_has_value}, {right_has_value}"
                );
                let payload_label = self.label("optional.eq.payload");
                let empty_label = self.label("optional.eq.empty");
                let merge_label = self.label("optional.eq.end");
                let _ = writeln!(
                    self.output,
                    "  br i1 {both_have_values}, label %{payload_label}, label %{empty_label}"
                );
                self.terminated = true;

                self.start_block(&payload_label);
                let left_payload = self.temp();
                let right_payload = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_payload} = extractvalue {optional_type} {}, 1",
                    left.operand
                );
                let _ = writeln!(
                    self.output,
                    "  {right_payload} = extractvalue {optional_type} {}, 1",
                    right.operand
                );
                let payload_equal = self.comparison(
                    expression,
                    BinaryOperator::Equal,
                    Value {
                        type_: *inner_type.clone(),
                        operand: left_payload,
                    },
                    Value {
                        type_: *inner_type,
                        operand: right_payload,
                    },
                );
                let payload_result = if operator == BinaryOperator::Equal {
                    payload_equal.operand
                } else {
                    let not_equal = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {not_equal} = xor i1 {}, true",
                        payload_equal.operand
                    );
                    not_equal
                };
                let payload_end = self.current_label.clone();
                if !self.terminated {
                    let _ = writeln!(self.output, "  br label %{merge_label}");
                    self.terminated = true;
                }

                self.start_block(&empty_label);
                let left_is_empty = self.temp();
                let right_is_empty = self.temp();
                let both_empty = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_is_empty} = xor i1 {left_has_value}, true"
                );
                let _ = writeln!(
                    self.output,
                    "  {right_is_empty} = xor i1 {right_has_value}, true"
                );
                let _ = writeln!(
                    self.output,
                    "  {both_empty} = and i1 {left_is_empty}, {right_is_empty}"
                );
                let empty_result = if operator == BinaryOperator::Equal {
                    both_empty
                } else {
                    let not_equal = self.temp();
                    let _ = writeln!(self.output, "  {not_equal} = xor i1 {both_empty}, true");
                    not_equal
                };
                let empty_end = self.current_label.clone();
                let _ = writeln!(self.output, "  br label %{merge_label}");
                self.terminated = true;

                self.start_block(&merge_label);
                let _ = writeln!(
                    self.output,
                    "  {result} = phi i1 [ {payload_result}, %{payload_end} ], [ {empty_result}, %{empty_end} ]"
                );
            }
            Type::Float64 => {
                let float_predicate = match operator {
                    BinaryOperator::Equal => "oeq",
                    BinaryOperator::NotEqual => "une",
                    BinaryOperator::Less => "olt",
                    BinaryOperator::LessEqual => "ole",
                    BinaryOperator::Greater => "ogt",
                    BinaryOperator::GreaterEqual => "oge",
                    _ => unreachable!("only comparison operators reach this function"),
                };
                let _ = writeln!(
                    self.output,
                    "  {result} = fcmp {float_predicate} double {}, {}",
                    left.operand, right.operand
                );
            }
            Type::String
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let left_length = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_length} = call i64 @ashe_string_length(ptr {})",
                    left.operand
                );
                let right_length = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {right_length} = call i64 @ashe_string_length(ptr {})",
                    right.operand
                );
                let left_data = self.string_data(&left.operand);
                let right_data = self.string_data(&right.operand);
                let left_is_shorter = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_is_shorter} = icmp ult i64 {left_length}, {right_length}"
                );
                let compared_length = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {compared_length} = select i1 {left_is_shorter}, i64 {left_length}, i64 {right_length}"
                );
                let comparison = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {comparison} = call i32 @memcmp(ptr {left_data}, ptr {right_data}, i64 {compared_length})"
                );
                let same_length = self.temp();
                let same_bytes = self.temp();
                let equal = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {same_length} = icmp eq i64 {left_length}, {right_length}"
                );
                let _ = writeln!(self.output, "  {same_bytes} = icmp eq i32 {comparison}, 0");
                let _ = writeln!(
                    self.output,
                    "  {equal} = and i1 {same_length}, {same_bytes}"
                );
                if operator == BinaryOperator::Equal {
                    let _ = writeln!(self.output, "  {result} = or i1 {equal}, false");
                } else {
                    let _ = writeln!(self.output, "  {result} = xor i1 {equal}, true");
                }
            }
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("comparison operand type"),
                    expression.span,
                );
                return Value {
                    type_: Type::Bool,
                    operand: "false".to_owned(),
                };
            }
        }
        Value {
            type_: Type::Bool,
            operand: result,
        }
    }

    fn enum_comparison(
        &mut self,
        expression: &Expression,
        operator: BinaryOperator,
        enum_name: &str,
        left: Value,
        right: Value,
        result: &str,
    ) {
        let Some(enum_) = self.module.enums.get(enum_name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedType(Type::Enum(enum_name.to_owned())),
                expression.span,
            );
            self.output.push_str("  unreachable\n");
            self.terminated = true;
            return;
        };
        let enum_type = llvm_type(&Type::Enum(enum_name.to_owned())).expect("enum LLVM type");
        let left_tag = self.temp();
        let right_tag = self.temp();
        let _ = writeln!(
            self.output,
            "  {left_tag} = extractvalue {enum_type} {}, 0",
            left.operand
        );
        let _ = writeln!(
            self.output,
            "  {right_tag} = extractvalue {enum_type} {}, 0",
            right.operand
        );
        let tags_match = self.temp();
        let _ = writeln!(
            self.output,
            "  {tags_match} = icmp eq i32 {left_tag}, {right_tag}"
        );
        let dispatch_label = self.label("enum.eq.dispatch");
        let different_label = self.label("enum.eq.different");
        let invalid_label = self.label("enum.eq.invalid");
        let merge_label = self.label("enum.eq.end");
        let case_labels = enum_
            .cases
            .iter()
            .map(|_| self.label("enum.eq.case"))
            .collect::<Vec<_>>();
        let _ = writeln!(
            self.output,
            "  br i1 {tags_match}, label %{dispatch_label}, label %{different_label}"
        );
        self.terminated = true;

        self.start_block(&different_label);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&dispatch_label);
        let cases = enum_
            .cases
            .iter()
            .zip(&case_labels)
            .enumerate()
            .map(|(tag, (_, label))| format!("i32 {tag}, label %{label}"))
            .collect::<Vec<_>>();
        let _ = writeln!(
            self.output,
            "  switch i32 {left_tag}, label %{invalid_label} [ {} ]",
            cases.join(" ")
        );
        self.terminated = true;

        let mut incoming = vec![("false".to_owned(), different_label)];
        for (tag, (case, label)) in enum_.cases.iter().zip(case_labels).enumerate() {
            self.start_block(&label);
            let mut payload_equalities = Vec::with_capacity(case.payload_types.len());
            for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                let left_payload = self.temp();
                let right_payload = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {left_payload} = extractvalue {enum_type} {}, 1, {tag}, {payload_index}",
                    left.operand
                );
                let _ = writeln!(
                    self.output,
                    "  {right_payload} = extractvalue {enum_type} {}, 1, {tag}, {payload_index}",
                    right.operand
                );
                let payload_equal = self.comparison(
                    expression,
                    BinaryOperator::Equal,
                    Value {
                        type_: payload_type.clone(),
                        operand: left_payload,
                    },
                    Value {
                        type_: payload_type.clone(),
                        operand: right_payload,
                    },
                );
                payload_equalities.push(payload_equal.operand);
            }
            let case_equal = if let Some(first) = payload_equalities.first() {
                payload_equalities
                    .iter()
                    .skip(1)
                    .fold(first.clone(), |combined, payload| {
                        let next = self.temp();
                        let _ = writeln!(self.output, "  {next} = and i1 {combined}, {payload}");
                        next
                    })
            } else {
                "true".to_owned()
            };
            let case_end = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
            incoming.push((case_equal, case_end));
        }

        self.start_block(&invalid_label);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        incoming.push(("false".to_owned(), invalid_label));

        self.start_block(&merge_label);
        let equal_value = if operator == BinaryOperator::Equal {
            result.to_owned()
        } else {
            self.temp()
        };
        let incoming_values = incoming
            .iter()
            .map(|(value, label)| format!("[ {value}, %{label} ]"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(self.output, "  {equal_value} = phi i1 {incoming_values}");
        if operator == BinaryOperator::NotEqual {
            let _ = writeln!(self.output, "  {result} = xor i1 {equal_value}, true");
        }
    }

    fn constant_negated_literal(&mut self, operand: &Expression, span: Span) -> Option<Value> {
        let ExpressionKind::IntegerLiteral(value) = &operand.kind else {
            return None;
        };
        let value = value.parse::<i128>().ok()?.checked_neg()?;
        let value = i64::try_from(value).ok()?;
        let _ = span;
        Some(Value {
            type_: Type::Int,
            operand: value.to_string(),
        })
    }

    fn checked_integer_operation(
        &mut self,
        intrinsic: &str,
        left: &str,
        right: &str,
        _span: Span,
    ) -> Value {
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ i64, i1 }} @{intrinsic}(i64 {left}, i64 {right})"
        );
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = extractvalue {{ i64, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
        );
        let error_label = self.label("overflow.trap");
        let success_label = self.label("overflow.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {overflow}, label %{error_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        self.emit_integer_trap();
        self.start_block(&success_label);
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    fn checked_integer_division(&mut self, left: &str, right: &str, _span: Span) -> Value {
        let divisor_is_zero = self.temp();
        let _ = writeln!(self.output, "  {divisor_is_zero} = icmp eq i64 {right}, 0");
        let division_by_zero_label = self.label("division.zero.trap");
        let check_overflow_label = self.label("division.check.overflow");
        let overflow_label = self.label("division.overflow");
        let success_label = self.label("division.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {divisor_is_zero}, label %{division_by_zero_label}, label %{check_overflow_label}"
        );
        self.terminated = true;

        self.start_block(&division_by_zero_label);
        self.emit_integer_trap();

        self.start_block(&check_overflow_label);
        let numerator_is_min = self.temp();
        let _ = writeln!(
            self.output,
            "  {numerator_is_min} = icmp eq i64 {left}, -9223372036854775808"
        );
        let divisor_is_negative_one = self.temp();
        let _ = writeln!(
            self.output,
            "  {divisor_is_negative_one} = icmp eq i64 {right}, -1"
        );
        let overflows = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflows} = and i1 {numerator_is_min}, {divisor_is_negative_one}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {overflows}, label %{overflow_label}, label %{success_label}"
        );
        self.terminated = true;

        self.start_block(&overflow_label);
        self.emit_integer_trap();

        self.start_block(&success_label);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = sdiv i64 {left}, {right}");
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    fn emit_integer_trap(&mut self) {
        self.output
            .push_str("  call void @llvm.trap()\n  unreachable\n");
        self.terminated = true;
    }

    fn checked_float_to_integer(&mut self, value: Value, span: Span) -> Value {
        let at_or_above_minimum = self.temp();
        let _ = writeln!(
            self.output,
            "  {at_or_above_minimum} = fcmp oge double {}, 0xC3E0000000000000",
            value.operand
        );
        let below_maximum = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_maximum} = fcmp olt double {}, 0x43E0000000000000",
            value.operand
        );
        let in_range = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_range} = and i1 {at_or_above_minimum}, {below_maximum}"
        );
        let range_error = self.label("conversion.range.error");
        let in_range_label = self.label("conversion.in.range");
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{in_range_label}, label %{range_error}"
        );
        self.terminated = true;
        self.start_block(&range_error);
        let error_text = self.module.c_string_pointer("conversion error");
        let error = self.wrap_error_text(&error_text);
        self.route_error(&error, span);

        self.start_block(&in_range_label);
        let truncated = self.temp();
        let _ = writeln!(
            self.output,
            "  {truncated} = fptosi double {} to i64",
            value.operand
        );
        let round_trip = self.temp();
        let _ = writeln!(
            self.output,
            "  {round_trip} = sitofp i64 {truncated} to double"
        );
        let integral = self.temp();
        let _ = writeln!(
            self.output,
            "  {integral} = fcmp oeq double {}, {round_trip}",
            value.operand
        );
        let fraction_error = self.label("conversion.fraction.error");
        let success = self.label("conversion.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {integral}, label %{success}, label %{fraction_error}"
        );
        self.terminated = true;
        self.start_block(&fraction_error);
        let error_text = self.module.c_string_pointer("conversion error");
        let error = self.wrap_error_text(&error_text);
        self.route_error(&error, span);
        self.start_block(&success);
        Value {
            type_: Type::Int,
            operand: truncated,
        }
    }

    fn checked_array_access(&mut self, expression: &Expression, arguments: &[Expression]) -> Value {
        if arguments.len() != 2 {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "checkedAt requires an array and an Int index",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let array_expression = &arguments[0];
        let index_expression = &arguments[1];
        let Type::Array(element_type) = &array_expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("checkedAt receiver is not an array"),
                array_expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if index_expression.type_ != Type::Int {
            self.report(
                CodegenErrorKind::UnsupportedExpression("checkedAt index must be Int"),
                index_expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }

        self.temporary_cleanup_scopes.push(Vec::new());
        let array = self.expression(array_expression);
        self.track_owned_temporary(array_expression, &array);
        let index = self.expression(index_expression);
        self.finish_temporary_cleanup_scope();
        let array_llvm_type = llvm_type(&array.type_).expect("array has LLVM type");
        let data = self.temp();
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {array_llvm_type} {}, 0\n  {length} = extractvalue {array_llvm_type} {}, 1",
            array.operand, array.operand
        );
        let nonnegative = self.temp();
        let below_end = self.temp();
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0\n  {below_end} = icmp slt i64 {}, {length}\n  {in_bounds} = and i1 {nonnegative}, {below_end}",
            index.operand, index.operand
        );
        let failure_label = self.label("checked.array.failure");
        let success_label = self.label("checked.array.success");
        let merge_label = self.label("checked.array.end");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{failure_label}"
        );
        self.terminated = true;

        self.start_block(&failure_label);
        let error_text = self.module.c_string_pointer("array index out of bounds");
        let error = self.wrap_error_text(&error_text);
        let result_llvm_type = llvm_type(&expression.type_).expect("Result type has LLVM type");
        let failure_value = self.build_enum_aggregate(
            &expression.type_,
            "1",
            Some((1, &Type::BoundsError, &error)),
            &result_llvm_type,
            expression.span,
        );
        if array_expression.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&array);
        }
        let failure_block = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&success_label);
        let element_llvm_type = llvm_type(element_type).expect("checkedAt element has LLVM type");
        let slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {slot} = getelementptr {element_llvm_type}, ptr {data}, i64 {}",
            index.operand
        );
        let element = self.temp();
        let _ = writeln!(
            self.output,
            "  {element} = load {element_llvm_type}, ptr {slot}"
        );
        if self.module.contains_owned_storage(element_type) {
            self.retain_owned_value(element_type, &element);
        }
        let success_value = self.build_enum_aggregate(
            &expression.type_,
            "0",
            Some((0, element_type, &element)),
            &result_llvm_type,
            expression.span,
        );
        if array_expression.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&array);
        }
        let success_block = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi {result_llvm_type} [ {failure_value}, %{failure_block} ], [ {success_value}, %{success_block} ]"
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    fn checked_integer_method(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        if arguments.len() != 2
            || arguments.iter().any(|argument| argument.type_ != Type::Int)
            || !matches!(expression.type_, Type::Enum(_))
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "checked integer operation requires Int operands and a Result type",
                ),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let left = self.expression(&arguments[0]);
        let right = self.expression(&arguments[1]);
        let result_type = llvm_type(&expression.type_).expect("Result enum has LLVM type");
        let (operation, intrinsic) = match function {
            "__ashe_int_checkedAdd" => ("add", Some("llvm.sadd.with.overflow.i64")),
            "__ashe_int_checkedSubtract" => ("sub", Some("llvm.ssub.with.overflow.i64")),
            "__ashe_int_checkedMultiply" => ("mul", Some("llvm.smul.with.overflow.i64")),
            "__ashe_int_checkedDivide" => ("div", None),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("unknown checked integer operation"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };

        let failure_label = self.label("checked.integer.failure");
        let success_label = self.label("checked.integer.success");
        let merge_label = self.label("checked.integer.end");
        if operation == "div" {
            let zero = self.temp();
            let _ = writeln!(self.output, "  {zero} = icmp eq i64 {}, 0", right.operand);
            let is_min = self.temp();
            let _ = writeln!(
                self.output,
                "  {is_min} = icmp eq i64 {}, -9223372036854775808",
                left.operand
            );
            let is_negative_one = self.temp();
            let _ = writeln!(
                self.output,
                "  {is_negative_one} = icmp eq i64 {}, -1",
                right.operand
            );
            let quotient_overflow = self.temp();
            let _ = writeln!(
                self.output,
                "  {quotient_overflow} = and i1 {is_min}, {is_negative_one}"
            );
            let invalid = self.temp();
            let _ = writeln!(
                self.output,
                "  {invalid} = or i1 {zero}, {quotient_overflow}"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {invalid}, label %{failure_label}, label %{success_label}"
            );
            self.terminated = true;

            self.start_block(&failure_label);
            let error_tag = self.temp();
            let _ = writeln!(
                self.output,
                "  {error_tag} = select i1 {zero}, i32 1, i32 0"
            );
            let failure_value = self.emit_checked_result_failure(
                &expression.type_,
                &result_type,
                &error_tag,
                expression.span,
            );
            let failure_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&success_label);
            let quotient = self.temp();
            let _ = writeln!(
                self.output,
                "  {quotient} = sdiv i64 {}, {}",
                left.operand, right.operand
            );
            let success_value = self.emit_checked_result_success(
                &expression.type_,
                &result_type,
                &quotient,
                expression.span,
            );
            let success_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&merge_label);
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = phi {result_type} [ {failure_value}, %{failure_block} ], [ {success_value}, %{success_block} ]"
            );
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        } else {
            let intrinsic = intrinsic.expect("non-division checked operations use LLVM intrinsics");
            let pair = self.temp();
            let _ = writeln!(
                self.output,
                "  {pair} = call {{ i64, i1 }} @{intrinsic}(i64 {}, i64 {})",
                left.operand, right.operand
            );
            let wrapped = self.temp();
            let _ = writeln!(
                self.output,
                "  {wrapped} = extractvalue {{ i64, i1 }} {pair}, 0"
            );
            let overflow = self.temp();
            let _ = writeln!(
                self.output,
                "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
            );
            let _ = writeln!(
                self.output,
                "  br i1 {overflow}, label %{failure_label}, label %{success_label}"
            );
            self.terminated = true;
            self.start_block(&failure_label);
            let failure_value = self.emit_checked_result_failure(
                &expression.type_,
                &result_type,
                "0",
                expression.span,
            );
            let failure_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&success_label);
            let success_value = self.emit_checked_result_success(
                &expression.type_,
                &result_type,
                &wrapped,
                expression.span,
            );
            let success_block = self.current_label.clone();
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;

            self.start_block(&merge_label);
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = phi {result_type} [ {failure_value}, %{failure_block} ], [ {success_value}, %{success_block} ]"
            );
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        }
    }

    fn emit_checked_result_success(
        &mut self,
        result_type: &Type,
        result_llvm_type: &str,
        value: &str,
        span: Span,
    ) -> String {
        self.build_enum_aggregate(
            result_type,
            "0",
            Some((0, &Type::Int, value)),
            result_llvm_type,
            span,
        )
    }

    fn emit_checked_result_failure(
        &mut self,
        result_type: &Type,
        result_llvm_type: &str,
        arithmetic_error_tag: &str,
        span: Span,
    ) -> String {
        let error_type = Type::Enum("ArithmeticError".to_owned());
        let error_llvm_type = llvm_type(&error_type).expect("ArithmeticError has LLVM type");
        let error_value = self.build_enum_aggregate(
            &error_type,
            arithmetic_error_tag,
            None,
            &error_llvm_type,
            span,
        );
        self.build_enum_aggregate(
            result_type,
            "1",
            Some((1, &error_type, &error_value)),
            result_llvm_type,
            span,
        )
    }

    fn build_enum_aggregate(
        &mut self,
        type_: &Type,
        case_tag: &str,
        payload: Option<(usize, &Type, &str)>,
        aggregate_llvm_type: &str,
        span: Span,
    ) -> String {
        let Type::Enum(enum_name) = type_ else {
            self.report(CodegenErrorKind::UnsupportedType(type_.clone()), span);
            return "undef".to_owned();
        };
        let Some(enum_) = self.module.enums.get(enum_name) else {
            self.report(CodegenErrorKind::UnsupportedType(type_.clone()), span);
            return "undef".to_owned();
        };
        if let Some((case_index, payload_type, _)) = payload
            && enum_
                .cases
                .get(case_index)
                .and_then(|case| case.payload_types.first())
                != Some(payload_type)
        {
            self.report(
                CodegenErrorKind::UnsupportedExpression("Result payload type mismatch"),
                span,
            );
            return "undef".to_owned();
        }
        let mut aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {aggregate_llvm_type} undef, i32 {case_tag}, 0"
        );
        if let Some((case_index, payload_type, payload_value)) = payload {
            let payload_llvm_type = llvm_type(payload_type).expect("enum payload has LLVM type");
            let next = self.temp();
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_llvm_type} {aggregate}, {payload_llvm_type} {payload_value}, 1, {case_index}, 0"
            );
            aggregate = next;
        }
        aggregate
    }

    fn integer_wrapping_or_saturating(
        &mut self,
        expression: &Expression,
        function: &str,
        arguments: &[Expression],
    ) -> Value {
        let invalid = || Value {
            type_: Type::Int,
            operand: "0".to_owned(),
        };
        if arguments.len() != 2 || arguments.iter().any(|argument| argument.type_ != Type::Int) {
            self.report(
                CodegenErrorKind::UnsupportedExpression(
                    "integer operation requires two Int operands",
                ),
                expression.span,
            );
            return invalid();
        }
        let left = self.expression(&arguments[0]);
        let right = self.expression(&arguments[1]);
        let (opcode, intrinsic, operation) = match function {
            "__ashe_int_wrappingAdd" => (Some("add"), None, "add"),
            "__ashe_int_wrappingSubtract" => (Some("sub"), None, "sub"),
            "__ashe_int_wrappingMultiply" => (Some("mul"), None, "mul"),
            "__ashe_int_saturatingAdd" => (None, Some("llvm.sadd.with.overflow.i64"), "add"),
            "__ashe_int_saturatingSubtract" => (None, Some("llvm.ssub.with.overflow.i64"), "sub"),
            "__ashe_int_saturatingMultiply" => (None, Some("llvm.smul.with.overflow.i64"), "mul"),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("unknown built-in integer operation"),
                    expression.span,
                );
                return invalid();
            }
        };
        if let Some(opcode) = opcode {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = {opcode} i64 {}, {}",
                left.operand, right.operand
            );
            return Value {
                type_: Type::Int,
                operand: result,
            };
        }

        let intrinsic = intrinsic.expect("saturating operations use an overflow intrinsic");
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ i64, i1 }} @{intrinsic}(i64 {}, i64 {})",
            left.operand, right.operand
        );
        let wrapped = self.temp();
        let _ = writeln!(
            self.output,
            "  {wrapped} = extractvalue {{ i64, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
        );
        let positive_overflow = self.temp();
        if operation == "mul" {
            let left_negative = self.temp();
            let right_negative = self.temp();
            let signs_differ = self.temp();
            let _ = writeln!(
                self.output,
                "  {left_negative} = icmp slt i64 {}, 0\n  {right_negative} = icmp slt i64 {}, 0\n  {signs_differ} = xor i1 {left_negative}, {right_negative}\n  {positive_overflow} = xor i1 {signs_differ}, true",
                left.operand, right.operand
            );
        } else {
            let _ = writeln!(
                self.output,
                "  {positive_overflow} = icmp sge i64 {}, 0",
                left.operand
            );
        }
        let saturation = self.temp();
        let _ = writeln!(
            self.output,
            "  {saturation} = select i1 {positive_overflow}, i64 9223372036854775807, i64 -9223372036854775808"
        );
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = select i1 {overflow}, i64 {saturation}, i64 {wrapped}"
        );
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    fn call(&mut self, expression: &Expression, function: &str, arguments: &[Expression]) -> Value {
        if matches!(function, "Int" | "Float" | "Float64")
            && arguments.len() == 1
            && !self.module.functions.contains_key(function)
        {
            let value = self.expression(&arguments[0]);
            match (function, &value.type_) {
                ("Int", Type::Float64) => {
                    return self.checked_float_to_integer(value, expression.span);
                }
                ("Float" | "Float64", Type::Int) => {
                    let result = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {result} = sitofp i64 {} to double",
                        value.operand
                    );
                    return Value {
                        type_: Type::Float64,
                        operand: result,
                    };
                }
                (_, Type::Int | Type::Float64) => return value,
                _ => {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("numeric conversion operand"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                }
            }
        }
        if function == "print" {
            if let [argument] = arguments {
                if let ExpressionKind::StringInterpolation(parts) = &argument.kind {
                    self.emit_interpolation_print(parts, expression.span);
                } else {
                    self.emit_print(argument, expression.span);
                }
            } else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("print requires exactly one argument"),
                    expression.span,
                );
            }
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }

        let signature = self.module.functions.get(function).cloned();
        let Some(signature) = signature else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("function signature is unavailable"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        self.temporary_cleanup_scopes.push(Vec::new());
        let mut values = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let value = self.expression(argument);
            let value = match signature.parameters.get(index) {
                Some(expected) => match self.coerce(value, expected, argument.span) {
                    Some(value) => value,
                    None => {
                        self.temporary_cleanup_scopes.pop();
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                },
                None => value,
            };
            if argument.ownership == ashe_ir::ValueOwnership::Owned
                && self.module.contains_owned_storage(&value.type_)
                && let Some(scope) = self.temporary_cleanup_scopes.last_mut()
            {
                scope.push(value.clone());
            }
            values.push(value);
        }
        let args = values
            .iter()
            .map(|value| {
                format!(
                    "{} {}",
                    llvm_type(&value.type_).unwrap_or_else(|| "i64".to_owned()),
                    value.operand
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = callable_return_type(&signature.return_type, &signature.throws_type);
        if signature.throws_type.is_some() {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = call {return_type} @ashe_{function}({args})"
            );
            self.release_call_argument_temporaries();
            let succeeded = self.temp();
            let _ = writeln!(
                self.output,
                "  {succeeded} = extractvalue {return_type} {result}, 0"
            );
            let error = self.temp();
            let _ = writeln!(
                self.output,
                "  {error} = extractvalue {return_type} {result}, 1"
            );
            let error_label = self.label("call.error");
            let success_label = self.label("call.ok");
            let _ = writeln!(
                self.output,
                "  br i1 {succeeded}, label %{success_label}, label %{error_label}"
            );
            self.terminated = true;
            self.start_block(&error_label);
            self.route_error(&error, expression.span);
            self.start_block(&success_label);
            if signature.return_type == Type::Unit {
                return Value {
                    type_: Type::Unit,
                    operand: "0".to_owned(),
                };
            }
            let value = self.temp();
            let _ = writeln!(
                self.output,
                "  {value} = extractvalue {return_type} {result}, 2"
            );
            Value {
                type_: expression.type_.clone(),
                operand: value,
            }
        } else if signature.return_type == Type::Unit {
            let _ = writeln!(self.output, "  call void @ashe_{function}({args})");
            self.release_call_argument_temporaries();
            Value {
                type_: Type::Unit,
                operand: String::new(),
            }
        } else {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = call {return_type} @ashe_{function}({args})"
            );
            self.release_call_argument_temporaries();
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        }
    }

    fn release_call_argument_temporaries(&mut self) {
        let Some(values) = self.temporary_cleanup_scopes.pop() else {
            return;
        };
        for value in values.iter().rev() {
            self.emit_drop_value(value);
        }
    }

    fn emit_print(&mut self, argument: &Expression, span: Span) {
        let value = self.expression(argument);
        if matches!(value.type_, Type::String | Type::Error | Type::BoundsError) {
            self.write_string(&value.operand, "@stdout");
            let newline = self.module.string_pointer("\n");
            self.write_string(&newline, "@stdout");
            self.drop_owned_expression_value(argument, &value);
            return;
        }
        if matches!(
            &value.type_,
            Type::Array(_) | Type::Tuple(_) | Type::Optional(_) | Type::Enum(_) | Type::Struct(_)
        ) {
            if let Some(string) = self.string_value(value.clone(), span) {
                self.write_string(&string.operand, "@stdout");
                let newline = self.module.string_pointer("\n");
                self.write_string(&newline, "@stdout");
                self.release_string_value(&string);
            }
            self.drop_owned_expression_value(argument, &value);
            return;
        }
        let (format, ty, operand) = match value.type_ {
            Type::String
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::BoundsError
            | Type::Error => ("%s\n", "ptr", value.operand),
            Type::Int => ("%lld\n", "i64", value.operand),
            Type::Float64 => ("%.15g\n", "double", value.operand),
            Type::Bool => {
                let string = self.boolean_string_pointer(&value.operand);
                self.write_string(&string, "@stdout");
                let newline = self.module.string_pointer("\n");
                self.write_string(&newline, "@stdout");
                return;
            }
            Type::Char => {
                let _ = writeln!(
                    self.output,
                    "  call void @ashe_print_char(i32 {})",
                    value.operand
                );
                let newline = self.module.string_pointer("\n");
                self.write_string(&newline, "@stdout");
                return;
            }
            _ => {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
                return;
            }
        };
        let format_pointer = self.module.c_string_pointer(format);
        let _ = writeln!(
            self.output,
            "  call i32 (ptr, ...) @printf(ptr {format_pointer}, {ty} {operand})"
        );
    }

    fn coerce(&mut self, value: Value, expected: &Type, span: Span) -> Option<Value> {
        if &value.type_ == expected {
            return Some(value);
        }
        if let Type::Optional(inner) = expected
            && inner.as_ref() == &value.type_
        {
            return Some(self.optional_some(value, expected));
        }
        self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
        None
    }

    fn optional_some(&mut self, payload: Value, optional_type: &Type) -> Value {
        let optional_llvm_type =
            llvm_type(optional_type).expect("optional has an LLVM representation");
        let payload_llvm_type =
            llvm_type(&payload.type_).expect("optional payload has an LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = insertvalue {optional_llvm_type} zeroinitializer, i1 true, 0"
        );
        let value = self.temp();
        let _ = writeln!(
            self.output,
            "  {value} = insertvalue {optional_llvm_type} {has_value}, {payload_llvm_type} {}, 1",
            payload.operand
        );
        Value {
            type_: optional_type.clone(),
            operand: value,
        }
    }

    fn emit_interpolation_print(&mut self, parts: &[StringPart], span: Span) {
        for part in parts {
            match part {
                StringPart::Text(text) => {
                    let pointer = self.module.string_pointer(text);
                    self.write_string(&pointer, "@stdout");
                }
                StringPart::Interpolation(expression) => {
                    let value = self.expression(expression);
                    if matches!(
                        &value.type_,
                        Type::Char
                            | Type::Array(_)
                            | Type::Tuple(_)
                            | Type::Optional(_)
                            | Type::Enum(_)
                            | Type::Struct(_)
                            | Type::OverflowError
                            | Type::DivisionError
                            | Type::ConversionError
                            | Type::BoundsError
                    ) {
                        if let Some(string) = self.string_value(value.clone(), expression.span) {
                            self.write_string(&string.operand, "@stdout");
                            self.release_string_value(&string);
                        }
                    } else {
                        let printable = match &value.type_ {
                            Type::String => {
                                self.write_string(&value.operand, "@stdout");
                                None
                            }
                            Type::Error | Type::BoundsError => {
                                self.write_string(&value.operand, "@stdout");
                                None
                            }
                            Type::Int => Some(("%lld", "i64", value.operand.clone())),
                            Type::Float64 => Some(("%.15g", "double", value.operand.clone())),
                            Type::Bool => {
                                let string = self.boolean_string_pointer(&value.operand);
                                self.write_string(&string, "@stdout");
                                None
                            }
                            unsupported => {
                                self.report(
                                    CodegenErrorKind::UnsupportedType(unsupported.clone()),
                                    expression.span,
                                );
                                self.drop_owned_expression_value(expression, &value);
                                return;
                            }
                        };
                        if let Some((format, type_, operand)) = printable {
                            self.emit_printf(format, type_, &operand);
                        }
                    }
                    self.drop_owned_expression_value(expression, &value);
                }
            }
        }
        let newline = self.module.string_pointer("\n");
        self.write_string(&newline, "@stdout");
        let _ = span;
    }

    fn interpolation_value(&mut self, parts: &[StringPart], span: Span) -> Value {
        // Evaluate expressions before opening the stream. A `try` inside an
        // interpolation can leave its caller through the error path, so keep
        // earlier owned values in the active cleanup scope until evaluation
        // has completed.
        self.temporary_cleanup_scopes.push(Vec::new());
        let values = parts
            .iter()
            .map(|part| match part {
                StringPart::Text(_) => None,
                StringPart::Interpolation(expression) => {
                    let value = self.expression(expression);
                    self.track_owned_temporary(expression, &value);
                    Some(value)
                }
            })
            .collect::<Vec<_>>();

        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.string");
        for (part, value) in parts.iter().zip(values) {
            match part {
                StringPart::Text(text) => {
                    let piece = self.module.string_pointer(text);
                    self.emit_stream_write(&stream, &piece);
                }
                StringPart::Interpolation(expression) => {
                    let value = value.expect("interpolation expression was evaluated");
                    if let Some(string) = self.string_value(value.clone(), expression.span) {
                        self.emit_stream_write(&stream, &string.operand);
                        self.release_string_value(&string);
                    }
                    self.drop_owned_expression_value(expression, &value);
                }
            }
        }
        let operand = self.finish_string_stream(&stream, &buffer_slot, &size_slot);
        self.finish_temporary_cleanup_scope();
        let _ = span;
        Value {
            type_: Type::String,
            operand,
        }
    }

    fn string_value(&mut self, value: Value, span: Span) -> Option<StringValue> {
        match value.type_ {
            Type::String => Some(StringValue {
                operand: value.operand,
                owned: false,
            }),
            Type::BoundsError => Some(StringValue {
                operand: value.operand,
                owned: false,
            }),
            Type::OverflowError | Type::DivisionError | Type::ConversionError => {
                self.module.uses_heap_allocations = true;
                let descriptor = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {descriptor} = call ptr @ashe_wrap_c_string(ptr {})",
                    value.operand
                );
                Some(StringValue {
                    operand: descriptor,
                    owned: true,
                })
            }
            Type::Error => Some(StringValue {
                operand: value.operand,
                owned: false,
            }),
            Type::Int => Some(StringValue {
                operand: self.emit_asprintf("%lld", &[("i64".to_owned(), value.operand)]),
                owned: true,
            }),
            Type::Float64 => Some(StringValue {
                operand: self.emit_asprintf("%.15g", &[("double".to_owned(), value.operand)]),
                owned: true,
            }),
            Type::Bool => Some(StringValue {
                operand: self.boolean_string_pointer(&value.operand),
                owned: false,
            }),
            Type::Char => {
                self.module.uses_heap_allocations = true;
                self.module.uses_char_strings = true;
                let string = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {string} = call ptr @ashe_char_string(i32 {})",
                    value.operand
                );
                Some(StringValue {
                    operand: string,
                    owned: true,
                })
            }
            Type::Tuple(elements) => self.tuple_string_value(value.operand, &elements, span),
            Type::Array(inner) => self.array_string_value(value.operand, &inner, span),
            Type::Optional(inner) => self.optional_string_value(value.operand, &inner, span),
            Type::Enum(name) => self.enum_string_value(value.operand, &name, span),
            Type::Struct(name) => self.struct_string_value(value.operand, &name, span),
            unsupported => {
                self.report(CodegenErrorKind::UnsupportedType(unsupported), span);
                None
            }
        }
    }

    fn enum_string_value(
        &mut self,
        enum_value: String,
        enum_name: &str,
        span: Span,
    ) -> Option<StringValue> {
        let Some(enum_) = self.module.enums.get(enum_name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedType(Type::Enum(enum_name.to_owned())),
                span,
            );
            return None;
        };
        let enum_type = llvm_type(&Type::Enum(enum_name.to_owned()))?;
        let tag = self.temp();
        let _ = writeln!(
            self.output,
            "  {tag} = extractvalue {enum_type} {enum_value}, 0"
        );
        let cases = enum_.cases;
        if cases.iter().all(|case| case.payload_types.is_empty()) {
            let labels = cases
                .iter()
                .map(|_| self.label("enum.format.case"))
                .collect::<Vec<_>>();
            let invalid = self.label("enum.format.invalid");
            let merge = self.label("enum.format.end");
            let _ = write!(self.output, "  switch i32 {tag}, label %{invalid} [");
            for (index, label) in labels.iter().enumerate() {
                let _ = write!(self.output, " i32 {index}, label %{label}");
            }
            self.output.push_str(" ]\n");
            self.terminated = true;
            let strings = cases
                .iter()
                .map(|case| self.module.string_pointer(&case.name))
                .collect::<Vec<_>>();
            for label in &labels {
                self.start_block(label);
                let _ = writeln!(self.output, "  br label %{merge}");
                self.terminated = true;
            }
            self.start_block(&invalid);
            self.output.push_str("  unreachable\n");
            self.terminated = true;
            self.start_block(&merge);
            let result = self.temp();
            let incoming = labels
                .iter()
                .zip(strings)
                .map(|(label, string)| format!("[ {string}, %{label} ]"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(self.output, "  {result} = phi ptr {incoming}");
            return Some(StringValue {
                operand: result,
                owned: false,
            });
        }

        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.enum");
        let labels = cases
            .iter()
            .map(|_| self.label("enum.format.case"))
            .collect::<Vec<_>>();
        let invalid = self.label("enum.format.invalid");
        let merge = self.label("enum.format.end");
        let _ = write!(self.output, "  switch i32 {tag}, label %{invalid} [");
        for (index, label) in labels.iter().enumerate() {
            let _ = write!(self.output, " i32 {index}, label %{label}");
        }
        self.output.push_str(" ]\n");
        self.terminated = true;
        for (case_index, (case, label)) in cases.iter().zip(&labels).enumerate() {
            self.start_block(label);
            let case_name = self.module.string_pointer(&case.name);
            self.emit_stream_write(&stream, &case_name);
            if !case.payload_types.is_empty() {
                let opening = self.module.string_pointer("(");
                self.emit_stream_write(&stream, &opening);
                for (payload_index, payload_type) in case.payload_types.iter().enumerate() {
                    if payload_index > 0 {
                        let separator = self.module.string_pointer(", ");
                        self.emit_stream_write(&stream, &separator);
                    }
                    let payload = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {payload} = extractvalue {enum_type} {enum_value}, 1, {case_index}, {payload_index}"
                    );
                    let payload_string = self.string_value(
                        Value {
                            type_: payload_type.clone(),
                            operand: payload,
                        },
                        span,
                    )?;
                    self.emit_stream_write(&stream, &payload_string.operand);
                    self.release_string_value(&payload_string);
                }
                let closing = self.module.string_pointer(")");
                self.emit_stream_write(&stream, &closing);
            }
            let _ = writeln!(self.output, "  br label %{merge}");
            self.terminated = true;
        }
        self.start_block(&invalid);
        self.output.push_str("  unreachable\n");
        self.terminated = true;
        self.start_block(&merge);
        let result = self.finish_string_stream(&stream, &buffer_slot, &size_slot);
        Some(StringValue {
            operand: result,
            owned: true,
        })
    }

    fn tuple_string_value(
        &mut self,
        tuple: String,
        element_types: &[Type],
        span: Span,
    ) -> Option<StringValue> {
        let tuple_type = Type::Tuple(element_types.to_vec());
        let llvm_tuple_type = llvm_type(&tuple_type).expect("tuple has an LLVM representation");
        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.tuple");
        let opening = self.module.string_pointer("(");
        self.emit_stream_write(&stream, &opening);
        for (index, element_type) in element_types.iter().enumerate() {
            if index > 0 {
                let separator = self.module.string_pointer(", ");
                self.emit_stream_write(&stream, &separator);
            }
            let element = self.temp();
            let _ = writeln!(
                self.output,
                "  {element} = extractvalue {llvm_tuple_type} {tuple}, {index}"
            );
            let string = self.string_value(
                Value {
                    type_: element_type.clone(),
                    operand: element,
                },
                span,
            )?;
            self.emit_stream_write(&stream, &string.operand);
            self.release_string_value(&string);
        }
        let closing = self.module.string_pointer(")");
        self.emit_stream_write(&stream, &closing);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    fn struct_string_value(
        &mut self,
        struct_value: String,
        struct_name: &str,
        span: Span,
    ) -> Option<StringValue> {
        let Some(structure) = self.module.structs.get(struct_name).cloned() else {
            self.report(
                CodegenErrorKind::UnsupportedType(Type::Struct(struct_name.to_owned())),
                span,
            );
            return None;
        };
        let structure_type = Type::Struct(struct_name.to_owned());
        let llvm_struct_type = llvm_type(&structure_type).expect("struct has an LLVM type");
        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.struct");
        let name = self.module.string_pointer(struct_name);
        self.emit_stream_write(&stream, &name);
        let opening = self.module.string_pointer("(");
        self.emit_stream_write(&stream, &opening);
        for (index, field) in structure.fields.iter().enumerate() {
            if index > 0 {
                let separator = self.module.string_pointer(", ");
                self.emit_stream_write(&stream, &separator);
            }
            let label = self.module.string_pointer(&format!("{}: ", field.name));
            self.emit_stream_write(&stream, &label);
            let value = self.temp();
            let _ = writeln!(
                self.output,
                "  {value} = extractvalue {llvm_struct_type} {struct_value}, {index}"
            );
            let field_string = self.string_value(
                Value {
                    type_: field.type_.clone(),
                    operand: value,
                },
                span,
            )?;
            self.emit_stream_write(&stream, &field_string.operand);
            self.release_string_value(&field_string);
        }
        let closing = self.module.string_pointer(")");
        self.emit_stream_write(&stream, &closing);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    fn open_string_stream(&mut self, prefix: &str) -> (String, String, String) {
        self.module.uses_array_streams = true;
        self.module.uses_heap_allocations = true;
        let buffer_slot = self.stack_slot("ptr");
        let size_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store ptr null, ptr {buffer_slot}");
        let _ = writeln!(self.output, "  store i64 0, ptr {size_slot}");
        let stream = self.temp();
        let _ = writeln!(
            self.output,
            "  {stream} = call ptr @open_memstream(ptr {buffer_slot}, ptr {size_slot})"
        );
        let stream_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {stream_failed} = icmp eq ptr {stream}, null"
        );
        let open_failed = self.label(&format!("{prefix}.stream.failed"));
        let opened = self.label(&format!("{prefix}.stream.opened"));
        let _ = writeln!(
            self.output,
            "  br i1 {stream_failed}, label %{open_failed}, label %{opened}"
        );
        self.terminated = true;
        self.start_block(&open_failed);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&opened);
        (stream, buffer_slot, size_slot)
    }

    fn finish_string_stream(&mut self, stream: &str, buffer_slot: &str, size_slot: &str) -> String {
        let close_status = self.temp();
        let _ = writeln!(
            self.output,
            "  {close_status} = call i32 @fclose(ptr {stream})"
        );
        let close_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {close_failed} = icmp ne i32 {close_status}, 0"
        );
        let close_failure = self.label("interpolation.stream.close.failed");
        let closed = self.label("interpolation.stream.closed");
        let _ = writeln!(
            self.output,
            "  br i1 {close_failed}, label %{close_failure}, label %{closed}"
        );
        self.terminated = true;
        self.start_block(&close_failure);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&closed);
        let buffer = self.temp();
        let _ = writeln!(self.output, "  {buffer} = load ptr, ptr {buffer_slot}");
        let length = self.temp();
        let _ = writeln!(self.output, "  {length} = load i64, ptr {size_slot}");
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_make_string(ptr {buffer}, i64 {length})"
        );
        descriptor
    }

    fn array_string_value(
        &mut self,
        array: String,
        element_type: &Type,
        span: Span,
    ) -> Option<StringValue> {
        let array_type = Type::Array(Box::new(element_type.clone()));
        let llvm_array_type = llvm_type(&array_type).expect("array has an LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {llvm_array_type} {array}, 0"
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {llvm_array_type} {array}, 1"
        );

        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.array");
        let opening = self.module.string_pointer("[");
        self.emit_stream_write(&stream, &opening);

        let preheader = self.current_label.clone();
        let condition_label = self.label("interpolation.array.condition");
        let body_label = self.label("interpolation.array.body");
        let end_label = self.label("interpolation.array.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let index = self.temp();
        let phi_insertion = self.output.len();
        let has_element = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_element} = icmp ult i64 {index}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {has_element}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let element_llvm_type = llvm_type(element_type).expect("array element has LLVM type");
        let element_pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_pointer} = getelementptr {element_llvm_type}, ptr {data}, i64 {index}"
        );
        let element_operand = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_operand} = load {element_llvm_type}, ptr {element_pointer}"
        );
        let element = self.string_value(
            Value {
                type_: element_type.clone(),
                operand: element_operand,
            },
            span,
        )?;
        let first_element = self.temp();
        let _ = writeln!(self.output, "  {first_element} = icmp eq i64 {index}, 0");
        let separator = self.temp();
        let empty = self.module.string_pointer("");
        let comma = self.module.string_pointer(", ");
        let _ = writeln!(
            self.output,
            "  {separator} = select i1 {first_element}, ptr {empty}, ptr {comma}"
        );
        self.emit_stream_write(&stream, &separator);
        self.emit_stream_write(&stream, &element.operand);
        self.release_string_value(&element);
        let index_next = self.temp();
        let _ = writeln!(self.output, "  {index_next} = add i64 {index}, 1");
        let body_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        let phis =
            format!("  {index} = phi i64 [ 0, %{preheader} ], [ {index_next}, %{body_end} ]\n");
        self.output.insert_str(phi_insertion, &phis);

        self.start_block(&end_label);
        let closing = self.module.string_pointer("]");
        self.emit_stream_write(&stream, &closing);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    fn emit_stream_write(&mut self, stream: &str, string: &str) {
        let status = self.temp();
        let _ = writeln!(
            self.output,
            "  {status} = call i32 @ashe_write_string(ptr {string}, ptr {stream})"
        );
        let failed = self.temp();
        let _ = writeln!(self.output, "  {failed} = icmp slt i32 {status}, 0");
        let failure = self.label("interpolation.stream.write.failed");
        let success = self.label("interpolation.stream.write.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure}, label %{success}"
        );
        self.terminated = true;
        self.start_block(&failure);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success);
    }

    fn optional_string_value(
        &mut self,
        optional: String,
        inner: &Type,
        span: Span,
    ) -> Option<StringValue> {
        let (stream, buffer_slot, size_slot) = self.open_string_stream("interpolation.optional");
        let optional_type = Type::Optional(Box::new(inner.clone()));
        let llvm_optional = llvm_type(&optional_type).expect("optional value has LLVM type");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {llvm_optional} {optional}, 0"
        );
        let some_label = self.label("interpolation.some");
        let none_label = self.label("interpolation.none");
        let merge_label = self.label("interpolation.optional.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;
        self.start_block(&some_label);
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {llvm_optional} {optional}, 1"
        );
        let some = self.string_value(
            Value {
                type_: inner.clone(),
                operand: payload,
            },
            span,
        )?;
        self.emit_stream_write(&stream, &some.operand);
        self.release_string_value(&some);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        self.start_block(&none_label);
        let nil = self.module.string_pointer("nil");
        self.emit_stream_write(&stream, &nil);
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        self.start_block(&merge_label);
        Some(StringValue {
            operand: self.finish_string_stream(&stream, &buffer_slot, &size_slot),
            owned: true,
        })
    }

    fn emit_asprintf(&mut self, format: &str, arguments: &[(String, String)]) -> String {
        self.module.uses_heap_allocations = true;
        let format_pointer = self.module.c_string_pointer(format);
        let output_slot = self.stack_slot("ptr");
        let status = self.temp();
        let arguments = arguments
            .iter()
            .map(|(type_, operand)| format!("{type_} {operand}"))
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if arguments.is_empty() {
            String::new()
        } else {
            format!(", {arguments}")
        };
        let _ = writeln!(
            self.output,
            "  {status} = call i32 (ptr, ptr, ...) @asprintf(ptr {output_slot}, ptr {format_pointer}{suffix})"
        );
        let failed = self.temp();
        let _ = writeln!(self.output, "  {failed} = icmp slt i32 {status}, 0");
        let failure_label = self.label("string.allocation.failed");
        let success_label = self.label("string.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success_label);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = load ptr, ptr {output_slot}");
        let descriptor = self.temp();
        let _ = writeln!(
            self.output,
            "  {descriptor} = call ptr @ashe_wrap_c_string(ptr {result})"
        );
        let _ = writeln!(self.output, "  call void @free(ptr {result})");
        descriptor
    }

    fn emit_printf(&mut self, format: &str, type_: &str, operand: &str) {
        let format_pointer = self.module.c_string_pointer(format);
        let _ = writeln!(
            self.output,
            "  call i32 (ptr, ...) @printf(ptr {format_pointer}, {type_} {operand})"
        );
    }

    fn boolean_string_pointer(&mut self, value: &str) -> String {
        let true_pointer = self.module.string_pointer("true");
        let false_pointer = self.module.string_pointer("false");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = select i1 {value}, ptr {true_pointer}, ptr {false_pointer}"
        );
        pointer
    }

    fn emit_if(
        &mut self,
        condition: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let condition_value = self.expression(condition);
        if condition_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if condition must be Bool"),
                span,
            );
            return;
        }
        let then_label = self.label("if.then");
        let else_label = self.label("if.else");
        let merge_label = self.label("if.end");
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{then_label}, label %{else_label}",
            condition_value.operand
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    fn emit_if_let(
        &mut self,
        name: &str,
        optional: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if let source is not optional"),
                span,
            );
            return;
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );

        let then_label = self.label("iflet.then");
        let else_label = self.label("iflet.else");
        let merge_label = self.label("iflet.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{then_label}, label %{else_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        if optional.ownership == ValueOwnership::Owned {
            if self.module.contains_owned_storage(inner_type) {
                self.retain_owned_value(inner_type, &payload);
            }
            self.emit_drop_value(&optional_value);
        }
        let slot = self.stack_slot(&inner_llvm_type);
        let _ = writeln!(
            self.output,
            "  store {inner_llvm_type} {payload}, ptr {slot}"
        );
        let local = Local {
            type_: *inner_type.clone(),
            pointer: slot,
        };
        self.binding_locals
            .insert((name.to_owned(), span), local.clone());
        self.locals.insert(name.to_owned(), local);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if optional.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&optional_value);
        }
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    fn nil_coalescing(
        &mut self,
        expression: &Expression,
        optional: &Expression,
        fallback: &Expression,
    ) -> Value {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("nil coalescing source is not optional"),
                optional.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );

        let some_label = self.label("coalesce.some");
        let none_label = self.label("coalesce.none");
        let merge_label = self.label("coalesce.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;

        self.start_block(&some_label);
        let some_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {some_value} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );
        if optional.ownership == ValueOwnership::Owned {
            if self.module.contains_owned_storage(inner_type) {
                self.retain_owned_value(inner_type, &some_value);
            }
            self.emit_drop_value(&optional_value);
        }
        let some_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&none_label);
        if optional.ownership == ValueOwnership::Owned {
            self.emit_drop_value(&optional_value);
        }
        let fallback_value = self.expression(fallback);
        let fallback_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi {inner_llvm_type} [ {some_value}, %{some_predecessor} ], [ {}, %{fallback_predecessor} ]",
            fallback_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    fn emit_while(&mut self, condition: &Expression, body: &[Statement], _span: Span) {
        let condition_label = self.label("while.cond");
        let body_label = self.label("while.body");
        let end_label = self.label("while.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;
        self.start_block(&condition_label);
        let condition_value = self.expression(condition);
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{body_label}, label %{end_label}",
            condition_value.operand
        );
        self.terminated = true;
        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: condition_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{condition_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        self.start_block(&end_label);
    }

    fn emit_do_while(&mut self, body: &[Statement], condition: &Expression, _span: Span) {
        let body_label = self.label("do.body");
        let condition_label = self.label("do.cond");
        let end_label = self.label("do.end");
        let _ = writeln!(self.output, "  br label %{body_label}");
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: condition_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{condition_label}");
            self.terminated = true;
        }

        self.locals = outer_locals;
        self.start_block(&condition_label);
        let condition_value = self.expression(condition);
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{body_label}, label %{end_label}",
            condition_value.operand
        );
        self.terminated = true;
        self.start_block(&end_label);
    }

    fn emit_for_in_range(
        &mut self,
        name: &str,
        start: &Expression,
        end: &Expression,
        inclusive: bool,
        body: &[Statement],
        span: Span,
    ) {
        let start_value = self.expression(start);
        let end_value = self.expression(end);
        if start_value.type_ != Type::Int || end_value.type_ != Type::Int {
            self.report(
                CodegenErrorKind::UnsupportedExpression("range endpoints must be Int"),
                span,
            );
            return;
        }

        let induction_slot = self.stack_slot("i64");
        let _ = writeln!(
            self.output,
            "  store i64 {}, ptr {induction_slot}",
            start_value.operand
        );
        let condition_label = self.label("for.cond");
        let body_label = self.label("for.body");
        let next_label = self.label("for.next");
        let increment_label = self.label("for.increment");
        let end_label = self.label("for.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let current = self.temp();
        let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
        let in_range = self.temp();
        let predicate = if inclusive { "sle" } else { "slt" };
        let _ = writeln!(
            self.output,
            "  {in_range} = icmp {predicate} i64 {current}, {}",
            end_value.operand
        );
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: next_label.clone(),
        });
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: Type::Int,
                pointer: induction_slot.clone(),
            },
        );
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        if inclusive {
            let current = self.temp();
            let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
            let reached_end = self.temp();
            let _ = writeln!(
                self.output,
                "  {reached_end} = icmp eq i64 {current}, {}",
                end_value.operand
            );
            let _ = writeln!(
                self.output,
                "  br i1 {reached_end}, label %{end_label}, label %{increment_label}"
            );
            self.terminated = true;
        } else {
            let _ = writeln!(self.output, "  br label %{increment_label}");
            self.terminated = true;
        }

        self.start_block(&increment_label);
        let current = self.temp();
        let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
        let next = self.temp();
        let _ = writeln!(self.output, "  {next} = add i64 {current}, 1");
        let _ = writeln!(self.output, "  store i64 {next}, ptr {induction_slot}");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.locals = outer_locals;
        self.start_block(&end_label);
    }

    fn emit_for_in_collection(
        &mut self,
        name: &str,
        collection: &Expression,
        snapshot_binding: &str,
        body: &[Statement],
        span: Span,
    ) {
        let snapshot = self.expression(collection);
        match &snapshot.type_ {
            Type::Array(_) => {
                self.emit_for_in_array_snapshot(name, snapshot_binding, body, span, snapshot)
            }
            Type::String => {
                self.emit_for_in_string_snapshot(name, snapshot_binding, body, span, snapshot)
            }
            _ => self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "for-in source is not an iterable collection",
                ),
                span,
            ),
        }
    }

    fn emit_for_in_array_snapshot(
        &mut self,
        name: &str,
        snapshot_binding: &str,
        body: &[Statement],
        span: Span,
        snapshot: Value,
    ) {
        let Type::Array(element_type) = &snapshot.type_ else {
            unreachable!("array snapshot helper receives an array")
        };
        let element_type = (**element_type).clone();
        let array_type = llvm_type(&snapshot.type_).expect("array has an LLVM representation");
        let snapshot_slot = self.stack_slot(&array_type);
        let _ = writeln!(
            self.output,
            "  store {array_type} {}, ptr {snapshot_slot}",
            snapshot.operand
        );
        let outer_locals = self.locals.clone();
        let snapshot_local = Local {
            type_: snapshot.type_.clone(),
            pointer: snapshot_slot,
        };
        self.locals
            .insert(snapshot_binding.to_owned(), snapshot_local.clone());
        self.binding_locals
            .insert((snapshot_binding.to_owned(), span), snapshot_local);

        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {array_type} {}, 0",
            snapshot.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {array_type} {}, 1",
            snapshot.operand
        );
        let index_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store i64 0, ptr {index_slot}");
        let condition_label = self.label("for.array.cond");
        let body_label = self.label("for.array.body");
        let next_label = self.label("for.array.next");
        let end_label = self.label("for.array.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let index = self.temp();
        let _ = writeln!(self.output, "  {index} = load i64, ptr {index_slot}");
        let in_range = self.temp();
        let _ = writeln!(self.output, "  {in_range} = icmp ult i64 {index}, {length}");
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let element_pointer = self.temp();
        let element_llvm = llvm_type(&element_type).expect("array element has an LLVM type");
        let _ = writeln!(
            self.output,
            "  {element_pointer} = getelementptr {element_llvm}, ptr {data}, i64 {index}"
        );
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: element_type,
                pointer: element_pointer,
            },
        );
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: next_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        let current_index = self.temp();
        let _ = writeln!(
            self.output,
            "  {current_index} = load i64, ptr {index_slot}"
        );
        let next_index = self.temp();
        let _ = writeln!(self.output, "  {next_index} = add i64 {current_index}, 1");
        let _ = writeln!(self.output, "  store i64 {next_index}, ptr {index_slot}");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&end_label);
        self.emit_drop_binding(&DropBinding {
            name: snapshot_binding.to_owned(),
            type_: snapshot.type_.clone(),
            span,
            path: Vec::new(),
        });
        self.locals = outer_locals;
    }

    fn emit_for_in_string_snapshot(
        &mut self,
        name: &str,
        snapshot_binding: &str,
        body: &[Statement],
        span: Span,
        snapshot: Value,
    ) {
        debug_assert_eq!(snapshot.type_, Type::String);
        self.module.uses_string_iteration = true;
        let snapshot_slot = self.stack_slot("ptr");
        let _ = writeln!(
            self.output,
            "  store ptr {}, ptr {snapshot_slot}",
            snapshot.operand
        );
        let outer_locals = self.locals.clone();
        let snapshot_local = Local {
            type_: Type::String,
            pointer: snapshot_slot.clone(),
        };
        self.locals
            .insert(snapshot_binding.to_owned(), snapshot_local.clone());
        self.binding_locals
            .insert((snapshot_binding.to_owned(), span), snapshot_local);

        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = call ptr @ashe_string_data(ptr {})",
            snapshot.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = call i64 @ashe_string_length(ptr {})",
            snapshot.operand
        );

        let cursor_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store i64 0, ptr {cursor_slot}");
        let character_slot = self.stack_slot("i32");
        let condition_label = self.label("for.string.cond");
        let body_label = self.label("for.string.body");
        let next_label = self.label("for.string.next");
        let end_label = self.label("for.string.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let cursor = self.temp();
        let _ = writeln!(self.output, "  {cursor} = load i64, ptr {cursor_slot}");
        let has_character = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_character} = icmp ult i64 {cursor}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {has_character}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let character = self.temp();
        let _ = writeln!(
            self.output,
            "  {character} = call i32 @ashe_utf8_next(ptr {data}, ptr {cursor_slot})"
        );
        let _ = writeln!(self.output, "  store i32 {character}, ptr {character_slot}");
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: Type::Char,
                pointer: character_slot,
            },
        );
        self.loop_targets.push(LoopTarget {
            break_label: end_label.clone(),
            continue_label: next_label.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.loop_targets.pop();
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;
        self.start_block(&end_label);
        self.emit_drop_binding(&DropBinding {
            name: snapshot_binding.to_owned(),
            type_: Type::String,
            span,
            path: Vec::new(),
        });
        self.locals = outer_locals;
    }

    fn temp(&mut self) -> String {
        let name = format!("%v{}", self.next_value);
        self.next_value += 1;
        name
    }

    fn stack_slot(&mut self, type_: &str) -> String {
        let slot = self.temp();
        self.allocas.push((slot.clone(), type_.to_owned()));
        slot
    }

    fn emit_entry_allocas(&mut self) {
        if self.allocas.is_empty() {
            return;
        }
        let insertion = self
            .output
            .find("entry:\n")
            .expect("function entry block is emitted")
            + "entry:\n".len();
        let mut declarations = String::new();
        for (slot, type_) in &self.allocas {
            let _ = writeln!(declarations, "  {slot} = alloca {type_}");
        }
        self.output.insert_str(insertion, &declarations);
    }

    fn label(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}.{}", self.next_label);
        self.next_label += 1;
        name
    }

    fn start_block(&mut self, label: &str) {
        let _ = writeln!(self.output, "{label}:");
        self.current_label = label.to_owned();
        self.terminated = false;
    }

    fn report(&mut self, kind: CodegenErrorKind, span: Span) {
        self.module.errors.push(CodegenError { kind, span });
    }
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
mod tests {
    use ashe_ir::{
        BinaryOperator, BindingPattern, DropBinding, Enum, EnumCase, Expression, ExpressionKind,
        Function, Parameter, Program, Statement, StringPart, Struct, StructField, Type,
        ValueOwnership,
    };

    use super::{CodegenError, CodegenErrorKind, emit, emit_with_debug_info};
    use ashe_ir::Span;

    fn span() -> Span {
        Span { start: 0, end: 0 }
    }

    #[test]
    fn reference_count_retain_guards_signed_overflow() {
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![],
                span: span(),
            }],
        };

        let llvm = emit(&program).expect("empty main emits a valid module");
        assert_eq!(
            llvm.matches("%overflow = icmp eq i64 %references, 9223372036854775807")
                .count(),
            2,
            "both array and string retains reject i64::MAX"
        );
        assert_eq!(
            llvm.matches("%invalid = icmp sle i64 %references, 0")
                .count(),
            4,
            "array and dynamic string reference counts must stay positive"
        );
    }

    #[test]
    fn emits_printable_strings_and_float_literals() {
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![
                    Statement::Expression(Expression {
                        kind: ExpressionKind::Call {
                            function: "print".to_owned(),
                            arguments: vec![Expression {
                                kind: ExpressionKind::StringLiteral("\"Hello, Ashe!\"".to_owned()),
                                type_: Type::String,
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }],
                        },
                        type_: Type::Unit,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                    Statement::Expression(Expression {
                        kind: ExpressionKind::Call {
                            function: "print".to_owned(),
                            arguments: vec![Expression {
                                kind: ExpressionKind::FloatLiteral("0.1".to_owned()),
                                type_: Type::Float64,
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }],
                        },
                        type_: Type::Unit,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }),
                ],
                span: span(),
            }],
        };
        let llvm = emit(&program).expect("valid module emits");
        assert_eq!(emit(&program).expect("same module emits again"), llvm);
        assert!(llvm.contains("@printf(ptr @.ashe.str."));
        assert!(llvm.contains("0x3FB999999999999A"));
        assert!(llvm.contains("define i32 @main()"));
    }

    #[test]
    fn frees_asprintf_buffer_after_copying_interpolated_value() {
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Expression(Expression {
                    kind: ExpressionKind::StringInterpolation(vec![StringPart::Interpolation(
                        Expression {
                            kind: ExpressionKind::IntegerLiteral("42".to_owned()),
                            type_: Type::Int,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        },
                    )]),
                    type_: Type::String,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                })],
                span: span(),
            }],
        };

        let llvm = emit(&program).expect("numeric interpolation emits");
        let wrapper_call = llvm
            .lines()
            .position(|line| line.contains("= call ptr @ashe_wrap_c_string(ptr "))
            .expect("formatted value is copied into an owned string");
        let lines = llvm.lines().collect::<Vec<_>>();
        let result_buffer = lines[wrapper_call]
            .split_once("@ashe_wrap_c_string(ptr ")
            .and_then(|(_, suffix)| suffix.strip_suffix(')'))
            .expect("wrapper call has a source buffer")
            .trim();

        assert_eq!(
            lines[wrapper_call + 1].trim(),
            format!("call void @free(ptr {result_buffer})")
        );
    }

    #[test]
    fn drops_owned_string_operands_after_comparison() {
        let dynamic_string = |text: &str| Expression {
            kind: ExpressionKind::StringInterpolation(vec![StringPart::Text(text.to_owned())]),
            type_: Type::String,
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Expression(Expression {
                    kind: ExpressionKind::Binary {
                        left: Box::new(dynamic_string("left")),
                        operator: BinaryOperator::Equal,
                        right: Box::new(dynamic_string("right")),
                    },
                    type_: Type::Bool,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                })],
                span: span(),
            }],
        };

        let llvm = emit(&program).expect("valid comparison emits");
        let comparison = llvm
            .find("call i32 @memcmp")
            .expect("string comparison emitted");
        let comparison_tail = &llvm[comparison..];

        assert_eq!(
            comparison_tail
                .match_indices("call void @ashe_drop_0(ptr")
                .count(),
            2,
            "both dynamic string operands should be released after comparison"
        );
    }

    #[test]
    fn drops_first_owned_comparison_operand_if_second_throws() {
        let left = Expression {
            kind: ExpressionKind::StringInterpolation(vec![StringPart::Text("left".to_owned())]),
            type_: Type::String,
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let right = Expression {
            kind: ExpressionKind::Try {
                expression: Box::new(Expression {
                    kind: ExpressionKind::Call {
                        function: "fail".to_owned(),
                        arguments: vec![],
                    },
                    type_: Type::String,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                }),
                error_drops: vec![],
            },
            type_: Type::String,
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![
                Function {
                    name: "fail".to_owned(),
                    parameters: vec![],
                    return_type: Type::String,
                    throws_type: Some(Type::BoundsError),
                    body: vec![Statement::Return {
                        value: Some(Expression {
                            kind: ExpressionKind::StringLiteral("\"unused\"".to_owned()),
                            type_: Type::String,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        drops: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
                Function {
                    name: "main".to_owned(),
                    parameters: vec![],
                    return_type: Type::Unit,
                    throws_type: None,
                    body: vec![Statement::DoCatch {
                        body: vec![Statement::Expression(Expression {
                            kind: ExpressionKind::Binary {
                                left: Box::new(left),
                                operator: BinaryOperator::Equal,
                                right: Box::new(right),
                            },
                            type_: Type::Bool,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        })],
                        error_name: "error".to_owned(),
                        catch_body: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
            ],
        };

        let llvm = emit(&program).expect("valid throwing comparison emits");
        let error_block = llvm
            .find("call.error.")
            .map(|index| &llvm[index..])
            .expect("throwing call error block emitted");
        let release = error_block
            .find("call void @ashe_drop_0(ptr")
            .expect("first owned string released on the error path");
        let catch_transfer = error_block
            .find("br label %catch.error.")
            .expect("error forwarded to the catch block");

        assert!(
            release < catch_transfer,
            "owned comparison operand must be released before entering catch"
        );
    }

    #[test]
    fn evaluates_interpolation_expressions_before_opening_stream() {
        let failing_call = Expression {
            kind: ExpressionKind::Try {
                expression: Box::new(Expression {
                    kind: ExpressionKind::Call {
                        function: "fail".to_owned(),
                        arguments: vec![],
                    },
                    type_: Type::String,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                }),
                error_drops: vec![],
            },
            type_: Type::String,
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![
                Function {
                    name: "makeText".to_owned(),
                    parameters: vec![],
                    return_type: Type::String,
                    throws_type: None,
                    body: vec![Statement::Return {
                        value: Some(Expression {
                            kind: ExpressionKind::StringInterpolation(vec![StringPart::Text(
                                "owned".to_owned(),
                            )]),
                            type_: Type::String,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        drops: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
                Function {
                    name: "fail".to_owned(),
                    parameters: vec![],
                    return_type: Type::String,
                    throws_type: Some(Type::BoundsError),
                    body: vec![Statement::Return {
                        value: Some(Expression {
                            kind: ExpressionKind::StringLiteral("\"unused\"".to_owned()),
                            type_: Type::String,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        drops: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
                Function {
                    name: "main".to_owned(),
                    parameters: vec![],
                    return_type: Type::Unit,
                    throws_type: None,
                    body: vec![Statement::DoCatch {
                        body: vec![Statement::Expression(Expression {
                            kind: ExpressionKind::StringInterpolation(vec![
                                StringPart::Text("prefix: ".to_owned()),
                                StringPart::Interpolation(Expression {
                                    kind: ExpressionKind::Call {
                                        function: "makeText".to_owned(),
                                        arguments: vec![],
                                    },
                                    type_: Type::String,
                                    ownership: ValueOwnership::Owned,
                                    span: span(),
                                }),
                                StringPart::Text(" ".to_owned()),
                                StringPart::Interpolation(failing_call),
                            ]),
                            type_: Type::String,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        })],
                        error_name: "error".to_owned(),
                        catch_body: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
            ],
        };

        let llvm = emit(&program).expect("valid throwing interpolation emits");
        let call = llvm
            .find("call { i1, ptr, ptr } @ashe_fail()")
            .expect("throwing interpolation expression is emitted");
        let stream = llvm
            .rfind("call ptr @open_memstream")
            .expect("interpolation stream is emitted");
        assert!(
            call < stream,
            "all potentially throwing interpolation expressions must run before opening the stream"
        );
        let error_block = llvm[call..]
            .find("call.error.")
            .map(|index| &llvm[call + index..])
            .expect("throwing interpolation call has an error route");
        let release = error_block
            .find("call void @ashe_drop_")
            .expect("earlier owned interpolation value is released on the error route");
        let catch_transfer = error_block
            .find("br label %catch.error.")
            .expect("interpolation error is transferred to the catch branch");
        assert!(
            release < catch_transfer,
            "earlier owned interpolation values must be released before entering catch"
        );
    }

    #[test]
    fn drops_discarded_owned_array_expressions() {
        let array_type = Type::Array(Box::new(Type::Int));
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Expression(Expression {
                    kind: ExpressionKind::ArrayLiteral(vec![Expression {
                        kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                        type_: Type::Int,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    }]),
                    type_: array_type,
                    ownership: ValueOwnership::Owned,
                    span: span(),
                })],
                span: span(),
            }],
        };

        let llvm = emit(&program).expect("valid module emits");

        assert!(llvm.contains("call void @ashe_drop_0(ptr"));
        assert!(llvm.contains("call void @ashe_array_release"));
    }

    #[test]
    fn drops_owned_tuple_fields_discarded_by_nested_patterns() {
        let array_type = Type::Array(Box::new(Type::Int));
        let array = |value: &str| Expression {
            kind: ExpressionKind::ArrayLiteral(vec![Expression {
                kind: ExpressionKind::IntegerLiteral(value.to_owned()),
                type_: Type::Int,
                ownership: ValueOwnership::Owned,
                span: span(),
            }]),
            type_: array_type.clone(),
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let tuple_type = Type::Tuple(vec![array_type.clone(), array_type.clone()]);
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::TupleBinding {
                    pattern: BindingPattern::Tuple(vec![
                        BindingPattern::Discard,
                        BindingPattern::Name("retained".to_owned()),
                    ]),
                    mutable: false,
                    value: Expression {
                        kind: ExpressionKind::TupleLiteral(vec![array("1"), array("2")]),
                        type_: tuple_type,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    },
                    span: span(),
                }],
                span: span(),
            }],
        };

        let llvm = emit(&program).expect("valid tuple binding emits");
        assert_eq!(
            llvm.matches("call void @ashe_drop_0(ptr").count(),
            1,
            "the discarded owned array field must be dropped exactly once"
        );
    }

    #[test]
    fn releases_owned_array_arguments_after_the_call() {
        let array_type = Type::Array(Box::new(Type::Int));
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![
                Function {
                    name: "consume".to_owned(),
                    parameters: vec![Parameter {
                        name: "values".to_owned(),
                        type_: array_type.clone(),
                        span: span(),
                    }],
                    return_type: Type::Unit,
                    throws_type: None,
                    body: vec![],
                    span: span(),
                },
                Function {
                    name: "main".to_owned(),
                    parameters: vec![],
                    return_type: Type::Unit,
                    throws_type: None,
                    body: vec![Statement::Expression(Expression {
                        kind: ExpressionKind::Call {
                            function: "consume".to_owned(),
                            arguments: vec![Expression {
                                kind: ExpressionKind::ArrayLiteral(vec![Expression {
                                    kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                                    type_: Type::Int,
                                    ownership: ValueOwnership::Owned,
                                    span: span(),
                                }]),
                                type_: array_type,
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }],
                        },
                        type_: Type::Unit,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    })],
                    span: span(),
                },
            ],
        };

        let llvm = emit(&program).expect("valid module emits");
        let call_offset = llvm.find("call void @ashe_consume(").expect("call emitted");
        let drop_offset = llvm[call_offset..]
            .find("call void @ashe_drop_0(ptr")
            .map(|offset| call_offset + offset)
            .expect("owned argument cleanup emitted");

        assert!(call_offset < drop_offset);
    }

    #[test]
    fn cleans_up_earlier_owned_values_when_later_aggregate_children_throw() {
        let int_array = Type::Array(Box::new(Type::Int));
        let nested_array = Type::Array(Box::new(int_array.clone()));
        let owned_array = |value: &str| Expression {
            kind: ExpressionKind::ArrayLiteral(vec![Expression {
                kind: ExpressionKind::IntegerLiteral(value.to_owned()),
                type_: Type::Int,
                ownership: ValueOwnership::Owned,
                span: span(),
            }]),
            type_: int_array.clone(),
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let failing_array = || Expression {
            kind: ExpressionKind::Try {
                expression: Box::new(Expression {
                    kind: ExpressionKind::Call {
                        function: "fail".to_owned(),
                        arguments: vec![],
                    },
                    type_: int_array.clone(),
                    ownership: ValueOwnership::Owned,
                    span: span(),
                }),
                error_drops: vec![],
            },
            type_: int_array.clone(),
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let catch_expression = |expression| Statement::DoCatch {
            body: vec![Statement::Expression(expression)],
            error_name: "error".to_owned(),
            catch_body: vec![],
            span: span(),
        };
        let program = Program {
            enums: vec![Enum {
                name: "Payload".to_owned(),
                cases: vec![EnumCase {
                    name: "pair".to_owned(),
                    payload_types: vec![int_array.clone(), int_array.clone()],
                }],
            }],
            structs: vec![Struct {
                name: "Pair".to_owned(),
                fields: vec![
                    StructField {
                        name: "first".to_owned(),
                        type_: int_array.clone(),
                    },
                    StructField {
                        name: "second".to_owned(),
                        type_: int_array.clone(),
                    },
                ],
            }],
            functions: vec![
                Function {
                    name: "fail".to_owned(),
                    parameters: vec![],
                    return_type: int_array.clone(),
                    throws_type: Some(Type::BoundsError),
                    body: vec![Statement::Return {
                        value: Some(owned_array("9")),
                        drops: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
                Function {
                    name: "failIndex".to_owned(),
                    parameters: vec![],
                    return_type: Type::Int,
                    throws_type: Some(Type::BoundsError),
                    body: vec![Statement::Return {
                        value: Some(Expression {
                            kind: ExpressionKind::IntegerLiteral("0".to_owned()),
                            type_: Type::Int,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        drops: vec![],
                        span: span(),
                    }],
                    span: span(),
                },
                Function {
                    name: "main".to_owned(),
                    parameters: vec![],
                    return_type: Type::Unit,
                    throws_type: None,
                    body: vec![
                        catch_expression(Expression {
                            kind: ExpressionKind::ArrayLiteral(vec![
                                owned_array("1"),
                                failing_array(),
                            ]),
                            type_: nested_array,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        catch_expression(Expression {
                            kind: ExpressionKind::TupleLiteral(vec![
                                owned_array("2"),
                                failing_array(),
                            ]),
                            type_: Type::Tuple(vec![int_array.clone(), int_array.clone()]),
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        catch_expression(Expression {
                            kind: ExpressionKind::StructLiteral {
                                name: "Pair".to_owned(),
                                fields: vec![
                                    ("first".to_owned(), owned_array("3")),
                                    ("second".to_owned(), failing_array()),
                                ],
                            },
                            type_: Type::Struct("Pair".to_owned()),
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        catch_expression(Expression {
                            kind: ExpressionKind::EnumCase {
                                tag: 0,
                                payloads: vec![owned_array("4"), failing_array()],
                            },
                            type_: Type::Enum("Payload".to_owned()),
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                        catch_expression(Expression {
                            kind: ExpressionKind::Subscript {
                                target: Box::new(owned_array("5")),
                                index: Box::new(Expression {
                                    kind: ExpressionKind::Try {
                                        expression: Box::new(Expression {
                                            kind: ExpressionKind::Call {
                                                function: "failIndex".to_owned(),
                                                arguments: vec![],
                                            },
                                            type_: Type::Int,
                                            ownership: ValueOwnership::Owned,
                                            span: span(),
                                        }),
                                        error_drops: vec![],
                                    },
                                    type_: Type::Int,
                                    ownership: ValueOwnership::Owned,
                                    span: span(),
                                }),
                            },
                            type_: Type::Int,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }),
                    ],
                    span: span(),
                },
            ],
        };

        let llvm = emit(&program).expect("valid module emits");
        let main = llvm
            .split("define void @ashe_main()")
            .nth(1)
            .expect("main function is emitted")
            .split("\n}\n")
            .next()
            .expect("main function has a closing brace");
        let lines = main.lines().collect::<Vec<_>>();
        let error_indices = lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                (line.contains("call.error") && line.trim_end().ends_with(':')).then_some(index)
            })
            .collect::<Vec<_>>();
        assert_eq!(error_indices.len(), 5, "{main}");
        for error_index in error_indices {
            let error_block = lines[error_index + 1..]
                .iter()
                .take_while(|line| line.starts_with("  "))
                .copied()
                .collect::<Vec<_>>();
            let drop_index = error_block
                .iter()
                .position(|line| line.contains("call void @ashe_drop_0(ptr"))
                .expect("earlier owned array is released on the error path");
            let catch_index = error_block
                .iter()
                .position(|line| line.contains("store ptr"))
                .expect("error is transferred to catch after cleanup");
            assert!(drop_index < catch_index);
        }
    }

    #[test]
    fn array_storage_header_tracks_references_and_capacity() {
        let array_type = Type::Array(Box::new(Type::Int));
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Binding {
                    name: "values".to_owned(),
                    mutable: false,
                    type_: array_type.clone(),
                    value: Expression {
                        kind: ExpressionKind::ArrayLiteral(vec![Expression {
                            kind: ExpressionKind::IntegerLiteral("42".to_owned()),
                            type_: Type::Int,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        }]),
                        type_: array_type,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    },
                    span: span(),
                }],
                span: span(),
            }],
        };

        let llvm = emit(&program).expect("array program emits");
        assert!(llvm.contains("define internal void @ashe_array_retain(ptr %data)"));
        assert!(llvm.contains(
            "define internal void @ashe_array_release(ptr %data, i64 %length, i64 %stride, ptr %drop_element)"
        ));
        assert!(llvm.contains("getelementptr i64, ptr null, i64 1"));
        assert!(llvm.contains("@llvm.umul.with.overflow.i64(i64 1, i64 "));
        assert!(llvm.contains("@llvm.uadd.with.overflow.i64(i64 "));
        assert!(llvm.contains("icmp ugt i64 "));
        assert!(llvm.contains("array.literal.size.multiplication.overflow"));
        assert!(llvm.contains("array.literal.size.header.overflow"));
        let header = llvm
            .lines()
            .find_map(|line| {
                let (result, instruction) = line.split_once(" = call ptr @malloc(i64 ")?;
                let result = result.trim();
                let is_array_header = llvm.contains(&format!("store i64 1, ptr {result}"))
                    && llvm.contains(&format!("getelementptr i8, ptr {result}, i64 8"));
                (instruction.starts_with('%') && instruction.ends_with(')') && is_array_header)
                    .then(|| result.to_owned())
            })
            .expect("array allocation has a header pointer");
        assert!(llvm.contains(&format!("store i64 1, ptr {header}")));
        assert!(llvm.contains(&format!("getelementptr i8, ptr {header}, i64 8")));
        assert!(llvm.contains(&format!("getelementptr i8, ptr {header}, i64 16")));
        assert!(llvm.contains(&format!("call void @ashe_track_allocation(ptr {header})")));
    }

    #[test]
    fn rejects_array_elements_larger_than_the_target_pointer_range() {
        let mut structs = Vec::new();
        let mut element_type = Type::Int;
        for index in 0..160 {
            let name = format!("Huge{index}");
            structs.push(Struct {
                name: name.clone(),
                fields: if index == 0 {
                    vec![
                        StructField {
                            name: "left".to_owned(),
                            type_: Type::Int,
                        },
                        StructField {
                            name: "right".to_owned(),
                            type_: Type::Int,
                        },
                    ]
                } else {
                    vec![
                        StructField {
                            name: "left".to_owned(),
                            type_: element_type.clone(),
                        },
                        StructField {
                            name: "right".to_owned(),
                            type_: element_type,
                        },
                    ]
                },
            });
            element_type = Type::Struct(name);
        }
        let mut module = super::ModuleEmitter {
            structs: structs
                .into_iter()
                .map(|structure| (structure.name.clone(), structure))
                .collect(),
            ..super::ModuleEmitter::default()
        };
        let array_type = Type::Array(Box::new(element_type.clone()));
        let elements = vec![Expression {
            kind: ExpressionKind::Identifier("value".to_owned()),
            type_: element_type.clone(),
            ownership: ValueOwnership::Borrowed,
            span: span(),
        }];
        let expression = Expression {
            kind: ExpressionKind::ArrayLiteral(elements.clone()),
            type_: array_type,
            ownership: ValueOwnership::Owned,
            span: span(),
        };
        let function = Function {
            name: "make_array".to_owned(),
            parameters: vec![],
            return_type: Type::Unit,
            throws_type: None,
            body: vec![],
            span: span(),
        };
        let mut emitter = super::FunctionEmitter::new(&function, &mut module, None);
        let result = emitter.array_literal(&expression, &elements);

        assert_eq!(result.operand, "zeroinitializer");
        assert!(emitter.output.is_empty());
        assert!(matches!(
            emitter.module.errors.as_slice(),
            [CodegenError {
                kind: CodegenErrorKind::TypeLayoutTooLarge(Type::Struct(name)),
                ..
            }] if name == "Huge159"
        ));
    }

    #[test]
    fn emits_bounds_traps_and_drops_owned_values_after_return_evaluation() {
        let array_type = Type::Array(Box::new(Type::Int));
        let values = DropBinding {
            name: "values".to_owned(),
            type_: array_type.clone(),
            span: span(),
            path: Vec::new(),
        };
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![
                Function {
                    name: "read".to_owned(),
                    parameters: vec![],
                    return_type: Type::Int,
                    throws_type: Some(Type::BoundsError),
                    body: vec![
                        Statement::Binding {
                            name: "values".to_owned(),
                            mutable: false,
                            type_: array_type.clone(),
                            value: Expression {
                                kind: ExpressionKind::ArrayLiteral(vec![Expression {
                                    kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                                    type_: Type::Int,
                                    ownership: ValueOwnership::Owned,
                                    span: span(),
                                }]),
                                type_: array_type,
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            },
                            span: span(),
                        },
                        Statement::Return {
                            value: Some(Expression {
                                kind: ExpressionKind::Try {
                                    expression: Box::new(Expression {
                                        kind: ExpressionKind::Subscript {
                                            target: Box::new(Expression {
                                                kind: ExpressionKind::Identifier(
                                                    "values".to_owned(),
                                                ),
                                                type_: Type::Array(Box::new(Type::Int)),
                                                ownership: ValueOwnership::Borrowed,
                                                span: span(),
                                            }),
                                            index: Box::new(Expression {
                                                kind: ExpressionKind::IntegerLiteral(
                                                    "2".to_owned(),
                                                ),
                                                type_: Type::Int,
                                                ownership: ValueOwnership::Owned,
                                                span: span(),
                                            }),
                                        },
                                        type_: Type::Int,
                                        ownership: ValueOwnership::Owned,
                                        span: span(),
                                    }),
                                    error_drops: vec![values.clone()],
                                },
                                type_: Type::Int,
                                ownership: ValueOwnership::Owned,
                                span: span(),
                            }),
                            drops: vec![values],
                            span: span(),
                        },
                    ],
                    span: span(),
                },
                Function {
                    name: "main".to_owned(),
                    parameters: vec![],
                    return_type: Type::Unit,
                    throws_type: None,
                    body: vec![],
                    span: span(),
                },
            ],
        };

        let llvm = emit(&program).expect("valid module emits");
        let read_function = llvm
            .split("define { i1, ptr, i64 } @ashe_read()")
            .nth(1)
            .expect("read function is emitted")
            .split("\n}\n")
            .next()
            .expect("read function has a closing brace");
        assert_eq!(
            read_function.matches("call void @ashe_drop_0(ptr").count(),
            1
        );
        let bounds_error = read_function
            .find("bounds.error")
            .expect("subscript has a trap block");
        let trap = read_function
            .find("call void @llvm.trap()")
            .expect("invalid subscripts trap in every build profile");
        let cleanup = read_function
            .find("call void @ashe_drop_0(ptr")
            .expect("return path drops the local array");
        assert!(bounds_error < trap);
        assert!(cleanup > trap);
    }

    #[test]
    fn emits_function_and_statement_source_locations() {
        let source = "fn main() {\n  const value = 1\n}";
        let statement_span = Span { start: 14, end: 29 };
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::Binding {
                    name: "value".to_owned(),
                    mutable: false,
                    type_: Type::Int,
                    value: Expression {
                        kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                        type_: Type::Int,
                        ownership: ValueOwnership::Owned,
                        span: statement_span,
                    },
                    span: statement_span,
                }],
                span: Span {
                    start: 0,
                    end: source.len(),
                },
            }],
        };

        let llvm = emit_with_debug_info(&program, "main.ashe", "/project", source, false)
            .expect("debug module should emit");
        assert!(llvm.contains("!DICompileUnit(language: 32768"));
        assert!(llvm.contains("producer: \"Ashe compiler\", isOptimized: false"));
        assert!(llvm.contains("!DIFile(filename: \"main.ashe\", directory: \"/project\")"));
        assert!(llvm.contains("distinct !DISubprogram(name: \"main\""));
        assert!(llvm.contains("!DILocation(line: 2, column: 3, scope: !6)"));
        assert!(llvm.contains("store i64 1, ptr %v0, !dbg !8"));

        let optimized_llvm = emit_with_debug_info(&program, "main.ashe", "/project", source, true)
            .expect("optimized debug module should emit");
        assert!(optimized_llvm.contains("producer: \"Ashe compiler\", isOptimized: true"));
    }

    #[test]
    fn hoists_loop_body_slots_into_the_function_entry_block() {
        let program = Program {
            enums: vec![],
            structs: vec![],
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::While {
                    condition: Expression {
                        kind: ExpressionKind::BooleanLiteral(true),
                        type_: Type::Bool,
                        ownership: ValueOwnership::Owned,
                        span: span(),
                    },
                    body: vec![Statement::Binding {
                        name: "iterationValue".to_owned(),
                        mutable: false,
                        type_: Type::Int,
                        value: Expression {
                            kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                            type_: Type::Int,
                            ownership: ValueOwnership::Owned,
                            span: span(),
                        },
                        span: span(),
                    }],
                    span: span(),
                }],
                span: span(),
            }],
        };
        let llvm = emit(&program).expect("valid loop emits");
        let entry_alloca = llvm.find("entry:\n  %v0 = alloca i64").unwrap();
        let loop_body = llvm.find("while.body.1:").unwrap();
        assert!(entry_alloca < loop_body);
        assert!(llvm[loop_body..].contains("store i64 1, ptr %v0"));
    }
}
