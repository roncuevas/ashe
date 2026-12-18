use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

mod commands;
mod diagnostics;
mod module_loader;
mod profile;

use ashe_parser::FrontendError;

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

    if command == OsStr::new("--version") || command == OsStr::new("-V") {
        println!("ashe {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let Some(path) = arguments.next() else {
        usage();
        return ExitCode::from(2);
    };
    let path = Path::new(&path);
    let options = match parse_options(arguments.collect()) {
        Some(options) => options,
        None => return usage_error(),
    };
    let profile = if options.release {
        BuildProfile::Release
    } else {
        BuildProfile::Debug
    };

    match command.to_str() {
        Some("check") if options.trailing.is_empty() && !options.release => {
            commands::check_file(path, options.json_diagnostics)
        }
        Some("build") if options.trailing.is_empty() => commands::build_file(
            path,
            &path.with_extension(""),
            options.json_diagnostics,
            profile,
        ),
        Some("build") if options.trailing.len() == 2 && options.trailing[0] == OsStr::new("-o") => {
            commands::build_file(
                path,
                &PathBuf::from(&options.trailing[1]),
                options.json_diagnostics,
                profile,
            )
        }
        Some("run") if options.trailing.is_empty() => {
            commands::run_file(path, options.json_diagnostics, profile)
        }
        _ => usage_error(),
    }
}

fn usage_error() -> ExitCode {
    usage();
    ExitCode::from(2)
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

fn report_source_error(
    path: &Path,
    error: &SourceReadError,
    command: &str,
    json_diagnostics: bool,
) {
    match error {
        SourceReadError::Io(error) => {
            report_file_error(path, "reading source", error, command, json_diagnostics);
        }
        SourceReadError::InvalidUtf8 {
            bytes,
            valid_up_to,
            error_len,
        } => {
            if json_diagnostics {
                report_json(
                    command,
                    vec![diagnostics::invalid_source_encoding(
                        path,
                        bytes,
                        *valid_up_to,
                        *error_len,
                    )],
                );
            } else {
                let valid_prefix = std::str::from_utf8(&bytes[..*valid_up_to])
                    .expect("UTF-8 error offset ends at a valid prefix");
                eprintln!(
                    "{}:{}: source is not valid UTF-8 (invalid byte sequence)",
                    path.display(),
                    location(valid_prefix, valid_prefix.len())
                );
            }
        }
    }
}

fn read_source(path: &Path) -> Result<String, SourceReadError> {
    let bytes = fs::read(path).map_err(SourceReadError::Io)?;
    String::from_utf8(bytes).map_err(|error| {
        let valid_up_to = error.utf8_error().valid_up_to();
        let error_len = error.utf8_error().error_len();
        SourceReadError::InvalidUtf8 {
            bytes: error.into_bytes(),
            valid_up_to,
            error_len,
        }
    })
}

enum SourceReadError {
    Io(io::Error),
    InvalidUtf8 {
        bytes: Vec<u8>,
        valid_up_to: usize,
        error_len: Option<usize>,
    },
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

struct CliOptions {
    trailing: Vec<OsString>,
    json_diagnostics: bool,
    release: bool,
}

fn parse_options(arguments: Vec<OsString>) -> Option<CliOptions> {
    let mut options = CliOptions {
        trailing: Vec::new(),
        json_diagnostics: false,
        release: false,
    };
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == OsStr::new("--diagnostics") {
            if options.json_diagnostics || arguments.next()? != OsStr::new("json") {
                return None;
            }
            options.json_diagnostics = true;
        } else if argument == OsStr::new("--release") {
            if options.release {
                return None;
            }
            options.release = true;
        } else {
            options.trailing.push(argument);
        }
    }
    Some(options)
}

#[derive(Clone, Copy)]
enum BuildProfile {
    Debug,
    Release,
}

impl BuildProfile {
    fn optimization_flag(self) -> &'static str {
        match self {
            Self::Debug => "-O0",
            Self::Release => "-O2",
        }
    }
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
        remove_artifact(&self.0);
    }
}

fn debug_bundle_path(output: &Path) -> PathBuf {
    let mut path = output.as_os_str().to_owned();
    path.push(".dSYM");
    PathBuf::from(path)
}

fn remove_artifact(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn promote_compiled_output(staged: &Path, output: &Path) -> std::io::Result<()> {
    if output.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::IsADirectory,
            format!("output path {} is a directory", output.display()),
        ));
    }

    let staged_debug = debug_bundle_path(staged);
    let output_debug = debug_bundle_path(output);
    let backup_output = temporary_backup_path(output);
    let backup_debug = debug_bundle_path(&backup_output);
    let had_output = output.exists();
    let had_debug = output_debug.exists();

    if had_output {
        fs::rename(output, &backup_output)?;
    }
    if had_debug && let Err(error) = fs::rename(&output_debug, &backup_debug) {
        restore_artifact(&backup_output, output, had_output);
        return Err(error);
    }

    if let Err(error) = fs::rename(staged, output) {
        restore_artifact(&backup_debug, &output_debug, had_debug);
        restore_artifact(&backup_output, output, had_output);
        return Err(error);
    }
    if staged_debug.exists()
        && let Err(error) = fs::rename(&staged_debug, &output_debug)
    {
        remove_artifact(output);
        restore_artifact(&backup_debug, &output_debug, had_debug);
        restore_artifact(&backup_output, output, had_output);
        return Err(error);
    }

    if had_output {
        remove_artifact(&backup_output);
    }
    if had_debug {
        remove_artifact(&backup_debug);
    }
    Ok(())
}

fn restore_artifact(backup: &Path, original: &Path, exists: bool) {
    if exists {
        let _ = fs::rename(backup, original);
    }
}

fn temporary_path(prefix: &str, extension: &str) -> PathBuf {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!("{prefix}-{}-{id}{extension}", std::process::id()))
}

fn create_staged_output(output: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let output_name = output.file_name().unwrap_or(OsStr::new("ashe-output"));
    for _ in 0..32 {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let staging_directory = parent.join(format!(".ashe-stage-{}-{id}", std::process::id()));
        match fs::create_dir(&staging_directory) {
            Ok(()) => return Ok((staging_directory.join(output_name), staging_directory)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unable to allocate a unique build directory",
    ))
}

fn temporary_backup_path(output: &Path) -> PathBuf {
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".ashe-backup-{}-{id}", std::process::id()))
}

fn usage() {
    println!("Usage: ashe check <source-file> [--diagnostics json]");
    println!("       ashe build <source-file> [-o <output-file>] [--release] [--diagnostics json]");
    println!("       ashe run <source-file> [--release] [--diagnostics json]");
    println!("       ashe --version");
    println!("       ashe --help");
}
