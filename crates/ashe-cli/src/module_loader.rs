//! CLI adapter for `ashe-loader`. It chooses the lockfile policy for each
//! command, supplies generated Rust-API and bridge modules, and reports loader
//! errors with the same output as before the loader was extracted.

use std::io;
use std::path::{Path, PathBuf};

use ashe_loader::{LoadError, LockPolicy, decode_source};
use ashe_modules::{ModuleId, ModuleSource, ResolvedModules};
use ashe_package::AccessPolicy;
use ashe_parser::parse;

use crate::{bridge_generator, package_cli, rust_api_bindings};

pub(super) use ashe_loader::{package_name, project_root};

/// Loads a `Sources/` module tree when `path` belongs to one. Returns `None`
/// for legacy standalone files, which continue through the existing pipeline.
pub(super) fn load_for_source(
    path: &Path,
    command: &str,
    json_diagnostics: bool,
    locked: bool,
) -> Result<Option<ResolvedModules>, ()> {
    let policy = AccessPolicy::permissive();
    ashe_loader::load_for_source_with_policy(
        path,
        lock_policy(command, locked),
        &discover_generated_modules_with_policy,
        &policy,
    )
    .map_err(|error| report_load_error(error, command, json_diagnostics))
}

/// Existing lockfile behavior: every command except `check` writes the lockfile,
/// and `--locked` only verifies it. `check` without `--locked` leaves it untouched.
fn lock_policy(command: &str, locked: bool) -> LockPolicy {
    match (command != "check" || locked, locked) {
        (false, _) => LockPolicy::Ignore,
        (true, true) => LockPolicy::Verify,
        (true, false) => LockPolicy::Write,
    }
}

/// Generated Ashe modules from the Rust-API and bridge recipes. Discovery order
/// and errors are unchanged: bridge modules first, then Rust-API modules.
pub(crate) fn discover_generated_modules(
    root: &Path,
    root_name: &str,
) -> Result<Vec<ModuleSource>, LoadError> {
    let mut modules = Vec::new();
    for bridge in bridge_generator::discover_generated_modules(root)
        .map_err(|message| external_error(root, message))?
    {
        modules.push(generated_module(
            root,
            root_name,
            bridge.source,
            bridge.source_bytes,
            bridge.module,
        )?);
    }
    if let Some(generated) = rust_api_bindings::discover_active_generation(root)
        .map_err(|message| external_error(root, message))?
    {
        modules.push(generated_module(
            root,
            root_name,
            generated.source,
            generated.source_bytes,
            generated.module,
        )?);
    }
    Ok(modules)
}

/// The current built-in generators have not yet been instrumented for
/// per-operation policy checks, so restricted requests fail before discovery.
pub(crate) fn discover_generated_modules_with_policy(
    root: &Path,
    root_name: &str,
    policy: &AccessPolicy,
) -> Result<Vec<ModuleSource>, LoadError> {
    if !policy.is_permissive() {
        return Err(LoadError::AccessDenied);
    }
    discover_generated_modules(root, root_name)
}

/// Parses the verified `bytes` of `source_path`; the file is not read again.
fn generated_module(
    root: &Path,
    root_name: &str,
    source_path: PathBuf,
    bytes: Vec<u8>,
    module: String,
) -> Result<ModuleSource, LoadError> {
    let display_path = package_relative(root, &source_path)?;
    let source = decode_source(bytes).map_err(|error| LoadError::Source {
        path: source_path.clone(),
        error,
    })?;
    let program = parse(&source).map_err(|error| LoadError::Frontend {
        path: source_path.clone(),
        error,
    })?;
    Ok(ModuleSource {
        id: ModuleId {
            package: root_name.to_owned(),
            logical_path: vec![module],
        },
        display_path,
        source,
        program,
        names: None,
    })
}

/// `source_path` relative to the package root with `/` separators, whether
/// discovery built it from `root` as given (v1) or from its canonical form (v2).
/// The source itself is not canonicalized.
fn package_relative(root: &Path, source_path: &Path) -> Result<String, LoadError> {
    let canonical;
    let relative = match source_path.strip_prefix(root) {
        Ok(relative) => relative,
        Err(_) => {
            canonical = std::fs::canonicalize(root).map_err(|error| {
                external_error(root, format!("cannot resolve Ashe package root: {error}"))
            })?;
            source_path.strip_prefix(&canonical).map_err(|_| {
                external_error(root, "generated module is outside its package".into())
            })?
        }
    };
    Ok(relative
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/"))
}

fn external_error(root: &Path, message: String) -> LoadError {
    LoadError::External {
        path: root.to_path_buf(),
        code: "bridge.generated_module_invalid",
        message,
    }
}

pub(crate) fn report_load_error(error: LoadError, command: &str, json_diagnostics: bool) {
    match error {
        LoadError::AccessDenied => crate::report_external_error(
            Path::new(""),
            command,
            json_diagnostics,
            "access.denied",
            "filesystem access denied by request policy".into(),
        ),
        LoadError::Package { root, error } => {
            package_cli::report_error(&root, &error, command, json_diagnostics);
        }
        LoadError::ModuleIo { path, error } => report_io(&path, &error, command, json_diagnostics),
        LoadError::InvalidSourceRoot { path, error } => crate::report_external_error(
            &path,
            command,
            json_diagnostics,
            "module.invalid_source_root",
            format!("invalid `Sources/` root: {error}"),
        ),
        LoadError::Source { path, error } => {
            crate::report_source_error(&path, &error, command, json_diagnostics);
        }
        LoadError::Frontend { path, error } => {
            crate::report_frontend_error(&path, &error, command, json_diagnostics);
        }
        LoadError::ModuleLayout {
            display_path,
            message,
        } => report_module_layout_error(&display_path, message, command, json_diagnostics),
        LoadError::External {
            path,
            code,
            message,
        } => crate::report_external_error(&path, command, json_diagnostics, code, message),
        LoadError::Resolve { errors, sources } => {
            let diagnostics = crate::diagnostics::modules(&errors, &sources);
            if json_diagnostics {
                crate::report_json(command, diagnostics);
            } else {
                for diagnostic in diagnostics {
                    eprintln!(
                        "{}:{}:{}: {}",
                        diagnostic.file,
                        diagnostic.location.map_or(0, |location| location.0),
                        diagnostic.location.map_or(0, |location| location.1),
                        diagnostic.message
                    );
                }
            }
        }
    }
}

fn report_io(path: &Path, error: &io::Error, command: &str, json_diagnostics: bool) {
    if json_diagnostics {
        crate::report_json(
            command,
            vec![crate::diagnostics::file_error(
                path,
                "reading module sources",
                error,
            )],
        );
    } else {
        eprintln!("{}: error reading module sources: {error}", path.display());
    }
}

fn report_module_layout_error(path: &str, message: &str, command: &str, json_diagnostics: bool) {
    if json_diagnostics {
        crate::report_json(
            command,
            vec![crate::diagnostics::external_error(
                Path::new(path),
                "module.invalid_source_path",
                message,
            )],
        );
    } else {
        eprintln!("{path}: module error: {message}");
    }
}

#[cfg(test)]
mod lock_policy_tests {
    use super::{LockPolicy, lock_policy};

    #[test]
    fn check_without_locked_never_touches_the_lockfile() {
        assert!(matches!(lock_policy("check", false), LockPolicy::Ignore));
    }

    #[test]
    fn check_with_locked_verifies_without_writing() {
        assert!(matches!(lock_policy("check", true), LockPolicy::Verify));
    }

    #[test]
    fn build_without_locked_writes_the_lockfile() {
        assert!(matches!(lock_policy("build", false), LockPolicy::Write));
    }

    #[test]
    fn build_with_locked_verifies_without_writing() {
        assert!(matches!(lock_policy("build", true), LockPolicy::Verify));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The path only names the module: nothing exists there, so the parsed
    /// program can only come from the bytes the caller verified.
    #[test]
    fn generated_modules_parse_the_supplied_bytes_without_reading_the_file() {
        let root = Path::new("/nonexistent/package");
        let module = generated_module(
            root,
            "Demo",
            root.join("Generated/JSON.ashe"),
            b"public fn verified() {}\n".to_vec(),
            "JSON".into(),
        )
        .unwrap_or_else(|_| panic!("verified bytes parse"));
        assert_eq!(module.display_path, "Generated/JSON.ashe");
        assert_eq!(module.program.functions[0].name, "verified");
    }

    #[test]
    fn restricted_generated_module_discovery_fails_before_provider_reads() {
        use ashe_package::AccessPolicy;

        let policy = AccessPolicy::restrictive([], []).expect("empty policy is valid");
        assert!(matches!(
            discover_generated_modules_with_policy(Path::new("/outside"), "Demo", &policy),
            Err(LoadError::AccessDenied)
        ));
    }
}
