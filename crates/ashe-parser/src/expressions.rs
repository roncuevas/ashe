use ashe_ast::{
    BinaryOperator, Expression, ExpressionKind, Span, StringPart, StructFieldValue, UnaryOperator,
};
use ashe_lexer::{TokenKind, lex};

use super::{ParseError, ParseErrorKind, Parser, ast_span};

impl Parser<'_, '_> {
    pub(super) fn expression(
        &mut self,
        minimum_binding_power: u8,
    ) -> Result<Expression, ParseError> {
        let mut left = self.prefix_expression()?;

        loop {
            if self.check(TokenKind::LeftParen) && minimum_binding_power <= 14 {
                left = self.call(left)?;
                continue;
            }

            if minimum_binding_power <= 14 && self.take(TokenKind::LeftBracket) {
                let index = self.expression(0)?;
                let end = self
                    .expect(TokenKind::RightBracket, "`]` after array index")?
                    .span
                    .end;
                left = Expression {
                    span: Span {
                        start: left.span.start,
                        end,
                    },
                    kind: ExpressionKind::Subscript {
                        target: Box::new(left),
                        index: Box::new(index),
                    },
                };
                continue;
            }

            if minimum_binding_power <= 14 && self.take(TokenKind::Dot) {
                let (member, end) = if self.check(TokenKind::IntegerLiteral) {
                    let token = self.advance();
                    (self.token_text(token.span).to_owned(), token.span.end)
                } else {
                    let (member, _, end) =
                        self.identifier("member name or tuple index after `.`")?;
                    (member, end)
                };
                left = Expression {
                    span: Span {
                        start: left.span.start,
                        end,
                    },
                    kind: ExpressionKind::MemberAccess {
                        target: Box::new(left),
                        member,
                    },
                };
                continue;
            }

            if self.check(TokenKind::NilCoalescing) || self.check(TokenKind::Otherwise) {
                if minimum_binding_power > 0 {
                    break;
                }
                self.advance();
                let fallback = self.expression(0)?;
                let span = Span {
                    start: left.span.start,
                    end: fallback.span.end,
                };
                left = Expression {
                    kind: ExpressionKind::NilCoalescing {
                        optional: Box::new(left),
                        fallback: Box::new(fallback),
                    },
                    span,
                };
                continue;
            }

            let Some((operator, left_power, right_power)) = self.binary_operator() else {
                break;
            };
            if left_power < minimum_binding_power {
                break;
            }

            self.advance();
            let right = self.expression(right_power)?;
            let span = Span {
                start: left.span.start,
                end: right.span.end,
            };
            left = Expression {
                kind: ExpressionKind::Binary {
                    left: Box::new(left),
                    operator,
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn prefix_expression(&mut self) -> Result<Expression, ParseError> {
        let token = self.current_token();
        match token.kind {
            TokenKind::Identifier => {
                let text = self.token_text(token.span).to_owned();
                self.advance();
                Ok(Expression {
                    kind: ExpressionKind::Identifier(text),
                    span: ast_span(token.span),
                })
            }
            TokenKind::IntegerLiteral => self.literal(ExpressionKind::IntegerLiteral),
            TokenKind::FloatLiteral => self.literal(ExpressionKind::FloatLiteral),
            TokenKind::StringLiteral => self.string_literal(),
            TokenKind::CharacterLiteral => self.character_literal(),
            TokenKind::Try => {
                self.advance();
                let expression = self.expression(0)?;
                Ok(Expression {
                    span: Span {
                        start: token.span.start,
                        end: expression.span.end,
                    },
                    kind: ExpressionKind::Try(Box::new(expression)),
                })
            }
            TokenKind::True | TokenKind::False => {
                self.advance();
                Ok(Expression {
                    kind: ExpressionKind::BooleanLiteral(token.kind == TokenKind::True),
                    span: ast_span(token.span),
                })
            }
            TokenKind::Nil => {
                self.advance();
                Ok(Expression {
                    kind: ExpressionKind::NilLiteral,
                    span: ast_span(token.span),
                })
            }
            TokenKind::LeftParen => {
                let start = self.advance().span.start;
                let mut elements = vec![self.expression(0)?];
                if self.take(TokenKind::Comma) {
                    while !self.check(TokenKind::RightParen) {
                        elements.push(self.expression(0)?);
                        if !self.take(TokenKind::Comma) {
                            break;
                        }
                    }
                    if elements.len() < 2 {
                        return Err(self.error(ParseErrorKind::ExpectedExpression {
                            found: self.current_token().kind,
                        }));
                    }
                    let end = self
                        .expect(TokenKind::RightParen, "`)` after tuple elements")?
                        .span
                        .end;
                    Ok(Expression {
                        kind: ExpressionKind::TupleLiteral(elements),
                        span: Span { start, end },
                    })
                } else {
                    let end = self.expect(TokenKind::RightParen, "`)`")?.span.end;
                    let mut expression = elements.pop().expect("parenthesized expression exists");
                    expression.span = Span { start, end };
                    Ok(expression)
                }
            }
            TokenKind::LeftBracket => self.array_literal(),
            TokenKind::Plus | TokenKind::Minus => {
                let operator = if self.advance().kind == TokenKind::Plus {
                    UnaryOperator::Positive
                } else {
                    UnaryOperator::Negative
                };
                let operand = self.expression(11)?;
                Ok(Expression {
                    span: Span {
                        start: token.span.start,
                        end: operand.span.end,
                    },
                    kind: ExpressionKind::Unary {
                        operator,
                        operand: Box::new(operand),
                    },
                })
            }
            TokenKind::Bang => {
                self.advance();
                let operand = self.expression(11)?;
                Ok(Expression {
                    span: Span {
                        start: token.span.start,
                        end: operand.span.end,
                    },
                    kind: ExpressionKind::Unary {
                        operator: UnaryOperator::Not,
                        operand: Box::new(operand),
                    },
                })
            }
            found => Err(self.error(ParseErrorKind::ExpectedExpression { found })),
        }
    }

    fn literal(
        &mut self,
        constructor: fn(String) -> ExpressionKind,
    ) -> Result<Expression, ParseError> {
        let token = self.advance();
        Ok(Expression {
            kind: constructor(self.token_text(token.span).to_owned()),
            span: ast_span(token.span),
        })
    }

    fn string_literal(&mut self) -> Result<Expression, ParseError> {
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

    fn character_literal(&mut self) -> Result<Expression, ParseError> {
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
        &self,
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
            known_struct_names: self.known_struct_names.clone(),
            current: 0,
            interpolation_depth: self.interpolation_depth + 1,
        };
        let expression = parser.expression(0)?;
        if !parser.check(TokenKind::Eof) {
            return Err(parser.unexpected("end of interpolation expression"));
        }
        Ok(expression)
    }

    fn call(&mut self, callee: Expression) -> Result<Expression, ParseError> {
        let start = callee.span.start;
        self.expect(TokenKind::LeftParen, "`(`")?;
        // Preserve named-field constructor syntax for types declared anywhere in the file.
        if let ExpressionKind::Identifier(name) = &callee.kind
            && self.is_declared_struct(name)
            && self.check(TokenKind::Identifier)
            && self.check_next(TokenKind::Colon)
        {
            let mut fields = Vec::new();
            loop {
                let (field_name, field_start, _) = self.identifier("field name")?;
                self.expect(TokenKind::Colon, "`:` after field name")?;
                let value = self.expression(0)?;
                fields.push(StructFieldValue {
                    name: field_name,
                    span: Span {
                        start: field_start,
                        end: value.span.end,
                    },
                    value,
                });
                if !self.take(TokenKind::Comma) || self.check(TokenKind::RightParen) {
                    break;
                }
            }
            let end = self
                .expect(TokenKind::RightParen, "`)` after struct fields")?
                .span
                .end;
            return Ok(Expression {
                span: Span { start, end },
                kind: ExpressionKind::StructLiteral {
                    name: name.clone(),
                    fields,
                },
            });
        }
        let mut arguments = Vec::new();
        let mut labeled_arguments = Vec::new();
        let mut has_labels = false;
        if !self.check(TokenKind::RightParen) {
            loop {
                let (label, argument_start) =
                    if self.check(TokenKind::Identifier) && self.check_next(TokenKind::Colon) {
                        let (label, label_start, _) = self.identifier("argument label")?;
                        self.expect(TokenKind::Colon, "`:` after argument label")?;
                        has_labels = true;
                        ((label != "_").then_some(label), label_start)
                    } else {
                        (None, self.current_token().span.start)
                    };
                let value = self.expression(0)?;
                arguments.push(value.clone());
                labeled_arguments.push(ashe_ast::CallArgument {
                    label,
                    span: Span {
                        start: argument_start,
                        end: value.span.end,
                    },
                    value,
                });
                if !self.take(TokenKind::Comma) {
                    break;
                }
                if self.check(TokenKind::RightParen) {
                    break;
                }
            }
        }
        let end = self.expect(TokenKind::RightParen, "`)`")?.span.end;
        let kind = if has_labels {
            ExpressionKind::LabeledCall {
                callee: Box::new(callee),
                arguments: labeled_arguments,
            }
        } else {
            ExpressionKind::Call {
                callee: Box::new(callee),
                arguments,
            }
        };
        Ok(Expression {
            span: Span { start, end },
            kind,
        })
    }

    fn is_declared_struct(&self, name: &str) -> bool {
        self.known_struct_names.iter().any(|known| known == name)
    }

    fn array_literal(&mut self) -> Result<Expression, ParseError> {
        let start = self.advance().span.start;
        let mut elements = Vec::new();
        if !self.check(TokenKind::RightBracket) {
            loop {
                elements.push(self.expression(0)?);
                if !self.take(TokenKind::Comma) {
                    break;
                }
                if self.check(TokenKind::RightBracket) {
                    break;
                }
            }
        }
        let end = self
            .expect(TokenKind::RightBracket, "`]` after array elements")?
            .span
            .end;
        Ok(Expression {
            kind: ExpressionKind::ArrayLiteral(elements),
            span: Span { start, end },
        })
    }

    fn binary_operator(&self) -> Option<(BinaryOperator, u8, u8)> {
        match self.current_token().kind {
            TokenKind::OrOr | TokenKind::Or => Some((BinaryOperator::LogicalOr, 2, 3)),
            TokenKind::AndAnd => Some((BinaryOperator::LogicalAnd, 4, 5)),
            TokenKind::EqualEqual => Some((BinaryOperator::Equal, 6, 7)),
            TokenKind::NotEqual => Some((BinaryOperator::NotEqual, 6, 7)),
            TokenKind::Less => Some((BinaryOperator::Less, 8, 9)),
            TokenKind::LessEqual => Some((BinaryOperator::LessEqual, 8, 9)),
            TokenKind::Greater => Some((BinaryOperator::Greater, 8, 9)),
            TokenKind::GreaterEqual => Some((BinaryOperator::GreaterEqual, 8, 9)),
            TokenKind::Plus => Some((BinaryOperator::Add, 10, 11)),
            TokenKind::Minus => Some((BinaryOperator::Subtract, 10, 11)),
            TokenKind::Star => Some((BinaryOperator::Multiply, 12, 13)),
            TokenKind::Slash => Some((BinaryOperator::Divide, 12, 13)),
            _ => None,
        }
    }
}
