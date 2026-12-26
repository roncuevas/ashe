//! Read-only symbol queries over an Ashe package (AI-2 slice 1).
//!
//! The query reads files, never writes them (`Package.lock` is ignored), runs
//! no process, and never lowers to IR or LLVM. It fails closed: any loading,
//! resolution, or analysis error is returned and no symbol list is produced.

mod collect;
mod signature;
mod symbol;

use std::fs;
use std::io;
use std::path::Path;

use ashe_loader::{GeneratedModules, LoadError, LockPolicy, load_project_sources};
use ashe_modules::{ModuleSource, SourceFile};
use ashe_package::resolve_graph;
use ashe_semantics::{SemanticError, SemanticErrorKind, analyze};

pub use symbol::{Kind, Location, Namespace, SymbolId, SymbolRecord, visibility_text};

/// Why a package could not be listed. Errors carry the data the CLI needs to
/// print the existing diagnostics.
pub enum QueryError {
    /// Loading or resolution failed, including the interim bridge refusal.
    Load(LoadError),
    /// Semantic analysis rejected the package. `files` map global spans back
    /// to their source files for diagnostics.
    Semantic {
        errors: Vec<SemanticError>,
        files: Vec<SourceFile>,
    },
}

/// Lists the top-level declarations of the package rooted at `root`, sorted by
/// `(package, module, file, range.start)`.
///
/// Before loading, every package in the graph (the root and each dependency)
/// is checked for generated modules, using the same triggers as the CLI: an
/// `AsheBridge.toml` at the package root, or the modules `generated` returns for
/// that root. Any such package is refused with `bridge.discovery_unavailable`
/// until bridge discovery moves into the loader (phase 0b). The query never
/// returns a partial list.
pub fn package_symbols(
    root: &Path,
    generated: GeneratedModules<'_>,
) -> Result<Vec<SymbolRecord>, QueryError> {
    let graph = resolve_graph(root).map_err(|error| {
        QueryError::Load(LoadError::Package {
            root: root.to_path_buf(),
            error,
        })
    })?;
    for package in &graph.packages {
        refuse_generated(&package.root, &package.manifest.name, generated)
            .map_err(QueryError::Load)?;
    }
    // Every generated trigger was refused above, so the loader gets no generated modules.
    let project = load_project_sources(root, LockPolicy::Ignore, &no_generated_modules)
        .map_err(QueryError::Load)?;
    let records = collect::package_declarations(project.modules(), project.root_name());
    let resolved = project.clone().resolve().map_err(QueryError::Load)?;
    if let Err(errors) = analyze(&resolved.source, &resolved.program) {
        // `check` requires `fn main()` for packages; a library package is listable
        // without one. Every other error, including invalid `main` signatures,
        // still fails the query, exactly as `check` reports it.
        let errors = errors
            .into_iter()
            .filter(|error| !matches!(error.kind, SemanticErrorKind::MissingEntryPoint))
            .collect::<Vec<_>>();
        if !errors.is_empty() {
            return Err(QueryError::Semantic {
                errors,
                files: resolved.files,
            });
        }
    }
    Ok(records)
}

fn no_generated_modules(_root: &Path, _package: &str) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

/// Refuses a package that has a recipe or that the CLI's generator would populate.
fn refuse_generated(
    root: &Path,
    package: &str,
    generated: GeneratedModules<'_>,
) -> Result<(), LoadError> {
    if recipe_exists(root) || !generated(root, package)?.is_empty() {
        return Err(bridge_unavailable(root, package));
    }
    Ok(())
}

/// A present recipe, or one that cannot be inspected, counts as present.
fn recipe_exists(root: &Path) -> bool {
    match fs::symlink_metadata(root.join("AsheBridge.toml")) {
        Ok(_) => true,
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    }
}

fn bridge_unavailable(root: &Path, package: &str) -> LoadError {
    LoadError::External {
        path: root.to_path_buf(),
        code: "bridge.discovery_unavailable",
        message: format!(
            "package `{package}` has bridge or generated modules; `ashe symbols` cannot list them until bridge discovery is available"
        ),
    }
}
