//! Read-only symbol, reference and type queries over an Ashe package (AI-2).
//!
//! The query reads files, never writes them (`Package.lock` is ignored), runs
//! no process, and never lowers to IR or LLVM. It fails closed: any loading,
//! resolution, or analysis error is returned and no symbol list is produced.

mod collect;
mod locals;
mod members;
mod positions;
mod references;
mod signature;
mod symbol;
mod type_text;
mod types;

use std::path::Path;

use ashe_loader::{GeneratedModules, LoadError, LoadedProject, LockPolicy, load_project_sources};
use ashe_modules::{Reference, ResolvedModules, SourceFile};
use ashe_semantics::{
    Analysis, Recorded as Analyzed, SemanticError, analyze, analyze_library, analyze_recording,
};

pub use references::{
    Origin, Place, ReferenceQuery, References, Related, Target, package_references,
};
pub use symbol::{Kind, Location, Namespace, SymbolId, SymbolRecord, visibility_text};
pub use types::{TypeSelection, TypedExpression, Types, package_types};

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
    /// The name belongs to several declarations; each answers by its id.
    AmbiguousPosition {
        file: String,
        offset: usize,
        /// Sorted bytewise.
        candidates: Vec<String>,
    },
    /// The package is fine, but this is no source file of the root package.
    UnknownFile(String),
    /// The package is fine, but no typed expression holds this byte.
    NoTypeAtPosition { file: String, offset: usize },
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
    analyzed: Analyzed,
    /// Maps the analyzer's spans back to modules.
    files: Vec<SourceFile>,
}

/// Resolves and records. The same gate as [`package_symbols`]; the analyzer
/// records only when the query can name a local or a member.
fn load_references(project: &LoadedProject, analyzed: bool) -> Result<Recorded, QueryError> {
    let (resolved, references) = project
        .clone()
        .resolve_recording()
        .map_err(QueryError::Load)?;
    let (analyzed, files) = if analyzed {
        let library = !has_entry_point(&resolved);
        match analyze_recording(&resolved.source, &resolved.program, library) {
            Ok((_, analyzed)) => (analyzed, resolved.files),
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
        analyzed,
        files,
    })
}

/// A package with `fn main` is checked as `check` checks it. A library package
/// is queryable without one, and must use library mode: with a missing-entry
/// error in the list, `analyze` skips generic instance expansion.
fn has_entry_point(resolved: &ResolvedModules) -> bool {
    resolved.program.functions.iter().any(|f| f.name == "main")
}

/// The semantic gate every query shares, with what it established.
fn check(resolved: ResolvedModules) -> Result<(Analysis, Vec<SourceFile>), QueryError> {
    let gate = if has_entry_point(&resolved) {
        analyze
    } else {
        analyze_library
    };
    match gate(&resolved.source, &resolved.program) {
        Ok(analysis) => Ok((analysis, resolved.files)),
        Err(errors) => Err(QueryError::Semantic {
            errors,
            files: resolved.files,
        }),
    }
}
