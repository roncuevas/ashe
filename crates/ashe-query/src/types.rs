//! The types of the expressions of one source file (AI-2 slice 2c).
//!
//! Every type is read from [`ashe_semantics::Analysis::expression_types`], the
//! analysis every query already runs. Nothing is inferred here.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::Ordering;

use ashe_ast::Span;
use ashe_loader::{GeneratedModules, PolicyGeneratedModules};
use ashe_package::AccessPolicy;

use crate::positions::Positions;
use crate::references::{file_digest, is_generated};
use crate::symbol::Location;
use crate::type_text::TypeNames;
use crate::{Facts, QueryError, Snapshot};

const TYPE_INDEX_AFTER_QUERIES: usize = 16;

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
        let mut found = if self.type_span_order.get().is_some()
            || self.type_query_count.fetch_add(1, Ordering::Relaxed) >= TYPE_INDEX_AFTER_QUERIES - 1
        {
            let spans = self.type_span_order.get_or_init(|| {
                let mut spans = analysis
                    .expression_types
                    .keys()
                    .copied()
                    .collect::<Vec<_>>();
                spans.sort_unstable_by_key(|span| (span.start, span.end));
                spans
            });
            let start = spans.partition_point(|span| span.start < bundled.global_start);
            let end = spans.partition_point(|span| span.start <= bundled.global_end);
            spans[start..end]
                .iter()
                .filter_map(|span| {
                    let type_ = analysis.expression_types.get(span)?;
                    let range = Span {
                        start: bundled.local_offset(span.start)?,
                        end: bundled.local_offset(span.end)?,
                    };
                    Some((range, type_))
                })
                .collect::<Vec<_>>()
        } else {
            analysis
                .expression_types
                .iter()
                .filter_map(|(span, type_)| {
                    let range = Span {
                        start: bundled.local_offset(span.start)?,
                        end: bundled.local_offset(span.end)?,
                    };
                    Some((range, type_))
                })
                .collect::<Vec<_>>()
        };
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ashe_loader::LoadError;
    use ashe_modules::ModuleSource;
    use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};

    use super::{TYPE_INDEX_AFTER_QUERIES, TypeSelection};
    use crate::{Facts, QueryError, Snapshot};

    fn no_generated(_root: &Path, _package: &str) -> Result<Vec<ModuleSource>, LoadError> {
        Ok(Vec::new())
    }

    #[test]
    fn repeated_type_queries_keep_results_and_initialize_the_snapshot_local_index() {
        let root =
            std::env::temp_dir().join(format!("ashe-query-types-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Sources")).expect("create source directory");
        std::fs::create_dir_all(root.join("deps/Helper/Sources"))
            .expect("create dependency source directory");
        std::fs::write(
            root.join("Package.ashe"),
            "package \"Demo\" {\n    version \"0.1.0\"\n    dependencies { package \"Helper\" path \"deps/Helper\" }\n}\n",
        )
        .expect("write manifest");
        std::fs::write(
            root.join("deps/Helper/Package.ashe"),
            "package \"Helper\" {\n    version \"0.1.0\"\n}\n",
        )
        .expect("write dependency manifest");
        let source = "fn compute() -> Int { const value = 2\nreturn value }\n";
        std::fs::write(root.join("Sources/main.ashe"), source).expect("write source");
        std::fs::write(
            root.join("deps/Helper/Sources/main.ashe"),
            "fn compute() -> String { const value = \"dependency\"\nreturn value }\n",
        )
        .expect("write homonymous dependency source");
        std::fs::write(
            root.join("Sources/other.ashe"),
            "fn other() -> Int { const value = 3\nreturn value }\n",
        )
        .expect("write second source");
        std::fs::create_dir_all(root.join("Sources/nested")).expect("create nested source dir");
        std::fs::write(
            root.join("Sources/nested/third.ashe"),
            "fn third() -> Int { const value = 4\nreturn value }\n",
        )
        .expect("write third source");

        let snapshot = Snapshot::load(
            &root,
            &no_generated,
            Facts {
                types: true,
                ..Facts::default()
            },
        )
        .unwrap_or_else(|_| panic!("load type snapshot"));
        let selection = TypeSelection::Within {
            within: None,
            limit: None,
        };
        let files = [
            "Sources/main.ashe",
            "Sources/other.ashe",
            "Sources/nested/third.ashe",
        ];
        let expected = files
            .iter()
            .map(|file| {
                (
                    *file,
                    snapshot
                        .types(file, selection)
                        .unwrap_or_else(|_| panic!("initial query for {file}")),
                )
            })
            .collect::<Vec<_>>();
        assert!(expected[0].1.types.iter().any(|ty| ty.type_text == "Int"));
        assert!(
            expected[0]
                .1
                .types
                .iter()
                .all(|ty| ty.type_text != "String")
        );
        let expected_at = expected
            .iter()
            .map(|(file, result)| {
                let offset = result.types[0].range.start;
                (
                    *file,
                    snapshot
                        .types(file, TypeSelection::At(offset))
                        .unwrap_or_else(|_| panic!("initial position query for {file}")),
                )
            })
            .collect::<Vec<_>>();
        assert!(snapshot.type_span_order.get().is_none());
        for repetition in files.len() * 2..TYPE_INDEX_AFTER_QUERIES {
            let (file, expected) = &expected[repetition % expected.len()];
            let actual = snapshot
                .types(file, selection)
                .unwrap_or_else(|_| panic!("repeated query for {file}"));
            assert_eq!(&actual, expected);
            if repetition + 1 < TYPE_INDEX_AFTER_QUERIES {
                assert!(snapshot.type_span_order.get().is_none());
            }
        }
        let ordered_spans = snapshot
            .type_span_order
            .get()
            .expect("repeated queries initialize one index");
        assert_eq!(
            ordered_spans.len(),
            snapshot
                .analysis
                .as_ref()
                .expect("type facts are recorded")
                .expression_types
                .len()
        );
        for (file, expected) in &expected {
            let actual = snapshot
                .types(file, selection)
                .unwrap_or_else(|_| panic!("indexed query for {file}"));
            assert_eq!(&actual, expected);
        }
        for (file, expected) in &expected_at {
            let actual = snapshot
                .types(file, TypeSelection::At(expected.types[0].range.start))
                .unwrap_or_else(|_| panic!("indexed position query for {file}"));
            assert_eq!(&actual, expected);
        }

        let fresh_snapshot = Snapshot::load(
            &root,
            &no_generated,
            Facts {
                types: true,
                ..Facts::default()
            },
        )
        .unwrap_or_else(|_| panic!("load independent snapshot"));
        assert!(fresh_snapshot.type_span_order.get().is_none());
        let _ = fresh_snapshot
            .types(files[0], selection)
            .unwrap_or_else(|_| panic!("query independent snapshot"));
        assert!(fresh_snapshot.type_span_order.get().is_none());

        let operations = [
            FileOperation::ReadContent,
            FileOperation::EnumerateDirectory,
            FileOperation::QueryMetadata,
            FileOperation::ResolveSymlink,
            FileOperation::CheckExistence,
            FileOperation::DiscoverEntry,
        ];
        let grants = [FileClass::Manifest, FileClass::Source]
            .into_iter()
            .flat_map(|class| {
                operations
                    .iter()
                    .copied()
                    .map(move |operation| AccessGrant::new(class, operation))
            })
            .collect::<Vec<_>>();
        let canonical_root = root.canonicalize().expect("canonical restrictive root");
        let policy = AccessPolicy::restrictive([canonical_root.clone()], grants)
            .expect("valid restrictive policy");
        let restricted_generated =
            |_root: &Path, _package: &str, _policy: &AccessPolicy| Ok(Vec::new());
        let restricted_snapshot = Snapshot::load_with_policy(
            &canonical_root,
            &restricted_generated,
            Facts {
                types: true,
                ..Facts::default()
            },
            &policy,
        )
        .unwrap_or_else(|error| match error {
            QueryError::Load(LoadError::AccessDenied) => {
                panic!("load restrictive type snapshot: access denied")
            }
            QueryError::Load(_) => panic!("load restrictive type snapshot: other load error"),
            QueryError::Semantic { .. } => panic!("analyze restrictive type snapshot failed"),
            _ => panic!("unexpected restrictive type snapshot error"),
        });
        assert!(restricted_snapshot.type_span_order.get().is_none());
        let _ = restricted_snapshot
            .types(files[0], selection)
            .unwrap_or_else(|_| panic!("query restrictive snapshot"));
        assert!(restricted_snapshot.type_span_order.get().is_none());

        std::fs::remove_dir_all(root).expect("remove fixture");
    }

    #[test]
    fn concurrent_type_queries_share_one_snapshot_local_index() {
        let root = std::env::temp_dir().join(format!(
            "ashe-query-types-index-concurrent-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Sources")).expect("create source directory");
        std::fs::write(
            root.join("Package.ashe"),
            "package \"Demo\" {\n    version \"0.1.0\"\n}\n",
        )
        .expect("write manifest");
        std::fs::write(
            root.join("Sources/main.ashe"),
            "fn compute() -> Int { const value = 2\nreturn value }\n",
        )
        .expect("write source");

        let snapshot = Snapshot::load(
            &root,
            &no_generated,
            Facts {
                types: true,
                ..Facts::default()
            },
        )
        .unwrap_or_else(|_| panic!("load type snapshot"));
        let selection = TypeSelection::Within {
            within: None,
            limit: None,
        };
        let expected = snapshot
            .types("Sources/main.ashe", selection)
            .unwrap_or_else(|_| panic!("first query"));
        std::thread::scope(|scope| {
            let queries = (0..TYPE_INDEX_AFTER_QUERIES)
                .map(|_| {
                    scope.spawn(|| {
                        snapshot
                            .types("Sources/main.ashe", selection)
                            .unwrap_or_else(|_| panic!("concurrent query"))
                    })
                })
                .collect::<Vec<_>>();
            for query in queries {
                assert_eq!(query.join().expect("join query"), expected);
            }
        });
        assert!(snapshot.type_span_order.get().is_some());

        std::fs::remove_dir_all(root).expect("remove fixture");
    }
}
