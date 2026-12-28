//! One top-level declaration and the declarations one direct edge away from it
//! (AI-3 delivery 3b).
//!
//! Every edge is a use the resolver recorded: nothing is found in the text, and
//! nothing is followed further than one step.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ashe_ast::Span;
use ashe_modules::ModuleId;

use crate::references::{Index, Origin, is_generated, kind};
use crate::symbol::{Kind, SymbolRecord};
use crate::{Facts, QueryError, Snapshot};

/// Which declaration to start from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeclarationQuery {
    /// A top-level symbol id, as `ashe symbols` prints it.
    Symbol(String),
    /// The declaration of the root package holding this byte of this file.
    Position { file: String, offset: usize },
}

/// A declaration of any loaded module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Declared {
    pub record: SymbolRecord,
    pub origin: Origin,
}

/// A declaration of the root package that uses the target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct User {
    pub declared: Declared,
    /// The ranges of the target's name inside it, in order. Never empty.
    pub uses: Vec<Span>,
}

/// Both lists leave the target out and are sorted by
/// `(package, module, file, range.start)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Neighborhood {
    pub target: Declared,
    /// The declarations the target names.
    pub names: Vec<Declared>,
    pub users: Vec<User>,
}

/// The declaration's place in the loaded modules.
type Key<'a> = (&'a ModuleId, Kind, &'a str);

impl Snapshot {
    /// The declarations around one declaration.
    ///
    /// [`QueryError::NotRecorded`] unless the snapshot recorded
    /// [`Facts::references`].
    pub fn neighborhood(&self, query: &DeclarationQuery) -> Result<Neighborhood, QueryError> {
        let needed = Facts {
            references: true,
            ..Facts::default()
        };
        if !self.facts.covers(needed) {
            return Err(QueryError::NotRecorded(needed));
        }
        let root = self.project.root_name();
        let index = Index::new(self.project.modules(), root);
        let target = target(&index, query)?;
        let record = &index.records[&target];

        // Declarations do not nest, so the one holding an offset is the last
        // that starts at or before it, if it also ends after it.
        let mut by_module = HashMap::<&ModuleId, Vec<(Span, Key<'_>)>>::new();
        for (&key, declared) in &index.records {
            by_module
                .entry(key.0)
                .or_default()
                .push((declared.range, key));
        }
        for declarations in by_module.values_mut() {
            declarations.sort_unstable_by_key(|(range, _)| range.start);
        }
        let holding = |module: &ModuleId, offset: usize| {
            let declarations = by_module.get(module)?;
            let after = declarations.partition_point(|(range, _)| range.start <= offset);
            let &(range, key) = declarations[..after].last()?;
            (offset < range.end).then_some(key)
        };

        let mut names = BTreeSet::new();
        let mut users = BTreeMap::<Key<'_>, BTreeSet<(usize, usize)>>::new();
        for reference in &self.references {
            let module = index.modules[&reference.module];
            let named = (
                &reference.target,
                kind(reference.kind),
                reference.name.as_str(),
            );
            if reference.module == *target.0
                && record.range.start <= reference.span.start
                && reference.span.start < record.range.end
                && named != target
            {
                names.insert(named);
            }
            if named == target && reference.module.package == root && !is_generated(module) {
                // A protocol is named by a conformance or a constraint, whose
                // span starts where the declaration that carries it does or in it.
                if let Some(user) = holding(&reference.module, reference.span.start)
                    && user != target
                {
                    let range =
                        index.name_range(module, reference.span, &reference.name, reference.kind);
                    users
                        .entry(user)
                        .or_default()
                        .insert((range.start, range.end));
                }
            }
        }

        let declared = |key: &Key<'_>| {
            let record = index.records[key].clone();
            Declared {
                origin: index.origin(&record.file),
                record,
            }
        };
        let order = |declared: &Declared| {
            (
                declared.record.id.package.clone(),
                declared.record.id.module_text(),
                declared.record.file.clone(),
                declared.record.range.start,
            )
        };
        let mut names: Vec<_> = names.iter().map(declared).collect();
        names.sort_by_cached_key(order);
        let mut users: Vec<_> = users
            .iter()
            .map(|(key, uses)| User {
                declared: declared(key),
                uses: uses
                    .iter()
                    .map(|&(start, end)| Span { start, end })
                    .collect(),
            })
            .collect();
        users.sort_by_cached_key(|user| order(&user.declared));
        Ok(Neighborhood {
            target: declared(&target),
            names,
            users,
        })
    }
}

fn target<'a>(index: &Index<'a>, query: &DeclarationQuery) -> Result<Key<'a>, QueryError> {
    match query {
        DeclarationQuery::Symbol(id) => {
            // A local id contains `/`, and a member id a `.` after its kind.
            let inner = id.contains('/')
                || id
                    .split_once('#')
                    .is_some_and(|(_, rest)| rest.contains('.'));
            if inner {
                return Err(QueryError::NotTopLevel(id.clone()));
            }
            index
                .records
                .iter()
                .find(|(_, record)| record.id.canonical() == *id)
                .map(|(&key, _)| key)
                .ok_or_else(|| QueryError::UnknownSymbol(id.clone()))
        }
        DeclarationQuery::Position { file, offset } => {
            let in_root = index
                .files
                .get(file.as_str())
                .is_some_and(|module| module.id.package == index.root);
            if !in_root {
                return Err(QueryError::UnknownFile(file.clone()));
            }
            index
                .records
                .iter()
                .find(|(_, record)| {
                    record.file == *file && (record.range.start..record.range.end).contains(offset)
                })
                .map(|(&key, _)| key)
                .ok_or_else(|| QueryError::NoDeclarationAtPosition {
                    file: file.clone(),
                    offset: *offset,
                })
        }
    }
}
