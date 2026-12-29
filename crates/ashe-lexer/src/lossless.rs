//! A view of a source file that accounts for every byte (AI-4A).
//!
//! It is built from the tokens and errors of the one lexer: what lies between
//! them is what that lexer skips, whitespace and `//` comments. Nothing is
//! copied from the source, and [`lex`](crate::lex) does no work for it.
//!
//! This is textual reversibility only. It says nothing about what the text
//! means, or whether another text means the same.

use crate::{LexError, Span, TokenKind, lexer};

/// What one stretch of the source is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PieceKind {
    /// A token [`lex`](crate::lex) returns. A literal is one piece, with its
    /// delimiters, escapes and interpolations as written.
    Token(TokenKind),
    /// Spaces, tabs and other whitespace with no line break.
    Whitespace,
    /// One `\n` or `\r\n`.
    LineBreak,
    /// A `//` comment, without the line break that ends it.
    Comment,
    /// The bytes of a lexical error; [`Lossless::errors`] says which.
    Error,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Piece {
    pub kind: PieceKind,
    pub span: Span,
}

/// The whole source as consecutive, non-empty pieces: the first starts at 0,
/// each starts where the previous ends, and the last ends at the source's
/// length. So their texts in order are the source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Lossless<'source> {
    source: &'source str,
    pieces: Vec<Piece>,
    errors: Vec<LexError>,
}

impl<'source> Lossless<'source> {
    pub fn source(&self) -> &'source str {
        self.source
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// The errors [`lex`](crate::lex) returns for this source; empty when it
    /// lexes.
    pub fn errors(&self) -> &[LexError] {
        &self.errors
    }

    /// The bytes of `span`, or `None` if it is not a range of the source on
    /// character boundaries.
    pub fn text(&self, span: Span) -> Option<&'source str> {
        self.source.get(span.start..span.end)
    }
}

/// Lexes `source` keeping everything, whether or not it has errors.
pub fn lex_lossless(source: &str) -> Lossless<'_> {
    let (tokens, errors) = lexer::scan(source);
    let mut pieces = Vec::with_capacity(tokens.len() * 2 + errors.len());
    let mut at = 0;
    let mut tokens = tokens
        .into_iter()
        .filter(|token| token.kind != TokenKind::Eof)
        .peekable();
    let mut failed = errors.iter().peekable();
    loop {
        // Both lists are in source order and do not overlap.
        let next = match (tokens.peek(), failed.peek()) {
            (Some(token), Some(error)) if error.span.start < token.span.start => None,
            (Some(_), _) => tokens.next(),
            (None, _) => None,
        };
        let piece = match next {
            Some(token) => Piece {
                kind: PieceKind::Token(token.kind),
                span: token.span,
            },
            None => match failed.next() {
                Some(error) => Piece {
                    kind: PieceKind::Error,
                    span: error.span,
                },
                None => break,
            },
        };
        trivia(source, at, piece.span.start, &mut pieces);
        at = piece.span.end;
        pieces.push(piece);
    }
    trivia(source, at, source.len(), &mut pieces);
    Lossless {
        source,
        pieces,
        errors,
    }
}

/// Splits `source[at..end]`, which the lexer skipped.
fn trivia(source: &str, mut at: usize, end: usize, pieces: &mut Vec<Piece>) {
    while at < end {
        let rest = &source[at..end];
        let (kind, length) = if rest.starts_with('\n') {
            (PieceKind::LineBreak, 1)
        } else if rest.starts_with("\r\n") {
            (PieceKind::LineBreak, 2)
        } else if rest.starts_with("//") {
            // As the lexer: up to `\n`. A `\r` just before it is left to the
            // line break.
            let length = rest.find('\n').unwrap_or(rest.len());
            let crlf = length < rest.len() && rest[..length].ends_with('\r');
            (PieceKind::Comment, length - usize::from(crlf))
        } else {
            let length = rest
                .char_indices()
                .find(|&(index, character)| {
                    !character.is_whitespace()
                        || character == '\n'
                        || rest[index..].starts_with("\r\n")
                })
                .map_or(rest.len(), |(index, _)| index);
            match length {
                // Not something the lexer skips. Kept, so no byte is lost;
                // the tests require that valid input never reaches this.
                0 => (PieceKind::Error, rest.len()),
                _ => (PieceKind::Whitespace, length),
            }
        };
        pieces.push(Piece {
            kind,
            span: Span {
                start: at,
                end: at + length,
            },
        });
        at += length;
    }
}
