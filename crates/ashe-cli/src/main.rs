use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

mod bridge_generator;
mod bridge_recipe;
mod commands;
mod context_command;
mod diagnostics;
mod fmt_command;
mod module_loader;
mod package_cli;
mod profile;
mod project_commands;
mod references_command;
mod response;
mod rust_api_bindings;
mod rust_api_discovery;
mod rust_api_normalizer;
mod rust_api_recipe;
mod symbols_command;
mod types_command;

use ashe_loader::SourceReadError;
use ashe_parser::FrontendError;

pub(crate) use ashe_loader::read_source;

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

    let raw_arguments = arguments.collect::<Vec<_>>();
    if command == OsStr::new("bridge") {
        return bridge_recipe::run(&raw_arguments);
    }
    if command == OsStr::new("fmt") {
        return fmt_command::run(&raw_arguments);
    }
    if command == OsStr::new("context") {
        return context_command::run(&raw_arguments);
    }
    if command == OsStr::new("references") {
        return references_command::run(&raw_arguments);
    }
    if command == OsStr::new("symbols") {
        return symbols_command::run(&raw_arguments);
    }
    if command == OsStr::new("types") {
        return types_command::run(&raw_arguments);
    }
    if command == OsStr::new("init") {
        if raw_arguments.is_empty() {
            return project_commands::init_current_directory();
        }
        return usage_error();
    }
    if command == OsStr::new("test") {
        if raw_arguments.is_empty() {
            return project_commands::test_current_directory();
        }
        if raw_arguments.len() == 1 && raw_arguments[0] == OsStr::new("--locked") {
            return project_commands::test_current_directory_locked();
        }
        return usage_error();
    }
    let has_path = raw_arguments
        .first()
        .is_some_and(|argument| !argument.to_string_lossy().starts_with('-'));
    let (path, option_arguments) = if has_path {
        (
            PathBuf::from(&raw_arguments[0]),
            raw_arguments[1..].to_vec(),
        )
    } else {
        let Ok(current_dir) = env::current_dir() else {
            return usage_error();
        };
        if !matches!(command.to_str(), Some("build" | "run" | "check"))
            || crate::module_loader::project_root(&current_dir).is_none()
        {
            return usage_error();
        }
        (current_dir, raw_arguments)
    };
    let options = match parse_options(option_arguments) {
        Some(options) => options,
        None => return usage_error(),
    };
    if options.locked && crate::module_loader::project_root(&path).is_none() {
        return usage_error();
    }
    let profile = if options.release {
        BuildProfile::Release
    } else {
        BuildProfile::Debug
    };

    if options.emit_c_module.is_some()
        && (!matches!(command.to_str(), Some("build")) || !options.library)
    {
        return usage_error();
    }

    match command.to_str() {
        Some("check") if options.trailing.is_empty() && !options.release && !options.library => {
            commands::check_file(&path, options.json_diagnostics, options.locked)
        }
        Some("build") if options.trailing.is_empty() => {
            let output = default_output_path(&path, options.library);
            commands::build_file(
                &path,
                &output,
                options.json_diagnostics,
                profile,
                options.locked,
                options.library,
                options.emit_c_module.as_deref(),
            )
        }
        Some("build") if options.trailing.len() == 2 && options.trailing[0] == OsStr::new("-o") => {
            commands::build_file(
                &path,
                &PathBuf::from(&options.trailing[1]),
                options.json_diagnostics,
                profile,
                options.locked,
                options.library,
                options.emit_c_module.as_deref(),
            )
        }
        Some("run") if options.trailing.is_empty() && !options.library => {
            commands::run_file(&path, options.json_diagnostics, profile, options.locked)
        }
        _ => usage_error(),
    }
}

fn default_output_path(path: &Path, library_mode: bool) -> PathBuf {
    let library_name = if cfg!(target_os = "macos") {
        "libashe.dylib"
    } else {
        "libashe.so"
    };
    if let Some(root) = crate::module_loader::project_root(path) {
        root.join(".ashe")
            .join("build")
            .join(if library_mode { library_name } else { "ashe" })
    } else if library_mode {
        path.with_file_name(library_name)
    } else {
        path.with_extension("")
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
    locked: bool,
    library: bool,
    emit_c_module: Option<PathBuf>,
}

fn parse_options(arguments: Vec<OsString>) -> Option<CliOptions> {
    let mut options = CliOptions {
        trailing: Vec::new(),
        json_diagnostics: false,
        release: false,
        locked: false,
        library: false,
        emit_c_module: None,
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
        } else if argument == OsStr::new("--locked") {
            if options.locked {
                return None;
            }
            options.locked = true;
        } else if argument == OsStr::new("--library") {
            if options.library {
                return None;
            }
            options.library = true;
        } else if argument == OsStr::new("--emit-c-module") {
            if options.emit_c_module.is_some() {
                return None;
            }
            options.emit_c_module = Some(PathBuf::from(arguments.next()?));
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
    fs::create_dir_all(parent)?;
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
    println!("       ashe check [<package-root>] [--locked] [--diagnostics json]");
    println!(
        "       ashe symbols --format <json|json-min|text> <package-root> [--max-response <bytes>]"
    );
    println!(
        "       ashe context --format <json|json-min|text> <package-root> (--symbol <id> | --file <path> --offset <byte>) --budget <bytes> [--max-response <bytes>]"
    );
    println!(
        "       ashe references --format <json|json-min|text> <package-root> (--symbol <id> | --file <path> --offset <byte>)"
    );
    println!(
        "       ashe types --format <json|json-min|text> <package-root> --file <path> (--offset <byte> | [--start <byte> --end <byte>] [--limit <count>])"
    );
    println!("       ashe build <source-file> [-o <output-file>] [--release] [--diagnostics json]");
    println!("       ashe build <source-file> --library [-o <output-file>] [--release]");
    println!(
        "       ashe build <source-file> --library --emit-c-module <directory> [-o <output-file>] [--release]"
    );
    println!("       ashe build [<package-root>] [-o <output-file>] [--release] [--locked]");
    println!("       ashe run [<source-file-or-package-root>] [--release] [--locked]");
    println!("       ashe fmt [--check] [<file.ashe> | <directory>]");
    println!("       ashe init");
    println!("       ashe test [--locked]");
    println!("       ashe bridge plan <AsheBridge.toml>");
    println!(
        "       ashe bridge plan <AsheBridge.toml> --bindings AsheRustBindings.toml [--offline]"
    );
    println!(
        "       ashe bridge generate <AsheBridge.toml> --bindings AsheRustBindings.toml [--locked] [--offline]"
    );
    println!("       ashe bridge build <AsheBridge.toml> [--locked] [--offline] [--release]");
    println!("       ashe bridge discover <AsheBridge.toml> [--offline]");
    println!("       ashe --version");
    println!("       ashe --help");
}
