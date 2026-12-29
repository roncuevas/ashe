//! Lexer for the initial, deliberately small Ashe syntax slice.

/// A half-open byte range in the original source text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// Token categories recognized by the current lexer slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenKind {
    Async,
    Await,
    TaskGroup,
    Concurrent,
    Task,
    Foreign,
    Unsafe,
    At,
    Fn,
    Enum,
    Struct,
    Protocol,
    TypeAlias,
    Import,
    Private,
    Package,
    Public,
    Case,
    Switch,
    Const,
    Var,
    Return,
    Throw,
    If,
    Else,
    While,
    For,
    In,
    Break,
    Continue,
    Do,
    Catch,
    Throws,
    Try,
    True,
    False,
    Nil,
    Or,
    Otherwise,
    Identifier,
    IntegerLiteral,
    FloatLiteral,
    StringLiteral,
    CharacterLiteral,
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    Colon,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Comma,
    Dot,
    RangeHalfOpen,
    RangeClosed,
    Equal,
    EqualEqual,
    NotEqual,
    Bang,
    AndAnd,
    Ampersand,
    OrOr,
    Pipe,
    Caret,
    Tilde,
    ShiftLeft,
    ShiftRight,
    QuestionMark,
    NilCoalescing,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Arrow,
    Eof,
}

/// A token and its location in the original source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// A source-located lexical error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LexError {
    pub kind: LexErrorKind,
    pub span: Span,
    pub line: usize,
    pub column: usize,
}

/// The cause of a lexical error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LexErrorKind {
    UnexpectedCharacter(char),
    UnterminatedString,
    UnterminatedCharacter,
}

mod lexer;
mod lossless;
pub use lexer::lex;
pub use lossless::{Lossless, Piece, PieceKind, lex_lossless};

#[cfg(test)]
mod lossless_tests;
#[cfg(test)]
mod tests;
