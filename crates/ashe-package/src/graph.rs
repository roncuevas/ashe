#[cfg(test)]
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use ashe_lexer::Span;

use crate::access_policy::{AccessDecision, AccessPolicy, FileClass, FileOperation};
use crate::{Manifest, ManifestError, parse_manifest};

const LOCKFILE_NAME: &str = "Package.lock";
const MANIFEST_NAME: &str = "Package.ashe";
const MANIFEST_ACCESS_DENIED: &str = "package manifest access denied by request policy";
const MANIFEST_PATH_OPERATIONS: [FileOperation; 3] = [
    FileOperation::ResolveSymlink,
    FileOperation::CheckExistence,
    FileOperation::QueryMetadata,
];
const EFFECTIVE_MANIFEST_OPERATIONS: [FileOperation; 4] = [
    FileOperation::ResolveSymlink,
    FileOperation::CheckExistence,
    FileOperation::QueryMetadata,
    FileOperation::ReadContent,
];

#[cfg(test)]
thread_local! {
    static MANIFEST_READS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct DependencyEdge {
    pub from: String,
    pub to: String,
    /// Normalized path relative to the containing package manifest.
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPackage {
    pub manifest: Manifest,
    /// Canonical path used only for filesystem access, never package identity.
    pub root: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageGraph {
    pub root_name: String,
    pub packages: Vec<ResolvedPackage>,
    pub edges: Vec<DependencyEdge>,
    pub direct_dependencies: BTreeMap<String, Vec<String>>,
    pub lock_contents: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageError {
    pub manifest_path: PathBuf,
    pub span: Option<Span>,
    pub message: String,
}

pub fn resolve_graph(root: &Path) -> Result<PackageGraph, PackageError> {
    resolve_graph_with_policy(root, &AccessPolicy::permissive())
}

pub fn resolve_graph_with_policy(
    root: &Path,
    policy: &AccessPolicy,
) -> Result<PackageGraph, PackageError> {
    let mut resolver = Resolver {
        packages: BTreeMap::new(),
        edges: BTreeSet::new(),
        direct_dependencies: BTreeMap::new(),
        stack: Vec::new(),
        policy,
    };
    let root_name = resolver.visit(root, None)?;
    let packages = resolver.packages.into_values().collect::<Vec<_>>();
    let edges = resolver.edges.into_iter().collect::<Vec<_>>();
    let lock_contents = render_lockfile(&packages, &edges);
    Ok(PackageGraph {
        root_name,
        packages,
        edges,
        direct_dependencies: resolver.direct_dependencies,
        lock_contents,
    })
}

pub fn update_lockfile(root: &Path, contents: &str, locked: bool) -> Result<(), PackageError> {
    let path = root.join(LOCKFILE_NAME);
    match fs::read_to_string(&path) {
        Ok(existing) if existing == contents => return Ok(()),
        Ok(_) if locked => {
            return Err(PackageError {
                manifest_path: path,
                span: None,
                message: "lockfile is stale; run the command without `--locked` to update it"
                    .into(),
            });
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && locked => {
            return Err(PackageError {
                manifest_path: path,
                span: None,
                message: "lockfile is missing; run the command without `--locked` to create it"
                    .into(),
            });
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(PackageError {
                manifest_path: path,
                span: None,
                message: format!("cannot read lockfile: {error}"),
            });
        }
        _ => {}
    }
    if locked {
        unreachable!("all locked mismatch cases returned above")
    }
    write_atomic(&path, contents).map_err(|error| PackageError {
        manifest_path: path,
        span: None,
        message: format!("cannot update lockfile atomically: {error}"),
    })
}

struct Resolver<'policy> {
    packages: BTreeMap<String, ResolvedPackage>,
    edges: BTreeSet<DependencyEdge>,
    direct_dependencies: BTreeMap<String, Vec<String>>,
    stack: Vec<String>,
    policy: &'policy AccessPolicy,
}

impl Resolver<'_> {
    fn visit(
        &mut self,
        root: &Path,
        expected: Option<ExpectedPackage<'_>>,
    ) -> Result<String, PackageError> {
        let (canonical_root, manifest_path, source) = if self.policy.is_permissive() {
            let canonical_root = root.canonicalize().map_err(|error| PackageError {
                manifest_path: root.join(MANIFEST_NAME),
                span: expected.map(|dependency| dependency.span),
                message: format!("local dependency path does not resolve to a package: {error}"),
            })?;
            let manifest_path = canonical_root.join(MANIFEST_NAME);
            let source = read_manifest_contents(&manifest_path).map_err(|error| PackageError {
                manifest_path: manifest_path.clone(),
                span: expected.map(|dependency| dependency.span),
                message: format!("cannot read package manifest: {error}"),
            })?;
            (canonical_root, manifest_path, source)
        } else {
            self.read_restricted_manifest(root, expected)?
        };
        let mut manifest =
            parse_manifest(&source).map_err(|errors| manifest_error(&manifest_path, errors))?;
        if let Some(dependency) = expected
            && manifest.name != dependency.name
        {
            return Err(PackageError {
                manifest_path,
                span: Some(dependency.span),
                message: format!(
                    "dependency is declared as `{}` but its manifest names `{}`",
                    dependency.name, manifest.name
                ),
            });
        }
        if self.stack.contains(&manifest.name) {
            let cycle = self
                .stack
                .iter()
                .chain(std::iter::once(&manifest.name))
                .cloned()
                .collect::<Vec<_>>();
            return Err(PackageError {
                manifest_path,
                span: expected.map(|dependency| dependency.span),
                message: format!("package dependency cycle: {}", cycle.join(" -> ")),
            });
        }
        if let Some(existing) = self.packages.get(&manifest.name) {
            if existing.root != canonical_root {
                return Err(PackageError {
                    manifest_path,
                    span: expected.map(|dependency| dependency.span),
                    message: format!(
                        "package name `{}` resolves to more than one local directory",
                        manifest.name
                    ),
                });
            }
            return Ok(manifest.name);
        }

        let name = manifest.name.clone();
        let dependencies = std::mem::take(&mut manifest.dependencies);
        self.packages.insert(
            name.clone(),
            ResolvedPackage {
                manifest,
                root: canonical_root.clone(),
            },
        );
        self.stack.push(name.clone());
        let mut direct_names = Vec::new();
        for dependency in &dependencies {
            let normalized_path =
                normalize_relative_path(&dependency.path).map_err(|message| PackageError {
                    manifest_path: canonical_root.join("Package.ashe"),
                    span: Some(dependency.path_span),
                    message,
                })?;
            let child_root = canonical_root.join(Path::new(&normalized_path));
            let child_name = self.visit(
                &child_root,
                Some(ExpectedPackage {
                    name: &dependency.name,
                    span: dependency.span,
                    declaring_manifest: &manifest_path,
                }),
            )?;
            direct_names.push(child_name.clone());
            self.edges.insert(DependencyEdge {
                from: name.clone(),
                to: child_name,
                path: normalized_path,
            });
        }
        direct_names.sort();
        self.direct_dependencies.insert(name.clone(), direct_names);
        self.packages
            .get_mut(&name)
            .expect("current package remains registered while resolving dependencies")
            .manifest
            .dependencies = dependencies;
        self.stack.pop();
        Ok(name)
    }
}

#[derive(Clone, Copy)]
struct ExpectedPackage<'a> {
    name: &'a str,
    span: Span,
    declaring_manifest: &'a Path,
}

impl Resolver<'_> {
    fn read_restricted_manifest(
        &self,
        package_root: &Path,
        expected: Option<ExpectedPackage<'_>>,
    ) -> Result<(PathBuf, PathBuf, String), PackageError> {
        // Restrictive callers pass a package route already expressed against
        // the canonical request roots; resolution below still checks its target.
        // Authorize the declared spelling before canonicalization can inspect it.
        let declared_root =
            absolute_lexical_path(package_root).ok_or_else(|| access_denied(expected))?;
        let declared_manifest = declared_root.join(MANIFEST_NAME);
        self.authorize_manifest_operations(
            &declared_manifest,
            &MANIFEST_PATH_OPERATIONS,
            expected,
        )?;

        let canonical_root = package_root
            .canonicalize()
            .map_err(|_| access_denied(expected))?;
        let effective_root =
            absolute_lexical_path(&canonical_root).ok_or_else(|| access_denied(expected))?;
        self.authorize_manifest_operations(
            &effective_root.join(MANIFEST_NAME),
            &MANIFEST_PATH_OPERATIONS,
            expected,
        )?;

        // A manifest link is allowed only when its effective target remains in
        // this package, even if another authorized root contains the target.
        let declared_manifest = canonical_root.join(MANIFEST_NAME);
        self.authorize_manifest_operations(
            &declared_manifest,
            &MANIFEST_PATH_OPERATIONS,
            expected,
        )?;
        let effective_manifest = declared_manifest
            .canonicalize()
            .map_err(|_| access_denied(expected))?;
        if !effective_manifest.starts_with(&canonical_root) || effective_manifest == canonical_root
        {
            return Err(access_denied(expected));
        }
        self.authorize_manifest_operations(
            &effective_manifest,
            &EFFECTIVE_MANIFEST_OPERATIONS,
            expected,
        )?;
        let metadata = fs::metadata(&effective_manifest).map_err(|_| access_denied(expected))?;
        if !metadata.is_file() {
            return Err(access_denied(expected));
        }
        // shortcut: path checks race with later opens; use object-bound authorization to block hostile concurrent changes.
        let source =
            read_manifest_contents(&effective_manifest).map_err(|_| access_denied(expected))?;
        Ok((canonical_root, declared_manifest, source))
    }

    fn authorize_manifest_operations(
        &self,
        path: &Path,
        operations: &[FileOperation],
        expected: Option<ExpectedPackage<'_>>,
    ) -> Result<(), PackageError> {
        if operations.iter().any(|operation| {
            self.policy.decide(FileClass::Manifest, *operation, path) == AccessDecision::Denied
        }) {
            return Err(access_denied(expected));
        }
        Ok(())
    }
}

fn access_denied(expected: Option<ExpectedPackage<'_>>) -> PackageError {
    PackageError {
        manifest_path: access_error_path(expected),
        span: expected.map(|dependency| dependency.span),
        message: MANIFEST_ACCESS_DENIED.into(),
    }
}

fn access_error_path(expected: Option<ExpectedPackage<'_>>) -> PathBuf {
    expected.map_or_else(
        || PathBuf::from(MANIFEST_NAME),
        |item| item.declaring_manifest.into(),
    )
}

fn absolute_lexical_path(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized.is_absolute().then_some(normalized)
}

fn read_manifest_contents(path: &Path) -> std::io::Result<String> {
    #[cfg(test)]
    MANIFEST_READS.with(|reads| reads.borrow_mut().push(path.to_path_buf()));
    fs::read_to_string(path)
}

#[cfg(test)]
pub(super) fn take_manifest_reads() -> Vec<PathBuf> {
    MANIFEST_READS.with(|reads| std::mem::take(&mut *reads.borrow_mut()))
}

fn manifest_error(path: &Path, errors: Vec<ManifestError>) -> PackageError {
    let error = errors
        .into_iter()
        .next()
        .expect("manifest parser returns at least one error");
    PackageError {
        manifest_path: path.to_path_buf(),
        span: Some(error.span),
        message: error.message,
    }
}

fn normalize_relative_path(path: &str) -> Result<String, String> {
    if path.starts_with('/') || path.contains('\\') || path.as_bytes().get(1) == Some(&b':') {
        return Err("dependency paths must be portable relative paths using `/` separators".into());
    }
    let mut parts: Vec<&str> = Vec::new();
    for component in Path::new(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else {
                    parts.push("..");
                }
            }
            Component::Normal(part) => {
                let Some(part) = part.to_str() else {
                    return Err("dependency path is not valid UTF-8".into());
                };
                parts.push(part);
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("dependency paths must be relative".into());
            }
        }
    }
    if parts.is_empty() {
        return Err("dependency path cannot refer to the current package".into());
    }
    Ok(parts.join("/"))
}

fn render_lockfile(packages: &[ResolvedPackage], edges: &[DependencyEdge]) -> String {
    let mut output = String::from("ashe-lock 1\n");
    for package in packages {
        output.push_str(&format!(
            "package {} version {}\n",
            quote(&package.manifest.name),
            quote(&package.manifest.version)
        ));
    }
    for edge in edges {
        output.push_str(&format!(
            "dependency {} -> {} path {}\n",
            quote(&edge.from),
            quote(&edge.to),
            quote(&edge.path)
        ));
    }
    output
}

fn quote(value: &str) -> String {
    let mut result = String::from("\"");
    for character in value.chars() {
        match character {
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            '\\' => result.push_str("\\\\"),
            '"' => result.push_str("\\\""),
            character => result.push(character),
        }
    }
    result.push('"');
    result
}

fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for attempt in 0..32 {
        let temporary = parent.join(format!(
            ".Package.lock.{}.{}.tmp",
            std::process::id(),
            attempt
        ));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let result = file
            .write_all(contents.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        return Ok(());
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unable to reserve a temporary lockfile path",
    ))
}
