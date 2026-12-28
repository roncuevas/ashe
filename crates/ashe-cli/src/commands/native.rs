use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::BuildProfile;

const ASYNC_RUNTIME_C: &str = include_str!("io_runtime.c");
const IO_BRIDGE_ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libashe_io_bridge.a"));
const IO_BRIDGE_NATIVE_LIBS: &str = env!("ASHE_IO_BRIDGE_NATIVE_STATIC_LIBS");
const IO_HTTP_BRIDGE_ARCHIVE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/libashe_io_http_bridge.a"));
const IO_HTTP_BRIDGE_NATIVE_LIBS: &str = env!("ASHE_IO_HTTP_BRIDGE_NATIVE_STATIC_LIBS");

pub(super) struct ToolFailure {
    pub(super) code: &'static str,
    pub(super) message: String,
}

/// Private Ryu-backed float text support: a vendored digit core plus Ashe's
/// layout (docs/FLOAT64_TEXT_FORMAT.md). Each width is compiled only for
/// programs whose IR calls its runtime function. The layout file selects the
/// wrapper for the width defined before it.
const FLOAT64_TEXT_C: &str = concat!(
    include_str!("float_text/vendor/ryu/ryu_d2s.c"),
    "\n#define ASHE_FLOAT_TEXT_BINARY64 1\n",
    include_str!("float_text/ashe_float_text.c"),
);
const FLOAT32_TEXT_C: &str = concat!(
    include_str!("float_text/vendor/ryu/ryu_f2s.c"),
    "\n#define ASHE_FLOAT_TEXT_BINARY32 1\n",
    include_str!("float_text/ashe_float_text.c"),
);

pub(super) struct NativeOutputSettings<'a> {
    pub(super) profile: BuildProfile,
    pub(super) library_mode: bool,
    pub(super) uses_async_runtime: bool,
    pub(super) uses_http_runtime: bool,
    pub(super) uses_float64_text: bool,
    pub(super) uses_float32_text: bool,
    pub(super) libraries: &'a [String],
    pub(super) exported_symbols: &'a [String],
}

pub(super) fn compile_native(
    llvm_file: &Path,
    output: &Path,
    staging_directory: &Path,
    settings: NativeOutputSettings<'_>,
) -> Result<(), ToolFailure> {
    let NativeOutputSettings {
        profile,
        library_mode,
        uses_async_runtime,
        uses_http_runtime,
        uses_float64_text,
        uses_float32_text,
        libraries,
        exported_symbols,
    } = settings;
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
            NativeOutputSettings {
                profile,
                library_mode,
                uses_async_runtime,
                uses_http_runtime,
                libraries,
                uses_float64_text,
                uses_float32_text,
                exported_symbols,
            },
        );
    }
    let async_runtime_source = if uses_async_runtime {
        let path = staging_directory.join("ashe-io-runtime.c");
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| {
                use std::io::Write;
                file.write_all(ASYNC_RUNTIME_C.as_bytes())
            })
            .map_err(|error| ToolFailure {
                code: "io.write_async_runtime",
                message: format!("unable to stage async runtime source: {error}"),
            })?;
        Some(path)
    } else {
        None
    };
    let io_bridge_archive = if uses_async_runtime {
        Some(write_io_bridge_archive(
            staging_directory,
            uses_http_runtime,
        )?)
    } else {
        None
    };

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
        append_debug_prefix_map(&mut compiler, staging_directory);
        run_tool(&mut compiler, "clang", "compiling LLVM IR")?;

        let async_runtime_object = if let Some(source) = &async_runtime_source {
            let object = staging_directory.join("ashe-io-runtime.o");
            let mut compiler = Command::new("clang");
            compiler
                .arg("-g")
                .arg(profile.optimization_flag())
                .arg("-pthread")
                .arg("-c")
                .arg(source)
                .arg("-o")
                .arg(&object);
            append_debug_prefix_map(&mut compiler, staging_directory);
            run_tool(&mut compiler, "clang", "compiling async runtime support")?;
            Some(object)
        } else {
            None
        };

        let float_text_objects = stage_float_text_objects(
            staging_directory,
            profile,
            uses_float64_text,
            uses_float32_text,
        )?;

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
            .args(async_runtime_object.iter())
            .args(float_text_objects.iter());
        if uses_async_runtime {
            // Foreign static wrappers can introduce bridge references; GNU ld will not rescan an archive.
            append_libraries(&mut linker, libraries);
        }
        linker.args(io_bridge_archive.iter()).arg("-o").arg(output);
        if uses_async_runtime {
            linker.arg("-pthread");
            append_io_bridge_native_libs(&mut linker, uses_http_runtime);
        }
        if !uses_async_runtime {
            append_libraries(&mut linker, libraries);
        }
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
        let float_text_objects = stage_float_text_objects(
            staging_directory,
            profile,
            uses_float64_text,
            uses_float32_text,
        )?;
        let mut clang = Command::new("clang");
        clang
            .arg("-g")
            .arg(profile.optimization_flag())
            .args(float_text_objects.iter())
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(llvm_file)
            .args(async_runtime_source.iter().flat_map(|path| {
                [
                    std::ffi::OsStr::new("-x"),
                    std::ffi::OsStr::new("c"),
                    path.as_os_str(),
                ]
            }))
            .arg("-o")
            .arg(output)
            // Inputs listed after `-x ir` are parsed as IR, so the object above
            // must come first (a staged `.o` after `-x ir` fails on Linux).
            // `-x ir` otherwise applies to absolute shared-library paths too,
            // making Clang parse Rust `.so` inputs as textual LLVM IR.
            .arg("-x")
            .arg("none");
        if uses_async_runtime {
            // Resolve C wrapper references before GNU ld scans the Rust archive.
            append_libraries(&mut clang, libraries);
        }
        clang.args(io_bridge_archive.iter());
        append_debug_prefix_map(&mut clang, staging_directory);
        if uses_async_runtime {
            clang.arg("-pthread");
            append_io_bridge_native_libs(&mut clang, uses_http_runtime);
        }
        if !uses_async_runtime {
            append_libraries(&mut clang, libraries);
        }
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
    settings: NativeOutputSettings<'_>,
) -> Result<(), ToolFailure> {
    let NativeOutputSettings {
        profile,
        uses_async_runtime,
        uses_http_runtime,
        uses_float64_text,
        uses_float32_text,
        libraries,
        exported_symbols,
        ..
    } = settings;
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
    append_debug_prefix_map(&mut compiler, staging_directory);
    run_tool(
        &mut compiler,
        "clang",
        "compiling LLVM IR for a shared library",
    )?;

    let async_runtime_object = if uses_async_runtime {
        let source = staging_directory.join("ashe-io-runtime.c");
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&source)
            .and_then(|mut file| {
                use std::io::Write;
                file.write_all(ASYNC_RUNTIME_C.as_bytes())
            })
            .map_err(|error| ToolFailure {
                code: "io.write_async_runtime",
                message: format!("unable to stage async runtime source: {error}"),
            })?;
        let object = staging_directory.join("ashe-io-runtime.o");
        let mut compiler = Command::new("clang");
        compiler
            .arg("-fPIC")
            .arg(profile.optimization_flag())
            .arg("-pthread")
            .arg("-c")
            .arg(&source)
            .arg("-o")
            .arg(&object);
        append_debug_prefix_map(&mut compiler, staging_directory);
        run_tool(&mut compiler, "clang", "compiling async runtime support")?;
        Some(object)
    } else {
        None
    };
    let float_text_objects = stage_float_text_objects(
        staging_directory,
        profile,
        uses_float64_text,
        uses_float32_text,
    )?;
    let io_bridge_archive = if uses_async_runtime {
        Some(write_io_bridge_archive(
            staging_directory,
            uses_http_runtime,
        )?)
    } else {
        None
    };

    let mut linker = Command::new("clang");
    linker.arg("-g").arg(profile.optimization_flag());
    if cfg!(target_os = "macos") {
        linker.arg("-dynamiclib");
    } else {
        linker.arg("-shared");
    }
    linker
        .arg(&object_file)
        .args(async_runtime_object.iter())
        .args(float_text_objects.iter())
        .args(io_bridge_archive.iter())
        .arg("-o")
        .arg(output);
    if uses_async_runtime {
        linker.arg("-pthread");
        append_io_bridge_native_libs(&mut linker, uses_http_runtime);
    }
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

/// Stages the float text units the program calls. Each width is its own
/// translation unit, so a program never links the tables of a width it does not
/// print.
fn stage_float_text_objects(
    staging_directory: &Path,
    profile: BuildProfile,
    binary64: bool,
    binary32: bool,
) -> Result<Vec<PathBuf>, ToolFailure> {
    let mut objects = Vec::new();
    if binary64 {
        objects.push(stage_float_text_object(
            staging_directory,
            profile,
            ("ashe-float64-text", FLOAT64_TEXT_C, "Float64"),
        )?);
    }
    if binary32 {
        objects.push(stage_float_text_object(
            staging_directory,
            profile,
            ("ashe-float32-text", FLOAT32_TEXT_C, "Float32"),
        )?);
    }
    Ok(objects)
}

/// Stages one float text unit and compiles it with hidden visibility so its
/// symbols do not leave a shared library. `unit` is (file stem, source, label).
fn stage_float_text_object(
    staging_directory: &Path,
    profile: BuildProfile,
    unit: (&str, &str, &str),
) -> Result<PathBuf, ToolFailure> {
    let (stem, text, label) = unit;
    let source = staging_directory.join(format!("{stem}.c"));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&source)
        .and_then(|mut file| {
            use std::io::Write;
            file.write_all(text.as_bytes())
        })
        .map_err(|error| ToolFailure {
            code: "io.write_float_text",
            message: format!("unable to stage {label} text support: {error}"),
        })?;
    let object = staging_directory.join(format!("{stem}.o"));
    let mut compiler = Command::new("clang");
    compiler
        .arg("-fPIC")
        .arg("-g")
        .arg(profile.optimization_flag())
        .arg("-fvisibility=hidden")
        .arg("-c")
        .arg(&source)
        .arg("-o")
        .arg(&object);
    append_debug_prefix_map(&mut compiler, staging_directory);
    // The vendored Ryu `assert` expands `__FILE__`, which -fdebug-prefix-map
    // does not rewrite. Map the staging directory for macro expansion too.
    let mut file_map = std::ffi::OsString::from("-ffile-prefix-map=");
    file_map.push(staging_directory.as_os_str());
    file_map.push("=.");
    compiler.arg(file_map);
    run_tool(&mut compiler, "clang", "compiling float text support")?;
    Ok(object)
}

fn write_io_bridge_archive(
    staging_directory: &Path,
    uses_http_runtime: bool,
) -> Result<std::path::PathBuf, ToolFailure> {
    let (archive, name) = if uses_http_runtime {
        (IO_HTTP_BRIDGE_ARCHIVE, "libashe-io-http-bridge.a")
    } else {
        (IO_BRIDGE_ARCHIVE, "libashe-io-bridge.a")
    };
    let path = staging_directory.join(name);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut file| {
            use std::io::Write;
            file.write_all(archive)
        })
        .map_err(|error| ToolFailure {
            code: "io.write_async_bridge",
            message: format!("unable to stage the bundled Rust I/O bridge: {error}"),
        })?;
    Ok(path)
}

fn append_io_bridge_native_libs(command: &mut Command, uses_http_runtime: bool) {
    let native_libs = if uses_http_runtime {
        IO_HTTP_BRIDGE_NATIVE_LIBS
    } else {
        IO_BRIDGE_NATIVE_LIBS
    };
    command.args(native_libs.split_whitespace());
}

/// Maps the working directory and the per-build staging directory to stable
/// names. The staging name contains the process id and a counter, so without
/// the second mapping every build embeds a different path in debug information.
fn append_debug_prefix_map(command: &mut Command, staging_directory: &Path) {
    if let Ok(directory) = std::env::current_dir() {
        let mut mapping = std::ffi::OsString::from("-fdebug-prefix-map=");
        mapping.push(directory.as_os_str());
        mapping.push("=.");
        command.arg(mapping);
    }
    let mut mapping = std::ffi::OsString::from("-fdebug-prefix-map=");
    mapping.push(staging_directory.as_os_str());
    mapping.push("=.");
    command.arg(mapping);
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
            message: format!(
                "{tool} failed while {action}: {}",
                String::from_utf8_lossy(&output.stderr)
            ),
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
