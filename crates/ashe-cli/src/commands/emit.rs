use std::path::Path;

use ashe_codegen_llvm::{emit, emit_with_debug_info};
use ashe_ir::{Type, lower};
use ashe_parser::parse;
use ashe_semantics::{analyze, analyze_library};

use crate::{BuildProfile, diagnostics, location, profile, read_source};

pub(super) struct EmittedModule {
    pub(super) llvm_ir: String,
    pub(super) foreign_libraries: Vec<String>,
    pub(super) exported_symbols: Vec<String>,
    pub(super) c_module_exports: Option<Vec<super::c_module::ExportSignature>>,
}

pub(super) fn emit_source(
    path: &Path,
    command: &str,
    json_diagnostics: bool,
    profile: BuildProfile,
    locked: bool,
    library_mode: bool,
    emit_c_module: bool,
) -> Option<EmittedModule> {
    let read_started = profile::start();
    let parse_started = profile::start();
    let (source, ast, source_files) =
        match crate::module_loader::load_for_source(path, command, json_diagnostics, locked) {
            Ok(Some(resolved)) => (resolved.source, resolved.program, Some(resolved.files)),
            Err(()) => {
                profile::record("source_read", read_started);
                return None;
            }
            Ok(None) => {
                let source = match read_source(path) {
                    Ok(source) => source,
                    Err(error) => {
                        profile::record("source_read", read_started);
                        crate::report_source_error(path, &error, command, json_diagnostics);
                        return None;
                    }
                };
                let ast = match parse(&source) {
                    Ok(program) => program,
                    Err(error) => {
                        profile::record("source_read", read_started);
                        profile::record("frontend_total", parse_started);
                        crate::report_frontend_error(path, &error, command, json_diagnostics);
                        return None;
                    }
                };
                if !ast.imports.is_empty() {
                    profile::record("source_read", read_started);
                    crate::report_external_error(
                        path,
                        command,
                        json_diagnostics,
                        "module.import_requires_sources_root",
                        "imports require the source file to be inside a `Sources/` module tree"
                            .to_owned(),
                    );
                    return None;
                }
                (source, ast, None)
            }
        };
    profile::record("source_read", read_started);
    profile::record("frontend_total", parse_started);

    let semantic_started = profile::start();
    let analysis_result = if library_mode {
        analyze_library(&source, &ast)
    } else {
        analyze(&source, &ast)
    };
    let analysis = match analysis_result {
        Ok(analysis) => analysis,
        Err(errors) => {
            profile::record("semantic", semantic_started);
            if let Some(files) = &source_files {
                report_diagnostics(
                    command,
                    json_diagnostics,
                    crate::diagnostics::semantics_from_files(&errors, files),
                );
            } else {
                crate::report_semantic_errors(path, &errors, command, json_diagnostics);
            }
            return None;
        }
    };
    profile::record("semantic", semantic_started);

    let lowering_started = profile::start();
    let ir = match lower(&ast, &analysis) {
        Ok(ir) => ir,
        Err(errors) => {
            profile::record("ir_lowering", lowering_started);
            if let Some(files) = &source_files {
                report_diagnostics(
                    command,
                    json_diagnostics,
                    diagnostics::lowering_from_files(&errors, files),
                );
            } else if json_diagnostics {
                crate::report_json(command, diagnostics::lowering(path, &source, &errors));
            } else {
                for error in errors {
                    eprintln!(
                        "{}:{}: IR lowering error: {:?}",
                        path.display(),
                        location(&source, error.span.start),
                        error.kind
                    );
                }
            }
            return None;
        }
    };
    profile::record("ir_lowering", lowering_started);
    let c_module_exports = if emit_c_module {
        match super::c_module::signatures_from_ir(&ir) {
            Ok(exports) => Some(exports),
            Err(error) => {
                crate::report_external_error(
                    path,
                    command,
                    json_diagnostics,
                    error.code,
                    error.message,
                );
                return None;
            }
        }
    } else {
        None
    };
    let llvm_started = profile::start();
    // `check` validates code generation but discards the module, so source-level
    // DWARF metadata only adds work and output size there. Builds retain it.
    let emitted = if command == "check" || source_files.is_some() {
        emit(&ir)
    } else {
        let filename = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        let directory = path
            .parent()
            .map_or_else(String::new, |parent| parent.to_string_lossy().into_owned());
        emit_with_debug_info(
            &ir,
            &filename,
            &directory,
            &source,
            matches!(profile, BuildProfile::Release),
        )
    };
    let llvm_ir = match emitted {
        Ok(llvm_ir) => llvm_ir,
        Err(errors) => {
            profile::record("llvm_emission", llvm_started);
            if let Some(files) = &source_files {
                report_diagnostics(
                    command,
                    json_diagnostics,
                    diagnostics::codegen_from_files(&errors, files),
                );
            } else if json_diagnostics {
                crate::report_json(command, diagnostics::codegen(path, &source, &errors));
            } else {
                for error in errors {
                    eprintln!(
                        "{}:{}: code generation error: {:?}",
                        path.display(),
                        location(&source, error.span.start),
                        error.kind
                    );
                }
            }
            return None;
        }
    };
    profile::record("llvm_emission", llvm_started);
    let foreign_libraries = ir
        .foreign_functions
        .iter()
        .map(|function| function.library.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut exported_symbols = Vec::new();
    for export in &ir.exported_functions {
        exported_symbols.push(export.symbol.clone());
        if ir
            .functions
            .iter()
            .find(|function| function.name == export.function)
            .is_some_and(|function| function.return_type == Type::String)
        {
            exported_symbols.push(format!("{}_release", export.symbol));
        }
    }
    Some(EmittedModule {
        llvm_ir,
        foreign_libraries,
        exported_symbols,
        c_module_exports,
    })
}

fn report_diagnostics(
    command: &str,
    json_diagnostics: bool,
    diagnostics: Vec<diagnostics::Diagnostic>,
) {
    if json_diagnostics {
        crate::report_json(command, diagnostics);
    } else {
        for diagnostic in diagnostics {
            let location = diagnostic
                .location
                .map_or_else(String::new, |(line, column)| format!(":{line}:{column}"));
            eprintln!("{}{}: {}", diagnostic.file, location, diagnostic.message);
        }
    }
}
