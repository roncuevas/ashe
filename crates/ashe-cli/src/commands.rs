use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

mod c_module;
mod emit;
#[cfg(test)]
mod ffi_allocation_failure;
mod native;
mod string_adapter;

#[cfg(test)]
pub(super) fn asan_options() -> &'static str {
    if cfg!(target_os = "macos") {
        "halt_on_error=1"
    } else {
        "detect_leaks=1:halt_on_error=1"
    }
}

use crate::{
    BuildProfile, TemporaryPath, create_staged_output, debug_bundle_path, diagnostics, profile,
    promote_compiled_output, temporary_path,
};

struct BuildSettings<'a> {
    command: &'a str,
    json_diagnostics: bool,
    profile: BuildProfile,
    locked: bool,
    library_mode: bool,
    c_module_directory: Option<&'a Path>,
    c_module_name: Option<&'a str>,
}

pub(super) fn check_file(path: &Path, json_diagnostics: bool, locked: bool) -> ExitCode {
    if emit::emit_source(
        path,
        "check",
        json_diagnostics,
        BuildProfile::Debug,
        locked,
        false,
        false,
    )
    .is_none()
    {
        return ExitCode::FAILURE;
    }

    if !json_diagnostics {
        println!("Checked {}", path.display());
    }
    ExitCode::SUCCESS
}

pub(super) fn run_file(
    path: &Path,
    json_diagnostics: bool,
    profile: BuildProfile,
    locked: bool,
) -> ExitCode {
    let output = temporary_path("ashe-run", "");
    let cleanup = TemporaryPath(output.clone());
    let cleanup_debug_info = TemporaryPath(debug_bundle_path(&output));
    if !build_file_inner(
        path,
        &output,
        BuildSettings {
            command: "run",
            json_diagnostics,
            profile,
            locked,
            library_mode: false,
            c_module_directory: None,
            c_module_name: None,
        },
    ) {
        return ExitCode::FAILURE;
    }
    let execution_started = profile::start();
    let execution = match Command::new(&output).status() {
        Ok(status) => status,
        Err(error) => {
            profile::record("executable_run", execution_started);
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
    profile::record("executable_run", execution_started);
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
    locked: bool,
    library_mode: bool,
    c_module_directory: Option<&Path>,
) -> ExitCode {
    let c_module_name = if let Some(directory) = c_module_directory {
        match c_module::validate_output_paths(directory, output) {
            Ok(name) => Some(name.to_owned()),
            Err(error) => {
                crate::report_external_error(
                    path,
                    "build",
                    json_diagnostics,
                    error.code,
                    error.message,
                );
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    let success = build_file_inner(
        path,
        output,
        BuildSettings {
            command: "build",
            json_diagnostics,
            profile,
            locked,
            library_mode,
            c_module_directory,
            c_module_name: c_module_name.as_deref(),
        },
    );
    if success && !json_diagnostics {
        println!("Built {}", output.display());
    }
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_file_inner(path: &Path, output: &Path, settings: BuildSettings<'_>) -> bool {
    let Some(emitted) = emit::emit_source(
        path,
        settings.command,
        settings.json_diagnostics,
        settings.profile,
        settings.locked,
        settings.library_mode,
        settings.c_module_directory.is_some(),
    ) else {
        return false;
    };
    let uses_http_runtime = emitted.llvm_ir.contains("@ashe_http_");

    let llvm_file = temporary_path("ashe", ".ll");
    let _cleanup_llvm = TemporaryPath(llvm_file.clone());
    let write_ir_started = profile::start();
    if let Err(error) = fs::write(&llvm_file, emitted.llvm_ir) {
        profile::record("llvm_file_write", write_ir_started);
        crate::report_external_error(
            path,
            settings.command,
            settings.json_diagnostics,
            "io.write_temporary_ir",
            format!("error writing temporary LLVM IR: {error}"),
        );
        return false;
    }
    profile::record("llvm_file_write", write_ir_started);

    let staging_started = profile::start();
    let (staged_output, staging_directory) = match create_staged_output(output) {
        Ok(paths) => paths,
        Err(error) => {
            profile::record("output_staging", staging_started);
            crate::report_external_error(
                path,
                settings.command,
                settings.json_diagnostics,
                "io.create_staging_directory",
                format!("error creating a temporary build directory: {error}"),
            );
            return false;
        }
    };
    profile::record("output_staging", staging_started);
    let _cleanup_staging_directory = TemporaryPath(staging_directory.clone());
    let _cleanup_output = TemporaryPath(staged_output.clone());
    let _cleanup_debug_info = TemporaryPath(debug_bundle_path(&staged_output));
    let native_compile_started = crate::profile::start();
    let native_compile = native::compile_native(
        &llvm_file,
        &staged_output,
        &staging_directory,
        native::NativeOutputSettings {
            profile: settings.profile,
            library_mode: settings.library_mode,
            uses_async_runtime: emitted.uses_async_runtime,
            uses_float64_text: emitted.uses_float64_text,
            uses_float32_text: emitted.uses_float32_text,
            uses_http_runtime,
            libraries: &emitted.foreign_libraries,
            exported_symbols: &emitted.exported_symbols,
        },
    );
    crate::profile::record("clang_compile_link", native_compile_started);
    if let Err(error) = native_compile {
        crate::report_external_error(
            path,
            settings.command,
            settings.json_diagnostics,
            error.code,
            error.message,
        );
        return false;
    }

    if let (Some(directory), Some(module_name)) =
        (settings.c_module_directory, settings.c_module_name)
    {
        let Some(exports) = emitted.c_module_exports.as_deref() else {
            crate::report_external_error(
                path,
                settings.command,
                settings.json_diagnostics,
                "ffi.c_module_metadata_missing",
                "validated C module export metadata was not produced".to_owned(),
            );
            return false;
        };
        if let Err(error) = c_module::write_module_directory(directory, module_name, exports) {
            crate::report_external_error(
                path,
                settings.command,
                settings.json_diagnostics,
                error.code,
                error.message,
            );
            return false;
        }
    }
    let promotion_started = crate::profile::start();
    if let Err(error) = promote_compiled_output(&staged_output, output) {
        crate::profile::record("artifact_promote", promotion_started);
        crate::report_external_error(
            path,
            settings.command,
            settings.json_diagnostics,
            "io.move_compiled_output",
            format!(
                "error moving compiled output to {}: {error}",
                output.display()
            ),
        );
        return false;
    }
    crate::profile::record("artifact_promote", promotion_started);
    true
}
