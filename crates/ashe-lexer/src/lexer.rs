use crate::{LexError, LexErrorKind, Span, Token, TokenKind};

/// Converts source text into tokens, returning all lexical errors found.
pub fn lex(source: &str) -> Result<Vec<Token>, Vec<LexError>> {
    let (tokens, errors) = scan(source);
    if errors.is_empty() {
        Ok(tokens)
    } else {
        Err(errors)
    }
}

/// The tokens and the errors. With errors, the tokens around them are kept and
/// there is no `Eof`.
pub(crate) fn scan(source: &str) -> (Vec<Token>, Vec<LexError>) {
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

    fn tokenize(mut self) -> (Vec<Token>, Vec<LexError>) {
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
                    '@' => self.single(TokenKind::At, start),
                    '[' => self.single(TokenKind::LeftBracket, start),
                    ']' => self.single(TokenKind::RightBracket, start),
                    '{' => self.single(TokenKind::LeftBrace, start),
                    '}' => self.single(TokenKind::RightBrace, start),
                    ':' => self.single(TokenKind::Colon, start),
                    '<' if self.peek_next() == Some('<') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::ShiftLeft, start);
                    }
                    '<' if self.peek_next() == Some('=') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::LessEqual, start);
                    }
                    '<' => self.single(TokenKind::Less, start),
                    '>' if self.peek_next() == Some('>') => {
                        self.advance();
                        self.advance();
                        self.push(TokenKind::ShiftRight, start);
                    }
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
                    '|' => self.single(TokenKind::Pipe, start),
                    '^' => self.single(TokenKind::Caret, start),
                    '~' => self.single(TokenKind::Tilde, start),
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
                    '%' => self.single(TokenKind::Percent, start),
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
        }
        (self.tokens, self.errors)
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
            "async" => TokenKind::Async,
            "await" => TokenKind::Await,
            "taskgroup" => TokenKind::TaskGroup,
            "concurrent" => TokenKind::Concurrent,
            "task" => TokenKind::Task,
            "foreign" => TokenKind::Foreign,
            "unsafe" => TokenKind::Unsafe,
            "fn" => TokenKind::Fn,
            "enum" => TokenKind::Enum,
            "struct" => TokenKind::Struct,
            "protocol" => TokenKind::Protocol,
            "typealias" => TokenKind::TypeAlias,
            "import" => TokenKind::Import,
            "private" => TokenKind::Private,
            "package" => TokenKind::Package,
            "public" => TokenKind::Public,
            "case" => TokenKind::Case,
            "switch" => TokenKind::Switch,
            "const" => TokenKind::Const,
            "var" => TokenKind::Var,
            "return" => TokenKind::Return,
            "throw" => TokenKind::Throw,
            "if" => TokenKind::If,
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
            "or" => TokenKind::Or,
            "otherwise" => TokenKind::Otherwise,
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
