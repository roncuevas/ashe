//! LLVM declarations and C ABI export wrappers.

use std::fmt::Write as _;

use ashe_ir::{ExportedFunction, ForeignAbi, ForeignFunction, Function, Program, Type};

use super::llvm_type;

pub(super) fn append_foreign_declarations(output: &mut String, functions: &[ForeignFunction]) {
    for function in functions {
        if function.abi == ForeignAbi::AsheString {
            let _ = writeln!(
                output,
                "declare i32 @{}(ptr, i64, ptr, ptr)",
                function.symbol
            );
            let _ = writeln!(
                output,
                "declare void @{}_release(ptr, i64)",
                function.symbol
            );
            continue;
        }
        if function.abi == ForeignAbi::RustScalarStatus {
            let mut parameters = function
                .parameters
                .iter()
                .filter_map(|parameter| llvm_type(&parameter.type_))
                .collect::<Vec<_>>();
            if function.return_type != Type::Unit {
                parameters.push("ptr".to_owned());
            }
            let _ = writeln!(
                output,
                "declare i32 @{}({})",
                function.symbol,
                parameters.join(", ")
            );
            continue;
        }
        let parameters = function
            .parameters
            .iter()
            .filter_map(|parameter| llvm_type(&parameter.type_))
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = llvm_type(&function.return_type).unwrap_or_else(|| "void".to_owned());
        let _ = writeln!(
            output,
            "declare {return_type} @{}({parameters})",
            function.symbol
        );
    }
}

pub(super) fn append_export_wrappers(output: &mut String, program: &Program) {
    for export in &program.exported_functions {
        if let Some(function) = program
            .functions
            .iter()
            .find(|function| function.name == export.function)
        {
            if function.return_type == Type::String {
                output.push_str(&string_export_wrapper(
                    function,
                    export,
                    program.library_mode,
                ));
            } else {
                output.push_str(&export_wrapper(function, export, program.library_mode));
            }
            output.push('\n');
        }
    }
}

pub(super) fn uses_string_bridge(program: &Program) -> bool {
    program
        .foreign_functions
        .iter()
        .any(|foreign| foreign.abi == ForeignAbi::AsheString)
        || program.exported_functions.iter().any(|export| {
            program
                .functions
                .iter()
                .find(|function| function.name == export.function)
                .is_some_and(|function| {
                    function.return_type == Type::String
                        || function
                            .parameters
                            .iter()
                            .any(|parameter| parameter.type_ == Type::String)
                })
        })
}

pub(super) fn symbol_conflict(program: &Program) -> Option<super::CodegenError> {
    let string_bridge = uses_string_bridge(program);
    const RUNTIME_SYMBOLS: &[&str] = &[
        "abort",
        "ashe_array_release",
        "ashe_array_retain",
        "ashe_char_string",
        "ashe_make_string",
        "ashe_print_char",
        "ashe_print_string",
        "ashe_string_data",
        "ashe_string_length",
        "ashe_string_release",
        "ashe_string_retain",
        "ashe_utf8_next",
        "ashe_wrap_c_string",
        "ashe_write_string",
        "asprintf",
        "fclose",
        "fflush",
        "ferror",
        "free",
        "memcmp",
        "memcpy",
        "malloc",
        "open_memstream",
        "printf",
        "putchar",
        "stdout",
        "strlen",
        "fwrite",
    ];
    for export in &program.exported_functions {
        let function = program
            .functions
            .iter()
            .find(|function| function.name == export.function)?;
        let is_string_export = function.return_type == Type::String;
        let release_symbol = format!("{}_release", export.symbol);
        let generated_symbols = if is_string_export {
            vec![export.symbol.as_str(), release_symbol.as_str()]
        } else {
            vec![export.symbol.as_str()]
        };
        for symbol in generated_symbols {
            if (string_bridge && RUNTIME_SYMBOLS.contains(&symbol))
                || program
                    .foreign_functions
                    .iter()
                    .any(|function| function.symbol == symbol)
                || program
                    .functions
                    .iter()
                    .any(|item| format!("ashe_impl_{}", item.name) == symbol)
            {
                return Some(super::CodegenError {
                    kind: super::CodegenErrorKind::FfiSymbolConflict(symbol.to_owned()),
                    span: function.span,
                });
            }
        }
    }
    for adapter in program.foreign_functions.iter().filter(|function| {
        matches!(
            function.abi,
            ForeignAbi::AsheString | ForeignAbi::RustScalarStatus
        )
    }) {
        let release_symbol = format!("{}_release", adapter.symbol);
        let symbols = if adapter.abi == ForeignAbi::AsheString {
            vec![adapter.symbol.as_str(), release_symbol.as_str()]
        } else {
            vec![adapter.symbol.as_str()]
        };
        for symbol in symbols {
            if (string_bridge && RUNTIME_SYMBOLS.contains(&symbol))
                || program.foreign_functions.iter().any(|function| {
                    function.name != adapter.name
                        && (function.symbol == symbol
                            || (function.abi == ForeignAbi::AsheString
                                && format!("{}_release", function.symbol) == symbol))
                })
                || program.exported_functions.iter().any(|export| {
                    export.symbol == symbol
                        || (program
                            .functions
                            .iter()
                            .find(|function| function.name == export.function)
                            .is_some_and(|function| function.return_type == Type::String)
                            && format!("{}_release", export.symbol) == symbol)
                })
                || program.functions.iter().any(|function| {
                    format!("ashe_impl_{}", function.name) == symbol
                        || format!("ashe_{}", function.name) == symbol
                })
            {
                return Some(super::CodegenError {
                    kind: super::CodegenErrorKind::FfiSymbolConflict(symbol.to_owned()),
                    span: adapter.span,
                });
            }
        }
    }
    None
}

fn export_wrapper(function: &Function, export: &ExportedFunction, library_mode: bool) -> String {
    let parameters = function
        .parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            format!(
                "{} %arg{index}",
                llvm_type(&parameter.type_).expect("validated C export parameter type")
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let arguments = function
        .parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            format!(
                "{} %arg{index}",
                llvm_type(&parameter.type_).expect("validated C export parameter type")
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let return_type = llvm_type(&function.return_type).expect("validated C export result type");
    let implementation = if library_mode {
        format!("@ashe_impl_{}", function.name)
    } else {
        format!("@ashe_{}", function.name)
    };
    if function.return_type == Type::Unit {
        format!(
            "define dso_local void @{}({parameters}) {{\nentry:\n  call void {implementation}({arguments})\n  ret void\n}}\n",
            export.symbol
        )
    } else {
        format!(
            "define dso_local {return_type} @{}({parameters}) {{\nentry:\n  %result = call {return_type} {implementation}({arguments})\n  ret {return_type} %result\n}}\n",
            export.symbol
        )
    }
}

fn string_export_wrapper(
    function: &Function,
    export: &ExportedFunction,
    library_mode: bool,
) -> String {
    let implementation = if library_mode {
        format!("@ashe_impl_{}", function.name)
    } else {
        format!("@ashe_{}", function.name)
    };
    let release_symbol = format!("{}_release", export.symbol);
    format!(
        r#"define dso_local i32 @{symbol}(ptr %input_data, i64 %input_length, ptr %output_data_slot, ptr %output_length_slot) {{
entry:
  %output.data.null = icmp eq ptr %output_data_slot, null
  %output.length.null = icmp eq ptr %output_length_slot, null
  br i1 %output.data.null, label %output.data.missing, label %output.data.present
output.data.missing:
  br i1 %output.length.null, label %invalid.output.slots, label %clear.output.length
clear.output.length:
  store i64 0, ptr %output_length_slot
  ret i32 1
output.data.present:
  br i1 %output.length.null, label %clear.output.data, label %initialize.output
clear.output.data:
  store ptr null, ptr %output_data_slot
  ret i32 1
invalid.output.slots:
  ret i32 1
initialize.output:
  store ptr null, ptr %output_data_slot
  store i64 0, ptr %output_length_slot
  %input.is.null = icmp eq ptr %input_data, null
  %input.length.nonzero = icmp ne i64 %input_length, 0
  %input.null.with.length = and i1 %input.is.null, %input.length.nonzero
  br i1 %input.null.with.length, label %invalid.input, label %check.length
invalid.input:
  ret i32 1
check.length:
  %length.too.large = icmp ugt i64 %input_length, 9223372036854775807
  br i1 %length.too.large, label %length.out.of.range, label %validate.utf8
length.out.of.range:
  ret i32 3
validate.utf8:
  %utf8.valid = call i1 @__ashe_ffi_utf8_validate(ptr %input_data, i64 %input_length)
  br i1 %utf8.valid, label %allocate.input, label %invalid.utf8
invalid.utf8:
  ret i32 2
allocate.input:
  %input.empty = icmp eq i64 %input_length, 0
  %input.allocation.size = select i1 %input.empty, i64 1, i64 %input_length
  %input.copy = call ptr @malloc(i64 %input.allocation.size)
  %input.allocation.failed = icmp eq ptr %input.copy, null
  br i1 %input.allocation.failed, label %input.allocation.failure, label %copy.input.condition
input.allocation.failure:
  call void @abort()
  unreachable
copy.input.condition:
  br i1 %input.empty, label %input.empty.bytes, label %copy.input
copy.input:
  %input.copy.result = call ptr @memcpy(ptr %input.copy, ptr %input_data, i64 %input_length)
  br label %make.input.string
input.empty.bytes:
  br label %make.input.string
make.input.string:
  %owned.input.data = phi ptr [ %input.copy, %copy.input ], [ %input.copy, %input.empty.bytes ]
  %owned.input = call ptr @ashe_make_string(ptr %owned.input.data, i64 %input_length)
  %result = call ptr {implementation}(ptr %owned.input)
  call void @ashe_string_release(ptr %owned.input)
  %result.length = call i64 @ashe_string_length(ptr %result)
  %result.empty = icmp eq i64 %result.length, 0
  br i1 %result.empty, label %empty.result, label %allocate.result
empty.result:
  call void @ashe_string_release(ptr %result)
  ret i32 0
allocate.result:
  %result.data = call ptr @malloc(i64 %result.length)
  %result.allocation.failed = icmp eq ptr %result.data, null
  br i1 %result.allocation.failed, label %result.allocation.failure, label %copy.result
result.allocation.failure:
  call void @ashe_string_release(ptr %result)
  call void @abort()
  unreachable
copy.result:
  %result.source = call ptr @ashe_string_data(ptr %result)
  %result.copy = call ptr @memcpy(ptr %result.data, ptr %result.source, i64 %result.length)
  store ptr %result.data, ptr %output_data_slot
  store i64 %result.length, ptr %output_length_slot
  call void @ashe_string_release(ptr %result)
  ret i32 0
}}

define dso_local void @{release_symbol}(ptr %data, i64 %length) {{
entry:
  %data.is.null = icmp eq ptr %data, null
  %length.is.zero = icmp eq i64 %length, 0
  %is.canonical.empty = and i1 %data.is.null, %length.is.zero
  br i1 %is.canonical.empty, label %done, label %validate.release
validate.release:
  %length.nonzero = icmp ne i64 %length, 0
  %data.not.null = xor i1 %data.is.null, true
  %invalid.null = and i1 %data.is.null, %length.nonzero
  %invalid.length = and i1 %data.not.null, %length.is.zero
  %invalid = or i1 %invalid.null, %invalid.length
  br i1 %invalid, label %invalid.release, label %release
invalid.release:
  call void @abort()
  unreachable
release:
  call void @free(ptr %data)
  br label %done
done:
  ret void
}}
"#,
        symbol = export.symbol,
    )
}
