//! An opt-in record of which local binding, parameter or member each name use
//! refers to, and of the conformances accepted (AI-2 slices 2b-1 and 2b-2). The
//! analyzer writes it where it takes the decision; nothing else derives a scope,
//! a member or a relation.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ashe_ast::{Program, Span};

/// What a member is declared in.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum MemberKind {
    /// A struct field.
    Field,
    /// An enum case.
    Case,
    /// A protocol property requirement.
    Requirement,
}

/// One member, identified by where its owner is declared. The span is internal:
/// it names the owner within one analyzed program.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Member {
    pub kind: MemberKind,
    /// `(start, end)` of the struct, enum or protocol declaration.
    pub owner: (usize, usize),
    pub name: String,
}

/// Member uses and accepted conformances.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MemberReferences {
    /// `(span holding the name, member)`. One span may hold two requirements.
    pub uses: Vec<(Span, Member)>,
    /// `(field, requirement)` for each requirement of an accepted conformance.
    pub relations: Vec<(Member, Member)>,
}

/// Everything recorded by [`crate::analyze_recording`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Recorded {
    pub locals: LocalReferences,
    pub members: MemberReferences,
}

/// Where one parameter or local binding is introduced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalDefinition {
    pub name: String,
    /// A function parameter; otherwise a binding inside the body.
    pub parameter: bool,
    /// The syntax that introduces the name, not the name alone: a parameter's
    /// or pattern's span, or for `for` and `catch` the text between the keyword
    /// and what follows.
    pub span: Span,
}

/// Every local definition of a program and each use of one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LocalReferences {
    pub definitions: Vec<LocalDefinition>,
    /// `(span of the using expression, index into definitions)`, one per use.
    pub uses: Vec<(Span, usize)>,
}

/// The index a binding carries: the definition's position plus one, so that
/// zero means "not recorded". It is four bytes, which keeps `LocalBinding` the
/// size it was.
pub(crate) type DefinitionId = u32;

#[derive(Clone, Default)]
pub(crate) struct Recorder {
    definitions: Vec<LocalDefinition>,
    uses: BTreeMap<(usize, usize), DefinitionId>,
    /// Declaration spans of the program's structs, enums and protocols.
    owners: HashMap<(MemberKind, String), (usize, usize)>,
    member_uses: BTreeSet<((usize, usize), Member)>,
    relations: BTreeSet<(Member, Member)>,
}

impl Recorder {
    pub(crate) fn new(program: &Program) -> Self {
        let span = |span: Span| (span.start, span.end);
        let owners = program
            .structs
            .iter()
            .map(|item| ((MemberKind::Field, item.name.clone()), span(item.span)))
            .chain(
                program
                    .enums
                    .iter()
                    .map(|item| ((MemberKind::Case, item.name.clone()), span(item.span))),
            )
            .chain(program.protocols.iter().map(|item| {
                (
                    (MemberKind::Requirement, item.name.clone()),
                    span(item.span),
                )
            }))
            .collect();
        Self {
            owners,
            ..Self::default()
        }
    }

    /// `None` for members of types the compiler synthesizes, which have no
    /// declaration.
    fn member(&self, kind: MemberKind, owner: &str, name: &str) -> Option<Member> {
        let owner = *self.owners.get(&(kind, owner.to_owned()))?;
        Some(Member {
            kind,
            owner,
            name: name.to_owned(),
        })
    }

    pub(crate) fn record_member(&mut self, span: Span, kind: MemberKind, owner: &str, name: &str) {
        if let Some(member) = self.member(kind, owner, name) {
            self.member_uses.insert(((span.start, span.end), member));
        }
    }

    pub(crate) fn record_relation(&mut self, structure: &str, protocol: &str, name: &str) {
        let field = self.member(MemberKind::Field, structure, name);
        let requirement = self.member(MemberKind::Requirement, protocol, name);
        if let (Some(field), Some(requirement)) = (field, requirement) {
            self.relations.insert((field, requirement));
        }
    }

    pub(crate) fn define(&mut self, name: &str, parameter: bool, span: Span) -> DefinitionId {
        self.definitions.push(LocalDefinition {
            name: name.to_owned(),
            parameter,
            span,
        });
        DefinitionId::try_from(self.definitions.len()).expect("fewer than 2^32 bindings")
    }

    pub(crate) fn record_use(&mut self, span: Span, definition: DefinitionId) {
        if definition == 0 {
            return;
        }
        let previous = self.uses.insert((span.start, span.end), definition);
        debug_assert!(
            previous.is_none_or(|previous| previous == definition),
            "one use resolved to two definitions"
        );
    }

    pub(crate) fn finish(self) -> Recorded {
        Recorded {
            locals: LocalReferences {
                definitions: self.definitions,
                uses: self
                    .uses
                    .into_iter()
                    .map(|((start, end), id)| (Span { start, end }, id as usize - 1))
                    .collect(),
            },
            members: MemberReferences {
                uses: self
                    .member_uses
                    .into_iter()
                    .map(|((start, end), member)| (Span { start, end }, member))
                    .collect(),
                relations: self.relations.into_iter().collect(),
            },
        }
    }
}
