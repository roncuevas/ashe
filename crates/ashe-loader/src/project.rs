use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(test)]
use std::cell::RefCell;

use ashe_modules::{
    ModuleId, ModuleSource, Reference, ResolvedModules, resolve_package, resolve_package_recording,
};
use ashe_package::{
    AccessPolicy, FileClass, FileOperation, PackageGraph, resolve_graph_with_policy,
    update_lockfile,
};
use ashe_parser::{parse, parse_with_names};

use crate::access::{AccessDenied, authorize, authorize_lookup};
use crate::error::LoadError;
use crate::read::read_source;
use crate::sources::{LAYOUT_MESSAGE, module_path, validate_source_root};
use crate::std_modules::bundled_standard_modules;

#[cfg(test)]
thread_local! {
    static FILESYSTEM_EVENTS: RefCell<Vec<(FileOperation, PathBuf)>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn record_filesystem_event(operation: FileOperation, path: &Path) {
    FILESYSTEM_EVENTS.with(|events| events.borrow_mut().push((operation, path.to_path_buf())));
}

#[cfg(not(test))]
fn record_filesystem_event(_operation: FileOperation, _path: &Path) {}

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

/// Policy-aware generated-module provider for request-scoped loading.
///
/// The provider must consult the same policy before every filesystem
/// operation and return no modules when an input is denied.
pub type PolicyGeneratedModules<'a> =
    &'a dyn Fn(&Path, &str, &AccessPolicy) -> Result<Vec<ModuleSource>, LoadError>;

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

/// Discovers a package root only through locations permitted by the request.
pub fn project_root_with_policy(
    path: &Path,
    policy: &AccessPolicy,
) -> Result<Option<PathBuf>, LoadError> {
    if policy.is_permissive() {
        return Ok(project_root(path));
    }
    for operation in [FileOperation::CheckExistence, FileOperation::QueryMetadata] {
        authorize_lookup(policy, FileClass::Metadata, operation, path)
            .map_err(|AccessDenied| LoadError::AccessDenied)?;
    }
    let path_metadata = fs::symlink_metadata(path).map_err(|_| LoadError::AccessDenied)?;
    let is_directory = if path_metadata.file_type().is_symlink() {
        authorize(
            policy,
            FileClass::Metadata,
            FileOperation::ResolveSymlink,
            path,
        )
        .map_err(|AccessDenied| LoadError::AccessDenied)?;
        authorize(
            policy,
            FileClass::Metadata,
            FileOperation::QueryMetadata,
            path,
        )
        .map_err(|AccessDenied| LoadError::AccessDenied)?;
        fs::metadata(path)
            .map_err(|_| LoadError::AccessDenied)?
            .is_dir()
    } else {
        path_metadata.is_dir()
    };
    let start = if is_directory {
        path
    } else {
        path.parent().ok_or(LoadError::AccessDenied)?
    };
    for ancestor in start.ancestors() {
        let manifest = ancestor.join("Package.ashe");
        for operation in [
            FileOperation::CheckExistence,
            FileOperation::DiscoverEntry,
            FileOperation::QueryMetadata,
        ] {
            authorize_lookup(policy, FileClass::Manifest, operation, &manifest)
                .map_err(|AccessDenied| LoadError::AccessDenied)?;
        }
        let Ok(metadata) = fs::symlink_metadata(&manifest) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            authorize(
                policy,
                FileClass::Manifest,
                FileOperation::ResolveSymlink,
                &manifest,
            )
            .map_err(|AccessDenied| LoadError::AccessDenied)?;
            authorize(
                policy,
                FileClass::Manifest,
                FileOperation::QueryMetadata,
                &manifest,
            )
            .map_err(|AccessDenied| LoadError::AccessDenied)?;
        }
        let is_manifest = fs::metadata(&manifest).is_ok_and(|metadata| metadata.is_file());
        if !is_manifest {
            continue;
        }
        if is_directory || path.file_name().is_some_and(|name| name == "Package.ashe") {
            return Ok(Some(ancestor.to_path_buf()));
        }
        let relative = path
            .strip_prefix(ancestor)
            .map_err(|_| LoadError::AccessDenied)?;
        if relative
            .components()
            .next()
            .is_some_and(|component| component.as_os_str() == "Sources")
        {
            return Ok(Some(ancestor.to_path_buf()));
        }
        return Ok(None);
    }
    Ok(None)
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

/// Reads the root manifest only after the request policy permits it.
pub fn package_name_with_policy(root: &Path, policy: &AccessPolicy) -> Result<String, String> {
    let path = root.join("Package.ashe");
    for operation in [
        FileOperation::ResolveSymlink,
        FileOperation::CheckExistence,
        FileOperation::QueryMetadata,
        FileOperation::ReadContent,
    ] {
        authorize(policy, FileClass::Manifest, operation, &path)
            .map_err(|_| "access denied by request policy".to_owned())?;
    }
    let source = fs::read_to_string(&path)
        .map_err(|_| "cannot read authorized package manifest".to_owned())?;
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

/// Loads a package using one immutable authorization snapshot.
pub fn load_project_with_policy(
    root: &Path,
    lock: LockPolicy,
    generated: PolicyGeneratedModules<'_>,
    policy: &AccessPolicy,
) -> Result<ResolvedModules, LoadError> {
    load_project_sources_with_policy(root, lock, generated, policy)?.resolve()
}

/// Reads the package rooted at `root` without resolving it.
pub fn load_project_sources(
    root: &Path,
    lock: LockPolicy,
    generated: GeneratedModules<'_>,
) -> Result<LoadedProject, LoadError> {
    let policy = AccessPolicy::permissive();
    let provider = |root: &Path, name: &str, _policy: &AccessPolicy| generated(root, name);
    load_project_sources_with_policy(root, lock, &provider, &policy)
}

/// Reads a package graph and sources under one immutable request policy.
pub fn load_project_sources_with_policy(
    root: &Path,
    lock: LockPolicy,
    generated: PolicyGeneratedModules<'_>,
    policy: &AccessPolicy,
) -> Result<LoadedProject, LoadError> {
    load_sources(root, lock, generated, policy, false)
}

/// [`load_project_sources_with_policy`], also keeping where the names of each
/// file stand ([`ModuleSource::names`]), for queries that report places.
pub fn load_project_sources_with_names(
    root: &Path,
    lock: LockPolicy,
    generated: PolicyGeneratedModules<'_>,
    policy: &AccessPolicy,
) -> Result<LoadedProject, LoadError> {
    load_sources(root, lock, generated, policy, true)
}

fn load_sources(
    root: &Path,
    lock: LockPolicy,
    generated: PolicyGeneratedModules<'_>,
    policy: &AccessPolicy,
    record_names: bool,
) -> Result<LoadedProject, LoadError> {
    let graph = resolve_graph_with_policy(root, policy).map_err(|error| {
        if error.message == "package manifest access denied by request policy" {
            LoadError::AccessDenied
        } else {
            LoadError::Package {
                root: root.to_path_buf(),
                error,
            }
        }
    })?;
    if lock == LockPolicy::Write && !policy.is_permissive() {
        return Err(LoadError::AccessDenied);
    }
    if lock == LockPolicy::Verify && !policy.is_permissive() {
        verify_lockfile(root, &graph.lock_contents, policy)?;
    } else if let Some(locked) = lock.update_mode() {
        update_lockfile(root, &graph.lock_contents, locked).map_err(|error| {
            LoadError::Package {
                root: root.to_path_buf(),
                error,
            }
        })?;
    }
    let mut modules = load_graph_sources(&graph, policy, record_names)?;
    modules.extend(generated(root, &graph.root_name, policy)?);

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

fn verify_lockfile(root: &Path, expected: &str, policy: &AccessPolicy) -> Result<(), LoadError> {
    let path = root.join("Package.lock");
    for operation in [FileOperation::CheckExistence, FileOperation::QueryMetadata] {
        authorize(policy, FileClass::Metadata, operation, &path)
            .map_err(|AccessDenied| LoadError::AccessDenied)?;
    }
    authorize(
        policy,
        FileClass::Metadata,
        FileOperation::ReadContent,
        &path,
    )
    .map_err(|AccessDenied| LoadError::AccessDenied)?;
    record_filesystem_event(FileOperation::ReadContent, &path);
    let contents = fs::read_to_string(&path).map_err(|_| LoadError::AccessDenied)?;
    if contents != expected {
        return Err(LoadError::AccessDenied);
    }
    Ok(())
}

fn load_graph_sources(
    graph: &PackageGraph,
    policy: &AccessPolicy,
    record_names: bool,
) -> Result<Vec<ModuleSource>, LoadError> {
    let mut modules = Vec::new();
    for package in &graph.packages {
        let source_root = package.root.join("Sources");
        authorize(
            policy,
            FileClass::Source,
            FileOperation::ResolveSymlink,
            &source_root,
        )
        .map_err(|AccessDenied| LoadError::AccessDenied)?;
        authorize(
            policy,
            FileClass::Source,
            FileOperation::QueryMetadata,
            &source_root,
        )
        .map_err(|AccessDenied| LoadError::AccessDenied)?;
        validate_source_root(&package.root, &source_root).map_err(|error| {
            LoadError::InvalidSourceRoot {
                path: source_root.clone(),
                error,
            }
        })?;
        let mut paths = Vec::new();
        collect_sources_with_policy(&source_root, &mut paths, policy).map_err(
            |error| match error {
                SourceCollectError::Denied => LoadError::AccessDenied,
                SourceCollectError::Io(error) => LoadError::ModuleIo {
                    path: source_root.clone(),
                    error,
                },
            },
        )?;
        paths.sort();
        for source_path in paths {
            authorize(
                policy,
                FileClass::Source,
                FileOperation::ReadContent,
                &source_path,
            )
            .map_err(|AccessDenied| LoadError::AccessDenied)?;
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
            let (program, names) = if record_names {
                parse_with_names(&source).map(|(program, names)| (program, Some(names)))
            } else {
                parse(&source).map(|program| (program, None))
            }
            .map_err(|error| LoadError::Frontend {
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
                names,
            });
        }
    }
    Ok(modules)
}

pub(super) enum SourceCollectError {
    Denied,
    Io(std::io::Error),
}

pub(super) fn collect_sources_with_policy(
    directory: &Path,
    files: &mut Vec<PathBuf>,
    policy: &AccessPolicy,
) -> Result<(), SourceCollectError> {
    authorize(
        policy,
        FileClass::Source,
        FileOperation::EnumerateDirectory,
        directory,
    )
    .map_err(|AccessDenied| SourceCollectError::Denied)?;
    record_filesystem_event(FileOperation::EnumerateDirectory, directory);
    let mut entries = fs::read_dir(directory)
        .map_err(SourceCollectError::Io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(SourceCollectError::Io)?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        authorize_lookup(
            policy,
            FileClass::Source,
            FileOperation::DiscoverEntry,
            &path,
        )
        .map_err(|AccessDenied| SourceCollectError::Denied)?;
        authorize_lookup(
            policy,
            FileClass::Source,
            FileOperation::QueryMetadata,
            &path,
        )
        .map_err(|AccessDenied| SourceCollectError::Denied)?;
        record_filesystem_event(FileOperation::QueryMetadata, &path);
        let file_type = entry.file_type().map_err(SourceCollectError::Io)?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_sources_with_policy(&path, files, policy)?;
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

#[cfg(test)]
mod access_policy_tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};

    use super::{LockPolicy, load_project_sources_with_policy};
    use crate::LoadError;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn take_filesystem_events() -> Vec<(FileOperation, PathBuf)> {
        super::FILESYSTEM_EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()))
    }

    struct Package(PathBuf);

    impl Package {
        fn new() -> Self {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir()
                .join(format!("ashe-loader-policy-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("Sources")).expect("create Sources");
            fs::write(
                root.join("Package.ashe"),
                "package \"Demo\" { version \"0.1.0\" }\n",
            )
            .expect("write manifest");
            fs::write(root.join("Sources/main.ashe"), "fn main() {}\n").expect("write source");
            Self(root.canonicalize().expect("canonical package"))
        }
    }

    impl Drop for Package {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn grants(class: FileClass, operations: &[FileOperation]) -> Vec<AccessGrant> {
        operations
            .iter()
            .map(|operation| AccessGrant::new(class, *operation))
            .collect()
    }

    fn manifest_grants() -> Vec<AccessGrant> {
        grants(
            FileClass::Manifest,
            &[
                FileOperation::ResolveSymlink,
                FileOperation::CheckExistence,
                FileOperation::QueryMetadata,
                FileOperation::ReadContent,
            ],
        )
    }

    fn source_grants(read: bool) -> Vec<AccessGrant> {
        let mut operations = vec![
            FileOperation::ResolveSymlink,
            FileOperation::CheckExistence,
            FileOperation::QueryMetadata,
            FileOperation::EnumerateDirectory,
            FileOperation::DiscoverEntry,
        ];
        if read {
            operations.push(FileOperation::ReadContent);
        }
        grants(FileClass::Source, &operations)
    }

    fn no_generated(
        _root: &Path,
        _package: &str,
        _policy: &AccessPolicy,
    ) -> Result<Vec<ashe_modules::ModuleSource>, LoadError> {
        Ok(Vec::new())
    }

    #[test]
    fn denied_source_content_never_reaches_the_reader() {
        let package = Package::new();
        let mut allowed = manifest_grants();
        allowed.push(AccessGrant::new(
            FileClass::Manifest,
            FileOperation::DiscoverEntry,
        ));
        allowed.extend(source_grants(false));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let _ = crate::read::take_source_reads();

        assert!(matches!(
            load_project_sources_with_policy(
                &package.0,
                LockPolicy::Ignore,
                &no_generated,
                &policy
            ),
            Err(LoadError::AccessDenied)
        ));
        assert!(crate::read::take_source_reads().is_empty());
    }

    #[test]
    fn a_new_request_with_revoked_source_access_does_not_reuse_loaded_content() {
        let package = Package::new();
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let initial =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid initial policy");
        let loaded = load_project_sources_with_policy(
            &package.0,
            LockPolicy::Ignore,
            &no_generated,
            &initial,
        )
        .unwrap_or_else(|_| panic!("the initial request can read the source"));
        assert_eq!(loaded.modules().len(), 1);

        let mut revoked = manifest_grants();
        revoked.extend(source_grants(false));
        let next_request =
            AccessPolicy::restrictive([package.0.clone()], revoked).expect("valid new policy");
        let _ = crate::read::take_source_reads();

        assert!(matches!(
            load_project_sources_with_policy(
                &package.0,
                LockPolicy::Ignore,
                &no_generated,
                &next_request
            ),
            Err(LoadError::AccessDenied)
        ));
        assert!(crate::read::take_source_reads().is_empty());
        // Revocation governs the next request; it does not rewrite an active
        // request's already loaded values.
        assert_eq!(loaded.modules()[0].source, "fn main() {}\n");
    }

    #[test]
    fn a_transitive_denial_returns_no_partial_project_or_generated_modules() {
        let package = Package::new();
        let dependency = package.0.with_file_name(format!(
            "{}-private",
            package.0.file_name().unwrap().to_string_lossy()
        ));
        let _ = fs::remove_dir_all(&dependency);
        fs::create_dir_all(&dependency).expect("create dependency");
        fs::write(
            dependency.join("Package.ashe"),
            "package \"Private\" { version \"0.1.0\" }\n",
        )
        .expect("write dependency manifest");
        let dependency_name = dependency.file_name().unwrap().to_string_lossy();
        fs::write(
            package.0.join("Package.ashe"),
            format!(
                "package \"Demo\" {{ version \"0.1.0\" dependencies {{ package \"Private\" path \"../{dependency_name}\" }} }}\n"
            ),
        )
        .expect("declare dependency");
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let generated_called = Cell::new(false);
        let generated = |_root: &Path,
                         _name: &str,
                         _policy: &AccessPolicy|
         -> Result<Vec<ashe_modules::ModuleSource>, LoadError> {
            generated_called.set(true);
            Ok(Vec::new())
        };
        let _ = crate::read::take_source_reads();

        let result =
            load_project_sources_with_policy(&package.0, LockPolicy::Ignore, &generated, &policy);

        assert!(matches!(result, Err(LoadError::AccessDenied)));
        assert!(crate::read::take_source_reads().is_empty());
        assert!(!generated_called.get());
        let _ = fs::remove_dir_all(dependency);
    }

    #[test]
    fn generated_provider_receives_the_request_policy_and_cannot_expand_it() {
        let package = Package::new();
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let generated_path = package.0.join("Generated/bridge.ashe");
        let provider_called = Cell::new(false);
        let generated = |root: &Path,
                         _name: &str,
                         request: &AccessPolicy|
         -> Result<Vec<ashe_modules::ModuleSource>, LoadError> {
            provider_called.set(true);
            assert_eq!(request, &policy);
            assert_eq!(
                request.decide(
                    FileClass::GeneratedModule,
                    FileOperation::ReadContent,
                    &root.join("Generated/bridge.ashe")
                ),
                ashe_package::AccessDecision::Denied
            );
            assert!(!generated_path.exists());
            Err(LoadError::AccessDenied)
        };

        assert!(matches!(
            load_project_sources_with_policy(&package.0, LockPolicy::Ignore, &generated, &policy),
            Err(LoadError::AccessDenied)
        ));
        assert!(provider_called.get());
    }

    #[test]
    fn denied_discovery_never_reaches_entry_metadata() {
        let package = Package::new();
        let mut allowed = manifest_grants();
        allowed.extend(grants(
            FileClass::Source,
            &[
                FileOperation::ResolveSymlink,
                FileOperation::CheckExistence,
                FileOperation::QueryMetadata,
                FileOperation::EnumerateDirectory,
                FileOperation::ReadContent,
            ],
        ));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let _ = take_filesystem_events();

        assert!(matches!(
            load_project_sources_with_policy(
                &package.0,
                LockPolicy::Ignore,
                &no_generated,
                &policy
            ),
            Err(LoadError::AccessDenied)
        ));
        let events = take_filesystem_events();
        assert_eq!(
            events,
            vec![(FileOperation::EnumerateDirectory, package.0.join("Sources"))]
        );
    }

    #[test]
    fn package_root_can_be_discovered_without_authorizing_its_parent() {
        let package = Package::new();
        let mut allowed = manifest_grants();
        allowed.push(AccessGrant::new(
            FileClass::Manifest,
            FileOperation::DiscoverEntry,
        ));
        allowed.extend(source_grants(true));
        allowed.extend(grants(
            FileClass::Metadata,
            &[
                FileOperation::ResolveSymlink,
                FileOperation::CheckExistence,
                FileOperation::QueryMetadata,
            ],
        ));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");

        let discovered = match super::project_root_with_policy(&package.0, &policy) {
            Ok(discovered) => discovered,
            Err(_) => panic!("authorized package root is discoverable"),
        };
        assert_eq!(discovered, Some(package.0.clone()));
    }

    #[test]
    fn allowed_sources_keep_their_logical_path_under_a_restrictive_policy() {
        let package = Package::new();
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let loaded = load_project_sources_with_policy(
            &package.0,
            LockPolicy::Ignore,
            &no_generated,
            &policy,
        )
        .unwrap_or_else(|_| panic!("allowed source is loaded"));
        assert_eq!(loaded.modules()[0].display_path, "Sources/main.ashe");
        assert_eq!(loaded.modules()[0].id.logical_path, ["main"]);
    }

    #[cfg(unix)]
    #[test]
    fn internal_sources_symlink_keeps_logical_module_identity() {
        let package = Package::new();
        let target = package.0.join("real-sources");
        fs::rename(package.0.join("Sources"), &target).expect("move source tree");
        std::os::unix::fs::symlink("real-sources", package.0.join("Sources"))
            .expect("link internal source tree");
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");

        let loaded = load_project_sources_with_policy(
            &package.0,
            LockPolicy::Ignore,
            &no_generated,
            &policy,
        )
        .unwrap_or_else(|_| panic!("internal source link is allowed"));
        assert_eq!(loaded.modules()[0].display_path, "Sources/main.ashe");
        assert_eq!(loaded.modules()[0].id.logical_path, ["main"]);
    }

    #[cfg(unix)]
    #[test]
    fn nested_source_symlink_is_skipped_without_resolving_its_external_target() {
        let package = Package::new();
        let outside = package.0.with_file_name(format!(
            "{}-nested-target",
            package.0.file_name().unwrap().to_string_lossy()
        ));
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&outside).expect("create outside source tree");
        fs::write(outside.join("secret.ashe"), "fn hidden() {}\n").expect("write target source");
        std::os::unix::fs::symlink(&outside, package.0.join("Sources/ignored"))
            .expect("link nested source entry outside package");
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let _ = crate::read::take_source_reads();

        let loaded = load_project_sources_with_policy(
            &package.0,
            LockPolicy::Ignore,
            &no_generated,
            &policy,
        )
        .unwrap_or_else(|_| panic!("authorized source tree loads and skips nested symlinks"));
        assert_eq!(loaded.modules().len(), 1);
        assert!(
            crate::read::take_source_reads()
                .iter()
                .all(|path| !path.starts_with(&outside))
        );
        let _ = fs::remove_dir_all(outside);
    }

    #[cfg(unix)]
    #[test]
    fn sources_link_to_similar_prefix_is_denied_before_source_read() {
        let package = Package::new();
        let outside = package.0.with_file_name(format!(
            "{}-outside",
            package.0.file_name().unwrap().to_string_lossy()
        ));
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&outside).expect("create sibling package");
        fs::write(
            outside.join("Package.ashe"),
            "package \"Outside\" { version \"0.1.0\" }\n",
        )
        .expect("write sibling manifest");
        fs::create_dir_all(outside.join("Sources")).expect("create sibling sources");
        fs::write(outside.join("Sources/main.ashe"), "fn secret() {}\n")
            .expect("write sibling source");
        fs::remove_dir_all(package.0.join("Sources")).expect("remove original Sources");
        std::os::unix::fs::symlink(&outside, package.0.join("Sources"))
            .expect("link outside source tree");
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let _ = crate::read::take_source_reads();

        assert!(matches!(
            load_project_sources_with_policy(
                &package.0,
                LockPolicy::Ignore,
                &no_generated,
                &policy
            ),
            Err(LoadError::AccessDenied)
        ));
        assert!(crate::read::take_source_reads().is_empty());
        let _ = fs::remove_dir_all(outside);
    }

    #[cfg(unix)]
    #[test]
    fn independently_authorized_external_sources_still_fail_package_containment() {
        let package = Package::new();
        let outside = package.0.with_file_name(format!(
            "{}-shared",
            package.0.file_name().unwrap().to_string_lossy()
        ));
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&outside).expect("create shared source root");
        fs::write(outside.join("main.ashe"), "fn shared() {}\n").expect("write source");
        fs::remove_dir_all(package.0.join("Sources")).expect("remove original Sources");
        std::os::unix::fs::symlink(&outside, package.0.join("Sources"))
            .expect("link shared source tree");
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy = AccessPolicy::restrictive([package.0.clone(), outside.clone()], allowed)
            .expect("valid policy roots");

        assert!(matches!(
            load_project_sources_with_policy(
                &package.0,
                LockPolicy::Ignore,
                &no_generated,
                &policy
            ),
            Err(LoadError::InvalidSourceRoot { .. })
        ));
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn restrictive_write_lock_policy_is_denied_before_writing() {
        let package = Package::new();
        let policy = AccessPolicy::restrictive([package.0.clone()], manifest_grants())
            .expect("valid policy roots");
        assert!(matches!(
            load_project_sources_with_policy(&package.0, LockPolicy::Write, &no_generated, &policy),
            Err(LoadError::AccessDenied)
        ));
        assert!(!package.0.join("Package.lock").exists());
    }

    #[test]
    fn lock_metadata_denial_happens_before_lock_content_read() {
        let package = Package::new();
        let legacy =
            |_root: &Path, _name: &str| -> Result<Vec<ashe_modules::ModuleSource>, LoadError> {
                Ok(Vec::new())
            };
        crate::project::load_project_sources(&package.0, LockPolicy::Write, &legacy)
            .unwrap_or_else(|_| panic!("create fixture lockfile"));
        let mut allowed = manifest_grants();
        allowed.extend(source_grants(true));
        let policy =
            AccessPolicy::restrictive([package.0.clone()], allowed).expect("valid policy roots");
        let _ = take_filesystem_events();

        assert!(matches!(
            load_project_sources_with_policy(
                &package.0,
                LockPolicy::Verify,
                &no_generated,
                &policy
            ),
            Err(LoadError::AccessDenied)
        ));
        let lock = package.0.join("Package.lock");
        assert!(take_filesystem_events().iter().all(|(operation, path)| {
            *operation != FileOperation::ReadContent || path != &lock
        }));
    }
}
