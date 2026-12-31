//! Which node a comment belongs to, from the tokens and the nodes alone
//! (rules of section 5 of the AI-4C design). Conservative: a comment that is
//! not plainly of one statement, member or declaration is left to what holds it.

use std::collections::HashMap;

use ashe_ast::{NodeKind, Span};
use ashe_lexer::{Piece, PieceKind, TokenKind, lex_lossless};

use super::{NodeId, NodeIndex};

/// Whose a comment is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommentOwner {
    /// Written after this node, on its last line.
    Trailing(NodeId),
    /// Written on the lines directly above this node.
    Leading(NodeId),
    /// No node's: it stays where it is, inside this block, case body,
    /// declaration or file. An edit that would lose it is to be refused.
    Free(NodeId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Comment {
    pub span: Span,
    pub owner: CommentOwner,
}

/// A statement, member or declaration: what can own a comment.
fn is_unit(kind: NodeKind) -> bool {
    use NodeKind::*;
    match kind {
        Import | ForeignBlock | ForeignFunction | Function | TypeAlias | Protocol | Requirement
        | Enum | EnumCase | Struct | Field | Binding | Assignment | Return | Throw | If | IfLet
        | While | DoWhile | ForRange | ForCollection | Break | Continue | DoCatch | TaskGroup
        | Task | Switch | SwitchCase | ExpressionStatement => true,
        Program | ExportAttribute | Parameter | TypeParameter | Type | Block | SyntheticBlock
        | Pattern | SyntheticReturn | CaseBody | Expression | Argument | FieldValue | Token => {
            false
        }
    }
}

/// What holds the comments that no unit owns.
fn holds_comments(kind: NodeKind) -> bool {
    use NodeKind::*;
    matches!(
        kind,
        Program | Block | CaseBody | Function | ForeignBlock | Struct | Enum | Protocol | Switch
    )
}

impl NodeIndex<'_> {
    /// Every comment of the file, in order, with its owner.
    pub fn comments(&self) -> Vec<Comment> {
        // The outermost unit starting and ending at each offset: nodes are in
        // order outer before inner, so the first one stays.
        let mut starting = HashMap::new();
        let mut ending = HashMap::new();
        for (id, node) in self.iter().filter(|(_, node)| is_unit(node.kind)) {
            starting.entry(node.range.start).or_insert(id);
            ending.entry(node.range.end).or_insert(id);
        }

        let mut comments: Vec<Comment> = Vec::new();
        // Positions in `comments` of own-line comments waiting for what follows.
        let mut above: Vec<usize> = Vec::new();
        // Holders that are open at the current offset, outer first.
        let mut holders: Vec<NodeId> = Vec::new();
        let mut next_node = 0;
        // The end of the last token of this line, commas aside.
        let mut code = None;
        let mut blank_line = true;
        for piece in self.pieces_with_interpolations() {
            match piece.kind {
                PieceKind::Whitespace | PieceKind::Error => {}
                PieceKind::LineBreak => {
                    // An empty line separates what is above from what follows.
                    if blank_line {
                        above.clear();
                    }
                    blank_line = true;
                    code = None;
                }
                PieceKind::Comment => {
                    while let Some(node) = self.nodes().get(next_node)
                        && node.range.start <= piece.span.start
                    {
                        if holds_comments(node.kind) {
                            holders.push(super::id(next_node));
                        }
                        next_node += 1;
                    }
                    while holders.len() > 1
                        && holders.last().is_some_and(|&id| {
                            self.nodes()[id.index()].range.end <= piece.span.start
                        })
                    {
                        holders.pop();
                    }
                    // The root is pushed first and holds every offset.
                    let holder = holders.last().copied().unwrap_or(super::id(0));
                    let trailing = code.and_then(|end| ending.get(&end));
                    if blank_line {
                        above.push(comments.len());
                    }
                    blank_line = false;
                    comments.push(Comment {
                        span: super::super::ast_span(piece.span),
                        owner: trailing
                            .map_or(CommentOwner::Free(holder), |&id| CommentOwner::Trailing(id)),
                    });
                }
                PieceKind::Token(kind) => {
                    if let Some(&unit) = starting.get(&piece.span.start) {
                        for &comment in &above {
                            comments[comment].owner = CommentOwner::Leading(unit);
                        }
                    }
                    above.clear();
                    blank_line = false;
                    if kind != TokenKind::Comma {
                        code = Some(piece.span.end);
                    }
                }
            }
        }
        comments
    }

    /// The pieces of the file, with every interpolating string literal opened
    /// up: the lexer keeps it whole, comments of its expressions included.
    fn pieces_with_interpolations(&self) -> Vec<Piece> {
        let mut fragments = self.interpolations.iter().peekable();
        let mut pieces = Vec::with_capacity(self.view().pieces().len());
        for &piece in self.view().pieces() {
            let mut rest = piece;
            while let Some(fragment) = fragments.next_if(|fragment| fragment.end <= piece.span.end)
            {
                let mut before = rest;
                before.span.end = fragment.start;
                pieces.push(before);
                pieces.extend(
                    lex_lossless(self.text(*fragment))
                        .pieces()
                        .iter()
                        .map(|&inner| {
                            let mut inner = inner;
                            inner.span.start += fragment.start;
                            inner.span.end += fragment.start;
                            inner
                        }),
                );
                rest.span.start = fragment.end;
            }
            pieces.push(rest);
        }
        pieces
    }
}
