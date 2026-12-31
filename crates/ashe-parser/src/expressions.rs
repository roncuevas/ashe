use ashe_ast::{BinaryOperator, Expression, ExpressionKind, Span, StructFieldValue, UnaryOperator};
use ashe_lexer::TokenKind;

use super::{NameRole, ParseError, ParseErrorKind, Parser, ast_span};

/// Binding powers, from loosest to tightest. A left-associative infix operator
/// at power `p` takes `p` on its left and `p + 1` on its right, so a right side
/// binds only operators strictly tighter than itself.
const LOGICAL_OR: u8 = 2;
const LOGICAL_AND: u8 = 4;
const EQUALITY: u8 = 6;
const COMPARISON: u8 = 8;
const BITWISE_OR: u8 = 10;
const BITWISE_XOR: u8 = 12;
const BITWISE_AND: u8 = 14;
const SHIFT: u8 = 16;
const ADDITIVE: u8 = 18;
const MULTIPLICATIVE: u8 = 20;
/// Operand of prefix `!`: takes multiplicative operators, not additive.
const NOT_OPERAND: u8 = ADDITIVE + 1;
/// Operand of prefix `-`, `+`, and `~`: takes no binary operator, so `-a * b`
/// is `(-a) * b`.
const SIGN_OPERAND: u8 = MULTIPLICATIVE + 1;
/// Postfix call, subscript, and member access apply to a right side of at most this power.
const POSTFIX: u8 = MULTIPLICATIVE + 2;

impl Parser<'_, '_> {
    pub(super) fn expression(
        &mut self,
        minimum_binding_power: u8,
    ) -> Result<Expression, ParseError> {
        let mut left = self.prefix_expression()?;

        loop {
            if self.check(TokenKind::LeftParen) && minimum_binding_power <= POSTFIX {
                left = self.call(left)?;
                continue;
            }

            if minimum_binding_power <= POSTFIX && self.take(TokenKind::LeftBracket) {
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

            if minimum_binding_power <= POSTFIX && self.take(TokenKind::Dot) {
                let (member, end) = if self.check(TokenKind::IntegerLiteral) {
                    let token = self.advance();
                    self.note_name(NameRole::Member, token.span.start, token.span.end);
                    (self.token_text(token.span).to_owned(), token.span.end)
                } else {
                    let (member, _, end) =
                        self.name(NameRole::Member, "member name or tuple index after `.`")?;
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
                self.note_name(NameRole::Reference, token.span.start, token.span.end);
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
            TokenKind::Await => {
                self.advance();
                let operation = self.expression(POSTFIX)?;
                Ok(Expression {
                    span: Span {
                        start: token.span.start,
                        end: operation.span.end,
                    },
                    kind: ExpressionKind::Await(Box::new(operation)),
                })
            }
            TokenKind::Unsafe => {
                self.advance();
                let block = self.block()?;
                Ok(Expression {
                    span: Span {
                        start: token.span.start,
                        end: block.span.end,
                    },
                    kind: ExpressionKind::UnsafeBlock(block),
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
                    self.note_list_end(TokenKind::RightParen);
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
                    self.note_parentheses(expression.span);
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
                let operand = self.expression(SIGN_OPERAND)?;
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
            TokenKind::Tilde => {
                self.advance();
                let operand = self.expression(SIGN_OPERAND)?;
                Ok(Expression {
                    span: Span {
                        start: token.span.start,
                        end: operand.span.end,
                    },
                    kind: ExpressionKind::Unary {
                        operator: UnaryOperator::BitwiseNot,
                        operand: Box::new(operand),
                    },
                })
            }
            TokenKind::Bang => {
                self.advance();
                let operand = self.expression(NOT_OPERAND)?;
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
                let (field_name, field_start, _) = self.name(NameRole::Member, "field name")?;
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
            self.note_list_end(TokenKind::RightParen);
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
                        let (label, label_start, label_end) = self.identifier("argument label")?;
                        if label != "_" {
                            self.note_name(NameRole::Label, label_start, label_end);
                        }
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
        self.note_list_end(TokenKind::RightParen);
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
        self.known_struct_names.binary_search(&name).is_ok()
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
        self.note_list_end(TokenKind::RightBracket);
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
            TokenKind::OrOr | TokenKind::Or => {
                Some((BinaryOperator::LogicalOr, LOGICAL_OR, LOGICAL_OR + 1))
            }
            TokenKind::AndAnd => Some((BinaryOperator::LogicalAnd, LOGICAL_AND, LOGICAL_AND + 1)),
            TokenKind::EqualEqual => Some((BinaryOperator::Equal, EQUALITY, EQUALITY + 1)),
            TokenKind::NotEqual => Some((BinaryOperator::NotEqual, EQUALITY, EQUALITY + 1)),
            TokenKind::Less => Some((BinaryOperator::Less, COMPARISON, COMPARISON + 1)),
            TokenKind::LessEqual => Some((BinaryOperator::LessEqual, COMPARISON, COMPARISON + 1)),
            TokenKind::Greater => Some((BinaryOperator::Greater, COMPARISON, COMPARISON + 1)),
            TokenKind::GreaterEqual => {
                Some((BinaryOperator::GreaterEqual, COMPARISON, COMPARISON + 1))
            }
            TokenKind::Pipe => Some((BinaryOperator::BitwiseOr, BITWISE_OR, BITWISE_OR + 1)),
            TokenKind::Caret => Some((BinaryOperator::BitwiseXor, BITWISE_XOR, BITWISE_XOR + 1)),
            TokenKind::Ampersand => {
                Some((BinaryOperator::BitwiseAnd, BITWISE_AND, BITWISE_AND + 1))
            }
            TokenKind::ShiftLeft => Some((BinaryOperator::ShiftLeft, SHIFT, SHIFT + 1)),
            TokenKind::ShiftRight => Some((BinaryOperator::ShiftRight, SHIFT, SHIFT + 1)),
            TokenKind::Plus => Some((BinaryOperator::Add, ADDITIVE, ADDITIVE + 1)),
            TokenKind::Minus => Some((BinaryOperator::Subtract, ADDITIVE, ADDITIVE + 1)),
            TokenKind::Star => Some((BinaryOperator::Multiply, MULTIPLICATIVE, MULTIPLICATIVE + 1)),
            TokenKind::Slash => Some((BinaryOperator::Divide, MULTIPLICATIVE, MULTIPLICATIVE + 1)),
            TokenKind::Percent => Some((
                BinaryOperator::Remainder,
                MULTIPLICATIVE,
                MULTIPLICATIVE + 1,
            )),
            _ => None,
        }
    }
}
