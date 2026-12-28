//! Read-only symbol and reference queries over an Ashe package (AI-2).
//!
//! The query reads files, never writes them (`Package.lock` is ignored), runs
//! no process, and never lowers to IR or LLVM. It fails closed: any loading,
//! resolution, or analysis error is returned and no symbol list is produced.

mod collect;
mod locals;
mod positions;
mod references;
mod signature;
mod symbol;

use std::path::Path;

use ashe_loader::{GeneratedModules, LoadError, LoadedProject, LockPolicy, load_project_sources};
use ashe_modules::{Reference, ResolvedModules, SourceFile};
use ashe_semantics::{LocalReferences, SemanticError, analyze, analyze_library, analyze_recording};

pub use references::{Origin, Place, ReferenceQuery, References, Target, package_references};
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
    /// The package is fine, but this file and offset name no symbol.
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

/// What the resolver and, if asked, the analyzer decided.
struct Recorded {
    references: Vec<Reference>,
    locals: LocalReferences,
    /// Maps the analyzer's spans back to modules.
    files: Vec<SourceFile>,
}

/// Resolves and records. The same gate as [`package_symbols`]; locals are
/// recorded only when the query can name one.
fn load_references(project: &LoadedProject, locals: bool) -> Result<Recorded, QueryError> {
    let (resolved, references) = project
        .clone()
        .resolve_recording()
        .map_err(QueryError::Load)?;
    let (locals, files) = if locals {
        let library = !has_entry_point(&resolved);
        match analyze_recording(&resolved.source, &resolved.program, library) {
            Ok((_, locals)) => (locals, resolved.files),
            Err(errors) => {
                return Err(QueryError::Semantic {
                    errors,
                    files: resolved.files,
                });
            }
        }
    } else {
        check(resolved)?;
        Default::default()
    };
    Ok(Recorded {
        references,
        locals,
        files,
    })
}

/// A package with `fn main` is checked as `check` checks it. A library package
/// is queryable without one, and must use library mode: with a missing-entry
/// error in the list, `analyze` skips generic instance expansion.
fn has_entry_point(resolved: &ResolvedModules) -> bool {
    resolved.program.functions.iter().any(|f| f.name == "main")
}

/// The semantic gate every query shares.
fn check(resolved: ResolvedModules) -> Result<(), QueryError> {
    let gate = if has_entry_point(&resolved) {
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
