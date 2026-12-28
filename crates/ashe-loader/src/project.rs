use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use ashe_modules::{
    ModuleId, ModuleSource, Reference, ResolvedModules, resolve_package, resolve_package_recording,
};
use ashe_package::{PackageGraph, resolve_graph, update_lockfile};
use ashe_parser::parse;

use crate::error::LoadError;
use crate::read::read_source;
use crate::sources::{LAYOUT_MESSAGE, collect_sources, module_path, validate_source_root};
use crate::std_modules::bundled_standard_modules;

/// What the loader does with `Package.lock`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockPolicy {
    /// Create or update the lockfile.
    Write,
    /// Fail if the lockfile is missing or stale; never write.
    Verify,
    /// Neither read nor write the lockfile.
    Ignore,
}

impl LockPolicy {
    fn update_mode(self) -> Option<bool> {
        match self {
            Self::Write => Some(false),
            Self::Verify => Some(true),
            Self::Ignore => None,
        }
    }
}

/// Supplies generated modules for the package at `root` whose root package is
/// named by the second argument. Called once per project load, after the
/// package sources are read and before standard modules are bundled.
pub type GeneratedModules<'a> = &'a dyn Fn(&Path, &str) -> Result<Vec<ModuleSource>, LoadError>;

/// Returns the package root for `path` when it belongs to a package.
pub fn project_root(path: &Path) -> Option<PathBuf> {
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

/// Returns the package name declared in `root/Package.ashe`.
pub fn package_name(root: &Path) -> Result<String, String> {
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

/// A package whose sources are read but not yet resolved. `modules` hold the
/// original per-file programs (names, signatures and file-local spans), which
/// resolution rewrites in place. Keep this value to query the original AST.
#[derive(Clone)]
pub struct LoadedProject {
    root_name: String,
    direct_dependencies: BTreeMap<String, Vec<String>>,
    modules: Vec<ModuleSource>,
}

impl LoadedProject {
    /// The root package name.
    pub fn root_name(&self) -> &str {
        &self.root_name
    }

    /// Modules with their original, pre-resolution programs.
    pub fn modules(&self) -> &[ModuleSource] {
        &self.modules
    }

    /// [`Self::resolve`] that also returns the top-level references.
    pub fn resolve_recording(self) -> Result<(ResolvedModules, Vec<Reference>), LoadError> {
        let diagnostic_sources = self.modules.clone();
        resolve_package_recording(self.modules, &self.direct_dependencies, &self.root_name).map_err(
            |errors| LoadError::Resolve {
                errors,
                sources: diagnostic_sources,
            },
        )
    }

    /// Resolves the modules, consuming the loaded project. The diagnostic
    /// copy of the sources is cloned before resolution, as the CLI path did
    /// before the split, so error reporting keeps the unresolved text.
    pub fn resolve(self) -> Result<ResolvedModules, LoadError> {
        let diagnostic_sources = self.modules.clone();
        resolve_package(self.modules, &self.direct_dependencies, &self.root_name).map_err(
            |errors| LoadError::Resolve {
                errors,
                sources: diagnostic_sources,
            },
        )
    }
}

/// Loads and resolves the package rooted at `root`.
pub fn load_project(
    root: &Path,
    lock: LockPolicy,
    generated: GeneratedModules<'_>,
) -> Result<ResolvedModules, LoadError> {
    load_project_sources(root, lock, generated)?.resolve()
}

/// Reads the package rooted at `root` without resolving it.
pub fn load_project_sources(
    root: &Path,
    lock: LockPolicy,
    generated: GeneratedModules<'_>,
) -> Result<LoadedProject, LoadError> {
    let graph = resolve_graph(root).map_err(|error| LoadError::Package {
        root: root.to_path_buf(),
        error,
    })?;
    if let Some(locked) = lock.update_mode() {
        update_lockfile(root, &graph.lock_contents, locked).map_err(|error| {
            LoadError::Package {
                root: root.to_path_buf(),
                error,
            }
        })?;
    }
    let mut modules = load_graph_sources(&graph)?;
    modules.extend(generated(root, &graph.root_name)?);

    let requested_standard_modules = modules
        .iter()
        .flat_map(|module| &module.program.imports)
        .filter(|import| import.path.first().is_some_and(|package| package == "Std"))
        .filter_map(|import| import.path.get(1).cloned())
        .collect::<BTreeSet<_>>();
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
        modules.extend(bundled_standard_modules(&requested_standard_modules)?);
    }
    modules.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(LoadedProject {
        root_name: graph.root_name,
        direct_dependencies,
        modules,
    })
}

fn load_graph_sources(graph: &PackageGraph) -> Result<Vec<ModuleSource>, LoadError> {
    let mut modules = Vec::new();
    for package in &graph.packages {
        let source_root = package.root.join("Sources");
        validate_source_root(&package.root, &source_root).map_err(|error| {
            LoadError::InvalidSourceRoot {
                path: source_root.clone(),
                error,
            }
        })?;
        let mut paths = Vec::new();
        collect_sources(&source_root, &mut paths).map_err(|error| LoadError::ModuleIo {
            path: source_root.clone(),
            error,
        })?;
        paths.sort();
        for source_path in paths {
            let source = read_source(&source_path).map_err(|error| LoadError::Source {
                path: source_path.clone(),
                error,
            })?;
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
            let program = parse(&source).map_err(|error| LoadError::Frontend {
                path: PathBuf::from(&display_path),
                error,
            })?;
            let logical_path =
                module_path(&source_root, &source_path).ok_or_else(|| LoadError::ModuleLayout {
                    display_path: display_path.clone(),
                    message: LAYOUT_MESSAGE,
                })?;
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
