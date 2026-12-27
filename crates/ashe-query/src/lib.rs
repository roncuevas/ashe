//! Read-only symbol queries over an Ashe package (AI-2 slice 1).
//!
//! The query reads files, never writes them (`Package.lock` is ignored), runs
//! no process, and never lowers to IR or LLVM. It fails closed: any loading,
//! resolution, or analysis error is returned and no symbol list is produced.

mod collect;
mod signature;
mod symbol;

use std::path::Path;

use ashe_loader::{GeneratedModules, LoadError, LockPolicy, load_project_sources};
use ashe_modules::SourceFile;
use ashe_semantics::{SemanticError, analyze, analyze_library};

pub use symbol::{Kind, Location, Namespace, SymbolId, SymbolRecord, visibility_text};

/// Why a package could not be listed. Errors carry the data the CLI needs to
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
    let project =
        load_project_sources(root, LockPolicy::Ignore, generated).map_err(QueryError::Load)?;
    let records = collect::package_declarations(project.modules(), project.root_name());
    let resolved = project.clone().resolve().map_err(QueryError::Load)?;
    // A package with `fn main` is checked as `check` checks it. A library package
    // is listable without one, and must use library mode: with a missing-entry
    // error in the list, `analyze` skips generic instance expansion.
    let has_entry_point = resolved.program.functions.iter().any(|f| f.name == "main");
    let gate = if has_entry_point {
        analyze
    } else {
        analyze_library
    };
    if let Err(errors) = gate(&resolved.source, &resolved.program) {
        return Err(QueryError::Semantic {
            errors,
            files: resolved.files,
        });
    }
    Ok(records)
}
