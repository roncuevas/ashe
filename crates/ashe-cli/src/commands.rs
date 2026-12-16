use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

use ashe_codegen_llvm::emit_with_debug_info;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;

use crate::{
    BuildProfile, TemporaryPath, create_staged_output, debug_bundle_path, diagnostics, location,
    promote_compiled_output, read_source, temporary_path,
};

pub(super) fn check_file(path: &Path, json_diagnostics: bool) -> ExitCode {
    if emit_source(path, "check", json_diagnostics, BuildProfile::Debug).is_none() {
        return ExitCode::FAILURE;
    }

    if !json_diagnostics {
        println!("Checked {}", path.display());
    }
    ExitCode::SUCCESS
}

pub(super) fn run_file(path: &Path, json_diagnostics: bool, profile: BuildProfile) -> ExitCode {
    let output = temporary_path("ashe-run", "");
    let cleanup = TemporaryPath(output.clone());
    let cleanup_debug_info = TemporaryPath(debug_bundle_path(&output));
    if !build_file_inner(path, &output, "run", json_diagnostics, profile) {
        return ExitCode::FAILURE;
    }
    let execution = match Command::new(&output).status() {
        Ok(status) => status,
        Err(error) => {
            if json_diagnostics {
                crate::report_json(
                    "run",
                    vec![diagnostics::external_error(
                        path,
                        "runtime.launch_failed",
                        format!("error running program: {error}"),
                    )],
                );
            } else {
                eprintln!("{}: error running program: {error}", path.display());
            }
            return ExitCode::FAILURE;
        }
    };
    drop(cleanup);
    drop(cleanup_debug_info);
    execution
        .code()
        .map_or(ExitCode::FAILURE, |code| ExitCode::from(code as u8))
}

pub(super) fn build_file(
    path: &Path,
    output: &Path,
    json_diagnostics: bool,
    profile: BuildProfile,
) -> ExitCode {
    let success = build_file_inner(path, output, "build", json_diagnostics, profile);
    if success && !json_diagnostics {
        println!("Built {}", output.display());
    }
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_file_inner(
    path: &Path,
    output: &Path,
    command: &str,
    json_diagnostics: bool,
    profile: BuildProfile,
) -> bool {
    let Some(llvm_ir) = emit_source(path, command, json_diagnostics, profile) else {
        return false;
    };

    let llvm_file = temporary_path("ashe", ".ll");
    let _cleanup_llvm = TemporaryPath(llvm_file.clone());
    if let Err(error) = fs::write(&llvm_file, llvm_ir) {
        crate::report_external_error(
            path,
            command,
            json_diagnostics,
            "io.write_temporary_ir",
            format!("error writing temporary LLVM IR: {error}"),
        );
        return false;
    }

    let (staged_output, staging_directory) = match create_staged_output(output) {
        Ok(paths) => paths,
        Err(error) => {
            crate::report_external_error(
                path,
                command,
                json_diagnostics,
                "io.create_staging_directory",
                format!("error creating a temporary build directory: {error}"),
            );
            return false;
        }
    };
    let _cleanup_staging_directory = TemporaryPath(staging_directory.clone());
    let _cleanup_output = TemporaryPath(staged_output.clone());
    let _cleanup_debug_info = TemporaryPath(debug_bundle_path(&staged_output));
    if let Err(error) = compile_native(&llvm_file, &staged_output, &staging_directory, profile) {
        crate::report_external_error(path, command, json_diagnostics, error.code, error.message);
        return false;
    }
    if let Err(error) = promote_compiled_output(&staged_output, output) {
        crate::report_external_error(
            path,
            command,
            json_diagnostics,
            "io.move_compiled_output",
            format!(
                "error moving compiled output to {}: {error}",
                output.display()
            ),
        );
        return false;
    }
    true
}

fn emit_source(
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

struct ToolFailure {
    code: &'static str,
    message: String,
}

fn compile_native(
    llvm_file: &Path,
    output: &Path,
    staging_directory: &Path,
    profile: BuildProfile,
) -> Result<(), ToolFailure> {
    if cfg!(target_os = "macos") {
        let mut object_name = output
            .file_name()
            .unwrap_or(OsStr::new("ashe-output"))
            .to_os_string();
        object_name.push(".o");
        let object_file = staging_directory.join(object_name);

        let mut compiler = Command::new("clang");
        compiler
            .arg("-g")
            .arg(profile.optimization_flag())
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg("-c")
            .arg(llvm_file)
            .arg("-o")
            .arg(&object_file);
        run_tool(&mut compiler, "clang", "compiling LLVM IR")?;

        let mut oso_prefix = staging_directory.as_os_str().to_os_string();
        oso_prefix.push(std::path::MAIN_SEPARATOR.to_string());
        let mut linker = Command::new("clang");
        linker
            .arg("-g")
            .arg(profile.optimization_flag())
            .arg("-Wl,-reproducible")
            .arg("-Xlinker")
            .arg("-oso_prefix")
            .arg("-Xlinker")
            .arg(oso_prefix)
            .arg(&object_file)
            .arg("-o")
            .arg(output);
        run_tool(&mut linker, "clang", "linking the native executable")?;

        let output_name = output.file_name().unwrap_or(OsStr::new("ashe-output"));
        let mut debug_bundle_name = output_name.to_os_string();
        debug_bundle_name.push(".dSYM");
        let mut dsymutil = Command::new("dsymutil");
        dsymutil
            .arg(output_name)
            .arg("-o")
            .arg(debug_bundle_name)
            .current_dir(staging_directory);
        run_tool(&mut dsymutil, "dsymutil", "generating the dSYM bundle")?;
    } else {
        let mut clang = Command::new("clang");
        clang
            .arg("-g")
            .arg(profile.optimization_flag())
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(llvm_file)
            .arg("-o")
            .arg(output);
        run_tool(
            &mut clang,
            "clang",
            "compiling and linking the native executable",
        )?;
    }
    Ok(())
}

fn run_tool(
    command: &mut Command,
    tool: &'static str,
    action: &'static str,
) -> Result<(), ToolFailure> {
    let output = command.output().map_err(|error| ToolFailure {
        code: tool_unavailable_code(tool),
        message: format!(
            "unable to start {tool} while {action}; ensure it is installed and on PATH: {error}"
        ),
    })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(ToolFailure {
            code: tool_failed_code(tool),
            message: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

fn tool_unavailable_code(tool: &str) -> &'static str {
    match tool {
        "clang" => "native.clang_unavailable",
        "dsymutil" => "native.dsymutil_unavailable",
        _ => "native.tool_unavailable",
    }
}

fn tool_failed_code(tool: &str) -> &'static str {
    match tool {
        "clang" => "native.clang_failed",
        "dsymutil" => "native.dsymutil_failed",
        _ => "native.tool_failed",
    }
}
