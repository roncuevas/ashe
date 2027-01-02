//! References to top-level declarations, parameters, locals and members (AI-2
//! slice 2, phases 2a, 2b-1 and 2b-2).
//!
//! Nothing here decides what a name means: targets come from the records of the
//! resolver and the analyzer. This module only attaches identities, name ranges
//! and provenance.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use ashe_ast::Span;
use ashe_loader::{GeneratedModules, PolicyGeneratedModules};
use ashe_modules::{DeclarationKind, ModuleId, ModuleSource};
use ashe_package::AccessPolicy;
use ashe_parser::{Name, NameRole, parse_with_names};
use sha2::{Digest, Sha256};

use crate::collect::push_module;
use crate::locals::locals;
use crate::members::{Found, Members};
use crate::positions::Positions;
use crate::symbol::{Kind, Location, SymbolRecord};
use crate::{Facts, QueryError, Snapshot};

/// What to look up.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReferenceQuery {
    /// A canonical symbol id, as `ashe symbols` prints it.
    Symbol(String),
    /// The symbol named at a byte offset of a file, by its declaration or a use.
    Position { file: String, offset: usize },
}

impl ReferenceQuery {
    /// What a [`Snapshot`] must record to answer this query. A top-level id
    /// needs no analyzer records; a position may name anything.
    pub fn facts(&self) -> Facts {
        // A local id contains `/`, and a member id a `.` after its kind; no
        // top-level id has either.
        let bindings = match self {
            Self::Symbol(id) => {
                id.contains('/')
                    || id
                        .split_once('#')
                        .is_some_and(|(_, rest)| rest.contains('.'))
            }
            Self::Position { .. } => true,
        };
        Facts {
            types: false,
            references: true,
            bindings,
        }
    }
}

/// Where a declaration or use comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Source,
    /// Under `Generated/`: a signature with a placeholder body.
    Generated,
    Dependency,
    Std,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Generated => "generated",
            Self::Dependency => "dependency",
            Self::Std => "std",
        }
    }
}

/// The range of a symbol's name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    pub file: String,
    pub range: Span,
    pub location: Location,
    pub origin: Origin,
}

/// What was looked up.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    /// A top-level symbol id, `{owner id}.{member}`, or
    /// `{function id}/parameter|local:{name}@{offset}`. The last is valid only
    /// for the analyzed version of the file.
    pub id: String,
    pub kind: &'static str,
    pub name: String,
}

/// A declaration linked to the target by an accepted conformance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Related {
    /// `satisfies` or `satisfiedBy`.
    pub relation: &'static str,
    pub target: Target,
    pub definition: Place,
}

/// One declaration and the uses of it in the root package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct References {
    pub target: Target,
    pub definition: Place,
    /// Sorted by file and offset. Uses inside generated bodies are omitted.
    pub references: Vec<Place>,
    /// Direct conformance links, sorted by id: `Some` for fields and
    /// requirements only. They are declarations, not uses.
    pub related: Option<Vec<Related>>,
    /// `(file, sha256)` of every file mentioned here, over the bytes the
    /// compiler consumed. Detects a changed snapshot; proves no authorship.
    pub files: Vec<(String, String)>,
}

/// Finds the references to one declaration, parameter, local or member of the
/// package at `root`.
/// It fails closed like [`crate::package_symbols`].
pub fn package_references(
    root: &Path,
    generated: GeneratedModules<'_>,
    query: &ReferenceQuery,
) -> Result<References, QueryError> {
    Snapshot::load(root, generated, query.facts())?.references(query)
}

/// Finds references under one immutable request policy.
pub fn package_references_with_policy(
    root: &Path,
    generated: PolicyGeneratedModules<'_>,
    query: &ReferenceQuery,
    policy: &AccessPolicy,
) -> Result<References, QueryError> {
    Snapshot::load_with_policy(root, generated, query.facts(), policy)?.references(query)
}

impl Snapshot {
    /// The references of one declaration, parameter, local or member.
    ///
    /// [`QueryError::NotRecorded`] unless the snapshot recorded
    /// [`ReferenceQuery::facts`] of `query`: answering would omit uses.
    pub fn references(&self, query: &ReferenceQuery) -> Result<References, QueryError> {
        if !self.facts.covers(query.facts()) {
            return Err(QueryError::NotRecorded(query.facts()));
        }
        let project = &self.project;
        references(self, project.modules(), project.root_name(), query)
    }
}

fn references(
    snapshot: &Snapshot,
    modules: &[ModuleSource],
    root_name: &str,
    query: &ReferenceQuery,
) -> Result<References, QueryError> {
    let direct_record = match query {
        ReferenceQuery::Symbol(id) if is_top_level_id(id) => Some(
            top_level_record(modules, id).ok_or_else(|| QueryError::UnknownSymbol(id.clone()))?,
        ),
        ReferenceQuery::Symbol(_) | ReferenceQuery::Position { .. } => None,
    };
    let index = if direct_record.is_some() {
        Index::without_records(modules, root_name)
    } else {
        Index::new(modules, root_name)
    };
    let uses = match query {
        ReferenceQuery::Position { .. } => Some(all_uses(snapshot, &index, root_name)),
        ReferenceQuery::Symbol(_) => None,
    };

    // Naming every binding costs time, so only a query that can name one does.
    let mut bindings = match query {
        ReferenceQuery::Symbol(id) if !id.contains('/') => Vec::new(),
        _ => locals(&index, &snapshot.recorded.locals, &snapshot.files),
    };

    let at = |offset: usize, file: &str, name: (&str, usize, usize)| {
        name.0 == file && (name.1..name.2).contains(&offset)
    };
    let record = match query {
        ReferenceQuery::Symbol(_) if direct_record.is_some() => direct_record.as_ref(),
        ReferenceQuery::Symbol(id) => index
            .records
            .values()
            .find(|record| record.id.canonical() == *id),
        ReferenceQuery::Position { file, offset } => index.records.values().find(|record| {
            let name = index.definition_range(record);
            at(*offset, file, (&record.file, name.start, name.end))
                || uses
                    .as_ref()
                    .and_then(|uses| uses.get(&record.id.canonical()))
                    .is_some_and(|set| set.iter().any(|u| at(*offset, file, *u)))
        }),
    };
    let (target, file, range, found, related) = if let Some(record) = record {
        let id = record.id.canonical();
        let found = match query {
            ReferenceQuery::Symbol(_) if direct_record.is_some() => {
                uses_for_record(snapshot, &index, root_name, record)
            }
            _ => uses
                .as_ref()
                .and_then(|uses| uses.get(&id))
                .cloned()
                .unwrap_or_default(),
        };
        let target = Target {
            id,
            kind: record.id.kind.as_str(),
            name: record.id.name.clone(),
        };
        (
            target,
            record.file.as_str(),
            index.definition_range(record),
            found,
            None,
        )
    } else {
        let position = bindings.iter().position(|local| match query {
            ReferenceQuery::Symbol(id) => local.id == *id,
            ReferenceQuery::Position { file, offset } => {
                let name = local.definition;
                at(*offset, file, (local.file, name.start, name.end))
                    || local.uses.iter().any(|u| at(*offset, file, *u))
            }
        });
        if let Some(position) = position {
            let local = bindings.swap_remove(position);
            let target = Target {
                id: local.id,
                kind: if local.parameter {
                    "parameter"
                } else {
                    "local"
                },
                name: local.name,
            };
            (target, local.file, local.definition, local.uses, None)
        } else {
            let members = Members::new(&index, &snapshot.recorded.members, &snapshot.files);
            let member = match query {
                ReferenceQuery::Symbol(id) => members
                    .by_id(id)
                    .ok_or_else(|| QueryError::UnknownSymbol(id.clone()))?,
                ReferenceQuery::Position { file, offset } => {
                    let named: Vec<_> = members.at(file, *offset).into_iter().collect();
                    match named[..] {
                        [member] => member,
                        [] => {
                            return Err(QueryError::NoSymbolAtPosition {
                                file: file.clone(),
                                offset: *offset,
                            });
                        }
                        _ => {
                            let mut candidates: Vec<_> = named
                                .iter()
                                .map(|member| members.describe(member).id)
                                .collect();
                            candidates.sort();
                            return Err(QueryError::AmbiguousPosition {
                                file: file.clone(),
                                offset: *offset,
                                candidates,
                            });
                        }
                    }
                }
            };
            let found = members.describe(member);
            let uses = members.uses(member);
            let related = members.related(member).map(|related| {
                related
                    .into_iter()
                    .map(|(relation, other)| related_entry(&index, relation, other))
                    .collect::<Vec<_>>()
            });
            let (file, range) = (found.file, found.range);
            (target_of(found), file, range, uses, related)
        }
    };

    let definition = index.place(file, range);
    let references = found
        .into_iter()
        .map(|(file, start, end)| index.place(file, Span { start, end }))
        .collect::<Vec<_>>();
    let files = std::iter::once(&definition)
        .chain(&references)
        .chain(related.iter().flatten().map(|entry| &entry.definition))
        .map(|place| place.file.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|file| (file.to_owned(), file_digest(&index.files[file].source)))
        .collect();

    Ok(References {
        target,
        definition,
        references,
        related,
        files,
    })
}

fn all_uses<'a>(
    snapshot: &Snapshot,
    index: &Index<'a>,
    root_name: &str,
) -> BTreeMap<String, BTreeSet<(&'a str, usize, usize)>> {
    let mut uses = BTreeMap::<String, BTreeSet<(&str, usize, usize)>>::new();
    for reference in &snapshot.references {
        let module = index.modules[&reference.module];
        if reference.module.package != root_name || is_generated(module) {
            continue;
        }
        let range = index.name_range(module, reference.span, &reference.name, reference.kind);
        let record = &index.records[&(&reference.target, kind(reference.kind), &*reference.name)];
        uses.entry(record.id.canonical()).or_default().insert((
            &module.display_path,
            range.start,
            range.end,
        ));
    }
    uses
}

fn uses_for_record<'a>(
    snapshot: &Snapshot,
    index: &Index<'a>,
    root_name: &str,
    record: &SymbolRecord,
) -> BTreeSet<(&'a str, usize, usize)> {
    snapshot
        .references
        .iter()
        .filter(|reference| {
            reference.module.package == root_name
                && reference.target.package == record.id.package
                && reference.target.logical_path == record.id.module
                && kind(reference.kind) == record.id.kind
                && reference.name == record.id.name
        })
        .filter_map(|reference| {
            let module = index.modules[&reference.module];
            (!is_generated(module)).then(|| {
                let range =
                    index.name_range(module, reference.span, &reference.name, reference.kind);
                (module.display_path.as_str(), range.start, range.end)
            })
        })
        .collect()
}

fn top_level_record(modules: &[ModuleSource], id: &str) -> Option<SymbolRecord> {
    let (scope, _) = id.split_once('#')?;
    let module = modules
        .iter()
        .find(|module| module.id.qualified_display() == scope)?;
    let mut records = Vec::new();
    push_module(module, &OnceCell::new(), &mut records);
    records
        .into_iter()
        .find(|record| record.id.canonical() == id)
}

fn is_top_level_id(id: &str) -> bool {
    id.split_once('#')
        .and_then(|(_, declaration)| declaration.split_once(':'))
        .is_some_and(|(_, name)| !name.contains('.') && !name.contains('/'))
}

/// Hex SHA-256 of the bytes the compiler consumed.
pub(crate) fn file_digest(source: &str) -> String {
    let digest = Sha256::digest(source.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn target_of(found: Found<'_>) -> Target {
    Target {
        id: found.id,
        kind: found.kind,
        name: found.name,
    }
}

fn related_entry(index: &Index<'_>, relation: &'static str, found: Found<'_>) -> Related {
    let definition = index.place(found.file, found.range);
    Related {
        relation,
        target: target_of(found),
        definition,
    }
}

fn spells(module: &ModuleSource, found: &Name, name: &str) -> bool {
    &module.source[found.span.start..found.span.end] == name
}

pub(crate) struct Index<'a> {
    pub(crate) root: &'a str,
    pub(crate) modules: HashMap<&'a ModuleId, &'a ModuleSource>,
    pub(crate) files: HashMap<&'a str, &'a ModuleSource>,
    /// The names of a file whose load did not keep them, such as a bundled or
    /// generated module, parsed the first time one of them is placed.
    parsed_names: HashMap<&'a str, OnceCell<Vec<Name>>>,
    /// Built for a file the first time one of its names is placed.
    positions: HashMap<&'a str, OnceCell<Positions>>,
    /// Declarations of every loaded module, keyed as the resolver names them.
    pub(crate) records: BTreeMap<(&'a ModuleId, Kind, &'a str), SymbolRecord>,
}

impl<'a> Index<'a> {
    pub(crate) fn new(modules: &'a [ModuleSource], root: &'a str) -> Self {
        Self::build(modules, root, true)
    }

    fn without_records(modules: &'a [ModuleSource], root: &'a str) -> Self {
        Self::build(modules, root, false)
    }

    fn build(modules: &'a [ModuleSource], root: &'a str, with_records: bool) -> Self {
        let mut records = BTreeMap::new();
        let positions: HashMap<&str, OnceCell<Positions>> = modules
            .iter()
            .map(|module| (module.display_path.as_str(), OnceCell::new()))
            .collect();
        if with_records {
            for module in modules {
                let mut declared = Vec::new();
                push_module(
                    module,
                    &positions[module.display_path.as_str()],
                    &mut declared,
                );
                let names = declared_names(module);
                for record in declared {
                    let name = *names
                        .get(record.id.name.as_str())
                        .expect("a record names a declaration of its module");
                    records.insert((&module.id, record.id.kind, name), record);
                }
            }
        }
        Self {
            root,
            modules: modules.iter().map(|module| (&module.id, module)).collect(),
            files: modules
                .iter()
                .map(|module| (module.display_path.as_str(), module))
                .collect(),
            parsed_names: modules
                .iter()
                .filter(|module| module.names.is_none())
                .map(|module| (module.display_path.as_str(), OnceCell::new()))
                .collect(),
            positions,
            records,
        }
    }

    /// The names of one module's own source, in order: never of a bundle,
    /// whose positions are shifted and whose names are rewritten.
    fn names(&self, module: &'a ModuleSource) -> &[Name] {
        module.names.as_deref().unwrap_or_else(|| {
            self.parsed_names[module.display_path.as_str()].get_or_init(|| {
                parse_with_names(&module.source)
                    .expect("a resolved module parses")
                    .1
            })
        })
    }

    /// The names that start at or after `offset`.
    fn names_from(&self, module: &'a ModuleSource, offset: usize) -> &[Name] {
        let names = self.names(module);
        &names[names.partition_point(|name| name.span.start < offset)..]
    }

    /// The name a reference's span points at. A conformance reports the whole
    /// declaration and a constraint the type parameter it follows.
    pub(crate) fn name_range(
        &self,
        module: &'a ModuleSource,
        span: Span,
        name: &str,
        kind: DeclarationKind,
    ) -> Span {
        if kind != DeclarationKind::Protocol {
            return self.spelled_name(module, span, name);
        }
        let names = self.names_from(module, span.start);
        // A type parameter's span starts at its name; a declaration's starts
        // at its keyword.
        let constraint = names
            .first()
            .is_some_and(|first| first.span.start == span.start);
        let role = if constraint {
            NameRole::Constraint
        } else {
            NameRole::Conformance
        };
        names
            .iter()
            .find(|found| found.role == role && spells(module, found, name))
            .expect("a conformance or a constraint spells its protocol")
            .span
    }

    /// The first name spelled `name` inside `span`, which need not be a node:
    /// some records give the stretch of source that holds the name.
    pub(crate) fn spelled_name(&self, module: &'a ModuleSource, span: Span, name: &str) -> Span {
        self.name_in(module, span, name, None)
    }

    /// The name a parameter has inside its function, not its call label.
    pub(crate) fn parameter_name(&self, module: &'a ModuleSource, span: Span, name: &str) -> Span {
        self.name_in(module, span, name, Some(NameRole::Parameter))
    }

    fn name_in(
        &self,
        module: &'a ModuleSource,
        span: Span,
        name: &str,
        role: Option<NameRole>,
    ) -> Span {
        self.names_from(module, span.start)
            .iter()
            .take_while(|found| found.span.end <= span.end)
            .find(|found| role.is_none_or(|role| found.role == role) && spells(module, found, name))
            .expect("a syntax node spells its name")
            .span
    }

    fn definition_range(&self, record: &SymbolRecord) -> Span {
        let module = self.files[record.file.as_str()];
        self.name_in(
            module,
            record.range,
            &record.id.name,
            Some(NameRole::Declaration),
        )
    }

    pub(crate) fn origin(&self, file: &str) -> Origin {
        let module = self.files[file];
        if file.starts_with("Std/") {
            Origin::Std
        } else if module.id.package != self.root {
            Origin::Dependency
        } else if is_generated(module) {
            Origin::Generated
        } else {
            Origin::Source
        }
    }

    fn place(&self, file: &str, range: Span) -> Place {
        let module = self.files[file];
        let origin = self.origin(file);
        Place {
            file: file.to_owned(),
            range,
            location: self.positions[file]
                .get_or_init(|| Positions::new(&module.source))
                .location(&module.source, range.start),
            origin,
        }
    }
}

#[cfg(test)]
mod differential_tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ashe_loader::LoadError;
    use ashe_modules::ModuleSource;
    use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};

    use super::*;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "reference-differential-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("fixture root");
            fs::write(
                root.join("Package.ashe"),
                "package \"Root\" { version \"0.1.0\" dependencies { package \"Dep\" path \"deps/Dep\" } }\n",
            )
            .expect("root manifest");
            write_package(&root, "Target", "Root", TARGET);
            write_package(
                &root,
                "Other",
                "Root",
                "public fn duplicate() -> Int { return 8 }\n",
            );
            write_package(
                &root,
                "UseA",
                "Root",
                "import Target\nfn useA() -> Int { return duplicate() + duplicate() + identity(1) }\n",
            );
            write_package(
                &root,
                "UseB",
                "Root",
                "import Target\nfn useB() -> Int { return duplicate() }\n",
            );
            write_package(
                &root,
                "UseAlias",
                "Root",
                "import Target\nfn count(value: Count) -> Count { return value }\n",
            );
            write_package(
                &root,
                "UseShadow",
                "Root",
                "import Target\nfn shadow(duplicate: Int) -> Int { return duplicate }\n",
            );
            write_package(
                &root.join("deps/Dep"),
                "Api",
                "Dep",
                "public fn duplicate() -> Int { return 9 }\n",
            );
            Self(root.canonicalize().expect("canonical fixture root"))
        }

        fn roots(&self) -> [PathBuf; 2] {
            [
                self.0.clone(),
                self.0
                    .join("deps/Dep")
                    .canonicalize()
                    .expect("canonical dependency"),
            ]
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const TARGET: &str = "public fn duplicate() -> Int { return 7 }\n\
public fn identity<T>(value: T) -> T { return value }\n\
public typealias Count = Int\n";

    fn write_package(root: &Path, module: &str, package: &str, source: &str) {
        fs::create_dir_all(root.join("Sources")).expect("package sources");
        if package == "Dep" {
            fs::write(
                root.join("Package.ashe"),
                "package \"Dep\" { version \"0.1.0\" }\n",
            )
            .expect("dependency manifest");
        }
        fs::write(root.join("Sources").join(format!("{module}.ashe")), source)
            .expect("module source");
    }

    fn no_generated(_: &Path, _: &str) -> Result<Vec<ModuleSource>, LoadError> {
        Ok(Vec::new())
    }

    fn no_policy_generated(
        _: &Path,
        _: &str,
        _: &AccessPolicy,
    ) -> Result<Vec<ModuleSource>, LoadError> {
        Ok(Vec::new())
    }

    fn restrictive_policy(roots: impl IntoIterator<Item = PathBuf>) -> AccessPolicy {
        let mut grants = Vec::new();
        for class in [FileClass::Manifest, FileClass::Source] {
            for operation in [
                FileOperation::ReadContent,
                FileOperation::ResolveSymlink,
                FileOperation::CheckExistence,
                FileOperation::QueryMetadata,
                FileOperation::EnumerateDirectory,
                FileOperation::DiscoverEntry,
            ] {
                grants.push(AccessGrant::new(class, operation));
            }
        }
        AccessPolicy::restrictive(roots, grants).expect("valid fixture policy")
    }

    fn global_index_answer(snapshot: &Snapshot, id: &str) -> Result<References, QueryError> {
        let modules = snapshot.project.modules();
        let root = snapshot.project.root_name();
        let index = Index::new(modules, root);
        let record = index
            .records
            .values()
            .find(|record| record.id.canonical() == id)
            .ok_or_else(|| QueryError::UnknownSymbol(id.to_owned()))?;
        let all = all_uses(snapshot, &index, root);
        let target_id = record.id.canonical();
        let found = all.get(&target_id).cloned().unwrap_or_default();
        let definition = index.place(record.file.as_str(), index.definition_range(record));
        let references = found
            .into_iter()
            .map(|(file, start, end)| index.place(file, Span { start, end }))
            .collect::<Vec<_>>();
        let files = std::iter::once(&definition)
            .chain(&references)
            .map(|place| place.file.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|file| (file.to_owned(), file_digest(&index.files[file].source)))
            .collect();

        Ok(References {
            target: Target {
                id: target_id,
                kind: record.id.kind.as_str(),
                name: record.id.name.clone(),
            },
            definition,
            references,
            related: None,
            files,
        })
    }

    #[test]
    fn direct_top_level_queries_match_the_global_index() {
        let fixture = Fixture::new();
        let facts = Facts {
            references: true,
            ..Facts::default()
        };
        let permissive = Snapshot::load(&fixture.0, &no_generated, facts)
            .unwrap_or_else(|_| panic!("permissive load"));
        let policy = restrictive_policy(fixture.roots());
        let restrictive =
            Snapshot::load_with_policy(&fixture.0, &no_policy_generated, facts, &policy)
                .unwrap_or_else(|_| panic!("authorized restrictive load"));

        for id in [
            "Root.Target#function:duplicate",
            "Root.Target#function:identity",
            "Root.Target#typealias:Count",
            "Root.Other#function:duplicate",
            "Dep.Api#function:duplicate",
        ] {
            let query = ReferenceQuery::Symbol(id.to_owned());
            let expected = global_index_answer(&permissive, id)
                .unwrap_or_else(|_| panic!("global index answer"));
            let permissive_answer = permissive
                .references(&query)
                .unwrap_or_else(|_| panic!("permissive answer"));
            let restrictive_answer = restrictive
                .references(&query)
                .unwrap_or_else(|_| panic!("restrictive answer"));
            assert_eq!(permissive_answer, expected, "permissive query {id}");
            assert_eq!(restrictive_answer, expected, "restrictive query {id}");
            if id == "Root.Target#function:duplicate" {
                assert_eq!(expected.references.len(), 3);
                assert_eq!(
                    expected
                        .references
                        .iter()
                        .map(|place| (place.file.as_str(), place.range.start))
                        .collect::<BTreeSet<_>>()
                        .len(),
                    3,
                    "uses are deduplicated and ordered by source location"
                );
                assert_eq!(
                    expected
                        .references
                        .iter()
                        .map(|place| place.file.as_str())
                        .collect::<Vec<_>>(),
                    [
                        "Sources/UseA.ashe",
                        "Sources/UseA.ashe",
                        "Sources/UseB.ashe"
                    ],
                    "root uses exclude homonymous declarations in other modules and packages"
                );
                assert!(expected.references.windows(2).all(|pair| {
                    (&pair[0].file, pair[0].range.start) < (&pair[1].file, pair[1].range.start)
                }));
            }
            if id == "Root.Target#typealias:Count" {
                assert_eq!(expected.references.len(), 2);
            }
            if id == "Root.Other#function:duplicate" || id == "Dep.Api#function:duplicate" {
                assert!(expected.references.is_empty());
            }
        }

        let id = "Root.Target#function:absent";
        let query = ReferenceQuery::Symbol(id.to_owned());
        assert!(matches!(
            permissive.references(&query),
            Err(QueryError::UnknownSymbol(found)) if found == id
        ));
        assert!(matches!(
            restrictive.references(&query),
            Err(QueryError::UnknownSymbol(found)) if found == id
        ));
        assert!(matches!(
            global_index_answer(&permissive, id),
            Err(QueryError::UnknownSymbol(found)) if found == id
        ));
    }
}

/// Every name declared by a module, borrowed from it so that index keys need no
/// allocation. A set, because each of the module's records looks its name up.
fn declared_names(module: &ModuleSource) -> HashSet<&str> {
    let program = &module.program;
    program
        .functions
        .iter()
        .map(|item| item.name.as_str())
        .chain(
            program
                .foreign_blocks
                .iter()
                .flat_map(|block| block.functions.iter().map(|item| item.name.as_str())),
        )
        .chain(program.structs.iter().map(|item| item.name.as_str()))
        .chain(program.enums.iter().map(|item| item.name.as_str()))
        .chain(program.type_aliases.iter().map(|item| item.name.as_str()))
        .chain(program.protocols.iter().map(|item| item.name.as_str()))
        .collect()
}

/// The root package's generated modules; their bodies are placeholders.
pub(crate) fn is_generated(module: &ModuleSource) -> bool {
    module.display_path.starts_with("Generated/")
}

pub(crate) fn kind(kind: DeclarationKind) -> Kind {
    match kind {
        DeclarationKind::Function => Kind::Function,
        DeclarationKind::Foreign => Kind::ForeignFunction,
        DeclarationKind::Struct => Kind::Struct,
        DeclarationKind::Enum => Kind::Enum,
        DeclarationKind::TypeAlias => Kind::TypeAlias,
        DeclarationKind::Protocol => Kind::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use ashe_modules::{ModuleId, ModuleSource};
    use ashe_parser::{parse, parse_with_names};

    use super::Index;

    fn module(name: &str, source: &str) -> ModuleSource {
        ModuleSource {
            id: ModuleId {
                package: "Demo".into(),
                logical_path: vec![name.into()],
            },
            display_path: format!("Sources/{name}.ashe"),
            source: source.into(),
            program: parse(source).expect("test module parses"),
            names: None,
        }
    }

    /// Nothing is parsed for names the load recorded, and a module whose load
    /// did not record them is parsed only when one of its names is placed.
    #[test]
    fn reference_index_parses_only_files_used_for_name_locations() {
        let recorded = ModuleSource {
            names: Some(
                parse_with_names("public fn kept() {}")
                    .expect("test module parses")
                    .1,
            ),
            ..module("recorded", "public fn kept() {}")
        };
        let modules = vec![
            recorded,
            module("queried", "public fn target() -> Int { return 1 }"),
            module("unqueried", "public fn other() -> Int { return 2 }"),
        ];
        let index = Index::new(&modules, "Demo");
        let parsed = |path: &str| {
            index
                .parsed_names
                .get(path)
                .is_some_and(|names| names.get().is_some())
        };
        assert!(!index.parsed_names.contains_key("Sources/recorded.ashe"));
        assert!(index.parsed_names.contains_key("Sources/queried.ashe"));
        assert!(index.parsed_names.contains_key("Sources/unqueried.ashe"));
        let start = |name: &str| {
            let record = index
                .records
                .values()
                .find(|record| record.id.name == name)
                .expect("the record exists");
            index.definition_range(record).start
        };

        assert_eq!(start("kept"), "public fn ".len());
        assert!(!parsed("Sources/recorded.ashe"));
        assert!(!parsed("Sources/queried.ashe"));

        assert_eq!(start("target"), "public fn ".len());
        assert!(parsed("Sources/queried.ashe"));
        assert!(!parsed("Sources/unqueried.ashe"));
    }
}
