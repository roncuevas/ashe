//! Parser for the provisional v0.1 syntax slice.

use std::fmt;
use std::time::Instant;

mod declarations;
mod expression_strings;
mod expressions;
mod index;
mod positions;
mod statements;

pub use ashe_ast::NodeKind;
pub use index::{Comment, CommentOwner, Node, NodeId, NodeIndex, NodeText};
pub use positions::{Name, NameRole};

use ashe_ast::{Block, Program, Span};
use ashe_lexer::{LexError, Token, TokenKind, lex};

/// Parses source text into the initial backend-independent AST.
pub fn parse(source: &str) -> Result<Program, FrontendError> {
    parse_profiled(source, None).map(|(program, _)| program)
}

/// [`parse`], also returning every name in the source with its place and role,
/// in source order. It costs one entry per name: no tree, no lossless tokens.
pub fn parse_with_names(source: &str) -> Result<(Program, Vec<Name>), FrontendError> {
    let record = positions::Positions {
        names_only: true,
        ..positions::Positions::default()
    };
    let (program, positions) = parse_profiled(source, Some(record))?;
    let mut names = positions.map_or_else(Vec::new, |found| found.names);
    // A parameter's label is noted after the name that follows it.
    names.sort_by_key(|name| name.span.start);
    Ok((program, names))
}

fn parse_profiled(
    source: &str,
    positions: Option<positions::Positions>,
) -> Result<(Program, Option<positions::Positions>), FrontendError> {
    let profile = std::env::var_os("ASHE_PROFILE_TIMINGS").is_some();
    let lex_started = profile.then(Instant::now);
    let tokens = lex(source);
    if let Some(started) = lex_started {
        eprintln!("ASHE_PROFILE_STAGE\tlex\t{}", started.elapsed().as_nanos());
    }
    let tokens = tokens.map_err(FrontendError::Lexical)?;

    let parse_started = profile.then(Instant::now);
    let names = struct_names(source, &tokens);
    let mut parser = Parser::new(source, &tokens, &names);
    parser.positions = positions;
    let program = parser.program();
    if let Some(started) = parse_started {
        eprintln!(
            "ASHE_PROFILE_STAGE\tparse\t{}",
            started.elapsed().as_nanos()
        );
    }
    let program = program.map_err(FrontendError::Syntax)?;
    Ok((program, parser.positions.take()))
}

/// What the parser knows about some tokens and a formatter cannot tell from the
/// tokens alone. All positions are byte offsets into the source.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TokenRoles {
    /// The `<` and `>` that open and close generic lists. The two closers
    /// that the lexer reads as one `>>` are listed separately.
    pub generic_angles: Vec<usize>,
    /// The `case` and `default` words that begin a `switch` branch.
    pub switch_labels: Vec<usize>,
    /// The closing delimiter of each list that accepts a trailing comma and
    /// has none.
    pub open_list_ends: Vec<usize>,
}

/// [`parse`], also recording [`TokenRoles`].
pub fn parse_with_roles(source: &str) -> Result<(Program, TokenRoles), FrontendError> {
    let tokens = lex(source).map_err(FrontendError::Lexical)?;
    let names = struct_names(source, &tokens);
    let mut parser = Parser::new(source, &tokens, &names);
    parser.roles = Some(TokenRoles::default());
    let program = parser.program().map_err(FrontendError::Syntax)?;
    let roles = parser.roles.take().unwrap_or_default();
    Ok((program, roles))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrontendError {
    Lexical(Vec<LexError>),
    Syntax(ParseError),
}

impl fmt::Display for FrontendError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lexical(errors) => {
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        writeln!(formatter)?;
                    }
                    write!(
                        formatter,
                        "{}:{}: lexical error: {:?}",
                        error.line, error.column, error.kind
                    )?;
                }
                Ok(())
            }
            Self::Syntax(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for FrontendError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub span: Span,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParseErrorKind {
    UnexpectedToken {
        expected: &'static str,
        found: TokenKind,
    },
    ExpectedExpression {
        found: TokenKind,
    },
    InvalidStringEscape(char),
    InvalidCharacterLiteral,
    InvalidInterpolation,
    NestedInterpolation,
    ExpectedAsyncCall,
    ImportAfterDeclaration,
    VisibilityWithoutDeclaration,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ParseErrorKind::UnexpectedToken { expected, found } => write!(
                formatter,
                "{}:{}: expected {expected}, found {found:?}",
                self.line, self.column
            ),
            ParseErrorKind::ExpectedExpression { found } => write!(
                formatter,
                "{}:{}: expected an expression, found {found:?}",
                self.line, self.column
            ),
            ParseErrorKind::InvalidStringEscape(character) => write!(
                formatter,
                "{}:{}: unknown string escape \\{character}",
                self.line, self.column
            ),
            ParseErrorKind::InvalidCharacterLiteral => write!(
                formatter,
                "{}:{}: character literal must contain exactly one Unicode scalar",
                self.line, self.column
            ),
            ParseErrorKind::InvalidInterpolation => write!(
                formatter,
                "{}:{}: invalid string interpolation",
                self.line, self.column
            ),
            ParseErrorKind::NestedInterpolation => write!(
                formatter,
                "{}:{}: nested string interpolation is not supported",
                self.line, self.column
            ),
            ParseErrorKind::ExpectedAsyncCall => write!(
                formatter,
                "{}:{}: `async const` requires an async function call",
                self.line, self.column
            ),
            ParseErrorKind::ImportAfterDeclaration => write!(
                formatter,
                "{}:{}: imports must appear before declarations",
                self.line, self.column
            ),
            ParseErrorKind::VisibilityWithoutDeclaration => write!(
                formatter,
                "{}:{}: visibility modifier must precede a declaration",
                self.line, self.column
            ),
        }
    }
}

impl std::error::Error for ParseError {}

fn struct_names<'source>(source: &'source str, tokens: &[Token]) -> Vec<&'source str> {
    let mut names: Vec<&str> = tokens
        .windows(2)
        .filter(|pair| pair[0].kind == TokenKind::Struct && pair[1].kind == TokenKind::Identifier)
        .map(|pair| &source[pair[1].span.start..pair[1].span.end])
        .collect();
    names.sort_unstable();
    names
}

struct Parser<'source, 'tokens> {
    source: &'source str,
    tokens: &'tokens [Token],
    /// Every struct the file declares, sorted; interpolation parsers borrow it.
    known_struct_names: &'tokens [&'source str],
    current: usize,
    /// The second `>` of a `>>` token that a nested generic list has partly
    /// consumed. It stands in for the token at `current` until it is advanced past.
    split_closer: Option<Token>,
    interpolation_depth: usize,
    /// Recorded only for [`parse_with_roles`].
    roles: Option<TokenRoles>,
    /// Recorded only for [`NodeIndex::parse`] and [`parse_with_names`].
    positions: Option<positions::Positions>,
}

impl<'source, 'tokens> Parser<'source, 'tokens> {
    fn new(
        source: &'source str,
        tokens: &'tokens [Token],
        known_struct_names: &'tokens [&'source str],
    ) -> Self {
        Self {
            source,
            tokens,
            known_struct_names,
            current: 0,
            split_closer: None,
            interpolation_depth: 0,
            roles: None,
            positions: None,
        }
    }

    fn program(&mut self) -> Result<Program, ParseError> {
        let mut imports = Vec::new();
        let mut foreign_blocks = Vec::new();
        let mut type_aliases = Vec::new();
        let mut enums = Vec::new();
        let mut protocols = Vec::new();
        let mut structs = Vec::new();
        let mut functions = Vec::new();
        let mut saw_declaration = false;
        while !self.check(TokenKind::Eof) {
            if self.check(TokenKind::Import) {
                if saw_declaration {
                    return Err(self.error(ParseErrorKind::ImportAfterDeclaration));
                }
                imports.push(self.import_declaration()?);
            } else {
                saw_declaration = true;
                // Where the declaration's text starts, modifiers included.
                let first = self.current_token().span.start;
                if self.check(TokenKind::Foreign) {
                    foreign_blocks.push(self.foreign_block()?);
                    continue;
                }
                let export = if self.check(TokenKind::At) {
                    Some(self.export_attribute()?)
                } else {
                    None
                };
                let visibility = self.visibility_modifier();
                if matches!(
                    self.current_token().kind,
                    TokenKind::Eof | TokenKind::Import
                ) && visibility != ashe_ast::Visibility::Private
                {
                    return Err(self.error(ParseErrorKind::VisibilityWithoutDeclaration));
                }
                if self.check(TokenKind::TypeAlias) {
                    let declaration = self.type_alias_declaration(visibility)?;
                    self.note_extent(declaration.span, first, declaration.span.end);
                    type_aliases.push(declaration);
                    continue;
                } else if self.check(TokenKind::Protocol) {
                    let declaration = self.protocol_declaration(visibility)?;
                    self.note_extent(declaration.span, first, declaration.span.end);
                    protocols.push(declaration);
                    continue;
                } else if self.check(TokenKind::Enum) {
                    let declaration = self.enum_declaration(visibility)?;
                    self.note_extent(declaration.span, first, declaration.span.end);
                    enums.push(declaration);
                    continue;
                } else if self.check(TokenKind::Struct) {
                    let declaration = self.struct_declaration(visibility)?;
                    self.note_extent(declaration.span, first, declaration.span.end);
                    structs.push(declaration);
                    continue;
                }
                let async_span = self.take(TokenKind::Async).then(|| {
                    let token = self.tokens[self.current - 1];
                    Span {
                        start: token.span.start,
                        end: token.span.end,
                    }
                });
                if !self.check(TokenKind::Fn) {
                    return Err(self.unexpected("a declaration"));
                }
                let function = self.function(visibility, async_span, export)?;
                self.note_extent(function.span, first, function.span.end);
                functions.push(function);
            }
        }
        let end = self.current_token().span.end;
        Ok(Program {
            imports,
            foreign_blocks,
            type_aliases,
            protocols,
            enums,
            structs,
            functions,
            span: Span { start: 0, end },
        })
    }

    fn visibility_modifier(&mut self) -> ashe_ast::Visibility {
        if self.take(TokenKind::Private) {
            ashe_ast::Visibility::Private
        } else if self.take(TokenKind::Package) {
            ashe_ast::Visibility::Package
        } else if self.take(TokenKind::Public) {
            ashe_ast::Visibility::Public
        } else {
            ashe_ast::Visibility::Private
        }
    }

    fn block(&mut self) -> Result<Block, ParseError> {
        let start = self.expect(TokenKind::LeftBrace, "`{`")?.span.start;
        let mut statements = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.check(TokenKind::Eof) {
            statements.push(self.statement()?);
        }
        let end = self.expect(TokenKind::RightBrace, "`}`")?.span.end;
        Ok(Block {
            statements,
            span: Span { start, end },
        })
    }

    fn identifier(&mut self, expected: &'static str) -> Result<(String, usize, usize), ParseError> {
        if !self.check(TokenKind::Identifier) {
            return Err(self.unexpected(expected));
        }
        let token = self.advance();
        Ok((
            self.token_text(token.span).to_owned(),
            token.span.start,
            token.span.end,
        ))
    }

    fn expect(&mut self, kind: TokenKind, expected: &'static str) -> Result<Token, ParseError> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.unexpected(expected))
        }
    }

    fn unexpected(&self, expected: &'static str) -> ParseError {
        self.error(ParseErrorKind::UnexpectedToken {
            expected,
            found: self.current_token().kind,
        })
    }

    fn error(&self, kind: ParseErrorKind) -> ParseError {
        self.error_at(kind, ast_span(self.current_token().span))
    }

    fn error_at(&self, kind: ParseErrorKind, span: Span) -> ParseError {
        let prefix = &self.source[..span.start];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .map_or(1, |last_line| last_line.chars().count() + 1);
        ParseError {
            kind,
            span,
            line,
            column,
        }
    }

    fn note_generic_angle(&mut self, at: usize) {
        if let Some(roles) = &mut self.roles {
            roles.generic_angles.push(at);
        }
    }

    fn note_switch_label(&mut self, at: usize) {
        if let Some(roles) = &mut self.roles {
            roles.switch_labels.push(at);
        }
    }

    /// Called where a list that accepts a trailing comma stands before its
    /// `closer`.
    fn note_list_end(&mut self, closer: TokenKind) {
        // An empty list takes no comma either.
        let ends_with_element = !matches!(
            self.previous_token().kind,
            TokenKind::Comma | TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace
        );
        if !self.check(closer) || !ends_with_element {
            return;
        }
        let at = self.current_token().span.start;
        if let Some(roles) = &mut self.roles {
            roles.open_list_ends.push(at);
        }
    }

    fn check(&self, kind: TokenKind) -> bool {
        self.current_token().kind == kind
    }

    fn check_next(&self, kind: TokenKind) -> bool {
        self.tokens
            .get(self.current + 1)
            .is_some_and(|token| token.kind == kind)
    }

    fn current_text(&self) -> &str {
        self.token_text(self.current_token().span)
    }

    fn take(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn advance(&mut self) -> Token {
        if let Some(closer) = self.split_closer.take() {
            self.current += 1;
            return closer;
        }
        let token = self.current_token();
        if token.kind != TokenKind::Eof {
            self.current += 1;
        }
        token
    }

    fn current_token(&self) -> Token {
        self.split_closer.unwrap_or(self.tokens[self.current])
    }

    /// Consumes the `>` that closes a generic list. The lexer reads `>>` as one
    /// token, so when a nested list closes on it, the first `>` closes the inner
    /// list and the second is left as the current token.
    fn expect_generic_close(&mut self, expected: &'static str) -> Result<Token, ParseError> {
        let token = self.current_token();
        if token.kind != TokenKind::ShiftRight {
            let closer = self.expect(TokenKind::Greater, expected)?;
            self.note_generic_angle(closer.span.start);
            return Ok(closer);
        }
        self.note_generic_angle(token.span.start);
        let start = token.span.start;
        self.split_closer = Some(Token {
            kind: TokenKind::Greater,
            span: ashe_lexer::Span {
                start: start + 1,
                end: token.span.end,
            },
        });
        Ok(Token {
            kind: TokenKind::Greater,
            span: ashe_lexer::Span {
                start,
                end: start + 1,
            },
        })
    }

    fn previous_token(&self) -> Token {
        self.tokens[self.current - 1]
    }

    fn token_text(&self, span: ashe_lexer::Span) -> &str {
        &self.source[span.start..span.end]
    }
}

fn ast_span(span: ashe_lexer::Span) -> Span {
    Span {
        start: span.start,
        end: span.end,
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
