use std::path::Path;

use ashe_codegen_llvm::{emit, emit_with_debug_info};
use ashe_ir::{Type, lower};
use ashe_parser::parse;
use ashe_semantics::{analyze, analyze_library};

use crate::{BuildProfile, diagnostics, location, profile, read_source};

pub(super) struct EmittedModule {
    pub(super) llvm_ir: String,
    pub(super) uses_async_runtime: bool,
    pub(super) uses_float64_text: bool,
    pub(super) uses_float32_text: bool,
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
    let mut ir = match lower(&ast, &analysis) {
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
    if !super::string_adapter::inject_for_source(path, &mut ir, command, json_diagnostics, profile)
    {
        return None;
    }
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
        let directory = std::env::current_dir().map_or_else(
            |_| {
                path.parent()
                    .unwrap_or(Path::new(""))
                    .to_string_lossy()
                    .into_owned()
            },
            |cwd| debug_source_directory(path, &cwd),
        );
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
    let uses_async_runtime = llvm_ir.contains("call ptr @ashe_io_queue_create")
        || llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr");
    let uses_float64_text = llvm_ir.contains("call ptr @ashe_float64_text(");
    let uses_float32_text = llvm_ir.contains("call ptr @ashe_float32_text(");
    Some(EmittedModule {
        llvm_ir,
        uses_async_runtime,
        uses_float64_text,
        uses_float32_text,
        foreign_libraries,
        exported_symbols,
        c_module_exports,
    })
}

fn debug_source_directory(path: &Path, working_directory: &Path) -> String {
    let Some(directory) = path.parent() else {
        return String::new();
    };
    let Ok(directory) = directory.canonicalize() else {
        return directory.to_string_lossy().into_owned();
    };
    let Ok(working_directory) = working_directory.canonicalize() else {
        return directory.to_string_lossy().into_owned();
    };
    directory
        .strip_prefix(working_directory)
        .unwrap_or(&directory)
        .to_string_lossy()
        .into_owned()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn debug_source_directory_is_relative_for_sources_in_the_checkout() {
        let working_directory = std::env::current_dir()
            .expect("read current directory")
            .canonicalize()
            .expect("canonicalize current directory");
        let root = working_directory
            .join("../../")
            .canonicalize()
            .expect("canonicalize workspace root");
        let source = root.join("benchmarks/fixtures/ashe/async_taskgroup.ashe");
        assert_eq!(
            debug_source_directory(&source, &root),
            "benchmarks/fixtures/ashe"
        );

        let external = std::env::temp_dir().join("ashe-external/main.ashe");
        let expected = external.parent().unwrap().to_string_lossy().into_owned();
        assert_eq!(debug_source_directory(&external, &root), expected);
    }

    #[test]
    fn generated_string_call_passes_asan_and_ubsan() {
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("ashe-string-asan-{}-{id}", std::process::id()));
        let sources = root.join("Sources");
        fs::create_dir_all(&sources).expect("create ASan adapter fixture");
        let rust = root.join("adapter.rs");
        fs::write(
            &rust,
            r#"
use std::ptr;
#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_echo(input: *const u8, length: u64, output: *mut *mut u8, output_length: *mut u64) -> i32 {
    if output.is_null() { if !output_length.is_null() { unsafe { output_length.write(0) } } return 1; }
    if output_length.is_null() { unsafe { output.write(ptr::null_mut()) } return 1; }
    unsafe { output.write(ptr::null_mut()); output_length.write(0); }
    if input.is_null() && length != 0 { return 1; }
    if length > isize::MAX as u64 { return 3; }
    let bytes = if length == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(input, length as usize) } };
    if std::str::from_utf8(bytes).is_err() { return 2; }
    if bytes.is_empty() { return 0; }
    let boxed = bytes.to_vec().into_boxed_slice();
    let len = boxed.len() as u64;
    let data = Box::into_raw(boxed) as *mut u8;
    unsafe { output.write(data); output_length.write(len); }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_echo_release(data: *mut u8, length: u64) {
    if data.is_null() && length == 0 { return; }
    if data.is_null() || length == 0 || length > isize::MAX as u64 { return; }
    unsafe { drop(Box::from_raw(ptr::slice_from_raw_parts_mut(data, length as usize))); }
}
"#,
        )
        .expect("write sanitizer Rust adapter");
        let rust_build = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-type=cdylib",
                "--crate-name=adapter",
            ])
            .arg(&rust)
            .arg("--out-dir")
            .arg(&root)
            .output()
            .expect("build sanitizer Rust adapter");
        assert!(
            rust_build.status.success(),
            "{}",
            String::from_utf8_lossy(&rust_build.stderr)
        );

        fs::write(
            sources.join("Bridge.ashe"),
            "public enum AdapterError { case invalidArgument case invalidUtf8 case lengthOutOfRange case unknownFailure } public fn echo(input: borrow String) throws AdapterError -> String { return \"generated signature\" }",
        )
        .expect("write generated Ashe module");
        let source_path = sources.join("main.ashe");
        fs::write(
            &source_path,
            "import Bridge\nfn main() { do { print(try echo(\"¡🌎\")) } catch error { print(error) } do { print(try echo(\"\")) } catch error { print(error) } }",
        )
        .expect("write sanitizer Ashe program");
        fs::write(
            sources.join("main.asheffi"),
            "ashe-string-adapter 1\nfunction echo\nsymbol adapter_echo\nlibrary adapter\nthrows AdapterError\nstatus 1 invalidArgument\nstatus 2 invalidUtf8\nstatus 3 lengthOutOfRange\nunknown unknownFailure\n",
        )
        .expect("write sanitizer adapter metadata");

        let emitted = emit_source(
            &source_path,
            "build",
            false,
            BuildProfile::Debug,
            false,
            false,
            false,
        )
        .expect("emit generated adapter program");
        let llvm = root.join("program.ll");
        fs::write(&llvm, emitted.llvm_ir).expect("write generated adapter LLVM");
        let executable = root.join("program");
        let clang = Command::new("clang")
            .args([
                "-g",
                "-O1",
                "-fsanitize=address,undefined",
                "-fno-omit-frame-pointer",
                "-Wno-override-module",
                "-x",
                "ir",
            ])
            .arg(&llvm)
            .arg("-L")
            .arg(&root)
            .args(["-ladapter", "-o"])
            .arg(&executable)
            .output()
            .expect("build generated Ashe program with sanitizers");
        assert!(
            clang.status.success(),
            "{}",
            String::from_utf8_lossy(&clang.stderr)
        );
        let run = Command::new(&executable)
            .env(
                if cfg!(target_os = "macos") {
                    "DYLD_LIBRARY_PATH"
                } else {
                    "LD_LIBRARY_PATH"
                },
                &root,
            )
            .env("ASAN_OPTIONS", super::super::asan_options())
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .output()
            .expect("run sanitized Ashe adapter program");
        assert!(
            run.status.success(),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(run.stdout, "¡🌎\n\n".as_bytes());
        assert!(run.stderr.is_empty());
        fs::remove_dir_all(root).expect("remove sanitizer adapter fixture");
    }
}
