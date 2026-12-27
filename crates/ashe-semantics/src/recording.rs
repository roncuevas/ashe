//! An opt-in record of which local binding or parameter each name use refers
//! to (AI-2 slice 2b-1). The analyzer writes it where it takes the decision;
//! nothing else derives a scope.

use ashe_ast::Span;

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
    uses: std::collections::BTreeMap<(usize, usize), DefinitionId>,
}

impl Recorder {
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

    pub(crate) fn finish(self) -> LocalReferences {
        LocalReferences {
            definitions: self.definitions,
            uses: self
                .uses
                .into_iter()
                .map(|((start, end), id)| (Span { start, end }, id as usize - 1))
                .collect(),
        }
    }
}
