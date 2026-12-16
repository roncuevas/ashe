use std::path::Path;

use ashe_codegen_llvm::emit_with_debug_info;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;

use crate::{BuildProfile, diagnostics, location, read_source};

pub(super) fn emit_source(
    path: &Path,
    command: &str,
    json_diagnostics: bool,
    profile: BuildProfile,
) -> Option<String> {
    let source = match read_source(path) {
        Ok(source) => source,
        Err(error) => {
            crate::report_source_error(path, &error, command, json_diagnostics);
            return None;
        }
    };
    let ast = match parse(&source) {
        Ok(program) => program,
        Err(error) => {
            crate::report_frontend_error(path, &error, command, json_diagnostics);
            return None;
        }
    };
    let analysis = match analyze(&source, &ast) {
        Ok(analysis) => analysis,
        Err(errors) => {
            crate::report_semantic_errors(path, &errors, command, json_diagnostics);
            return None;
        }
    };
    let ir = match lower(&ast, &analysis) {
        Ok(ir) => ir,
        Err(errors) => {
            if json_diagnostics {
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
    let filename = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let directory = path
        .parent()
        .map_or_else(String::new, |parent| parent.to_string_lossy().into_owned());
    let llvm_ir = match emit_with_debug_info(
        &ir,
        &filename,
        &directory,
        &source,
        matches!(profile, BuildProfile::Release),
    ) {
        Ok(llvm_ir) => llvm_ir,
        Err(errors) => {
            if json_diagnostics {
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
    Some(llvm_ir)
}
