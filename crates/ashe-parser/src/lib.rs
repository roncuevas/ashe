//! Parser for the provisional v0.1 syntax slice.

use std::fmt;

use ashe_ast::{
    Assignment, BinaryOperator, BindingDecl, Block, Expression, ExpressionKind, FunctionDecl,
    Parameter, Program, Span, Statement, TypeName, UnaryOperator,
};
use ashe_lexer::{LexError, Token, TokenKind, lex};

/// Parses source text into the initial backend-independent AST.
pub fn parse(source: &str) -> Result<Program, FrontendError> {
    let tokens = lex(source).map_err(FrontendError::Lexical)?;
    Parser::new(source, &tokens)
        .program()
        .map_err(FrontendError::Syntax)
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
        }
    }
}

impl std::error::Error for ParseError {}

struct Parser<'source, 'tokens> {
    source: &'source str,
    tokens: &'tokens [Token],
    current: usize,
}

impl<'source, 'tokens> Parser<'source, 'tokens> {
    fn new(source: &'source str, tokens: &'tokens [Token]) -> Self {
        Self {
            source,
            tokens,
            current: 0,
        }
    }

    fn program(mut self) -> Result<Program, ParseError> {
        let mut functions = Vec::new();
        while !self.check(TokenKind::Eof) {
            functions.push(self.function()?);
        }
        let end = self.current_token().span.end;
        Ok(Program {
            functions,
            span: Span { start: 0, end },
        })
    }

    fn function(&mut self) -> Result<FunctionDecl, ParseError> {
        let start = self.expect(TokenKind::Fn, "`fn`")?.span.start;
        let name = self.expect_identifier("function name")?;
        self.expect(TokenKind::LeftParen, "`(`")?;

        let mut parameters = Vec::new();
        if !self.check(TokenKind::RightParen) {
            loop {
                parameters.push(self.parameter()?);
                if !self.take(TokenKind::Comma) {
                    break;
                }
                if self.check(TokenKind::RightParen) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RightParen, "`)`")?;

        let return_type = if self.take(TokenKind::Arrow) {
            Some(self.type_name()?)
        } else {
            None
        };
        let body = self.block()?;
        Ok(FunctionDecl {
            name,
            parameters,
            return_type,
            span: Span {
                start,
                end: body.span.end,
            },
            body,
        })
    }

    fn parameter(&mut self) -> Result<Parameter, ParseError> {
        let (name, start, end) = self.identifier("parameter name")?;
        self.expect(TokenKind::Colon, "`:` after parameter name")?;
        let type_name = self.type_name()?;
        Ok(Parameter {
            name,
            span: Span {
                start,
                end: type_name.span.end.max(end),
            },
            type_name,
        })
    }

    fn type_name(&mut self) -> Result<TypeName, ParseError> {
        let (name, start, mut end) = self.identifier("type name")?;
        let optional = if self.take(TokenKind::QuestionMark) {
            end = self.previous_token().span.end;
            true
        } else {
            false
        };
        Ok(TypeName {
            name,
            optional,
            span: Span { start, end },
        })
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

    fn statement(&mut self) -> Result<Statement, ParseError> {
        if self.check(TokenKind::Const) || self.check(TokenKind::Var) {
            return self.binding().map(Statement::Binding);
        }
        if self.check(TokenKind::If) {
            return self.if_statement();
        }
        if self.check(TokenKind::While) {
            return self.while_statement();
        }
        if self.check(TokenKind::Identifier) && self.check_next(TokenKind::Equal) {
            let (name, start, target_end) = self.identifier("assignment target")?;
            self.expect(TokenKind::Equal, "`=` in assignment")?;
            let value = self.expression(0)?;
            return Ok(Statement::Assignment(Assignment {
                name,
                target_span: Span {
                    start,
                    end: target_end,
                },
                span: Span {
                    start,
                    end: value.span.end,
                },
                value,
            }));
        }
        if self.check(TokenKind::Return) {
            let return_token = self.advance();
            let value = if self.check(TokenKind::RightBrace)
                || self.check(TokenKind::Const)
                || self.check(TokenKind::Var)
                || self.check(TokenKind::Return)
                || self.check(TokenKind::If)
                || self.check(TokenKind::While)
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
        self.expression(0).map(Statement::Expression)
    }

    fn if_statement(&mut self) -> Result<Statement, ParseError> {
        let if_token = self.expect(TokenKind::If, "`if`")?;
        if self.take(TokenKind::Let) {
            let (name, target_start, target_end) = self.identifier("optional binding name")?;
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

    fn binding(&mut self) -> Result<BindingDecl, ParseError> {
        let binding_token = self.advance();
        let start = binding_token.span.start;
        let mutable = binding_token.kind == TokenKind::Var;
        let (name, _, _) = self.identifier("binding name")?;
        let type_annotation = if self.take(TokenKind::Colon) {
            Some(self.type_name()?)
        } else {
            None
        };
        self.expect(TokenKind::Equal, "`=` in binding")?;
        let initializer = self.expression(0)?;
        Ok(BindingDecl {
            mutable,
            name,
            type_annotation,
            span: Span {
                start,
                end: initializer.span.end,
            },
            initializer,
        })
    }

    fn expression(&mut self, minimum_binding_power: u8) -> Result<Expression, ParseError> {
        let mut left = self.prefix_expression()?;

        loop {
            if self.check(TokenKind::LeftParen) && minimum_binding_power <= 7 {
                left = self.call(left)?;
                continue;
            }

            if self.check(TokenKind::NilCoalescing) {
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
            TokenKind::StringLiteral => self.literal(ExpressionKind::StringLiteral),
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
                let mut expression = self.expression(0)?;
                let end = self.expect(TokenKind::RightParen, "`)`")?.span.end;
                expression.span = Span { start, end };
                Ok(expression)
            }
            TokenKind::Plus | TokenKind::Minus => {
                let operator = if self.advance().kind == TokenKind::Plus {
                    UnaryOperator::Positive
                } else {
                    UnaryOperator::Negative
                };
                let operand = self.expression(5)?;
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
        self.expect(TokenKind::LeftParen, "`(`")?;
        let mut arguments = Vec::new();
        if !self.check(TokenKind::RightParen) {
            loop {
                arguments.push(self.expression(0)?);
                if !self.take(TokenKind::Comma) {
                    break;
                }
                if self.check(TokenKind::RightParen) {
                    break;
                }
            }
        }
        let end = self.expect(TokenKind::RightParen, "`)`")?.span.end;
        Ok(Expression {
            span: Span {
                start: callee.span.start,
                end,
            },
            kind: ExpressionKind::Call {
                callee: Box::new(callee),
                arguments,
            },
        })
    }

    fn binary_operator(&self) -> Option<(BinaryOperator, u8, u8)> {
        match self.current_token().kind {
            TokenKind::Plus => Some((BinaryOperator::Add, 1, 2)),
            TokenKind::Minus => Some((BinaryOperator::Subtract, 1, 2)),
            TokenKind::Star => Some((BinaryOperator::Multiply, 3, 4)),
            TokenKind::Slash => Some((BinaryOperator::Divide, 3, 4)),
            _ => None,
        }
    }

    fn expect_identifier(&mut self, expected: &'static str) -> Result<String, ParseError> {
        self.identifier(expected).map(|(name, _, _)| name)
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
        let span = ast_span(self.current_token().span);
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

    fn check(&self, kind: TokenKind) -> bool {
        self.current_token().kind == kind
    }

    fn check_next(&self, kind: TokenKind) -> bool {
        self.tokens
            .get(self.current + 1)
            .is_some_and(|token| token.kind == kind)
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
        let token = self.current_token();
        if token.kind != TokenKind::Eof {
            self.current += 1;
        }
        token
    }

    fn current_token(&self) -> Token {
        self.tokens[self.current]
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
mod tests {
    use ashe_ast::{BinaryOperator, ExpressionKind, Statement};

    use super::{FrontendError, ParseErrorKind, parse};

    #[test]
    fn parses_the_initial_program_shape() {
        let program = parse(
            "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\\\(language)!\")\n    print(version)\n}",
        )
        .expect("sample program should parse");
        assert_eq!(program.functions.len(), 1);
        let main = &program.functions[0];
        assert_eq!(main.name, "main");
        assert_eq!(main.body.statements.len(), 4);
        let Statement::Binding(version) = &main.body.statements[1] else {
            panic!("expected version binding");
        };
        assert_eq!(version.type_annotation.as_ref().unwrap().name, "Float64");
    }

    #[test]
    fn parses_precedence_and_calls() {
        let program = parse("fn calculate(x: Int) -> Int { return 1 + 2 * square(x) }")
            .expect("function should parse");
        let Statement::Return {
            value: Some(expression),
            ..
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected return expression");
        };
        let ExpressionKind::Binary {
            operator: BinaryOperator::Add,
            right,
            ..
        } = &expression.kind
        else {
            panic!("expected addition at the expression root");
        };
        assert!(matches!(
            right.kind,
            ExpressionKind::Binary {
                operator: BinaryOperator::Multiply,
                ..
            }
        ));
    }

    #[test]
    fn parses_simple_variable_reassignment() {
        let program = parse("fn main() { var attempts = 0 attempts = attempts + 1 }")
            .expect("assignment should parse");
        let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
            panic!("expected assignment statement");
        };
        assert_eq!(assignment.name, "attempts");
    }

    #[test]
    fn parses_optional_types_coalescing_and_control_flow() {
        let program = parse("fn main() { const label: String? = nil const name = label ?? \"guest\" if let value = label { print(value) } else { while false { print(name) } } }").expect("new v0.1 syntax should parse");
        let Statement::Binding(optional) = &program.functions[0].body.statements[0] else {
            panic!("expected optional binding");
        };
        assert!(optional.type_annotation.as_ref().expect("type").optional);
        assert!(matches!(
            optional.initializer.kind,
            ExpressionKind::NilLiteral
        ));
        let Statement::Binding(coalesced) = &program.functions[0].body.statements[1] else {
            panic!("expected binding");
        };
        assert!(matches!(
            coalesced.initializer.kind,
            ExpressionKind::NilCoalescing { .. }
        ));
        assert!(matches!(
            program.functions[0].body.statements[2],
            Statement::IfLet { .. }
        ));
    }

    #[test]
    fn reports_syntax_errors_with_a_source_location() {
        let error = parse("fn main() {\n  const value = }\n").expect_err("missing expression");
        let FrontendError::Syntax(error) = error else {
            panic!("expected syntax error");
        };
        assert_eq!((error.line, error.column), (2, 17));
        assert!(matches!(
            error.kind,
            ParseErrorKind::ExpectedExpression { .. }
        ));
    }

    #[test]
    fn preserves_lexer_errors_as_frontend_errors() {
        let error = parse("fn main() { § }").expect_err("invalid character");
        assert!(matches!(error, FrontendError::Lexical(_)));
    }
}
