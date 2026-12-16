use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

mod emit;
mod native;

use crate::{
    BuildProfile, TemporaryPath, create_staged_output, debug_bundle_path, diagnostics,
    promote_compiled_output, temporary_path,
};

pub(super) fn check_file(path: &Path, json_diagnostics: bool) -> ExitCode {
    if emit::emit_source(path, "check", json_diagnostics, BuildProfile::Debug).is_none() {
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
    let Some(llvm_ir) = emit::emit_source(path, command, json_diagnostics, profile) else {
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
    if let Err(error) =
        native::compile_native(&llvm_file, &staged_output, &staging_directory, profile)
    {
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
