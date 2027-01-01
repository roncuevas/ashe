//! One input, read once: its tokens, the comments between them and the nodes
//! the existing parser and index find.

use ashe_ast::{NodeKind, Program, Span};
use ashe_lexer::{PieceKind, TokenKind, lex};
use ashe_parser::{CommentOwner, NodeIndex, NodeText};

use crate::Refusal;

/// The deepest bracket nesting read. Deeper input can abort the parser, and
/// this bound does not make untrusted input safe.
pub const MAX_NESTING: usize = 64;

pub(crate) struct Comment<'a> {
    pub text: &'a str,
    /// A line break stands between it and the token or comment before it.
    pub own_line: bool,
    /// An empty line stands above it.
    pub blank_before: bool,
    pub owner: CommentOwner,
}

pub(crate) struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
    pub span: Span,
    /// The comments written before this token.
    pub comments: Vec<Comment<'a>>,
    /// An empty line stands between the last of those comments and the token.
    pub blank_after_comments: bool,
}

pub(crate) struct Source<'a> {
    pub program: Program,
    pub index: NodeIndex<'a>,
    pub tokens: Vec<Token<'a>>,
    /// The comments after the last token.
    pub rest: Vec<Comment<'a>>,
    /// Every comment with its owner, as the index gives them.
    pub owners: Vec<ashe_parser::Comment>,
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count() + 1
}

fn bounded(text: &str) -> Result<(), Refusal> {
    // A source that does not lex is left for the parser to report.
    let Ok(tokens) = lex(text) else { return Ok(()) };
    let mut depth = 0usize;
    for token in tokens {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => {
                depth += 1;
                if depth > MAX_NESTING {
                    let line = line_of(text, token.span.start);
                    return Err(Refusal::TooDeep { line });
                }
            }
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Ok(())
}

impl<'a> Source<'a> {
    pub fn read(text: &'a str) -> Result<Self, Refusal> {
        bounded(text)?;
        let (program, index) = NodeIndex::parse(text).map_err(Refusal::Invalid)?;
        let owners = index.comments();
        let view = index.view();
        // The index also finds comments inside interpolations; the pieces of
        // the file do not, since a string literal is one token.
        let mut found = view
            .pieces()
            .iter()
            .filter(|piece| piece.kind == PieceKind::Comment)
            .map(|piece| piece.span.start)
            .peekable();
        for comment in &owners {
            if found.next_if_eq(&comment.span.start).is_none() {
                let line = line_of(text, comment.span.start);
                return Err(Refusal::InterpolationComment { line });
            }
        }
        let mut next_owner = owners.iter();
        // Sized once: a large file has tens of thousands.
        let code = |piece: &&ashe_lexer::Piece| matches!(piece.kind, PieceKind::Token(_));
        let mut tokens = Vec::with_capacity(view.pieces().iter().filter(code).count());
        let mut comments = Vec::new();
        // Line breaks since the last token or comment.
        let mut breaks = 0;
        for piece in view.pieces() {
            let part = &text[piece.span.start..piece.span.end];
            match piece.kind {
                PieceKind::LineBreak => breaks += 1,
                PieceKind::Whitespace | PieceKind::Error => {}
                PieceKind::Comment => {
                    let Some(comment) = next_owner.next() else {
                        continue;
                    };
                    comments.push(Comment {
                        text: part,
                        own_line: breaks > 0 || (tokens.is_empty() && comments.is_empty()),
                        blank_before: breaks > 1,
                        owner: comment.owner,
                    });
                    breaks = 0;
                }
                PieceKind::Token(kind) => {
                    tokens.push(Token {
                        kind,
                        text: part,
                        span: Span {
                            start: piece.span.start,
                            end: piece.span.end,
                        },
                        blank_after_comments: breaks > 1 && !comments.is_empty(),
                        comments: std::mem::take(&mut comments),
                    });
                    breaks = 0;
                }
            }
        }
        Ok(Self {
            program,
            index,
            tokens,
            rest: comments,
            owners,
        })
    }
}

/// Whether the `at`-th token is a comma that may be left out: one right before
/// a closer. A tuple needs two elements, so it never changes what is meant.
pub(crate) fn optional_comma(tokens: &[Token<'_>], at: usize) -> bool {
    tokens[at].kind == TokenKind::Comma
        && tokens.get(at + 1).is_some_and(|next| {
            matches!(
                next.kind,
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace
            )
        })
}

/// Whether a node of this kind starts a line of human source.
pub(crate) fn starts_a_line(kind: NodeKind, text: NodeText) -> bool {
    use NodeKind::*;
    let unit = match kind {
        Import | ForeignBlock | ForeignFunction | Function | TypeAlias | Protocol | Requirement
        | Enum | EnumCase | Struct | Field | Binding | Assignment | Return | Throw | If | IfLet
        | While | DoWhile | ForRange | ForCollection | Break | Continue | DoCatch | TaskGroup
        | Task | Switch | SwitchCase | ExpressionStatement => true,
        Program | ExportAttribute | Parameter | TypeParameter | Type | Block | SyntheticBlock
        | Pattern | SyntheticReturn | CaseBody | Expression | Argument | FieldValue | Token => {
            false
        }
    };
    unit && text == NodeText::Own
}
