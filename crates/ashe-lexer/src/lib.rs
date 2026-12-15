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
    Fn,
    Enum,
    Struct,
    Protocol,
    TypeAlias,
    Case,
    Switch,
    Const,
    Var,
    Return,
    Throw,
    If,
    Let,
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
    QuestionMark,
    NilCoalescing,
    Plus,
    Minus,
    Star,
    Slash,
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

/// Converts source text into tokens, returning all lexical errors found.
pub fn lex(source: &str) -> Result<Vec<Token>, Vec<LexError>> {
    Lexer::new(source).tokenize()
}

struct Lexer<'source> {
    source: &'source str,
    offset: usize,
    line: usize,
    column: usize,
    tokens: Vec<Token>,
    errors: Vec<LexError>,
}

impl<'source> Lexer<'source> {
    fn new(source: &'source str) -> Self {
        Self {
            source,
            offset: 0,
            line: 1,
            column: 1,
            tokens: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn tokenize(mut self) -> Result<Vec<Token>, Vec<LexError>> {
        while let Some(character) = self.peek() {
            if character.is_whitespace() {
                self.advance();
                continue;
            }

            let start = self.offset;
            let line = self.line;
            let column = self.column;

            if character.is_ascii_alphabetic() || character == '_' {
                self.identifier(start);
            } else if character.is_ascii_digit() {
                self.number(start);
            } else {
                match character {
                    '"' => self.string(start, line, column),
                    '\'' => self.character(start, line, column),
                    '/' if self.peek_next() == Some('/') => self.line_comment(),
                    '(' => self.single(TokenKind::LeftParen, start),
                    ')' => self.single(TokenKind::RightParen, start),
                    '[' => self.single(TokenKind::LeftBracket, start),
                    ']' => self.single(TokenKind::RightBracket, start),
                    '{' => self.single(TokenKind::LeftBrace, start),
                    '}' => self.single(TokenKind::RightBrace, start),
                    ':' => self.single(TokenKind::Colon, start),
                    '<' if self.peek_next() == Some('=') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::LessEqual, start);
                    }
                    '<' => self.single(TokenKind::Less, start),
                    '>' if self.peek_next() == Some('=') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::GreaterEqual, start);
                    }
                    '>' => self.single(TokenKind::Greater, start),
                    '&' if self.peek_next() == Some('&') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::AndAnd, start);
                    }
                    '&' => self.single(TokenKind::Ampersand, start),
                    '|' if self.peek_next() == Some('|') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::OrOr, start);
                    }
                    ',' => self.single(TokenKind::Comma, start),
                    '.' if self.source[self.offset..].starts_with("..<") => {
                        for _ in 0..3 {
                            self.advance();
                        }
                        self.push(TokenKind::RangeHalfOpen, start);
                    }
                    '.' if self.source[self.offset..].starts_with("...") => {
                        for _ in 0..3 {
                            self.advance();
                        }
                        self.push(TokenKind::RangeClosed, start);
                    }
                    '.' => self.single(TokenKind::Dot, start),
                    '=' if self.peek_next() == Some('=') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::EqualEqual, start);
                    }
                    '=' => self.single(TokenKind::Equal, start),
                    '!' if self.peek_next() == Some('=') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::NotEqual, start);
                    }
                    '!' => self.single(TokenKind::Bang, start),
                    '?' if self.peek_next() == Some('?') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::NilCoalescing, start);
                    }
                    '?' => self.single(TokenKind::QuestionMark, start),
                    '+' => self.single(TokenKind::Plus, start),
                    '*' => self.single(TokenKind::Star, start),
                    '/' => self.single(TokenKind::Slash, start),
                    '-' if self.peek_next() == Some('>') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::Arrow, start);
                    }
                    '-' => self.single(TokenKind::Minus, start),
                    other => {
                        self.advance();
                        self.errors.push(LexError {
                            kind: LexErrorKind::UnexpectedCharacter(other),
                            span: Span {
                                start,
                                end: self.offset,
                            },
                            line,
                            column,
                        });
                    }
                }
            }
        }

        if self.errors.is_empty() {
            self.tokens.push(Token {
                kind: TokenKind::Eof,
                span: Span {
                    start: self.offset,
                    end: self.offset,
                },
            });
            Ok(self.tokens)
        } else {
            Err(self.errors)
        }
    }

    fn identifier(&mut self, start: usize) {
        self.advance();
        while self
            .peek()
            .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            self.advance();
        }

        let text = &self.source[start..self.offset];
        let kind = match text {
            "fn" => TokenKind::Fn,
            "enum" => TokenKind::Enum,
            "struct" => TokenKind::Struct,
            "protocol" => TokenKind::Protocol,
            "typealias" => TokenKind::TypeAlias,
            "case" => TokenKind::Case,
            "switch" => TokenKind::Switch,
            "const" => TokenKind::Const,
            "var" => TokenKind::Var,
            "return" => TokenKind::Return,
            "throw" => TokenKind::Throw,
            "if" => TokenKind::If,
            "let" => TokenKind::Let,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "do" => TokenKind::Do,
            "catch" => TokenKind::Catch,
            "throws" => TokenKind::Throws,
            "try" => TokenKind::Try,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "nil" => TokenKind::Nil,
            "or" => TokenKind::NilCoalescing,
            _ => TokenKind::Identifier,
        };
        self.push(kind, start);
    }

    fn number(&mut self, start: usize) {
        while self
            .peek()
            .is_some_and(|character| character.is_ascii_digit())
        {
            self.advance();
        }

        let follows_member_dot = self
            .tokens
            .last()
            .is_some_and(|token| token.kind == TokenKind::Dot);
        let kind = if !follows_member_dot
            && self.peek() == Some('.')
            && self
                .peek_next()
                .is_some_and(|character| character.is_ascii_digit())
        {
            self.advance();
            while self
                .peek()
                .is_some_and(|character| character.is_ascii_digit())
            {
                self.advance();
            }
            TokenKind::FloatLiteral
        } else {
            TokenKind::IntegerLiteral
        };
        self.push(kind, start);
    }

    fn string(&mut self, start: usize, line: usize, column: usize) {
        let multiline = self.source[start..].starts_with("\"\"\"");
        let delimiter_width = if multiline { 3 } else { 1 };
        for _ in 0..delimiter_width {
            self.advance();
        }
        loop {
            if multiline && self.source[self.offset..].starts_with("\"\"\"") {
                for _ in 0..delimiter_width {
                    self.advance();
                }
                self.push(TokenKind::StringLiteral, start);
                return;
            }
            match self.peek() {
                Some('"') if !multiline => {
                    self.advance();
                    self.push(TokenKind::StringLiteral, start);
                    return;
                }
                Some('\n' | '\r') if !multiline => {
                    self.errors.push(LexError {
                        kind: LexErrorKind::UnterminatedString,
                        span: Span {
                            start,
                            end: self.offset,
                        },
                        line,
                        column,
                    });
                    return;
                }
                None => {
                    self.errors.push(LexError {
                        kind: LexErrorKind::UnterminatedString,
                        span: Span {
                            start,
                            end: self.offset,
                        },
                        line,
                        column,
                    });
                    return;
                }
                Some('\\') => {
                    self.advance();
                    match self.peek() {
                        Some('(') => {
                            self.advance();
                            if !self.skip_interpolation_expression() {
                                self.errors.push(LexError {
                                    kind: LexErrorKind::UnterminatedString,
                                    span: Span {
                                        start,
                                        end: self.offset,
                                    },
                                    line,
                                    column,
                                });
                                return;
                            }
                        }
                        Some(character) if !matches!(character, '\n' | '\r') => {
                            self.advance();
                        }
                        _ => {}
                    }
                }
                Some(_) => {
                    self.advance();
                }
            }
        }
    }

    fn character(&mut self, start: usize, line: usize, column: usize) {
        self.advance();
        let mut escaped = false;
        while let Some(character) = self.peek() {
            if character == '\n' || character == '\r' {
                break;
            }
            self.advance();
            if character == '\'' && !escaped {
                self.push(TokenKind::CharacterLiteral, start);
                return;
            }
            escaped = character == '\\' && !escaped;
        }
        self.errors.push(LexError {
            kind: LexErrorKind::UnterminatedCharacter,
            span: Span {
                start,
                end: self.offset,
            },
            line,
            column,
        });
    }

    fn skip_interpolation_expression(&mut self) -> bool {
        let mut depth = 1usize;
        let mut inside_string = false;
        let mut escaped = false;
        let mut string_delimiter_width = 1usize;
        while let Some(character) = self.peek() {
            if inside_string {
                if escaped {
                    escaped = false;
                } else if character == '\\' {
                    escaped = true;
                } else if self.source[self.offset..]
                    .starts_with(&"\"".repeat(string_delimiter_width))
                {
                    inside_string = false;
                    for _ in 0..string_delimiter_width {
                        self.advance();
                    }
                    continue;
                }
                self.advance();
                continue;
            }

            if character == '/' && self.peek_next() == Some('/') {
                while self.peek().is_some_and(|character| character != '\n') {
                    self.advance();
                }
                continue;
            }
            match character {
                '"' => {
                    inside_string = true;
                    string_delimiter_width = if self.source[self.offset..].starts_with("\"\"\"") {
                        3
                    } else {
                        1
                    };
                    for _ in 0..string_delimiter_width {
                        self.advance();
                    }
                    continue;
                }
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    self.advance();
                    if depth == 0 {
                        return true;
                    }
                    continue;
                }
                _ => {}
            }
            self.advance();
        }
        false
    }

    fn line_comment(&mut self) {
        while self.peek().is_some_and(|character| character != '\n') {
            self.advance();
        }
    }

    fn single(&mut self, kind: TokenKind, start: usize) {
        self.advance();
        self.push(kind, start);
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.tokens.push(Token {
            kind,
            span: Span {
                start,
                end: self.offset,
            },
        });
    }

    fn peek(&self) -> Option<char> {
        self.source[self.offset..].chars().next()
    }

    fn peek_next(&self) -> Option<char> {
        let mut characters = self.source[self.offset..].chars();
        characters.next()?;
        characters.next()
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.offset += character.len_utf8();
        if character == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(character)
    }
}

#[cfg(test)]
mod tests {
    use super::{LexErrorKind, TokenKind, lex};

    fn kinds(source: &str) -> Vec<TokenKind> {
        lex(source)
            .expect("source should lex")
            .into_iter()
            .map(|token| token.kind)
            .collect()
    }

    #[test]
    fn lexes_the_initial_program_shape() {
        assert_eq!(
            kinds("fn main() {\n    const version: Float64 = 0.1\n    print(\"Ashe\")\n}"),
            [
                TokenKind::Fn,
                TokenKind::Identifier,
                TokenKind::LeftParen,
                TokenKind::RightParen,
                TokenKind::LeftBrace,
                TokenKind::Const,
                TokenKind::Identifier,
                TokenKind::Colon,
                TokenKind::Identifier,
                TokenKind::Equal,
                TokenKind::FloatLiteral,
                TokenKind::Identifier,
                TokenKind::LeftParen,
                TokenKind::StringLiteral,
                TokenKind::RightParen,
                TokenKind::RightBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_keywords_and_operator_pair() {
        assert_eq!(
            kinds("var ready = true\nreturn false -> nil\nbreak continue"),
            [
                TokenKind::Var,
                TokenKind::Identifier,
                TokenKind::Equal,
                TokenKind::True,
                TokenKind::Return,
                TokenKind::False,
                TokenKind::Arrow,
                TokenKind::Nil,
                TokenKind::Break,
                TokenKind::Continue,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_word_and_symbolic_nil_coalescing_operators() {
        assert_eq!(
            kinds("value ?? fallback value or fallback"),
            [
                TokenKind::Identifier,
                TokenKind::NilCoalescing,
                TokenKind::Identifier,
                TokenKind::Identifier,
                TokenKind::NilCoalescing,
                TokenKind::Identifier,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_logical_operators_without_redefining_word_or() {
        assert_eq!(
            kinds("!ready && left || right != false value or fallback"),
            [
                TokenKind::Bang,
                TokenKind::Identifier,
                TokenKind::AndAnd,
                TokenKind::Identifier,
                TokenKind::OrOr,
                TokenKind::Identifier,
                TokenKind::NotEqual,
                TokenKind::False,
                TokenKind::Identifier,
                TokenKind::NilCoalescing,
                TokenKind::Identifier,
                TokenKind::Eof,
            ]
        );
        assert_eq!(
            kinds("left & right"),
            [
                TokenKind::Identifier,
                TokenKind::Ampersand,
                TokenKind::Identifier,
                TokenKind::Eof,
            ]
        );
        assert!(lex("left | right").is_err());
    }

    #[test]
    fn keeps_chained_tuple_indices_separate_from_decimal_literals() {
        assert_eq!(
            kinds("pair.0.1 + 2.5"),
            [
                TokenKind::Identifier,
                TokenKind::Dot,
                TokenKind::IntegerLiteral,
                TokenKind::Dot,
                TokenKind::IntegerLiteral,
                TokenKind::Plus,
                TokenKind::FloatLiteral,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_enum_and_switch_keywords() {
        assert_eq!(
            kinds("enum Direction { case north } switch direction { case .north {} }"),
            [
                TokenKind::Enum,
                TokenKind::Identifier,
                TokenKind::LeftBrace,
                TokenKind::Case,
                TokenKind::Identifier,
                TokenKind::RightBrace,
                TokenKind::Switch,
                TokenKind::Identifier,
                TokenKind::LeftBrace,
                TokenKind::Case,
                TokenKind::Dot,
                TokenKind::Identifier,
                TokenKind::LeftBrace,
                TokenKind::RightBrace,
                TokenKind::RightBrace,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn recognizes_struct_keyword() {
        assert_eq!(
            kinds("struct Point { x: Int, y: Int }"),
            [
                TokenKind::Struct,
                TokenKind::Identifier,
                TokenKind::LeftBrace,
                TokenKind::Identifier,
                TokenKind::Colon,
                TokenKind::Identifier,
                TokenKind::Comma,
                TokenKind::Identifier,
                TokenKind::Colon,
                TokenKind::Identifier,
                TokenKind::RightBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_typealias_keyword() {
        assert_eq!(
            kinds("typealias UserId = Int"),
            [
                TokenKind::TypeAlias,
                TokenKind::Identifier,
                TokenKind::Equal,
                TokenKind::Identifier,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_throw_keyword() {
        assert_eq!(
            kinds("throw Failure.invalid"),
            vec![
                TokenKind::Throw,
                TokenKind::Identifier,
                TokenKind::Dot,
                TokenKind::Identifier,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn recognizes_comparison_operators_without_splitting_them() {
        assert_eq!(
            kinds("a < b <= c > d >= e == f != g"),
            [
                TokenKind::Identifier,
                TokenKind::Less,
                TokenKind::Identifier,
                TokenKind::LessEqual,
                TokenKind::Identifier,
                TokenKind::Greater,
                TokenKind::Identifier,
                TokenKind::GreaterEqual,
                TokenKind::Identifier,
                TokenKind::EqualEqual,
                TokenKind::Identifier,
                TokenKind::NotEqual,
                TokenKind::Identifier,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn lexes_half_open_and_closed_ranges_as_single_tokens() {
        assert_eq!(
            kinds("for n in 0..<3 { } for n in 3...5 { }"),
            [
                TokenKind::For,
                TokenKind::Identifier,
                TokenKind::In,
                TokenKind::IntegerLiteral,
                TokenKind::RangeHalfOpen,
                TokenKind::IntegerLiteral,
                TokenKind::LeftBrace,
                TokenKind::RightBrace,
                TokenKind::For,
                TokenKind::Identifier,
                TokenKind::In,
                TokenKind::IntegerLiteral,
                TokenKind::RangeClosed,
                TokenKind::IntegerLiteral,
                TokenKind::LeftBrace,
                TokenKind::RightBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn keeps_interpolation_text_inside_an_opaque_string_token() {
        assert_eq!(
            kinds(r#"print("Hello, \(language)!")"#),
            [
                TokenKind::Identifier,
                TokenKind::LeftParen,
                TokenKind::StringLiteral,
                TokenKind::RightParen,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn escaped_quote_does_not_end_string_early() {
        assert_eq!(
            kinds(r#""say \"hi\"""#),
            [TokenKind::StringLiteral, TokenKind::Eof]
        );
    }

    #[test]
    fn skips_line_comments_and_preserves_byte_spans() {
        let tokens = lex("// ignored\nname").expect("source should lex");
        let identifier = tokens[0];
        assert_eq!(identifier.kind, TokenKind::Identifier);
        assert_eq!(identifier.span.start, 11);
        assert_eq!(identifier.span.end, 15);
    }

    #[test]
    fn reports_unexpected_characters_with_line_and_column() {
        let errors = lex("fn main() {\n  §\n}").expect_err("character should be rejected");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].kind, LexErrorKind::UnexpectedCharacter('§'));
        assert_eq!((errors[0].line, errors[0].column), (2, 3));
        assert_eq!((errors[0].span.start, errors[0].span.end), (14, 16));
    }

    #[test]
    fn reports_unterminated_string_at_its_start() {
        let errors = lex("\n  \"unfinished").expect_err("string should be rejected");
        assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
        assert_eq!((errors[0].line, errors[0].column), (2, 3));
    }

    #[test]
    fn rejects_multiline_strings_even_after_a_backslash() {
        let errors = lex("\"first\\\nsecond\"").expect_err("multiline string is not in this slice");
        assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
    }

    #[test]
    fn lexes_triple_quoted_strings_across_lines() {
        assert_eq!(
            kinds("\"\"\"first\nsecond\"\"\""),
            [TokenKind::StringLiteral, TokenKind::Eof]
        );
    }
}
