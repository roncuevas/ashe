//! Positions the AST does not keep, recorded only when an index or the names
//! are asked for.
//! Nothing here is read by the compiler.

use std::collections::{HashMap, HashSet};

use ashe_ast::Span;

use super::Parser;

/// Why a name stands where it does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameRole {
    /// A component of an `import` path.
    Path,
    /// The name a declaration introduces, members and type parameters included.
    Declaration,
    /// The external label of a parameter, or the label of a call argument.
    Label,
    /// The name a parameter has inside its function.
    Parameter,
    /// A local name: `const`, `var`, a pattern, a loop variable or `catch`.
    Binding,
    /// A use of a name: an expression or a type.
    Reference,
    /// A name looked up in a type: after `.`, in a struct literal or a `case`.
    Member,
    /// A protocol a type declares it conforms to.
    Conformance,
    /// A protocol a type parameter is bounded by.
    Constraint,
}

/// One name the parser read, at its place in the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Name {
    pub span: Span,
    pub role: NameRole,
}

#[derive(Debug, Default)]
pub(crate) struct Positions {
    pub(crate) names: Vec<Name>,
    /// Record the names and nothing else.
    pub(crate) names_only: bool,
    /// Full text range of the nodes whose AST span is not all of their text,
    /// keyed by that span.
    pub(crate) extents: HashMap<Span, Span>,
    /// AST spans that take in parentheses no node stands for.
    pub(crate) parenthesized: HashSet<Span>,
    /// The expression text of each string interpolation, in source order.
    pub(crate) interpolations: Vec<Span>,
}

impl Parser<'_, '_> {
    pub(super) fn note_name(&mut self, role: NameRole, start: usize, end: usize) {
        if let Some(positions) = &mut self.positions {
            positions.names.push(Name {
                span: Span { start, end },
                role,
            });
        }
    }

    pub(super) fn note_extent(&mut self, span: Span, start: usize, end: usize) {
        if let Some(positions) = &mut self.positions
            && !positions.names_only
            && (span.start, span.end) != (start, end)
        {
            positions.extents.insert(span, Span { start, end });
        }
    }

    pub(super) fn note_parentheses(&mut self, span: Span) {
        if let Some(positions) = &mut self.positions
            && !positions.names_only
        {
            positions.parenthesized.insert(span);
        }
    }

    pub(super) fn note_interpolation(&mut self, start: usize, end: usize) {
        if let Some(positions) = &mut self.positions
            && !positions.names_only
        {
            positions.interpolations.push(Span { start, end });
        }
    }

    /// [`Parser::identifier`] for a name with a place in the syntax. Words such
    /// as `from` or `own` are read with `identifier` and are not names.
    pub(super) fn name(
        &mut self,
        role: NameRole,
        expected: &'static str,
    ) -> Result<(String, usize, usize), super::ParseError> {
        let (name, start, end) = self.identifier(expected)?;
        self.note_name(role, start, end);
        Ok((name, start, end))
    }
}
