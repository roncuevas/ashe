//! Symbol records and their canonical identities (AI-2 contract, sections 5-8).

use ashe_ast::{Span, Visibility};

/// The namespace a declaration occupies; see the collision matrix in the contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Namespace {
    Value,
    Type,
    Protocol,
}

impl Namespace {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Type => "type",
            Self::Protocol => "protocol",
        }
    }
}

/// The declaration kinds listed in schema version 1.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Function,
    ForeignFunction,
    Struct,
    Enum,
    TypeAlias,
    Protocol,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::ForeignFunction => "foreign_function",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::TypeAlias => "typealias",
            Self::Protocol => "protocol",
        }
    }

    /// Type aliases occupy the type namespace in the schema; they also collide
    /// with protocols, which the matrix enforces at compile time.
    pub fn namespace(self) -> Namespace {
        match self {
            Self::Function | Self::ForeignFunction => Namespace::Value,
            Self::Struct | Self::Enum | Self::TypeAlias => Namespace::Type,
            Self::Protocol => Namespace::Protocol,
        }
    }
}

/// Structured identity. The canonical text is `{package}.{module}#{kind}:{name}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolId {
    pub package: String,
    pub module: Vec<String>,
    pub namespace: Namespace,
    pub kind: Kind,
    pub name: String,
    /// Reserved for overloads; always `None` in schema version 1.
    pub discriminator: Option<String>,
}

impl SymbolId {
    /// The module path joined with `.`, as used in the output schema.
    pub fn module_text(&self) -> String {
        self.module.join(".")
    }

    /// Canonical identity text. Identifiers cannot contain `.`, `#`, `:`, or
    /// `(`, so this text is unambiguous; the discriminator is appended in
    /// parentheses only when present (contract section 5).
    pub fn canonical(&self) -> String {
        let base = format!(
            "{}.{}#{}:{}",
            self.package,
            self.module_text(),
            self.kind.as_str(),
            self.name
        );
        match &self.discriminator {
            Some(discriminator) => format!("{base}({discriminator})"),
            None => base,
        }
    }
}

/// One-based position of a byte offset: lines count `\n`, columns count
/// Unicode scalar values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

/// A top-level declaration of the queried package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolRecord {
    pub id: SymbolId,
    /// `None` for foreign functions, whose AST has no visibility.
    pub visibility: Option<Visibility>,
    pub signature: Option<String>,
    /// ABI and library are set only for foreign functions.
    pub abi: Option<String>,
    pub library: Option<String>,
    /// Path relative to the package root, with `/` separators.
    pub file: String,
    /// The declaration's AST span, unmodified and file-local.
    pub range: Span,
    /// Location of `range.start`.
    pub location: Location,
}

/// The schema text for a visibility.
pub fn visibility_text(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Private => "private",
        Visibility::Package => "package",
        Visibility::Public => "public",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(discriminator: Option<&str>) -> SymbolId {
        SymbolId {
            package: "Pkg".to_owned(),
            module: vec!["Geometry".to_owned(), "Point".to_owned()],
            namespace: Namespace::Value,
            kind: Kind::Function,
            name: "origin".to_owned(),
            discriminator: discriminator.map(str::to_owned),
        }
    }

    #[test]
    fn canonical_text_follows_section_five() {
        assert_eq!(id(None).canonical(), "Pkg.Geometry.Point#function:origin");
        assert_eq!(
            id(Some("Int")).canonical(),
            "Pkg.Geometry.Point#function:origin(Int)"
        );
    }

    #[test]
    fn struct_and_function_with_one_name_have_distinct_identities() {
        let function = id(None);
        let structure = SymbolId {
            kind: Kind::Struct,
            namespace: Namespace::Type,
            ..function.clone()
        };
        assert_ne!(function.canonical(), structure.canonical());
    }
}
