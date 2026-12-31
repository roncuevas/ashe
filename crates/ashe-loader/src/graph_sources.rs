//! Reads and parses the sources of every package of a resolved graph.

use std::fs;
use std::path::{Path, PathBuf};

use ashe_modules::{ModuleId, ModuleSource};
use ashe_package::{AccessPolicy, FileClass, FileOperation, PackageGraph};
use ashe_parser::{parse, parse_with_names};

use crate::access::{AccessDenied, authorize, authorize_lookup};
use crate::error::LoadError;
use crate::project::record_filesystem_event;
use crate::read::read_source;
use crate::sources::{LAYOUT_MESSAGE, module_path, validate_source_root};

pub(crate) fn load_graph_sources(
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

pub(crate) enum SourceCollectError {
    Denied,
    Io(std::io::Error),
}

pub(crate) fn collect_sources_with_policy(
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
