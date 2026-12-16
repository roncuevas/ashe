use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use crate::BuildProfile;

pub(super) struct ToolFailure {
    pub(super) code: &'static str,
    pub(super) message: String,
}

pub(super) fn compile_native(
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
