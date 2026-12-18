use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use ashe_lexer::Span;

use crate::{Manifest, ManifestError, parse_manifest};

const LOCKFILE_NAME: &str = "Package.lock";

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
    let canonical_root = root.canonicalize().map_err(|error| PackageError {
        manifest_path: root.join("Package.ashe"),
        span: None,
        message: format!("cannot access package directory: {error}"),
    })?;
    let mut resolver = Resolver {
        packages: BTreeMap::new(),
        edges: BTreeSet::new(),
        direct_dependencies: BTreeMap::new(),
        stack: Vec::new(),
    };
    let root_name = resolver.visit(&canonical_root, None)?;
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

struct Resolver {
    packages: BTreeMap<String, ResolvedPackage>,
    edges: BTreeSet<DependencyEdge>,
    direct_dependencies: BTreeMap<String, Vec<String>>,
    stack: Vec<String>,
}

impl Resolver {
    fn visit(
        &mut self,
        root: &Path,
        expected_name: Option<(&str, Span)>,
    ) -> Result<String, PackageError> {
        let canonical_root = root.canonicalize().map_err(|error| PackageError {
            manifest_path: root.join("Package.ashe"),
            span: expected_name.map(|(_, span)| span),
            message: format!("local dependency path does not resolve to a package: {error}"),
        })?;
        let manifest_path = canonical_root.join("Package.ashe");
        let source = fs::read_to_string(&manifest_path).map_err(|error| PackageError {
            manifest_path: manifest_path.clone(),
            span: expected_name.map(|(_, span)| span),
            message: format!("cannot read package manifest: {error}"),
        })?;
        let manifest =
            parse_manifest(&source).map_err(|errors| manifest_error(&manifest_path, errors))?;
        if let Some((expected, span)) = expected_name
            && manifest.name != expected
        {
            return Err(PackageError {
                manifest_path,
                span: Some(span),
                message: format!(
                    "dependency is declared as `{expected}` but its manifest names `{}`",
                    manifest.name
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
                span: expected_name.map(|(_, span)| span),
                message: format!("package dependency cycle: {}", cycle.join(" -> ")),
            });
        }
        if let Some(existing) = self.packages.get(&manifest.name) {
            if existing.root != canonical_root {
                return Err(PackageError {
                    manifest_path,
                    span: expected_name.map(|(_, span)| span),
                    message: format!(
                        "package name `{}` resolves to more than one local directory",
                        manifest.name
                    ),
                });
            }
            return Ok(manifest.name);
        }

        let name = manifest.name.clone();
        let dependencies = manifest.dependencies.clone();
        self.packages.insert(
            name.clone(),
            ResolvedPackage {
                manifest,
                root: canonical_root.clone(),
            },
        );
        self.stack.push(name.clone());
        let mut direct_names = Vec::new();
        for dependency in dependencies {
            let normalized_path =
                normalize_relative_path(&dependency.path).map_err(|message| PackageError {
                    manifest_path: canonical_root.join("Package.ashe"),
                    span: Some(dependency.path_span),
                    message,
                })?;
            let child_root = canonical_root.join(Path::new(&normalized_path));
            let child_name = self.visit(&child_root, Some((&dependency.name, dependency.span)))?;
            direct_names.push(child_name.clone());
            self.edges.insert(DependencyEdge {
                from: name.clone(),
                to: child_name,
                path: normalized_path,
            });
        }
        direct_names.sort();
        self.direct_dependencies.insert(name.clone(), direct_names);
        self.stack.pop();
        Ok(name)
    }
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
