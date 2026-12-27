//! Read-only symbol and reference queries over an Ashe package (AI-2).
//!
//! The query reads files, never writes them (`Package.lock` is ignored), runs
//! no process, and never lowers to IR or LLVM. It fails closed: any loading,
//! resolution, or analysis error is returned and no symbol list is produced.

mod collect;
mod references;
mod signature;
mod symbol;

use std::path::Path;

use ashe_loader::{GeneratedModules, LoadError, LoadedProject, LockPolicy, load_project_sources};
use ashe_modules::{Reference, ResolvedModules, SourceFile};
use ashe_semantics::{SemanticError, analyze, analyze_library};

pub use references::{Origin, Place, ReferenceQuery, References, package_references};
pub use symbol::{Kind, Location, Namespace, SymbolId, SymbolRecord, visibility_text};

/// Why a query could not answer. Errors carry the data the CLI needs to
/// print the existing diagnostics.
pub enum QueryError {
    /// Loading or resolution failed.
    Load(LoadError),
    /// Semantic analysis rejected the package. `files` map global spans back
    /// to their source files for diagnostics.
    Semantic {
        errors: Vec<SemanticError>,
        files: Vec<SourceFile>,
    },
    /// The package is fine, but no listed declaration has this identity.
    UnknownSymbol(String),
    /// The package is fine, but this file and offset name no top-level symbol.
    NoSymbolAtPosition { file: String, offset: usize },
}

/// Lists the top-level declarations of the package rooted at `root`, sorted by
/// `(package, module, file, range.start)`.
///
/// `generated` supplies the root package's generated modules, as it does for
/// `check`; the loader calls it for that package only.
pub fn package_symbols(
    root: &Path,
    generated: GeneratedModules<'_>,
) -> Result<Vec<SymbolRecord>, QueryError> {
    let project = load(root, generated)?;
    let records = collect::package_declarations(project.modules(), project.root_name());
    let resolved = project.clone().resolve().map_err(QueryError::Load)?;
    check(resolved)?;
    Ok(records)
}

/// Loads a package for any query: same discovery as `check`, lockfile ignored.
fn load(root: &Path, generated: GeneratedModules<'_>) -> Result<LoadedProject, QueryError> {
    load_project_sources(root, LockPolicy::Ignore, generated).map_err(QueryError::Load)
}

/// Resolves and records. The same gate as [`package_symbols`], plus what the
/// resolver decided.
fn load_references(project: &LoadedProject) -> Result<Vec<Reference>, QueryError> {
    let (resolved, references) = project
        .clone()
        .resolve_recording()
        .map_err(QueryError::Load)?;
    check(resolved)?;
    Ok(references)
}

/// The semantic gate every query shares.
fn check(resolved: ResolvedModules) -> Result<(), QueryError> {
    // A package with `fn main` is checked as `check` checks it. A library package
    // is queryable without one, and must use library mode: with a missing-entry
    // error in the list, `analyze` skips generic instance expansion.
    let has_entry_point = resolved.program.functions.iter().any(|f| f.name == "main");
    let gate = if has_entry_point {
        analyze
    } else {
        analyze_library
    };
    gate(&resolved.source, &resolved.program)
        .map(drop)
        .map_err(|errors| QueryError::Semantic {
            errors,
            files: resolved.files,
        })
}
