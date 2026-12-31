//! The node index of one file (AI-4C): its syntax nodes in source order, the
//! names it spells and the owner of each comment.
//!
//! It is built on request from the text of one file. The compiler does not use
//! it. It says where syntax is, not what it means, and not which nodes an edit
//! may replace.

use std::cmp::Reverse;

use ashe_ast::{NodeKind, Program, Span};
use ashe_lexer::{Lossless, PieceKind, TokenKind, lex, lex_lossless};

use super::positions::{Name, Positions};
use super::{FrontendError, Parser, struct_names};

mod comments;
pub use comments::{Comment, CommentOwner};

/// A node of one [`NodeIndex`], by its place in source order. It means nothing
/// in another index: it says neither which file nor which version of it.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct NodeId(u32);

impl NodeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// How a node relates to the text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeText {
    /// Its range is its own syntax.
    Own,
    /// Made by the parser; it has no text of its own.
    Synthetic,
    /// Inside a string literal token.
    Interpolated,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Node {
    pub kind: NodeKind,
    /// The span in the AST, which analysis results are keyed by.
    pub span: Span,
    /// All of the node's text: the AST span, extended to modifiers,
    /// constraints and a `switch` case's body, or cut at a case body's last
    /// token.
    pub range: Span,
    /// `None` for the root, which is the file.
    pub parent: Option<NodeId>,
    pub text: NodeText,
    /// The range takes in parentheses that no node stands for.
    pub parenthesized: bool,
}

/// The nodes and names of one file. Every position is a byte offset into the
/// source it was built from.
#[derive(Debug)]
pub struct NodeIndex<'source> {
    view: Lossless<'source>,
    /// In order of where their text starts, outer before inner.
    nodes: Vec<Node>,
    /// In source order.
    names: Vec<Name>,
    /// The expression text of each string interpolation, in source order.
    interpolations: Vec<Span>,
}

impl<'source> NodeIndex<'source> {
    /// [`parse`](super::parse), also indexing the file. It fails where `parse`
    /// does.
    pub fn parse(source: &'source str) -> Result<(Program, Self), FrontendError> {
        let tokens = lex(source).map_err(FrontendError::Lexical)?;
        let names = struct_names(source, &tokens);
        let mut parser = Parser::new(source, &tokens, &names);
        parser.positions = Some(Positions::default());
        let mut program = parser.program().map_err(FrontendError::Syntax)?;
        let positions = parser.positions.take().unwrap_or_default();
        let index = Self::build(lex_lossless(source), &mut program, positions);
        Ok((program, index))
    }

    fn build(view: Lossless<'source>, program: &mut Program, positions: Positions) -> Self {
        let pieces = view.pieces();
        let inside_string = |range: Span| {
            let at = pieces.partition_point(|piece| piece.span.end <= range.start);
            pieces.get(at).is_some_and(|piece| {
                piece.kind == PieceKind::Token(TokenKind::StringLiteral)
                    && piece.span.start < range.start
                    && range.end < piece.span.end
            })
        };
        let mut nodes = Vec::new();
        program.visit_nodes(&mut |kind, span| {
            let span = *span;
            if kind == NodeKind::Token {
                return;
            }
            // A synthetic node shares its span with the expression it wraps,
            // and has no extent or parentheses of its own.
            let synthetic = matches!(kind, NodeKind::SyntheticBlock | NodeKind::SyntheticReturn);
            let range = match positions.extents.get(&span) {
                Some(&range) if has_extent(kind) => range,
                _ => span,
            };
            nodes.push(Node {
                kind,
                span,
                range,
                parent: None,
                text: if synthetic {
                    NodeText::Synthetic
                } else if inside_string(range) {
                    NodeText::Interpolated
                } else {
                    NodeText::Own
                },
                parenthesized: has_parentheses(kind) && positions.parenthesized.contains(&span),
            });
        });
        // Stable: nodes with one range stay outer before inner, as visited.
        nodes.sort_by_key(|node| (node.range.start, Reverse(node.range.end)));
        let mut open: Vec<usize> = Vec::new();
        for at in 0..nodes.len() {
            let range = nodes[at].range;
            while open
                .last()
                .is_some_and(|&outer| nodes[outer].range.end < range.end)
            {
                open.pop();
            }
            nodes[at].parent = open.last().map(|&outer| id(outer));
            open.push(at);
        }
        let mut names = positions.names;
        names.sort_by_key(|name| name.span.start);
        Self {
            view,
            nodes,
            names,
            interpolations: positions.interpolations,
        }
    }

    pub fn source(&self) -> &'source str {
        self.view.source()
    }

    /// Every byte of the file, comments and whitespace included.
    pub fn view(&self) -> &Lossless<'source> {
        &self.view
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index())
    }

    /// Every node with its id, in source order.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(at, node)| (id(at), node))
    }

    pub fn names(&self) -> &[Name] {
        &self.names
    }

    /// The names that start at `offset` or later, in source order.
    pub fn names_from(&self, offset: usize) -> &[Name] {
        let first = self.names.partition_point(|name| name.span.start < offset);
        &self.names[first..]
    }

    /// The text of a range of this file.
    pub fn text(&self, range: Span) -> &'source str {
        &self.view.source()[range.start..range.end]
    }
}

fn id(at: usize) -> NodeId {
    NodeId(u32::try_from(at).expect("fewer than 2^32 nodes"))
}

/// The kinds whose text the parser may report as more or less than their span.
fn has_extent(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Function
            | NodeKind::Struct
            | NodeKind::Enum
            | NodeKind::EnumCase
            | NodeKind::Protocol
            | NodeKind::TypeAlias
            | NodeKind::TypeParameter
            | NodeKind::SwitchCase
            | NodeKind::CaseBody
    )
}

fn has_parentheses(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Expression | NodeKind::ExpressionStatement | NodeKind::Type
    )
}

#[cfg(test)]
#[path = "tests/index.rs"]
mod tests;
