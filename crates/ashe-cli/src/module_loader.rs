use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ashe_modules::{ModuleId, ModuleSource, ResolvedModules, resolve};
use ashe_parser::parse;

/// Loads a `Sources/` module tree when `path` belongs to one. Returns `None`
/// for legacy standalone files, which continue through the existing pipeline.
pub(super) fn load_for_source(
    path: &Path,
    command: &str,
    json_diagnostics: bool,
) -> Result<Option<ResolvedModules>, ()> {
    let Some((source_root, package_root)) = source_root(path) else {
        return Ok(None);
    };
    let mut paths = Vec::new();
    if let Err(error) = collect_sources(&source_root, &mut paths) {
        report_io(&source_root, &error, command, json_diagnostics);
        return Err(());
    }
    paths.sort();

    let package = package_identity(&package_root);
    let mut modules = Vec::with_capacity(paths.len());
    for source_path in paths {
        let source = match crate::read_source(&source_path) {
            Ok(source) => source,
            Err(error) => {
                crate::report_source_error(&source_path, &error, command, json_diagnostics);
                return Err(());
            }
        };
        let display_path = source_path
            .strip_prefix(&package_root)
            .unwrap_or(&source_path)
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let program = match parse(&source) {
            Ok(program) => program,
            Err(error) => {
                crate::report_frontend_error(
                    Path::new(&display_path),
                    &error,
                    command,
                    json_diagnostics,
                );
                return Err(());
            }
        };
        let Some(logical_path) = module_path(&source_root, &source_path) else {
            report_module_layout_error(
                &display_path,
                "source file name must be valid UTF-8 and end in `.ashe`",
                command,
                json_diagnostics,
            );
            return Err(());
        };
        modules.push(ModuleSource {
            id: ModuleId {
                package: package.clone(),
                logical_path,
            },
            display_path,
            source,
            program,
        });
    }

    let diagnostic_sources = modules.clone();
    match resolve(modules, &BTreeMap::new()) {
        Ok(resolved) => Ok(Some(resolved)),
        Err(errors) => {
            if json_diagnostics {
                crate::report_json(
                    command,
                    crate::diagnostics::modules(&errors, &diagnostic_sources),
                );
            } else {
                for diagnostic in crate::diagnostics::modules(&errors, &diagnostic_sources) {
                    eprintln!(
                        "{}:{}:{}: {}",
                        diagnostic.file,
                        diagnostic.location.map_or(0, |location| location.0),
                        diagnostic.location.map_or(0, |location| location.1),
                        diagnostic.message
                    );
                }
            }
            Err(())
        }
    }
}

fn source_root(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut current = path.parent()?;
    loop {
        if current.file_name().is_some_and(|name| name == "Sources") {
            return Some((current.to_path_buf(), current.parent()?.to_path_buf()));
        }
        current = current.parent()?;
    }
}

fn collect_sources(directory: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_sources(&path, files)?;
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "ashe")
        {
            files.push(path);
        }
    }
    Ok(())
}

fn module_path(source_root: &Path, path: &Path) -> Option<Vec<String>> {
    let relative = path.strip_prefix(source_root).ok()?;
    let mut components = relative
        .components()
        .map(|component| component.as_os_str().to_str().map(ToOwned::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let last = components.last_mut()?;
    let file_stem = Path::new(last).file_stem()?.to_str()?.to_owned();
    *last = file_stem;
    Some(components)
}

fn package_identity(package_root: &Path) -> String {
    let original = package_root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Package");
    let mut normalized = original
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if normalized.is_empty() {
        normalized.push_str("Package");
    }
    if normalized.as_bytes()[0].is_ascii_digit() {
        normalized.insert(0, '_');
    }
    normalized
}

fn report_io(path: &Path, error: &std::io::Error, command: &str, json_diagnostics: bool) {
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
