use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ashe_modules::{ModuleId, ModuleSource, ResolvedModules, resolve};
use ashe_package::{AccessPolicy, FileClass, FileOperation};
use ashe_parser::parse;

use crate::access::{AccessDenied, authorize};
use crate::error::LoadError;
use crate::project::{
    GeneratedModules, LockPolicy, PolicyGeneratedModules, project_root_with_policy,
};
use crate::read::read_source;

pub(crate) const LAYOUT_MESSAGE: &str = "source file name must be valid UTF-8 and end in `.ashe`";

/// Loads a `Sources/` module tree when `path` belongs to one. Returns `Ok(None)`
/// for legacy standalone files, which the caller handles separately.
pub fn load_for_source(
    path: &Path,
    lock: LockPolicy,
    generated: GeneratedModules<'_>,
) -> Result<Option<ResolvedModules>, LoadError> {
    let policy = AccessPolicy::permissive();
    let provider = |root: &Path, name: &str, _policy: &AccessPolicy| generated(root, name);
    load_for_source_with_policy(path, lock, &provider, &policy)
}

/// Loads a source or package using one immutable authorization snapshot.
pub fn load_for_source_with_policy(
    path: &Path,
    lock: LockPolicy,
    generated: PolicyGeneratedModules<'_>,
    policy: &AccessPolicy,
) -> Result<Option<ResolvedModules>, LoadError> {
    if let Some(root) = project_root_with_policy(path, policy)? {
        return crate::project::load_project_with_policy(&root, lock, generated, policy).map(Some);
    }
    let Some((source_root, package_root)) = source_root(path) else {
        return Ok(None);
    };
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
    validate_source_root(&package_root, &source_root).map_err(|error| {
        LoadError::InvalidSourceRoot {
            path: source_root.clone(),
            error,
        }
    })?;
    let mut paths = Vec::new();
    collect_sources_with_policy(&source_root, &mut paths, policy).map_err(|error| match error {
        crate::graph_sources::SourceCollectError::Denied => LoadError::AccessDenied,
        crate::graph_sources::SourceCollectError::Io(error) => LoadError::ModuleIo {
            path: source_root.clone(),
            error,
        },
    })?;
    paths.sort();

    let package = package_identity(&package_root);
    let mut modules = Vec::with_capacity(paths.len());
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
        let display_path = source_path
            .strip_prefix(&package_root)
            .unwrap_or(&source_path)
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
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
                package: package.clone(),
                logical_path,
            },
            display_path,
            source,
            program,
            names: None,
        });
    }

    let diagnostic_sources = modules.clone();
    resolve(modules, &BTreeMap::new())
        .map(Some)
        .map_err(|errors| LoadError::Resolve {
            errors,
            sources: diagnostic_sources,
        })
}

pub(crate) fn validate_source_root(package_root: &Path, source_root: &Path) -> std::io::Result<()> {
    // Callers keep using the lexical root for traversal and stable module paths.
    let canonical_package = if package_root.as_os_str().is_empty() {
        Path::new(".").canonicalize()?
    } else {
        package_root.canonicalize()?
    };
    let canonical_sources = source_root.canonicalize()?;
    if !fs::metadata(&canonical_sources)?.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotADirectory,
            "resolved `Sources/` is not a directory",
        ));
    }
    if canonical_sources == canonical_package || !canonical_sources.starts_with(&canonical_package)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "`Sources/` must resolve to a directory strictly inside its package root",
        ));
    }
    Ok(())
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

fn collect_sources_with_policy(
    directory: &Path,
    files: &mut Vec<PathBuf>,
    policy: &AccessPolicy,
) -> Result<(), crate::graph_sources::SourceCollectError> {
    crate::graph_sources::collect_sources_with_policy(directory, files, policy)
}

pub(crate) fn module_path(source_root: &Path, path: &Path) -> Option<Vec<String>> {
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

pub(crate) fn package_identity(package_root: &Path) -> String {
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

#[cfg(test)]
mod tests {
    use super::validate_source_root;
    use std::path::Path;

    #[test]
    fn empty_lexical_package_root_means_current_directory() {
        assert!(validate_source_root(Path::new(""), Path::new("src")).is_ok());
    }
}
