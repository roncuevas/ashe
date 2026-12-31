//! Read-only symbol, reference and type queries over an Ashe package (AI-2).
//!
//! The query reads files, never writes them (`Package.lock` is ignored), runs
//! no process, and never lowers to IR or LLVM. It fails closed: any loading,
//! resolution, or analysis error is returned and no symbol list is produced.

mod collect;
mod locals;
mod members;
mod neighborhood;
mod nodes;
mod positions;
mod references;
mod signature;
mod snapshot;
mod symbol;
mod type_text;
mod types;

use std::path::Path;

use ashe_loader::PolicyGeneratedModules;
use ashe_loader::{GeneratedModules, LoadError};
use ashe_modules::SourceFile;
use ashe_package::AccessPolicy;
use ashe_semantics::SemanticError;

pub use ashe_parser::{
    Comment, CommentOwner, Name, NameRole, Node, NodeId, NodeIndex, NodeKind, NodeText,
};

pub use neighborhood::{DeclarationQuery, Declared, Neighborhood, User};
pub use nodes::{FileNodes, HandleError, NodeHandle};
pub use references::{
    Origin, Place, ReferenceQuery, References, Related, Target, package_references,
    package_references_with_policy,
};
pub use snapshot::{Facts, Snapshot};
pub use symbol::{Kind, Location, Namespace, SymbolId, SymbolRecord, visibility_text};
pub use types::{TypeSelection, TypedExpression, Types, package_types, package_types_with_policy};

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
    /// A [`Snapshot`] was asked for something it did not record; it needs
    /// these facts. The `package_*` queries always record what they ask.
    NotRecorded(Facts),
    /// The id names a member, parameter or local where a declaration is needed.
    NotTopLevel(String),
    /// The file is fine, but no declaration holds this byte.
    NoDeclarationAtPosition { file: String, offset: usize },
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
    let project = snapshot::read(root, generated)?;
    // Listed before the analysis: records built after it land in new pages and
    // raise the peak memory of a listing.
    let records = collect::package_declarations(project.modules(), project.root_name());
    let resolved = project.clone().resolve().map_err(QueryError::Load)?;
    let (_analysis, _, resolved) = snapshot::check(resolved, false)?;
    // A listing releases the program before the analysis.
    drop(resolved);
    Ok(records)
}

/// Lists package declarations after loading the request under `policy`.
///
/// The same policy is passed to the generated-module provider. Any denied
/// input fails the request without returning a partial listing.
pub fn package_symbols_with_policy(
    root: &Path,
    generated: PolicyGeneratedModules<'_>,
    policy: &AccessPolicy,
) -> Result<Vec<SymbolRecord>, QueryError> {
    Ok(Snapshot::load_with_policy(root, generated, Facts::default(), policy)?.symbols())
}
