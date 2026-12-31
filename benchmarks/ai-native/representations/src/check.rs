//! Whether two texts say the same, section 6 of the design.

use std::fmt;

use ashe_ast::{NodeKind, Span};
use ashe_lexer::TokenKind;
use ashe_parser::CommentOwner;

use crate::Refusal;
use crate::source::{Source, Token, optional_comma};

/// The first thing found to differ.
#[derive(Debug, Eq, PartialEq)]
pub enum Difference {
    /// The `at`-th token, trailing commas aside; an empty text is the end.
    Token {
        at: usize,
        expected: String,
        found: String,
    },
    /// The `at`-th comment has other contents, or is missing or added.
    Comment { at: usize },
    /// The `at`-th comment belongs to another node.
    CommentOwner { at: usize },
    /// The `at`-th node in source order is of another kind.
    Node { at: usize },
    /// The ASTs differ with positions cleared.
    Ast,
}

impl fmt::Display for Difference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token {
                at,
                expected,
                found,
            } => write!(
                formatter,
                "token {at}: expected `{expected}`, found `{found}`"
            ),
            Self::Comment { at } => write!(formatter, "comment {at} is not the same"),
            Self::CommentOwner { at } => write!(formatter, "comment {at} moved to another node"),
            Self::Node { at } => write!(formatter, "node {at} is of another kind"),
            Self::Ast => write!(formatter, "the syntax trees differ"),
        }
    }
}

/// The tokens that must match: all but the optional trailing commas, whose
/// absence or presence the AST comparison confirms means nothing.
fn meaningful<'s, 'a>(source: &'s Source<'a>) -> impl Iterator<Item = &'s Token<'a>> {
    source
        .tokens
        .iter()
        .enumerate()
        .filter_map(|(at, token)| (!optional_comma(&source.tokens, at)).then_some(token))
}

/// Comments with their owners, a node named by its place in source order.
fn comments(source: &Source<'_>) -> Vec<(String, (u8, usize))> {
    source
        .tokens
        .iter()
        .flat_map(|token| &token.comments)
        .chain(&source.rest)
        .map(|comment| {
            let owner = match comment.owner {
                CommentOwner::Trailing(id) => (0, id.index()),
                CommentOwner::Leading(id) => (1, id.index()),
                CommentOwner::Free(id) => (2, id.index()),
            };
            (comment.text.to_owned(), owner)
        })
        .collect()
}

fn kinds(source: &Source<'_>) -> Vec<NodeKind> {
    source.index.nodes().iter().map(|node| node.kind).collect()
}

fn first_difference<T: PartialEq>(expected: &[T], found: &[T]) -> Option<usize> {
    let at = expected.iter().zip(found).position(|(a, b)| a != b);
    at.or((expected.len() != found.len()).then(|| expected.len().min(found.len())))
}

/// Accepts `converted` only if it has the tokens, the comments with their
/// owners, the nodes and the syntax tree of `original`.
pub fn check(original: &str, converted: &str) -> Result<(), Refusal> {
    verify(Source::read(original)?, converted)
}

/// [`check`] for an original already read.
pub(crate) fn verify(mut expected: Source<'_>, converted: &str) -> Result<(), Refusal> {
    let mut found = Source::read(converted)?;
    let differs = |difference| Err(Refusal::Differs(difference));
    let token = |token: &&Token<'_>| (token.kind, token.text.to_owned());
    let before: Vec<_> = meaningful(&expected).map(|t| token(&t)).collect();
    let after: Vec<_> = meaningful(&found).map(|t| token(&t)).collect();
    if let Some(at) = first_difference(&before, &after) {
        let text = |list: &[(TokenKind, String)]| list.get(at).map(|t| t.1.clone());
        return differs(Difference::Token {
            at,
            expected: text(&before).unwrap_or_default(),
            found: text(&after).unwrap_or_default(),
        });
    }
    let (before, after) = (comments(&expected), comments(&found));
    let texts = |list: &[(String, (u8, usize))]| list.iter().map(|c| c.0.clone()).collect();
    let (old, new): (Vec<String>, Vec<String>) = (texts(&before), texts(&after));
    if let Some(at) = first_difference(&old, &new) {
        return differs(Difference::Comment { at });
    }
    if let Some(at) = first_difference(&before, &after) {
        return differs(Difference::CommentOwner { at });
    }
    if let Some(at) = first_difference(&kinds(&expected), &kinds(&found)) {
        return differs(Difference::Node { at });
    }
    let clear = &mut |span: &mut Span| *span = Span { start: 0, end: 0 };
    expected.program.for_each_span(clear);
    found.program.for_each_span(clear);
    if expected.program != found.program {
        return differs(Difference::Ast);
    }
    Ok(())
}
