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
    Const,
    Var,
    Return,
    If,
    Let,
    Else,
    While,
    True,
    False,
    Nil,
    Identifier,
    IntegerLiteral,
    FloatLiteral,
    StringLiteral,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    Colon,
    Comma,
    Dot,
    Equal,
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
                    '/' if self.peek_next() == Some('/') => self.line_comment(),
                    '(' => self.single(TokenKind::LeftParen, start),
                    ')' => self.single(TokenKind::RightParen, start),
                    '{' => self.single(TokenKind::LeftBrace, start),
                    '}' => self.single(TokenKind::RightBrace, start),
                    ':' => self.single(TokenKind::Colon, start),
                    ',' => self.single(TokenKind::Comma, start),
                    '.' => self.single(TokenKind::Dot, start),
                    '=' => self.single(TokenKind::Equal, start),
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
            "const" => TokenKind::Const,
            "var" => TokenKind::Var,
            "return" => TokenKind::Return,
            "if" => TokenKind::If,
            "let" => TokenKind::Let,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "nil" => TokenKind::Nil,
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

        let kind = if self.peek() == Some('.')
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
        self.advance();
        loop {
            match self.peek() {
                Some('"') => {
                    self.advance();
                    self.push(TokenKind::StringLiteral, start);
                    return;
                }
                Some('\n' | '\r') | None => {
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
                    if self
                        .peek()
                        .is_some_and(|character| !matches!(character, '\n' | '\r'))
                    {
                        self.advance();
                    }
                }
                Some(_) => {
                    self.advance();
                }
            }
        }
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
            kinds("var ready = true\nreturn false -> nil"),
            [
                TokenKind::Var,
                TokenKind::Identifier,
                TokenKind::Equal,
                TokenKind::True,
                TokenKind::Return,
                TokenKind::False,
                TokenKind::Arrow,
                TokenKind::Nil,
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
}
