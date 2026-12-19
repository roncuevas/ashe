use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ashe_modules::{ModuleId, ModuleSource, ResolvedModules, resolve, resolve_package};
use ashe_package::{PackageGraph, resolve_graph, update_lockfile};
use ashe_parser::parse;

/// Loads a `Sources/` module tree when `path` belongs to one. Returns `None`
/// for legacy standalone files, which continue through the existing pipeline.
pub(super) fn load_for_source(
    path: &Path,
    command: &str,
    json_diagnostics: bool,
    locked: bool,
) -> Result<Option<ResolvedModules>, ()> {
    if let Some(root) = project_root(path) {
        return load_project(&root, command, json_diagnostics, locked).map(Some);
    }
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

pub(super) fn project_root(path: &Path) -> Option<PathBuf> {
    let is_directory = path.is_dir();
    let start = if is_directory { path } else { path.parent()? };
    for ancestor in start.ancestors() {
        if !ancestor.join("Package.ashe").is_file() {
            continue;
        }
        if is_directory || path.file_name().is_some_and(|name| name == "Package.ashe") {
            return Some(ancestor.to_path_buf());
        }
        let relative = path.strip_prefix(ancestor).ok()?;
        if relative
            .components()
            .next()
            .is_some_and(|component| component.as_os_str() == "Sources")
        {
            return Some(ancestor.to_path_buf());
        }
        return None;
    }
    None
}

pub(super) fn package_name(root: &Path) -> Result<String, String> {
    let path = root.join("Package.ashe");
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read package manifest {}: {error}", path.display()))?;
    ashe_package::parse_manifest(&source)
        .map(|manifest| manifest.name)
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|error| error.message)
                .collect::<Vec<_>>()
                .join("; ")
        })
}

fn load_project(
    root: &Path,
    command: &str,
    json_diagnostics: bool,
    locked: bool,
) -> Result<ResolvedModules, ()> {
    let graph = resolve_graph(root).map_err(|error| {
        crate::package_cli::report_error(root, &error, command, json_diagnostics);
    })?;
    if command != "check" || locked {
        update_lockfile(root, &graph.lock_contents, locked).map_err(|error| {
            crate::package_cli::report_error(root, &error, command, json_diagnostics);
        })?;
    }
    let mut modules = load_graph_sources(&graph, command, json_diagnostics)?;
    let generated_bridges =
        crate::bridge_generator::discover_generated_modules(root).map_err(|error| {
            crate::report_external_error(
                root,
                command,
                json_diagnostics,
                "bridge.generated_module_invalid",
                error,
            );
        })?;
    for bridge in generated_bridges {
        let source = crate::read_source(&bridge.source).map_err(|error| {
            crate::report_source_error(&bridge.source, &error, command, json_diagnostics);
        })?;
        let program = parse(&source).map_err(|error| {
            crate::report_frontend_error(&bridge.source, &error, command, json_diagnostics);
        })?;
        modules.push(ModuleSource {
            id: ModuleId {
                package: graph.root_name.clone(),
                logical_path: vec![bridge.module],
            },
            display_path: bridge
                .source
                .strip_prefix(root)
                .unwrap_or(&bridge.source)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
            source,
            program,
        });
    }
    let generated_rust_api =
        crate::rust_api_bindings::discover_active_generation(root).map_err(|error| {
            crate::report_external_error(
                root,
                command,
                json_diagnostics,
                "bridge.generated_module_invalid",
                error,
            );
        })?;
    if let Some(generated) = generated_rust_api {
        let source = crate::read_source(&generated.source).map_err(|error| {
            crate::report_source_error(&generated.source, &error, command, json_diagnostics);
        })?;
        let program = parse(&source).map_err(|error| {
            crate::report_frontend_error(&generated.source, &error, command, json_diagnostics);
        })?;
        modules.push(ModuleSource {
            id: ModuleId {
                package: graph.root_name.clone(),
                logical_path: vec![generated.module],
            },
            display_path: generated
                .source
                .strip_prefix(root)
                .unwrap_or(&generated.source)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
            source,
            program,
        });
    }
    let requested_standard_modules = modules
        .iter()
        .flat_map(|module| &module.program.imports)
        .filter(|import| import.path.first().is_some_and(|package| package == "Std"))
        .filter_map(|import| import.path.get(1).cloned())
        .collect::<std::collections::BTreeSet<_>>();
    let has_user_std_package = graph
        .packages
        .iter()
        .any(|package| package.manifest.name == "Std");
    let mut direct_dependencies = graph.direct_dependencies.clone();
    if !has_user_std_package && !requested_standard_modules.is_empty() {
        for dependencies in direct_dependencies.values_mut() {
            dependencies.push("Std".to_owned());
            dependencies.sort();
            dependencies.dedup();
        }
        modules.extend(bundled_standard_modules(
            &requested_standard_modules,
            command,
            json_diagnostics,
        )?);
    }
    modules.sort_by(|left, right| left.id.cmp(&right.id));
    let diagnostic_sources = modules.clone();
    resolve_package(modules, &direct_dependencies, &graph.root_name).map_err(|errors| {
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
    })
}

fn bundled_standard_modules(
    requested: &std::collections::BTreeSet<String>,
    command: &str,
    json_diagnostics: bool,
) -> Result<Vec<ModuleSource>, ()> {
    [
        ("Math", include_str!("../std/Math.ashe")),
        ("Text", include_str!("../std/Text.ashe")),
        ("Collections", include_str!("../std/Collections.ashe")),
    ]
    .into_iter()
    .filter(|(name, _)| requested.contains(*name))
    .map(|(name, source)| {
        let program = parse(source).map_err(|error| {
            crate::report_frontend_error(
                Path::new(&format!("Std/{name}.ashe")),
                &error,
                command,
                json_diagnostics,
            );
        })?;
        Ok(ModuleSource {
            id: ModuleId {
                package: "Std".to_owned(),
                logical_path: vec![name.to_owned()],
            },
            display_path: format!("Std/{name}.ashe"),
            source: source.to_owned(),
            program,
        })
    })
    .collect()
}

fn load_graph_sources(
    graph: &PackageGraph,
    command: &str,
    json_diagnostics: bool,
) -> Result<Vec<ModuleSource>, ()> {
    let mut modules = Vec::new();
    for package in &graph.packages {
        let source_root = package.root.join("Sources");
        let mut paths = Vec::new();
        if let Err(error) = collect_sources(&source_root, &mut paths) {
            report_io(&source_root, &error, command, json_diagnostics);
            return Err(());
        }
        paths.sort();
        for source_path in paths {
            let source = match crate::read_source(&source_path) {
                Ok(source) => source,
                Err(error) => {
                    crate::report_source_error(&source_path, &error, command, json_diagnostics);
                    return Err(());
                }
            };
            let relative = source_path
                .strip_prefix(&package.root)
                .unwrap_or(&source_path)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let display_path = if package.manifest.name == graph.root_name {
                relative
            } else {
                format!("Dependencies/{}/{}", package.manifest.name, relative)
            };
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
                    package: package.manifest.name.clone(),
                    logical_path,
                },
                display_path,
                source,
                program,
            });
        }
    }
    Ok(modules)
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
