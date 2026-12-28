//! Struct fields, enum cases and protocol requirements as query targets (AI-2
//! slice 2b-2).
//!
//! Which member a name refers to, and which field satisfies which requirement,
//! are the analyzer's records. This module only attaches identities, name ranges
//! and provenance. The analyzer names an owner by its declaration span; public
//! ids come from the owner's canonical id and the member name alone.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ashe_ast::Span;
use ashe_modules::{ModuleSource, SourceFile};
use ashe_semantics::{Member, MemberKind, MemberReferences};

use crate::locals::locate;
use crate::references::{Index, is_generated};
use crate::symbol::Kind;

/// A member declaration of a loaded module.
struct Declaration<'a> {
    id: String,
    module: &'a ModuleSource,
    /// The whole member syntax; the name is located when it is needed.
    span: Span,
}

/// One declaration to report, with its name's range.
pub(crate) struct Found<'a> {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub file: &'a str,
    pub range: Span,
}

pub(crate) struct Members<'a, 'r> {
    index: &'r Index<'a>,
    recorded: &'r MemberReferences,
    files: &'r [SourceFile],
    declarations: BTreeMap<Member, Declaration<'a>>,
}

fn kind_text(kind: MemberKind) -> &'static str {
    match kind {
        MemberKind::Field => "field",
        MemberKind::Case => "enum_case",
        MemberKind::Requirement => "requirement",
    }
}

impl<'a, 'r> Members<'a, 'r> {
    pub(crate) fn new(
        index: &'r Index<'a>,
        recorded: &'r MemberReferences,
        files: &'r [SourceFile],
    ) -> Self {
        let starts: HashMap<_, _> = files
            .iter()
            .map(|file| (&file.id, file.global_start))
            .collect();
        let mut declarations = BTreeMap::new();
        for (&id, &module) in &index.modules {
            let Some(&start) = starts.get(id) else {
                continue;
            };
            let program = &module.program;
            let structs = program.structs.iter().flat_map(|item| {
                item.fields.iter().map(move |field| {
                    let owner = (Kind::Struct, item.name.as_str(), item.span);
                    (MemberKind::Field, owner, field.name.as_str(), field.span)
                })
            });
            let enums = program.enums.iter().flat_map(|item| {
                item.cases.iter().map(move |case| {
                    let owner = (Kind::Enum, item.name.as_str(), item.span);
                    (MemberKind::Case, owner, case.name.as_str(), case.span)
                })
            });
            let protocols = program.protocols.iter().flat_map(|item| {
                item.properties.iter().map(move |property| {
                    let owner = (Kind::Protocol, item.name.as_str(), item.span);
                    let name = property.name.as_str();
                    (MemberKind::Requirement, owner, name, property.span)
                })
            });
            for (kind, (owner_kind, owner, owner_span), name, span) in
                structs.chain(enums).chain(protocols)
            {
                let record = &index.records[&(&module.id, owner_kind, owner)];
                let member = Member {
                    kind,
                    owner: (start + owner_span.start, start + owner_span.end),
                    name: name.to_owned(),
                };
                declarations.insert(
                    member,
                    Declaration {
                        id: format!("{}.{name}", record.id.canonical()),
                        module,
                        span,
                    },
                );
            }
        }
        Self {
            index,
            recorded,
            files,
            declarations,
        }
    }

    pub(crate) fn by_id(&self, id: &str) -> Option<&Member> {
        self.declarations
            .iter()
            .find(|(_, declaration)| declaration.id == id)
            .map(|(member, _)| member)
    }

    /// Every member named at `offset` of `file`, by its declaration or a use.
    pub(crate) fn at(&self, file: &str, offset: usize) -> BTreeSet<&Member> {
        let Some(source) = self.files.iter().find(|source| source.display_path == file) else {
            return BTreeSet::new();
        };
        let contains = |range: Span| (range.start..range.end).contains(&offset);
        // `offset` is the caller's: any number, not only one inside the file.
        let global = source.global_start.saturating_add(offset);
        let declared = self
            .declarations
            .iter()
            .filter(|(_, declaration)| {
                declaration.module.display_path == file
                    && (declaration.span.start..declaration.span.end).contains(&offset)
            })
            .filter(|(member, _)| contains(self.describe(member).range))
            .map(|(member, _)| member);
        let used = self
            .recorded
            .uses
            .iter()
            .filter(|(span, _)| (span.start..span.end).contains(&global))
            .filter(|(span, member)| {
                self.use_range(*span, member)
                    .is_some_and(|(used_in, range)| used_in == file && contains(range))
            })
            .map(|(_, member)| member);
        declared.chain(used).collect()
    }

    /// The name's place in a use, for uses the root package's source holds.
    fn use_range(&self, span: Span, member: &Member) -> Option<(&'a str, Span)> {
        let (file, local) = locate(self.files, span)?;
        let module = *self.index.modules.get(&file.id)?;
        (module.id.package == self.index.root && !is_generated(module)).then(|| {
            let range = self.index.spelled_name(module, local, &member.name);
            (module.display_path.as_str(), range)
        })
    }

    pub(crate) fn uses(&self, member: &Member) -> BTreeSet<(&'a str, usize, usize)> {
        self.recorded
            .uses
            .iter()
            .filter(|(_, used)| used == member)
            .filter_map(|(span, _)| self.use_range(*span, member))
            .map(|(file, range)| (file, range.start, range.end))
            .collect()
    }

    pub(crate) fn describe(&self, member: &Member) -> Found<'a> {
        let declaration = &self.declarations[member];
        let module = declaration.module;
        Found {
            id: declaration.id.clone(),
            kind: kind_text(member.kind),
            name: member.name.clone(),
            file: module.display_path.as_str(),
            range: self
                .index
                .spelled_name(module, declaration.span, &member.name),
        }
    }

    /// The declarations directly linked to `member` by an accepted conformance,
    /// sorted by id. Enum cases have no relations.
    pub(crate) fn related(&self, member: &Member) -> Option<Vec<(&'static str, Found<'a>)>> {
        let relation = match member.kind {
            MemberKind::Field => "satisfies",
            MemberKind::Requirement => "satisfiedBy",
            MemberKind::Case => return None,
        };
        let mut related: Vec<_> = self
            .recorded
            .relations
            .iter()
            .filter_map(|(field, requirement)| match member.kind {
                MemberKind::Field if field == member => Some(requirement),
                MemberKind::Requirement if requirement == member => Some(field),
                _ => None,
            })
            .map(|other| (relation, self.describe(other)))
            .collect();
        related.sort_by(|left, right| left.1.id.cmp(&right.1.id));
        Some(related)
    }
}
