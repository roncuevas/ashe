use ashe_ast::{Expression, ExpressionKind, Span, StringPart};
use ashe_lexer::{TokenKind, lex};

use super::{ParseError, ParseErrorKind, Parser, ast_span};

impl Parser<'_, '_> {
    pub(super) fn string_literal(&mut self) -> Result<Expression, ParseError> {
        let token = self.advance();
        let delimiter_width = if self.token_text(token.span).starts_with("\"\"\"") {
            3
        } else {
            1
        };
        let content_start = token.span.start + delimiter_width;
        let content_end = token.span.end - delimiter_width;
        let mut cursor = content_start;
        let mut text = String::new();
        let mut parts = Vec::new();

        while cursor < content_end {
            let character = self.source[cursor..content_end]
                .chars()
                .next()
                .expect("nonempty string slice");
            if character != '\\' {
                text.push(character);
                cursor += character.len_utf8();
                continue;
            }

            let escape_start = cursor;
            cursor += 1;
            let escaped = self.source[cursor..content_end]
                .chars()
                .next()
                .ok_or_else(|| {
                    self.error_at(
                        ParseErrorKind::InvalidInterpolation,
                        Span {
                            start: escape_start,
                            end: cursor,
                        },
                    )
                })?;
            cursor += escaped.len_utf8();
            match escaped {
                '(' => {
                    if self.interpolation_depth > 0 {
                        return Err(self.error_at(
                            ParseErrorKind::NestedInterpolation,
                            Span {
                                start: escape_start,
                                end: cursor,
                            },
                        ));
                    }
                    if !text.is_empty() {
                        parts.push(StringPart::Text(std::mem::take(&mut text)));
                    }
                    let expression_start = cursor;
                    let expression_end = self
                        .interpolation_end(expression_start, content_end)
                        .ok_or_else(|| {
                            self.error_at(
                                ParseErrorKind::InvalidInterpolation,
                                Span {
                                    start: escape_start,
                                    end: content_end,
                                },
                            )
                        })?;
                    let expression =
                        self.parse_interpolation_expression(expression_start, expression_end)?;
                    parts.push(StringPart::Interpolation(expression));
                    cursor = expression_end + 1;
                }
                'n' => text.push('\n'),
                'r' => text.push('\r'),
                't' => text.push('\t'),
                '\\' => text.push('\\'),
                '"' => text.push('"'),
                other => {
                    return Err(self.error_at(
                        ParseErrorKind::InvalidStringEscape(other),
                        Span {
                            start: escape_start,
                            end: cursor,
                        },
                    ));
                }
            }
        }

        let kind = if parts.is_empty() {
            ExpressionKind::StringLiteral(text)
        } else {
            if !text.is_empty() {
                parts.push(StringPart::Text(text));
            }
            ExpressionKind::StringInterpolation(parts)
        };
        Ok(Expression {
            kind,
            span: ast_span(token.span),
        })
    }

    pub(super) fn character_literal(&mut self) -> Result<Expression, ParseError> {
        let token = self.advance();
        let content = &self.source[token.span.start + 1..token.span.end - 1];
        let mut characters = content.chars();
        let character = match characters.next() {
            Some('\\') => match characters.next() {
                Some('n') => Some('\n'),
                Some('r') => Some('\r'),
                Some('t') => Some('\t'),
                Some('\\') => Some('\\'),
                Some('\'') => Some('\''),
                _ => None,
            },
            Some(character) => Some(character),
            None => None,
        };
        if characters.next().is_some() || character.is_none() {
            return Err(self.error_at(
                ParseErrorKind::InvalidCharacterLiteral,
                ast_span(token.span),
            ));
        }
        Ok(Expression {
            kind: ExpressionKind::CharacterLiteral(character.expect("checked above")),
            span: ast_span(token.span),
        })
    }

    fn interpolation_end(&self, start: usize, end: usize) -> Option<usize> {
        let mut cursor = start;
        let mut depth = 1usize;
        let mut inside_string = false;
        let mut escaped = false;
        let mut string_delimiter_width = 1usize;
        while cursor < end {
            let character = self.source[cursor..end].chars().next()?;
            let width = character.len_utf8();
            if inside_string {
                if escaped {
                    escaped = false;
                } else if character == '\\' {
                    escaped = true;
                } else if self.source[cursor..end].starts_with(&"\"".repeat(string_delimiter_width))
                {
                    inside_string = false;
                    cursor += string_delimiter_width;
                    continue;
                }
            } else {
                match character {
                    '"' => {
                        inside_string = true;
                        string_delimiter_width = if self.source[cursor..end].starts_with("\"\"\"") {
                            3
                        } else {
                            1
                        };
                        cursor += string_delimiter_width;
                        continue;
                    }
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(cursor);
                        }
                    }
                    _ => {}
                }
            }
            cursor += width;
        }
        None
    }

    fn parse_interpolation_expression(
        &mut self,
        start: usize,
        end: usize,
    ) -> Result<Expression, ParseError> {
        let fragment = &self.source[start..end];
        let mut tokens = lex(fragment).map_err(|_| {
            self.error_at(ParseErrorKind::InvalidInterpolation, Span { start, end })
        })?;
        for token in &mut tokens {
            token.span.start += start;
            token.span.end += start;
        }
        let mut parser = Parser {
            source: self.source,
            tokens: &tokens,
            known_struct_names: self.known_struct_names,
            current: 0,
            split_closer: None,
            interpolation_depth: self.interpolation_depth + 1,
            // The inside of a literal is never formatted.
            roles: None,
            positions: self.positions.take(),
        };
        let expression = parser.expression(0)?;
        if !parser.check(TokenKind::Eof) {
            return Err(parser.unexpected("end of interpolation expression"));
        }
        self.positions = parser.positions.take();
        self.note_interpolation(start, end);
        Ok(expression)
    }
}
