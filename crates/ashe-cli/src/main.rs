use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};

mod diagnostics;

use ashe_codegen_llvm::emit;
use ashe_ir::lower;
use ashe_parser::{FrontendError, parse};
use ashe_semantics::analyze;

static NEXT_TEMP_ID: AtomicUsize = AtomicUsize::new(0);

fn main() -> ExitCode {
    run(env::args_os().skip(1))
}

fn run(arguments: impl IntoIterator<Item = OsString>) -> ExitCode {
    let mut arguments = arguments.into_iter();
    let Some(command) = arguments.next() else {
        usage();
        return ExitCode::from(2);
    };

    if command == OsStr::new("--help") || command == OsStr::new("-h") {
        usage();
        return ExitCode::SUCCESS;
    }

    let Some(path) = arguments.next() else {
        usage();
        return ExitCode::from(2);
    };
    let path = Path::new(&path);
    let (trailing, json_diagnostics) = match parse_diagnostics_option(arguments.collect()) {
        Some(options) => options,
        None => return usage_error(),
    };

    match command.to_str() {
        Some("check") if trailing.is_empty() => check_file(path, json_diagnostics),
        Some("build") if trailing.is_empty() => {
            build_file(path, &path.with_extension(""), json_diagnostics)
        }
        Some("build") if trailing.len() == 2 && trailing[0] == OsStr::new("-o") => {
            build_file(path, &PathBuf::from(&trailing[1]), json_diagnostics)
        }
        Some("run") if trailing.is_empty() => run_file(path, json_diagnostics),
        _ => usage_error(),
    }
}

fn usage_error() -> ExitCode {
    usage();
    ExitCode::from(2)
}

fn check_file(path: &Path, json_diagnostics: bool) -> ExitCode {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            report_file_error(path, "reading source", &error, "check", json_diagnostics);
            return ExitCode::FAILURE;
        }
    };

    let program = match parse(&source) {
        Ok(program) => program,
        Err(error) => {
            report_frontend_error(path, &error, "check", json_diagnostics);
            return ExitCode::FAILURE;
        }
    };

    match analyze(&source, &program) {
        Ok(_) => {
            if !json_diagnostics {
                println!("Checked {}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(errors) => {
            report_semantic_errors(path, &errors, "check", json_diagnostics);
            ExitCode::FAILURE
        }
    }
}

fn run_file(path: &Path, json_diagnostics: bool) -> ExitCode {
    let output = temporary_path("ashe-run", "");
    let cleanup = TemporaryPath(output.clone());
    if !build_file_inner(path, &output, "run", json_diagnostics) {
        return ExitCode::FAILURE;
    }
    let execution = match Command::new(&output).status() {
        Ok(status) => status,
        Err(error) => {
            if json_diagnostics {
                report_json(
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
    execution
        .code()
        .map_or(ExitCode::FAILURE, |code| ExitCode::from(code as u8))
}

fn build_file(path: &Path, output: &Path, json_diagnostics: bool) -> ExitCode {
    let success = build_file_inner(path, output, "build", json_diagnostics);
    if success && !json_diagnostics {
        println!("Built {}", output.display());
    }
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_file_inner(path: &Path, output: &Path, command: &str, json_diagnostics: bool) -> bool {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            report_file_error(path, "reading source", &error, command, json_diagnostics);
            return false;
        }
    };
    let ast = match parse(&source) {
        Ok(program) => program,
        Err(error) => {
            report_frontend_error(path, &error, command, json_diagnostics);
            return false;
        }
    };
    let analysis = match analyze(&source, &ast) {
        Ok(analysis) => analysis,
        Err(errors) => {
            report_semantic_errors(path, &errors, command, json_diagnostics);
            return false;
        }
    };
    let ir = match lower(&ast, &analysis) {
        Ok(ir) => ir,
        Err(errors) => {
            if json_diagnostics {
                report_json(command, diagnostics::lowering(path, &source, &errors));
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
            return false;
        }
    };
    let llvm_ir = match emit(&ir) {
        Ok(llvm_ir) => llvm_ir,
        Err(errors) => {
            if json_diagnostics {
                report_json(command, diagnostics::codegen(path, &source, &errors));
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
            return false;
        }
    };
    let llvm_file = temporary_path("ashe", ".ll");
    let _cleanup_llvm = TemporaryPath(llvm_file.clone());
    if let Err(error) = fs::write(&llvm_file, llvm_ir) {
        report_external_error(
            path,
            command,
            json_diagnostics,
            "io.write_temporary_ir",
            format!("error writing temporary LLVM IR: {error}"),
        );
        return false;
    }

    let staged_output = staged_output_path(output);
    let _cleanup_output = TemporaryPath(staged_output.clone());
    let clang = match Command::new("clang")
        .arg("-Wno-override-module")
        .arg("-x")
        .arg("ir")
        .arg(&llvm_file)
        .arg("-o")
        .arg(&staged_output)
        .output()
    {
        Ok(output) => output,
        Err(error) => {
            report_external_error(
                path,
                command,
                json_diagnostics,
                "native.clang_unavailable",
                format!(
                    "unable to start clang; install LLVM/Clang and ensure `clang` is on PATH: {error}"
                ),
            );
            return false;
        }
    };
    if !clang.status.success() {
        report_external_error(
            path,
            command,
            json_diagnostics,
            "native.clang_failed",
            String::from_utf8_lossy(&clang.stderr).into_owned(),
        );
        return false;
    }
    if let Err(error) = fs::rename(&staged_output, output) {
        report_external_error(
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

fn report_frontend_error(
    path: &Path,
    error: &FrontendError,
    command: &str,
    json_diagnostics: bool,
) {
    if json_diagnostics {
        report_json(command, diagnostics::frontend(path, error));
        return;
    }
    match error {
        FrontendError::Lexical(errors) => {
            for error in errors {
                eprintln!(
                    "{}:{}:{}: lexical error: {:?}",
                    path.display(),
                    error.line,
                    error.column,
                    error.kind
                );
            }
        }
        FrontendError::Syntax(error) => eprintln!("{}:{error}", path.display()),
    }
}

fn report_semantic_errors(
    path: &Path,
    errors: &[ashe_semantics::SemanticError],
    command: &str,
    json_diagnostics: bool,
) {
    if json_diagnostics {
        report_json(command, diagnostics::semantics(path, errors));
    } else {
        for error in errors {
            eprintln!("{}:{error}", path.display());
        }
    }
}

fn report_file_error(
    path: &Path,
    action: &str,
    error: &std::io::Error,
    command: &str,
    json_diagnostics: bool,
) {
    if json_diagnostics {
        report_json(command, vec![diagnostics::file_error(path, action, error)]);
    } else {
        eprintln!("{}: error {action}: {error}", path.display());
    }
}

fn report_external_error(
    path: &Path,
    command: &str,
    json_diagnostics: bool,
    code: &str,
    message: String,
) {
    if json_diagnostics {
        report_json(
            command,
            vec![diagnostics::external_error(path, code, message)],
        );
    } else {
        eprintln!("{}: {message}", path.display());
    }
}

fn report_json(command: &str, diagnostics: Vec<diagnostics::Diagnostic>) {
    eprintln!("{}", diagnostics::envelope(command, &diagnostics));
}

fn parse_diagnostics_option(arguments: Vec<OsString>) -> Option<(Vec<OsString>, bool)> {
    let mut remaining = Vec::new();
    let mut json_diagnostics = false;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == OsStr::new("--diagnostics") {
            if json_diagnostics || arguments.next()? != OsStr::new("json") {
                return None;
            }
            json_diagnostics = true;
        } else {
            remaining.push(argument);
        }
    }
    Some((remaining, json_diagnostics))
}

fn location(source: &str, offset: usize) -> String {
    let prefix = &source[..offset.min(source.len())];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(1, |line| line.chars().count() + 1);
    format!("{line}:{column}")
}

struct TemporaryPath(PathBuf);

impl Drop for TemporaryPath {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn temporary_path(prefix: &str, extension: &str) -> PathBuf {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!("{prefix}-{}-{id}{extension}", std::process::id()))
}

fn staged_output_path(output: &Path) -> PathBuf {
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = output
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("ashe-output");
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.ashe-tmp-{}-{id}", std::process::id()))
}

fn usage() {
    println!("Usage: ashe check <source-file> [--diagnostics json]");
    println!("       ashe build <source-file> [-o <output-file>] [--diagnostics json]");
    println!("       ashe run <source-file> [--diagnostics json]");
    println!("       ashe --help");
}
