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
    library_mode: bool,
    libraries: &[String],
    exported_symbols: &[String],
) -> Result<(), ToolFailure> {
    if (!libraries.is_empty() || !exported_symbols.is_empty()) && !host_supports_scalar_ffi() {
        return Err(ToolFailure {
            code: "native.unsupported_ffi_target",
            message: format!(
                "the C scalar ABI is unsupported for target {}-{}; Stage A requires 64-bit macOS or Linux with 8-byte `int64_t` and `double` alignment",
                std::env::consts::ARCH,
                std::env::consts::OS
            ),
        });
    }
    if library_mode {
        return compile_library(
            llvm_file,
            output,
            staging_directory,
            profile,
            libraries,
            exported_symbols,
        );
    }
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
        append_libraries(&mut linker, libraries);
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
            .arg(output)
            // `-x ir` otherwise applies to absolute shared-library paths too,
            // making Clang parse Rust `.so` inputs as textual LLVM IR.
            .arg("-x")
            .arg("none");
        append_libraries(&mut clang, libraries);
        run_tool(
            &mut clang,
            "clang",
            "compiling and linking the native executable",
        )?;
    }
    Ok(())
}

fn host_supports_scalar_ffi() -> bool {
    cfg!(any(target_arch = "aarch64", target_arch = "x86_64"))
        && cfg!(any(target_os = "macos", target_os = "linux"))
        && std::mem::size_of::<i64>() == 8
        && std::mem::align_of::<i64>() == 8
        && std::mem::size_of::<f64>() == 8
        && std::mem::align_of::<f64>() == 8
}

fn compile_library(
    llvm_file: &Path,
    output: &Path,
    staging_directory: &Path,
    profile: BuildProfile,
    libraries: &[String],
    exported_symbols: &[String],
) -> Result<(), ToolFailure> {
    let export_file = staging_directory.join("ashe-exports.txt");
    let export_list = if cfg!(target_os = "macos") {
        exported_symbols
            .iter()
            .map(|symbol| format!("_{symbol}"))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        let globals = exported_symbols
            .iter()
            .map(|symbol| format!("    {symbol};"))
            .collect::<Vec<_>>()
            .join("\n");
        format!("{{\n  global:\n{globals}\n  local: *;\n}};\n")
    };
    std::fs::write(&export_file, export_list).map_err(|error| ToolFailure {
        code: "io.write_export_list",
        message: format!("unable to write C export allowlist: {error}"),
    })?;

    let object_file = staging_directory.join("ashe-library.o");
    let mut compiler = Command::new("clang");
    compiler
        .arg("-fPIC")
        .arg("-g")
        .arg(profile.optimization_flag())
        .arg("-Wno-override-module")
        .arg("-x")
        .arg("ir")
        .arg("-c")
        .arg(llvm_file)
        .arg("-o")
        .arg(&object_file);
    run_tool(
        &mut compiler,
        "clang",
        "compiling LLVM IR for a shared library",
    )?;

    let mut linker = Command::new("clang");
    linker.arg("-g").arg(profile.optimization_flag());
    if cfg!(target_os = "macos") {
        linker.arg("-dynamiclib");
    } else {
        linker.arg("-shared");
    }
    linker.arg(&object_file).arg("-o").arg(output);
    if cfg!(target_os = "macos") {
        linker.arg(format!(
            "-Wl,-exported_symbols_list,{}",
            export_file.display()
        ));
        if let Some(name) = output.file_name() {
            linker.arg(format!(
                "-Wl,-install_name,@rpath/{}",
                name.to_string_lossy()
            ));
        }
    } else {
        linker.arg(format!("-Wl,--version-script={}", export_file.display()));
    }
    append_libraries(&mut linker, libraries);
    run_tool(&mut linker, "clang", "building a shared library")
}

fn append_libraries(command: &mut Command, libraries: &[String]) {
    for library in libraries {
        if library.contains(std::path::MAIN_SEPARATOR)
            || library.ends_with(".a")
            || library.ends_with(".so")
            || library.ends_with(".dylib")
        {
            command.arg(library);
            if library.contains(std::path::MAIN_SEPARATOR)
                && let Some(parent) = Path::new(library).parent()
                && !parent.as_os_str().is_empty()
            {
                command.arg(format!("-Wl,-rpath,{}", parent.display()));
            }
        } else {
            command.arg(format!("-l{library}"));
        }
    }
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
