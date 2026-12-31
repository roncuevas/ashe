use ashe_ast::*;
use ashe_lexer::TokenKind;

use super::{NameRole, ParseError, ParseErrorKind, Parser, ast_span};

impl Parser<'_, '_> {
    pub(super) fn statement(&mut self) -> Result<Statement, ParseError> {
        if self.check(TokenKind::Async) && self.check_next(TokenKind::Const) {
            return self.async_const_binding().map(Statement::Binding);
        }
        if self.check(TokenKind::TaskGroup) || self.check(TokenKind::Concurrent) {
            let start = self.advance().span.start;
            let body = self.block()?;
            return Ok(Statement::TaskGroup {
                span: Span {
                    start,
                    end: body.span.end,
                },
                body,
            });
        }
        if self.check(TokenKind::Task) {
            let start = self.advance().span.start;
            let body = self.block()?;
            return Ok(Statement::Task {
                span: Span {
                    start,
                    end: body.span.end,
                },
                body,
            });
        }
        if self.check(TokenKind::Const) || self.check(TokenKind::Var) {
            return self.binding().map(Statement::Binding);
        }
        if self.check(TokenKind::If) {
            return self.if_statement();
        }
        if self.check(TokenKind::While) {
            return self.while_statement();
        }
        if self.check(TokenKind::For) {
            return self.for_in_statement();
        }
        if self.check(TokenKind::Break) {
            let token = self.advance();
            return Ok(Statement::Break {
                span: ast_span(token.span),
            });
        }
        if self.check(TokenKind::Continue) {
            let token = self.advance();
            return Ok(Statement::Continue {
                span: ast_span(token.span),
            });
        }
        if self.check(TokenKind::Throw) {
            let throw_token = self.advance();
            let value = self.expression(0)?;
            return Ok(Statement::Throw {
                span: Span {
                    start: throw_token.span.start,
                    end: value.span.end,
                },
                value,
            });
        }
        if self.check(TokenKind::Do) {
            return self.do_catch_statement();
        }
        if self.check(TokenKind::Switch) {
            return self.switch_statement();
        }
        if self.check(TokenKind::Return) {
            let return_token = self.advance();
            let value = if self.check(TokenKind::RightBrace)
                || self.check(TokenKind::Const)
                || self.check(TokenKind::Var)
                || self.check(TokenKind::Return)
                || self.check(TokenKind::Throw)
                || self.check(TokenKind::If)
                || self.check(TokenKind::While)
                || self.check(TokenKind::For)
                || self.check(TokenKind::Break)
                || self.check(TokenKind::Continue)
                || self.check(TokenKind::Do)
                || self.check(TokenKind::Switch)
                || self.check(TokenKind::Async)
                || self.check(TokenKind::TaskGroup)
                || self.check(TokenKind::Concurrent)
                || self.check(TokenKind::Task)
                || self.check(TokenKind::Case)
                || self.is_default_branch()
            {
                None
            } else {
                Some(self.expression(0)?)
            };
            let end = value
                .as_ref()
                .map_or(return_token.span.end, |expression| expression.span.end);
            return Ok(Statement::Return {
                value,
                span: Span {
                    start: return_token.span.start,
                    end,
                },
            });
        }
        let expression = self.expression(0)?;
        if self.take(TokenKind::Equal) {
            let value = self.expression(0)?;
            let start = expression.span.start;
            let (target, is_try) = match expression.kind {
                ExpressionKind::Try(target) => (*target, true),
                _ => (expression, false),
            };
            let span = Span {
                start,
                end: value.span.end,
            };
            return Ok(Statement::Assignment(Assignment {
                target,
                value,
                is_try,
                span,
            }));
        }
        Ok(Statement::Expression(expression))
    }

    fn if_statement(&mut self) -> Result<Statement, ParseError> {
        let if_token = self.expect(TokenKind::If, "`if`")?;
        if self.take(TokenKind::Const) {
            let (name, target_start, target_end) =
                self.name(NameRole::Binding, "optional binding name")?;
            self.expect(TokenKind::Equal, "`=` in optional binding")?;
            let value = self.expression(0)?;
            let then_block = self.block()?;
            let else_block = self.else_block()?;
            let end = else_block
                .as_ref()
                .map_or(then_block.span.end, |block| block.span.end);
            return Ok(Statement::IfLet {
                name,
                target_span: Span {
                    start: target_start,
                    end: target_end,
                },
                value,
                then_block,
                else_block,
                span: Span {
                    start: if_token.span.start,
                    end,
                },
            });
        }

        let condition = self.expression(0)?;
        let then_block = self.block()?;
        let else_block = self.else_block()?;
        let end = else_block
            .as_ref()
            .map_or(then_block.span.end, |block| block.span.end);
        Ok(Statement::If {
            condition,
            then_block,
            else_block,
            span: Span {
                start: if_token.span.start,
                end,
            },
        })
    }

    fn else_block(&mut self) -> Result<Option<Block>, ParseError> {
        if self.take(TokenKind::Else) {
            self.block().map(Some)
        } else {
            Ok(None)
        }
    }

    fn while_statement(&mut self) -> Result<Statement, ParseError> {
        let while_token = self.expect(TokenKind::While, "`while`")?;
        let condition = self.expression(0)?;
        let body = self.block()?;
        Ok(Statement::While {
            condition,
            span: Span {
                start: while_token.span.start,
                end: body.span.end,
            },
            body,
        })
    }

    fn for_in_statement(&mut self) -> Result<Statement, ParseError> {
        let for_token = self.expect(TokenKind::For, "`for`")?;
        let name = self.name(NameRole::Binding, "loop variable")?.0;
        self.expect(TokenKind::In, "`in` after loop variable")?;
        let start = self.expression(0)?;
        let range = if self.take(TokenKind::RangeHalfOpen) {
            Some(false)
        } else if self.take(TokenKind::RangeClosed) {
            Some(true)
        } else {
            None
        };
        match range {
            Some(inclusive) => {
                let end = self.expression(0)?;
                let body = self.block()?;
                Ok(Statement::ForInRange {
                    name,
                    start,
                    end,
                    inclusive,
                    span: Span {
                        start: for_token.span.start,
                        end: body.span.end,
                    },
                    body,
                })
            }
            None => {
                let body = self.block()?;
                Ok(Statement::ForInCollection {
                    name,
                    collection: start,
                    span: Span {
                        start: for_token.span.start,
                        end: body.span.end,
                    },
                    body,
                })
            }
        }
    }

    fn do_catch_statement(&mut self) -> Result<Statement, ParseError> {
        let do_token = self.expect(TokenKind::Do, "`do`")?;
        let body = self.block()?;
        if self.take(TokenKind::While) {
            let condition = self.expression(0)?;
            return Ok(Statement::DoWhile {
                span: Span {
                    start: do_token.span.start,
                    end: condition.span.end,
                },
                body,
                condition,
            });
        }
        self.expect(TokenKind::Catch, "`catch` after `do` block")?;
        let (error_name, _, _) = self.name(NameRole::Binding, "catch binding")?;
        let catch_body = self.block()?;
        Ok(Statement::DoCatch {
            span: Span {
                start: do_token.span.start,
                end: catch_body.span.end,
            },
            body,
            error_name,
            catch_body,
        })
    }

    fn switch_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect(TokenKind::Switch, "`switch`")?.span.start;
        let value = self.expression(0)?;
        self.expect(TokenKind::LeftBrace, "`{` after switch value")?;
        let mut cases = Vec::new();
        while self.check(TokenKind::Case) || self.is_default_branch() {
            let is_default = self.is_default_branch();
            let label_start = self.current_token().span.start;
            self.note_switch_label(label_start);
            let (case_name, case_start, case_end) = if is_default {
                let default = self.advance();
                (None, default.span.start, default.span.end)
            } else {
                self.expect(TokenKind::Case, "`case`")?;
                if self.check(TokenKind::Identifier) && self.current_text() == "_" {
                    let wildcard = self.advance();
                    (None, wildcard.span.start, wildcard.span.end)
                } else {
                    self.expect(TokenKind::Dot, "`.` before switch case")?;
                    let (name, start, end) = self.name(NameRole::Member, "switch case name")?;
                    (Some(name), start, end)
                }
            };
            let mut payload_bindings = Vec::new();
            let mut end = case_end;
            if case_name.is_some() && self.take(TokenKind::LeftParen) {
                if !self.check(TokenKind::RightParen) {
                    loop {
                        payload_bindings.push(self.binding_pattern()?);
                        if !self.take(TokenKind::Comma) {
                            break;
                        }
                        if self.check(TokenKind::RightParen) {
                            break;
                        }
                    }
                }
                self.note_list_end(TokenKind::RightParen);
                end = self
                    .expect(TokenKind::RightParen, "`)` after enum payload bindings")?
                    .span
                    .end;
            }
            self.expect(
                TokenKind::Colon,
                "`:` after switch case pattern (switch branches use `case PATTERN:` without braces)",
            )?;
            let body_start = self.previous_token().span.start;
            let mut statements = Vec::new();
            while !self.check(TokenKind::Case)
                && !self.is_default_branch()
                && !self.check(TokenKind::RightBrace)
                && !self.check(TokenKind::Eof)
            {
                statements.push(self.statement()?);
            }
            let body_end = self.current_token().span.start;
            let body = Block {
                statements,
                span: Span {
                    start: body_start,
                    end: body_end,
                },
            };
            // Both ranges are ones the AST does not keep: the case with its
            // body, and the body up to its last token rather than the next one.
            let last = self.previous_token().span.end;
            self.note_extent(
                Span {
                    start: case_start,
                    end,
                },
                label_start,
                last,
            );
            self.note_extent(body.span, body_start, last);
            cases.push(SwitchCase {
                case_name,
                payload_bindings,
                span: Span {
                    start: case_start,
                    end,
                },
                body,
            });
        }
        let end = self
            .expect(TokenKind::RightBrace, "`}` after switch cases")?
            .span
            .end;
        if cases.is_empty() {
            return Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected: "at least one `case` branch",
                    found: TokenKind::RightBrace,
                },
                Span {
                    start: end - 1,
                    end,
                },
            ));
        }
        Ok(Statement::Switch {
            value,
            cases,
            span: Span { start, end },
        })
    }

    fn is_default_branch(&self) -> bool {
        self.check(TokenKind::Identifier)
            && self.current_text() == "default"
            && self.check_next(TokenKind::Colon)
    }

    fn binding(&mut self) -> Result<BindingDecl, ParseError> {
        let binding_token = self.advance();
        let start = binding_token.span.start;
        let mutable = binding_token.kind == TokenKind::Var;
        let pattern = self.binding_pattern()?;
        let type_annotation = if self.take(TokenKind::Colon) {
            Some(self.type_name()?)
        } else {
            None
        };
        self.expect(TokenKind::Equal, "`=` in binding")?;
        let initializer = self.expression(0)?;
        Ok(BindingDecl {
            mutable,
            async_span: None,
            pattern,
            type_annotation,
            span: Span {
                start,
                end: initializer.span.end,
            },
            initializer,
        })
    }

    fn async_const_binding(&mut self) -> Result<BindingDecl, ParseError> {
        let async_token = self.expect(TokenKind::Async, "`async`")?;
        self.expect(TokenKind::Const, "`const` after `async`")?;
        let (name, start, end) = self.name(NameRole::Binding, "async child binding name")?;
        self.expect(TokenKind::Equal, "`=` in async child binding")?;
        let initializer = self.expression(0)?;
        if !matches!(
            &initializer.kind,
            ExpressionKind::Call { .. } | ExpressionKind::LabeledCall { .. }
        ) {
            return Err(self.error(ParseErrorKind::ExpectedAsyncCall));
        }
        Ok(BindingDecl {
            mutable: false,
            async_span: Some(Span {
                start: async_token.span.start,
                end: async_token.span.end,
            }),
            pattern: BindingPattern::Name {
                name,
                span: Span { start, end },
            },
            type_annotation: None,
            span: Span {
                start: async_token.span.start,
                end: initializer.span.end,
            },
            initializer,
        })
    }

    fn binding_pattern(&mut self) -> Result<BindingPattern, ParseError> {
        if !self.check(TokenKind::LeftParen) {
            let (name, start, end) = self.identifier("binding name or tuple pattern")?;
            if name == "_" {
                return Ok(BindingPattern::Discard {
                    span: Span { start, end },
                });
            }
            self.note_name(NameRole::Binding, start, end);
            return Ok(BindingPattern::Name {
                name,
                span: Span { start, end },
            });
        }
        let start = self.advance().span.start;
        let mut elements = vec![self.binding_pattern()?];
        while self.take(TokenKind::Comma) {
            if self.check(TokenKind::RightParen) {
                break;
            }
            elements.push(self.binding_pattern()?);
        }
        self.note_list_end(TokenKind::RightParen);
        let end = self
            .expect(TokenKind::RightParen, "`)` after tuple binding pattern")?
            .span
            .end;
        if elements.len() < 2 {
            return Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected: "at least two tuple binding elements",
                    found: TokenKind::RightParen,
                },
                Span { start, end },
            ));
        }
        Ok(BindingPattern::Tuple {
            elements,
            span: Span { start, end },
        })
    }
}
