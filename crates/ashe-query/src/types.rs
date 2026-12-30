//! The types of the expressions of one source file (AI-2 slice 2c).
//!
//! Every type is read from [`ashe_semantics::Analysis::expression_types`], the
//! analysis every query already runs. Nothing is inferred here.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::path::Path;

use ashe_ast::Span;
use ashe_loader::{GeneratedModules, PolicyGeneratedModules};
use ashe_package::AccessPolicy;

use crate::positions::Positions;
use crate::references::{file_digest, is_generated};
use crate::symbol::Location;
use crate::type_text::TypeNames;
use crate::{Facts, QueryError, Snapshot};

/// Which typed expressions of the file to report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypeSelection {
    /// The shortest one holding this byte.
    At(usize),
    /// Those lying wholly inside `[start, end)`, or all without `within`; at
    /// most `limit` of them.
    Within {
        within: Option<(usize, usize)>,
        limit: Option<usize>,
    },
}

/// One expression and its type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypedExpression {
    /// Bytes of the file.
    pub range: Span,
    pub location: Location,
    pub type_text: String,
    /// Canonical ids of the declared types composing it, sorted.
    pub symbols: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Types {
    /// Sorted by `(start, end)`.
    pub types: Vec<TypedExpression>,
    /// How many matched before `limit`.
    pub total: usize,
    /// `(file, sha256)` of the file asked about.
    pub file: (String, String),
}

/// Reports the types of expressions of `file`, a source file of the root
/// package at `root`. It fails closed like [`crate::package_symbols`].
pub fn package_types(
    root: &Path,
    generated: GeneratedModules<'_>,
    file: &str,
    selection: TypeSelection,
) -> Result<Types, QueryError> {
    let facts = Facts {
        types: true,
        ..Facts::default()
    };
    Snapshot::load(root, generated, facts)?.types(file, selection)
}

/// Reports expression types after loading under one immutable request policy.
pub fn package_types_with_policy(
    root: &Path,
    generated: PolicyGeneratedModules<'_>,
    file: &str,
    selection: TypeSelection,
    policy: &AccessPolicy,
) -> Result<Types, QueryError> {
    let facts = Facts {
        types: true,
        ..Facts::default()
    };
    Snapshot::load_with_policy(root, generated, facts, policy)?.types(file, selection)
}

impl Snapshot {
    /// The types of expressions of `file`, a source file of the root package.
    ///
    /// [`QueryError::NotRecorded`] unless the snapshot recorded
    /// [`Facts::types`].
    pub fn types(&self, file: &str, selection: TypeSelection) -> Result<Types, QueryError> {
        let Some(analysis) = self.analysis.as_ref() else {
            return Err(QueryError::NotRecorded(Facts {
                types: true,
                ..Facts::default()
            }));
        };
        let project = &self.project;
        let module = self
            .module(file)
            .filter(|module| module.id.package == project.root_name() && !is_generated(module));
        let (Some(module), Some(bundled)) = (
            module,
            self.files.iter().find(|source| source.display_path == file),
        ) else {
            return Err(QueryError::UnknownFile(file.to_owned()));
        };

        // The analyzer's spans are offsets into the bundled source.
        let mut found = analysis
            .expression_types
            .iter()
            .filter_map(|(span, type_)| {
                let range = Span {
                    start: bundled.local_offset(span.start)?,
                    end: bundled.local_offset(span.end)?,
                };
                Some((range, type_))
            })
            .collect::<Vec<_>>();
        let (total, limit) = match selection {
            TypeSelection::At(offset) => {
                found.retain(|(range, _)| (range.start..range.end).contains(&offset));
                let innermost = found
                    .into_iter()
                    .min_by_key(|(range, _)| (range.end - range.start, Reverse(range.start)));
                found = innermost.into_iter().collect();
                if found.is_empty() {
                    return Err(QueryError::NoTypeAtPosition {
                        file: file.to_owned(),
                        offset,
                    });
                }
                (1, None)
            }
            TypeSelection::Within { within, limit } => {
                if let Some((start, end)) = within {
                    found.retain(|(range, _)| start <= range.start && range.end <= end);
                }
                found.sort_unstable_by_key(|(range, _)| (range.start, range.end));
                (found.len(), limit)
            }
        };
        found.truncate(limit.unwrap_or(usize::MAX));

        let names = TypeNames::new(project.modules(), &analysis.synthetic_enums);
        let positions = Positions::new(&module.source);
        let types = found
            .into_iter()
            .map(|(range, type_)| {
                let (mut type_text, mut symbols) = (String::new(), BTreeSet::new());
                names.write(type_, &mut type_text, &mut symbols);
                TypedExpression {
                    range,
                    location: positions.location(&module.source, range.start),
                    type_text,
                    symbols: symbols.into_iter().collect(),
                }
            })
            .collect();
        Ok(Types {
            types,
            total,
            file: (file.to_owned(), file_digest(&module.source)),
        })
    }
}
