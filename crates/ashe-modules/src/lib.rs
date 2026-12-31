//! Deterministic module identity, import visibility, and source bundling.

mod resolver;

use std::fmt;

use ashe_ast::{Program, Span, Visibility};
use ashe_parser::Name;

pub use resolver::{
    DeclarationKind, canonical_name, resolve, resolve_package, resolve_package_recording,
};

/// A stable source identity. `logical_path` is relative to the package's
/// `Sources` root; filesystem paths are deliberately not part of identity.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ModuleId {
    pub package: String,
    pub logical_path: Vec<String>,
}

impl ModuleId {
    pub fn display_path(&self) -> String {
        self.logical_path.join(".")
    }

    pub fn qualified_display(&self) -> String {
        format!("{}.{}", self.package, self.display_path())
    }
}

/// Parsed source plus its diagnostic path. `display_path` must be package
/// relative; it is never consulted when computing symbol identity.
#[derive(Clone, Debug)]
pub struct ModuleSource {
    pub id: ModuleId,
    pub display_path: String,
    pub source: String,
    pub program: Program,
    /// The names of `source` with their places, when the load was asked to
    /// record them. Only queries read them.
    pub names: Option<Vec<Name>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceFile {
    pub id: ModuleId,
    pub display_path: String,
    pub source: String,
    pub global_start: usize,
    pub global_end: usize,
}

impl SourceFile {
    pub fn local_offset(&self, global_offset: usize) -> Option<usize> {
        (self.global_start..=self.global_end)
            .contains(&global_offset)
            .then(|| global_offset - self.global_start)
    }
}

/// One use of a top-level declaration, as the resolver decided it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reference {
    /// The module containing the use.
    pub module: ModuleId,
    /// The syntax node the name belongs to, relative to that module's source.
    /// The name is the first such token in it, possibly after parentheses, except
    /// for conformances, where it is the whole declaration, and constraints,
    /// where it is the constrained type parameter.
    pub span: Span,
    /// The declaring module.
    pub target: ModuleId,
    pub kind: DeclarationKind,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedModules {
    pub source: String,
    pub program: Program,
    pub files: Vec<SourceFile>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleError {
    pub kind: ModuleErrorKind,
    pub module: ModuleId,
    pub span: Span,
    pub related: Option<ModuleLocation>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleLocation {
    pub module: ModuleId,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModuleErrorKind {
    InvalidModuleIdentity(String),
    DuplicateModule(String),
    CaseInsensitiveModuleCollision {
        first: String,
        second: String,
    },
    DuplicateDeclaration {
        name: String,
        namespace: &'static str,
    },
    UnknownModule(String),
    DuplicateImport(String),
    ImportCycle(Vec<String>),
    AmbiguousImport {
        name: String,
        namespace: &'static str,
    },
    InaccessibleSymbol {
        name: String,
        namespace: &'static str,
        visibility: Visibility,
    },
    PrivateTypeInPublicInterface {
        item: String,
        type_name: String,
    },
}

impl fmt::Display for ModuleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ModuleErrorKind::InvalidModuleIdentity(identity) => {
                write!(formatter, "invalid module identity `{identity}`")
            }
            ModuleErrorKind::DuplicateModule(identity) => {
                write!(formatter, "module `{identity}` is declared more than once")
            }
            ModuleErrorKind::CaseInsensitiveModuleCollision { first, second } => write!(
                formatter,
                "module identities `{first}` and `{second}` differ only by letter case"
            ),
            ModuleErrorKind::DuplicateDeclaration { name, namespace } => write!(
                formatter,
                "{namespace} `{name}` is declared more than once in this module"
            ),
            ModuleErrorKind::UnknownModule(path) => {
                write!(formatter, "cannot resolve imported module `{path}`")
            }
            ModuleErrorKind::DuplicateImport(path) => {
                write!(formatter, "module `{path}` is imported more than once")
            }
            ModuleErrorKind::ImportCycle(path) => {
                write!(formatter, "module import cycle: {}", path.join(" -> "))
            }
            ModuleErrorKind::AmbiguousImport { name, namespace } => write!(
                formatter,
                "imported {namespace} name `{name}` is ambiguous; rename or remove one declaration"
            ),
            ModuleErrorKind::InaccessibleSymbol {
                name,
                namespace,
                visibility,
            } => write!(
                formatter,
                "{} {namespace} `{name}` is not accessible from this module",
                match visibility {
                    Visibility::Private => "private",
                    Visibility::Package => "package",
                    Visibility::Public => "public",
                }
            ),
            ModuleErrorKind::PrivateTypeInPublicInterface { item, type_name } => write!(
                formatter,
                "public declaration `{item}` exposes non-public type `{type_name}`"
            ),
        }
    }
}

#[cfg(test)]
mod tests;
