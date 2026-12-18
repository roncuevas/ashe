//! LLVM declarations and C ABI export wrappers.

use std::fmt::Write as _;

use ashe_ir::{ExportedFunction, ForeignFunction, Function, Program, Type};

use super::llvm_type;

pub(super) fn append_foreign_declarations(output: &mut String, functions: &[ForeignFunction]) {
    for function in functions {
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
            output.push_str(&export_wrapper(function, export, program.library_mode));
            output.push('\n');
        }
    }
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
