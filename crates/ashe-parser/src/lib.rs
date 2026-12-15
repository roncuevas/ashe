//! Parser for the provisional v0.1 syntax slice.

use std::fmt;

use ashe_ast::{
    Assignment, BinaryOperator, BindingDecl, BindingPattern, Block, EnumCaseDecl, EnumDecl,
    Expression, ExpressionKind, FunctionDecl, Parameter, Program, ProtocolDecl,
    ProtocolPropertyRequirement, Span, Statement, StringPart, StructDecl, StructFieldDecl,
    StructFieldValue, SwitchCase, TypeAliasDecl, TypeName, TypeNameKind, UnaryOperator,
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
    InvalidStringEscape(char),
    InvalidCharacterLiteral,
    InvalidInterpolation,
    NestedInterpolation,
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
        }
    }
}

impl std::error::Error for ParseError {}

struct Parser<'source, 'tokens> {
    source: &'source str,
    tokens: &'tokens [Token],
    known_struct_names: Vec<String>,
    current: usize,
    interpolation_depth: usize,
}

impl<'source, 'tokens> Parser<'source, 'tokens> {
    fn new(source: &'source str, tokens: &'tokens [Token]) -> Self {
        let known_struct_names = tokens
            .windows(2)
            .filter(|pair| {
                pair[0].kind == TokenKind::Struct && pair[1].kind == TokenKind::Identifier
            })
            .map(|pair| source[pair[1].span.start..pair[1].span.end].to_owned())
            .collect();
        Self {
            source,
            tokens,
            known_struct_names,
            current: 0,
            interpolation_depth: 0,
        }
    }

    fn program(mut self) -> Result<Program, ParseError> {
        let mut type_aliases = Vec::new();
        let mut enums = Vec::new();
        let mut protocols = Vec::new();
        let mut structs = Vec::new();
        let mut functions = Vec::new();
        while !self.check(TokenKind::Eof) {
            if self.check(TokenKind::TypeAlias) {
                type_aliases.push(self.type_alias_declaration()?);
            } else if self.check(TokenKind::Protocol) {
                protocols.push(self.protocol_declaration()?);
            } else if self.check(TokenKind::Enum) {
                enums.push(self.enum_declaration()?);
            } else if self.check(TokenKind::Struct) {
                structs.push(self.struct_declaration()?);
            } else {
                functions.push(self.function()?);
            }
        }
        let end = self.current_token().span.end;
        Ok(Program {
            type_aliases,
            protocols,
            enums,
            structs,
            functions,
            span: Span { start: 0, end },
        })
    }

    fn type_alias_declaration(&mut self) -> Result<TypeAliasDecl, ParseError> {
        let start = self.expect(TokenKind::TypeAlias, "`typealias`")?.span.start;
        let (name, _, _) = self.identifier("type alias name")?;
        self.expect(TokenKind::Equal, "`=` after type alias name")?;
        let type_name = self.type_name()?;
        Ok(TypeAliasDecl {
            name,
            span: Span {
                start,
                end: type_name.span.end,
            },
            type_name,
        })
    }

    fn protocol_declaration(&mut self) -> Result<ProtocolDecl, ParseError> {
        let start = self.expect(TokenKind::Protocol, "`protocol`")?.span.start;
        let (name, _, _) = self.identifier("protocol name")?;
        self.expect(TokenKind::LeftBrace, "`{` after protocol name")?;
        let mut properties = Vec::new();
        while !self.check(TokenKind::RightBrace) {
            let property_start = self
                .expect(TokenKind::Var, "`var` property requirement")?
                .span
                .start;
            let (property_name, _, _) = self.identifier("property requirement name")?;
            self.expect(TokenKind::Colon, "`:` after property requirement name")?;
            let type_name = self.type_name()?;
            self.expect(TokenKind::LeftBrace, "`{ get }` after property type")?;
            let (accessor, accessor_start, accessor_end) = self.identifier("`get` accessor")?;
            if accessor != "get" {
                return Err(self.error_at(
                    ParseErrorKind::UnexpectedToken {
                        expected: "`get`",
                        found: TokenKind::Identifier,
                    },
                    Span {
                        start: accessor_start,
                        end: accessor_end,
                    },
                ));
            }
            let property_end = self
                .expect(TokenKind::RightBrace, "`}` after `get`")?
                .span
                .end;
            properties.push(ProtocolPropertyRequirement {
                name: property_name,
                type_name,
                span: Span {
                    start: property_start,
                    end: property_end,
                },
            });
        }
        let end = self
            .expect(TokenKind::RightBrace, "`}` after protocol requirements")?
            .span
            .end;
        Ok(ProtocolDecl {
            name,
            properties,
            span: Span { start, end },
        })
    }

    fn struct_declaration(&mut self) -> Result<StructDecl, ParseError> {
        let start = self.expect(TokenKind::Struct, "`struct`")?.span.start;
        let (name, _, _) = self.identifier("struct name")?;
        let conformances = self.type_conformances()?;
        self.expect(TokenKind::LeftBrace, "`{` after struct name")?;
        let mut fields = Vec::new();
        while !self.check(TokenKind::RightBrace) {
            let (field_name, field_start, _) = self.identifier("stored field name")?;
            self.expect(TokenKind::Colon, "`:` after stored field name")?;
            let type_name = self.type_name()?;
            let field_end = type_name.span.end;
            fields.push(StructFieldDecl {
                name: field_name,
                type_name,
                span: Span {
                    start: field_start,
                    end: field_end,
                },
            });
            if !self.take(TokenKind::Comma) {
                break;
            }
        }
        let end = self
            .expect(TokenKind::RightBrace, "`}` after struct fields")?
            .span
            .end;
        if fields.is_empty() {
            return Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected: "at least one stored field",
                    found: TokenKind::RightBrace,
                },
                Span {
                    start: end - 1,
                    end,
                },
            ));
        }
        Ok(StructDecl {
            name,
            conformances,
            fields,
            span: Span { start, end },
        })
    }

    fn enum_declaration(&mut self) -> Result<EnumDecl, ParseError> {
        let start = self.expect(TokenKind::Enum, "`enum`")?.span.start;
        let (name, _, _) = self.identifier("enum name")?;
        let conformances = self.type_conformances()?;
        self.expect(TokenKind::LeftBrace, "`{` after enum name")?;
        let mut cases = Vec::new();
        while self.take(TokenKind::Case) {
            let (case_name, case_start, case_end) = self.identifier("enum case name")?;
            let mut payload_types = Vec::new();
            let mut end = case_end;
            if self.take(TokenKind::LeftParen) {
                if !self.check(TokenKind::RightParen) {
                    loop {
                        payload_types.push(self.type_name()?);
                        if !self.take(TokenKind::Comma) {
                            break;
                        }
                        if self.check(TokenKind::RightParen) {
                            break;
                        }
                    }
                }
                end = self
                    .expect(TokenKind::RightParen, "`)` after enum payload types")?
                    .span
                    .end;
            }
            cases.push(EnumCaseDecl {
                name: case_name,
                payload_types,
                span: Span {
                    start: case_start,
                    end,
                },
            });
        }
        let end = self
            .expect(TokenKind::RightBrace, "`}` after enum cases")?
            .span
            .end;
        if cases.is_empty() {
            return Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected: "at least one `case` declaration",
                    found: TokenKind::RightBrace,
                },
                Span {
                    start: end - 1,
                    end,
                },
            ));
        }
        Ok(EnumDecl {
            name,
            conformances,
            cases,
            span: Span { start, end },
        })
    }

    fn type_conformances(&mut self) -> Result<Vec<String>, ParseError> {
        let mut conformances = Vec::new();
        if self.take(TokenKind::Colon) {
            loop {
                conformances.push(self.identifier("protocol name")?.0);
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
        }
        Ok(conformances)
    }

    fn function(&mut self) -> Result<FunctionDecl, ParseError> {
        let start = self.expect(TokenKind::Fn, "`fn`")?.span.start;
        let name = self.expect_identifier("function name")?;
        let mut type_parameters = Vec::new();
        if self.take(TokenKind::Less) {
            loop {
                let (name, start, end) = self.identifier("generic type parameter")?;
                let constraints = if self.take(TokenKind::Colon) {
                    let mut constraints = vec![self.identifier("protocol constraint")?.0];
                    while self.take(TokenKind::Ampersand) {
                        constraints.push(self.identifier("protocol constraint after `&`")?.0);
                    }
                    constraints
                } else {
                    Vec::new()
                };
                type_parameters.push(ashe_ast::TypeParameter {
                    name,
                    constraints,
                    span: Span { start, end },
                });
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::Greater, "`>` after generic type parameters")?;
        }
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

        let throws_type = if self.take(TokenKind::Throws) {
            Some(self.type_name()?)
        } else {
            None
        };
        let return_type = if self.take(TokenKind::Arrow) {
            Some(self.type_name()?)
        } else {
            None
        };
        let (body, expression_body) = if self.take(TokenKind::Equal) {
            let expression = self.expression(0)?;
            let span = expression.span;
            (
                ashe_ast::Block {
                    statements: vec![Statement::Return {
                        value: Some(expression),
                        span,
                    }],
                    span,
                },
                true,
            )
        } else {
            (self.block()?, false)
        };
        Ok(FunctionDecl {
            name,
            type_parameters,
            parameters,
            return_type,
            expression_body,
            throws_type,
            span: Span {
                start,
                end: body.span.end,
            },
            body,
        })
    }

    fn parameter(&mut self) -> Result<Parameter, ParseError> {
        let (first_name, start, first_end) = self.identifier("parameter name")?;
        let (external_label, name, end) = if self.check(TokenKind::Identifier) {
            let (name, _, end) = self.identifier("internal parameter name")?;
            let label = (first_name != "_").then_some(first_name);
            (label, name, end)
        } else {
            (None, first_name, first_end)
        };
        self.expect(TokenKind::Colon, "`:` after parameter name")?;
        let type_name = self.type_name()?;
        Ok(Parameter {
            external_label,
            name,
            span: Span {
                start,
                end: type_name.span.end.max(end),
            },
            type_name,
        })
    }

    fn type_name(&mut self) -> Result<TypeName, ParseError> {
        if self.check(TokenKind::LeftParen) {
            return self.tuple_type_name();
        }
        let (name, start, mut end) = self.identifier("type name")?;
        let mut arguments = Vec::new();
        if self.take(TokenKind::Less) {
            loop {
                arguments.push(self.type_name()?);
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
            end = self
                .expect(TokenKind::Greater, "`>` after generic arguments")?
                .span
                .end;
        }
        let optional = if self.take(TokenKind::QuestionMark) {
            end = self.previous_token().span.end;
            true
        } else {
            false
        };
        Ok(TypeName {
            kind: TypeNameKind::Named { name, arguments },
            optional,
            span: Span { start, end },
        })
    }

    fn tuple_type_name(&mut self) -> Result<TypeName, ParseError> {
        let start = self.advance().span.start;
        let mut elements = vec![self.type_name()?];
        let mut is_tuple = false;
        if self.take(TokenKind::Comma) {
            is_tuple = true;
            loop {
                if self.check(TokenKind::RightParen) {
                    break;
                }
                elements.push(self.type_name()?);
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
        }
        if is_tuple && elements.len() < 2 {
            return Err(self.error(ParseErrorKind::UnexpectedToken {
                expected: "a second tuple element type",
                found: self.current_token().kind,
            }));
        }
        let end = self
            .expect(TokenKind::RightParen, "`)` after tuple type")?
            .span
            .end;
        let optional = self.take(TokenKind::QuestionMark);
        let end = if optional {
            self.previous_token().span.end
        } else {
            end
        };
        if is_tuple {
            Ok(TypeName {
                kind: TypeNameKind::Tuple(elements),
                optional,
                span: Span { start, end },
            })
        } else {
            let mut grouped = elements.pop().expect("grouped type exists");
            if optional && grouped.optional {
                return Err(self.error_at(
                    ParseErrorKind::UnexpectedToken {
                        expected: "a non-optional grouped type",
                        found: TokenKind::QuestionMark,
                    },
                    ast_span(self.previous_token().span),
                ));
            }
            grouped.span = Span { start, end };
            if optional {
                grouped.optional = true;
            }
            Ok(grouped)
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

    fn for_in_statement(&mut self) -> Result<Statement, ParseError> {
        let for_token = self.expect(TokenKind::For, "`for`")?;
        let name = self.expect_identifier("loop variable")?;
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
        let (error_name, _, _) = self.identifier("catch binding")?;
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
        while self.take(TokenKind::Case) {
            let (case_name, case_start, case_end) = if self.check(TokenKind::Identifier)
                && self.token_text(self.current_token().span) == "_"
            {
                let wildcard = self.advance();
                (None, wildcard.span.start, wildcard.span.end)
            } else {
                self.expect(TokenKind::Dot, "`.` before switch case")?;
                let (name, start, end) = self.identifier("switch case name")?;
                (Some(name), start, end)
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
                end = self
                    .expect(TokenKind::RightParen, "`)` after enum payload bindings")?
                    .span
                    .end;
            }
            let body = self.block()?;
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
            pattern,
            type_annotation,
            span: Span {
                start,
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

    fn expression(&mut self, minimum_binding_power: u8) -> Result<Expression, ParseError> {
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
    use ashe_ast::{
        BinaryOperator, BindingPattern, ExpressionKind, Statement, StringPart, TypeNameKind,
    };

    use super::{FrontendError, ParseErrorKind, parse};

    #[test]
    fn parses_file_level_type_aliases_for_composed_types() {
        let program = parse(
            "typealias UserId = Int typealias UserIds = Array<UserId>? typealias UserLabel = (String, UserId) fn main() {}",
        )
        .expect("type aliases should parse before other declarations");
        assert_eq!(program.type_aliases.len(), 3);
        assert_eq!(program.type_aliases[0].name, "UserId");
        let TypeNameKind::Named { name, arguments } = &program.type_aliases[1].type_name.kind
        else {
            panic!("expected a named generic alias target");
        };
        assert_eq!(name, "Array");
        assert!(program.type_aliases[1].type_name.optional);
        assert_eq!(arguments.len(), 1);
        assert!(matches!(
            program.type_aliases[2].type_name.kind,
            TypeNameKind::Tuple(_)
        ));
    }

    #[test]
    fn parses_throw_statements_with_enum_values() {
        let program = parse(
            "enum Failure { case invalid(Int) } fn work() throws Failure { throw Failure.invalid(4) } fn main() {}",
        )
        .expect("throw statement should parse");
        let Statement::Throw { value, span } = &program.functions[0].body.statements[0] else {
            panic!("expected throw statement");
        };
        assert!(span.start < span.end);
        assert_eq!(span.end, value.span.end);
    }

    #[test]
    fn parses_the_initial_program_shape() {
        let program = parse(
            "fn main() {\n    const language = \"Ashe\"\n    const version: Float64 = 0.1\n    print(\"Hello, \\(language)!\")\n    print(version)\n}",
        )
        .expect("sample program should parse");
        assert_eq!(program.functions.len(), 1);
        let main = &program.functions[0];
        assert_eq!(main.name, "main");
        assert_eq!(main.body.statements.len(), 4);
        let Statement::Binding(version) = &main.body.statements[1] else {
            panic!("expected version binding");
        };
        assert!(matches!(
            &version.type_annotation.as_ref().unwrap().kind,
            TypeNameKind::Named { name, .. } if name == "Float64"
        ));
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
    fn parses_mixed_external_and_positional_argument_labels() {
        let program = parse(
            "fn combine(first left: Int, _ middle: Int, last: Int) {} fn main() { combine(first: 1, 2, last: 3) }",
        )
        .expect("argument labels should parse");
        let parameters = &program.functions[0].parameters;
        assert_eq!(parameters[0].external_label.as_deref(), Some("first"));
        assert_eq!(parameters[1].external_label, None);
        assert_eq!(parameters[2].external_label, None);
        let Statement::Expression(call) = &program.functions[1].body.statements[0] else {
            panic!("expected a function call");
        };
        let ExpressionKind::LabeledCall { arguments, .. } = &call.kind else {
            panic!("expected labeled call syntax");
        };
        assert_eq!(
            arguments
                .iter()
                .map(|arg| arg.label.as_deref())
                .collect::<Vec<_>>(),
            [Some("first"), None, Some("last")]
        );
    }

    #[test]
    fn comparisons_bind_below_arithmetic() {
        let program = parse("fn main() { const result = 1 + 2 * 3 >= 7 }")
            .expect("comparison expression should parse");
        let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
            panic!("expected binding")
        };
        let ExpressionKind::Binary { left, operator, .. } = &binding.initializer.kind else {
            panic!("expected comparison")
        };
        assert_eq!(*operator, BinaryOperator::GreaterEqual);
        let ExpressionKind::Binary { operator, .. } = &left.kind else {
            panic!("expected addition on comparison left side")
        };
        assert_eq!(*operator, BinaryOperator::Add);
    }

    #[test]
    fn symbolic_and_word_logical_or_follow_boolean_precedence() {
        let program = parse(
            "fn main() { const result = first or second && !third == fourth + fifth * sixth }",
        )
        .expect("logical expression should parse");
        let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
            panic!("expected binding");
        };
        let ExpressionKind::Binary {
            operator: BinaryOperator::LogicalOr,
            right,
            ..
        } = &binding.initializer.kind
        else {
            panic!("OR should bind less tightly than AND");
        };
        let ExpressionKind::Binary {
            operator: BinaryOperator::LogicalAnd,
            right: and_right,
            ..
        } = &right.kind
        else {
            panic!("AND should bind more tightly than OR");
        };
        assert!(matches!(
            and_right.kind,
            ExpressionKind::Binary {
                operator: BinaryOperator::Equal,
                ..
            }
        ));
        let ExpressionKind::Binary { left, .. } = &and_right.kind else {
            panic!("expected equality after unary negation");
        };
        assert!(matches!(
            left.kind,
            ExpressionKind::Unary {
                operator: ashe_ast::UnaryOperator::Not,
                ..
            }
        ));
    }

    #[test]
    fn parses_typed_throwing_functions_try_and_do_catch() {
        let program = parse(
            "fn add(left: Int, right: Int) throws OverflowError -> Int { return try left + right } fn main() { do { const value = try add(1, 2) } catch error { print(error) } }",
        )
        .expect("typed error-handling syntax should parse");
        assert!(matches!(
            &program.functions[0].throws_type.as_ref().unwrap().kind,
            TypeNameKind::Named { name, .. } if name == "OverflowError"
        ));
        let Statement::Return {
            value: Some(value), ..
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected return expression");
        };
        assert!(matches!(value.kind, ExpressionKind::Try(_)));
        let Statement::DoCatch { error_name, .. } = &program.functions[1].body.statements[0] else {
            panic!("expected do/catch statement");
        };
        assert_eq!(error_name, "error");
    }

    #[test]
    fn parses_expression_bodied_functions() {
        let program = parse("fn triple(value: Int) = value * 3 fn main() { print(triple(4)) }")
            .expect("expression-bodied function should parse");
        let function = &program.functions[0];
        assert!(function.expression_body);
        assert!(function.return_type.is_none());
        let Statement::Return {
            value: Some(expression),
            ..
        } = &function.body.statements[0]
        else {
            panic!("expression body should lower to a return statement");
        };
        assert!(matches!(expression.kind, ExpressionKind::Binary { .. }));
    }

    #[test]
    fn parses_simple_variable_reassignment() {
        let program = parse("fn main() { var attempts = 0 attempts = attempts + 1 }")
            .expect("assignment should parse");
        let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
            panic!("expected assignment statement");
        };
        assert!(matches!(
            &assignment.target.kind,
            ExpressionKind::Identifier(name) if name == "attempts"
        ));
    }

    #[test]
    fn parses_try_array_element_assignment() {
        let program = parse("fn main() { var values = [1] try values[0] = 2 }")
            .expect("try array element assignment should parse");
        let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
            panic!("expected array element assignment");
        };
        assert!(assignment.is_try);
        assert!(matches!(
            assignment.target.kind,
            ExpressionKind::Subscript { .. }
        ));
    }

    #[test]
    fn parses_optional_types_coalescing_logical_or_and_control_flow() {
        let program = parse("fn main() { const label: String? = nil const name = label ?? \"guest\" const wordName = label otherwise \"guest\" const logical = true or false if const value = label { print(value) } else { while false { print(name) } } }").expect("new v0.1 syntax should parse");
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
        let Statement::Binding(word_coalesced) = &program.functions[0].body.statements[2] else {
            panic!("expected word-form coalescing binding");
        };
        assert!(matches!(
            word_coalesced.initializer.kind,
            ExpressionKind::NilCoalescing { .. }
        ));
        let Statement::Binding(logical) = &program.functions[0].body.statements[3] else {
            panic!("expected word-form logical OR binding");
        };
        assert!(matches!(
            logical.initializer.kind,
            ExpressionKind::Binary {
                operator: BinaryOperator::LogicalOr,
                ..
            }
        ));
        assert!(matches!(
            program.functions[0].body.statements[4],
            Statement::IfLet { .. }
        ));
    }

    #[test]
    fn optional_binding_uses_const_and_does_not_accept_let_alias() {
        parse("fn main() { const maybe: Int? = 1 if const value = maybe { print(value) } }")
            .expect("optional binding should use `if const`");
        assert!(
            parse("fn main() { const maybe: Int? = 1 if let value = maybe { print(value) } }")
                .is_err(),
            "`if let` is not a supported alias"
        );
    }

    #[test]
    fn coalescing_spellings_share_precedence_and_right_associativity() {
        let program = parse(
            "fn main() { const chained = first ?? second otherwise third const mixed = 1 + 2 otherwise 3 }",
        )
        .expect("both coalescing spellings should compose");
        let Statement::Binding(chained) = &program.functions[0].body.statements[0] else {
            panic!("expected chained coalescing binding");
        };
        let ExpressionKind::NilCoalescing { fallback, .. } = &chained.initializer.kind else {
            panic!("expected coalescing expression");
        };
        assert!(matches!(
            fallback.kind,
            ExpressionKind::NilCoalescing { .. }
        ));

        let Statement::Binding(mixed) = &program.functions[0].body.statements[1] else {
            panic!("expected mixed-precedence binding");
        };
        let ExpressionKind::NilCoalescing { optional, .. } = &mixed.initializer.kind else {
            panic!("expected coalescing expression");
        };
        assert!(matches!(optional.kind, ExpressionKind::Binary { .. }));
    }

    #[test]
    fn nil_coalescing_binds_less_tightly_than_logical_or() {
        let program = parse(
            "fn main() { const first = maybe ?? enabled or fallback const second = enabled or maybe otherwise fallback }",
        )
        .expect("coalescing and logical OR should compose");
        let Statement::Binding(first) = &program.functions[0].body.statements[0] else {
            panic!("expected first binding");
        };
        let ExpressionKind::NilCoalescing { fallback, .. } = &first.initializer.kind else {
            panic!("coalescing should be the outer expression");
        };
        assert!(matches!(
            fallback.kind,
            ExpressionKind::Binary {
                operator: BinaryOperator::LogicalOr,
                ..
            }
        ));

        let Statement::Binding(second) = &program.functions[0].body.statements[1] else {
            panic!("expected second binding");
        };
        let ExpressionKind::NilCoalescing { optional, .. } = &second.initializer.kind else {
            panic!("coalescing should be the outer expression");
        };
        assert!(matches!(
            optional.kind,
            ExpressionKind::Binary {
                operator: BinaryOperator::LogicalOr,
                ..
            }
        ));
    }

    #[test]
    fn parses_interpolated_strings_and_decodes_escapes() {
        let program = parse(r#"fn main() { print("Hello, \(uppercase("Ashe"))!\n") }"#)
            .expect("interpolation expression should parse");
        let Statement::Expression(call) = &program.functions[0].body.statements[0] else {
            panic!("expected print call");
        };
        let ExpressionKind::Call { arguments, .. } = &call.kind else {
            panic!("expected call expression");
        };
        let ExpressionKind::StringInterpolation(parts) = &arguments[0].kind else {
            panic!("expected interpolated string");
        };
        assert!(matches!(&parts[0], StringPart::Text(text) if text == "Hello, "));
        let StringPart::Interpolation(expression) = &parts[1] else {
            panic!("expected interpolation expression");
        };
        assert!(matches!(expression.kind, ExpressionKind::Call { .. }));
        assert!(matches!(&parts[2], StringPart::Text(text) if text == "!\n"));
    }

    #[test]
    fn parses_multiline_strings_and_preserves_content() {
        let program = parse("fn main() { print(\"\"\"first\n  second\\n\\(1)\"\"\") }")
            .expect("triple-quoted string should parse");
        let Statement::Expression(call) = &program.functions[0].body.statements[0] else {
            panic!("expected print call");
        };
        let ExpressionKind::Call { arguments, .. } = &call.kind else {
            panic!("expected call expression");
        };
        let ExpressionKind::StringInterpolation(parts) = &arguments[0].kind else {
            panic!("expected interpolation");
        };
        assert!(matches!(&parts[0], StringPart::Text(text) if text == "first\n  second\n"));
        assert!(matches!(parts[1], StringPart::Interpolation(_)));
    }

    #[test]
    fn parses_single_scalar_character_literals_and_escapes() {
        let program = parse(r"fn main() { print('ñ') print('\n') }")
            .expect("character literals should parse");
        let Statement::Expression(first) = &program.functions[0].body.statements[0] else {
            panic!("expected print expression");
        };
        let ExpressionKind::Call { arguments, .. } = &first.kind else {
            panic!("expected call");
        };
        assert!(matches!(
            arguments[0].kind,
            ExpressionKind::CharacterLiteral('ñ')
        ));

        let Statement::Expression(second) = &program.functions[0].body.statements[1] else {
            panic!("expected print expression");
        };
        let ExpressionKind::Call { arguments, .. } = &second.kind else {
            panic!("expected call");
        };
        assert!(matches!(
            arguments[0].kind,
            ExpressionKind::CharacterLiteral('\n')
        ));
    }

    #[test]
    fn rejects_character_literals_with_invalid_scalar_count_or_escape() {
        for source in [
            "fn main() { print('') }",
            "fn main() { print('ab') }",
            r"fn main() { print('\q') }",
        ] {
            assert!(matches!(
                parse(source),
                Err(FrontendError::Syntax(super::ParseError {
                    kind: ParseErrorKind::InvalidCharacterLiteral,
                    ..
                }))
            ));
        }
    }

    #[test]
    fn rejects_unknown_escapes_and_nested_interpolation() {
        let unknown =
            parse(r#"fn main() { print("bad\q") }"#).expect_err("unknown escape should fail");
        assert!(matches!(
            unknown,
            FrontendError::Syntax(super::ParseError {
                kind: ParseErrorKind::InvalidStringEscape('q'),
                ..
            })
        ));

        let nested = parse(r#"fn main() { print("\(wrap("nested \(value)"))") }"#)
            .expect_err("nested interpolation is unsupported");
        assert!(matches!(
            nested,
            FrontendError::Syntax(super::ParseError {
                kind: ParseErrorKind::NestedInterpolation,
                ..
            })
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

    #[test]
    fn parses_unconstrained_generic_function_parameters() {
        let program = parse(
            "fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn main() {}",
        )
        .expect("generic function syntax should parse");
        assert_eq!(program.functions[0].type_parameters[0].name, "T");
        assert_eq!(program.functions[1].type_parameters.len(), 2);
        assert_eq!(program.functions[1].type_parameters[0].name, "A");
        assert_eq!(program.functions[1].type_parameters[1].name, "B");
    }

    #[test]
    fn parses_empty_user_protocol_declarations() {
        let program =
            parse("protocol Sendable {} struct Message: Sendable { text: String } fn main() {}")
                .expect("empty protocol declaration should parse");
        assert_eq!(program.protocols.len(), 1);
        assert_eq!(program.protocols[0].name, "Sendable");
        assert_eq!(program.structs[0].conformances, ["Sendable"]);
    }

    #[test]
    fn parses_get_only_protocol_property_requirements() {
        let program = parse(
            "protocol Identifiable { var id: Int { get } } struct User: Identifiable { id: Int } fn main() {}",
        )
        .expect("get-only protocol property should parse");
        assert_eq!(program.protocols[0].properties.len(), 1);
        assert_eq!(program.protocols[0].properties[0].name, "id");

        assert!(parse("protocol Identifiable { var id: Int { get set } } fn main() {}").is_err());
    }

    #[test]
    fn parses_protocol_constrained_generic_parameters() {
        let program = parse(
            "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() {}",
        )
        .expect("protocol constraints should parse");
        assert_eq!(program.functions[0].type_parameters[0].name, "T");
        assert_eq!(
            program.functions[0].type_parameters[0].constraints,
            ["Equatable"]
        );
    }

    #[test]
    fn parses_composed_generic_protocol_constraints() {
        let program = parse(
            "protocol Marker {} fn equal<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right } fn main() {}",
        )
        .expect("composed protocol constraints should parse");
        assert_eq!(
            program.functions[0].type_parameters[0].constraints,
            ["Equatable", "Marker"]
        );
    }

    #[test]
    fn parses_explicit_builtin_protocol_conformances() {
        let program = parse(
            "struct Point: Equatable { x: Int } enum Direction: Equatable { case north case south } fn main() {}",
        )
        .expect("explicit protocol conformances should parse");
        assert_eq!(program.structs[0].conformances, ["Equatable"]);
        assert_eq!(program.enums[0].conformances, ["Equatable"]);
    }

    #[test]
    fn parses_generic_array_types_literals_members_and_subscripts() {
        let program = parse(
            "fn main() { const values: Array<Int> = [1, 2] print(values.count) print(values[0]) }",
        )
        .expect("array syntax should parse");
        assert_eq!(program.functions[0].body.statements.len(), 3);
        let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
            panic!("expected array binding")
        };
        let ty = binding.type_annotation.as_ref().expect("annotated type");
        let TypeNameKind::Named { name, arguments } = &ty.kind else {
            panic!("expected named generic type")
        };
        assert_eq!(name, "Array");
        assert_eq!(arguments.len(), 1);
        assert!(matches!(
            &arguments[0].kind,
            TypeNameKind::Named { name, .. } if name == "Int"
        ));
        assert!(matches!(
            binding.initializer.kind,
            ExpressionKind::ArrayLiteral(_)
        ));
        let Statement::Expression(call) = &program.functions[0].body.statements[2] else {
            panic!("expected print call")
        };
        let ExpressionKind::Call { arguments, .. } = &call.kind else {
            panic!("expected call")
        };
        assert!(matches!(
            arguments[0].kind,
            ExpressionKind::Subscript { .. }
        ));
    }

    #[test]
    fn parses_nested_tuple_binding_patterns_and_annotations() {
        let program =
            parse("fn main() { const (status, (payload, code)): (Int, (String, Int)) = result }")
                .expect("nested tuple binding should parse");
        let Statement::Binding(binding) = &program.functions[0].body.statements[0] else {
            panic!("expected binding");
        };
        let BindingPattern::Tuple { elements, .. } = &binding.pattern else {
            panic!("expected a tuple binding pattern");
        };
        assert_eq!(elements.len(), 2);
        assert!(matches!(
            &elements[1],
            BindingPattern::Tuple { elements, .. }
                if elements.len() == 2
                    && matches!(&elements[0], BindingPattern::Name { name, .. } if name == "payload")
        ));
        assert!(binding.type_annotation.is_some());
    }

    #[test]
    fn parses_positional_tuple_types_literals_and_member_access() {
        let program = parse(
            "fn echo(pair: (Int, String)) -> (Int, String) { return pair } fn main() { const pair: (Int, String) = (42, \"Ashe\",) print(pair.0) print(pair.1) }",
        )
        .expect("tuple syntax should parse");
        let function = &program.functions[0];
        assert!(matches!(
            &function.parameters[0].type_name.kind,
            TypeNameKind::Tuple(elements) if elements.len() == 2
        ));
        let Statement::Binding(binding) = &program.functions[1].body.statements[0] else {
            panic!("expected tuple binding")
        };
        assert!(matches!(
            binding.initializer.kind,
            ExpressionKind::TupleLiteral(_)
        ));
        for statement in &program.functions[1].body.statements[1..] {
            let Statement::Expression(call) = statement else {
                panic!("expected print call")
            };
            let ExpressionKind::Call { arguments, .. } = &call.kind else {
                panic!("expected call expression")
            };
            assert!(matches!(
                arguments[0].kind,
                ExpressionKind::MemberAccess { ref member, .. } if member == "0" || member == "1"
            ));
        }
    }

    #[test]
    fn parses_stored_struct_fields_named_initializers_and_access() {
        let program = parse(
            "struct Point { x: Int, y: Int, } fn main() { var point = Point(y: 2, x: 1) point.x = 3 print(point.x) }",
        )
        .expect("struct syntax should parse");
        assert_eq!(program.structs.len(), 1);
        assert_eq!(program.structs[0].name, "Point");
        assert_eq!(program.structs[0].fields.len(), 2);
        let Statement::Binding(point) = &program.functions[0].body.statements[0] else {
            panic!("expected struct value binding");
        };
        let ExpressionKind::StructLiteral { name, fields } = &point.initializer.kind else {
            panic!("expected named struct initializer");
        };
        assert_eq!(name, "Point");
        assert_eq!(
            fields
                .iter()
                .map(|field| field.name.as_str())
                .collect::<Vec<_>>(),
            ["y", "x"]
        );
        let Statement::Assignment(assignment) = &program.functions[0].body.statements[1] else {
            panic!("expected field assignment");
        };
        assert!(matches!(
            &assignment.target.kind,
            ExpressionKind::MemberAccess { .. }
        ));
        let Statement::Expression(print) = &program.functions[0].body.statements[2] else {
            panic!("expected member access expression");
        };
        let ExpressionKind::Call { arguments, .. } = &print.kind else {
            panic!("expected print call");
        };
        assert!(matches!(
            arguments[0].kind,
            ExpressionKind::MemberAccess { .. }
        ));
    }

    #[test]
    fn parses_half_open_and_inclusive_range_loops() {
        let program = parse(
            "fn main() { for index in 0..<3 { print(index) } for index in 3...5 { print(index) } }",
        )
        .expect("range loops should parse");
        let Statement::ForInRange {
            name,
            start,
            end,
            inclusive,
            ..
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected half-open range loop")
        };
        assert_eq!(name, "index");
        assert!(matches!(start.kind, ExpressionKind::IntegerLiteral(ref value) if value == "0"));
        assert!(matches!(end.kind, ExpressionKind::IntegerLiteral(ref value) if value == "3"));
        assert!(!inclusive);
        let Statement::ForInRange { inclusive, .. } = &program.functions[0].body.statements[1]
        else {
            panic!("expected inclusive range loop")
        };
        assert!(inclusive);
    }

    #[test]
    fn parses_array_iteration_alongside_range_loops() {
        let program = parse(
            "fn main() { for value in values { print(value) } for index in 0..<2 { print(index) } }",
        )
        .expect("collection and range loops should parse");
        let Statement::ForInCollection {
            name, collection, ..
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected array iteration")
        };
        assert_eq!(name, "value");
        assert!(
            matches!(collection.kind, ExpressionKind::Identifier(ref value) if value == "values")
        );
        assert!(matches!(
            program.functions[0].body.statements[1],
            Statement::ForInRange { .. }
        ));
    }

    #[test]
    fn parses_break_and_continue_statements() {
        let program = parse("fn main() { while true { continue } for i in 0..<2 { break } }")
            .expect("loop control statements should parse");
        let Statement::While { body, .. } = &program.functions[0].body.statements[0] else {
            panic!("expected while loop");
        };
        assert!(matches!(body.statements[0], Statement::Continue { .. }));
        let Statement::ForInRange { body, .. } = &program.functions[0].body.statements[1] else {
            panic!("expected range loop");
        };
        assert!(matches!(body.statements[0], Statement::Break { .. }));
    }

    #[test]
    fn parses_do_while_separately_from_do_catch() {
        let program = parse(
            "fn main() { do { continue } while true do { print(1) } catch error { print(error) } }",
        )
        .expect("both do-while and do-catch should parse");
        assert!(matches!(
            program.functions[0].body.statements[0],
            Statement::DoWhile { .. }
        ));
        assert!(matches!(
            program.functions[0].body.statements[1],
            Statement::DoCatch { .. }
        ));
    }

    #[test]
    fn parses_payload_free_enums_and_exhaustive_switch_branches() {
        let program = parse("enum Direction { case north case south } fn main() { const direction = Direction.north switch direction { case .north { print(1) } case .south { print(2) } } }")
            .expect("enum and switch syntax should parse");
        assert_eq!(program.enums[0].name, "Direction");
        assert_eq!(
            program.enums[0]
                .cases
                .iter()
                .map(|case| case.name.as_str())
                .collect::<Vec<_>>(),
            ["north", "south"]
        );
        let Statement::Switch { value, cases, .. } = &program.functions[0].body.statements[1]
        else {
            panic!("expected switch statement");
        };
        assert!(matches!(value.kind, ExpressionKind::Identifier(ref name) if name == "direction"));
        assert_eq!(
            cases
                .iter()
                .map(|case| case.case_name.as_deref())
                .collect::<Vec<_>>(),
            [Some("north"), Some("south")]
        );
    }

    #[test]
    fn parses_associated_enum_values_and_case_bindings() {
        let program = parse(
            "enum Outcome { case success(String,) case failure(Int) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case .failure(code) { print(code) } } }",
        )
        .expect("associated enum payloads should parse");
        assert_eq!(program.enums[0].cases[0].payload_types.len(), 1);
        assert_eq!(program.enums[0].cases[1].payload_types.len(), 1);
        let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
            panic!("expected switch statement");
        };
        assert!(matches!(
            &cases[0].payload_bindings[0],
            BindingPattern::Name { name, .. } if name == "value"
        ));
        assert!(matches!(
            &cases[1].payload_bindings[0],
            BindingPattern::Name { name, .. } if name == "code"
        ));
    }

    #[test]
    fn parses_provisional_wildcard_switch_branch() {
        let program = parse(
            "enum Outcome { case success(String) case failure(Int) } fn main() { const result = Outcome.success(\"ok\") switch result { case .success(value) { print(value) } case _ { print(\"other\") } } }",
        )
        .expect("wildcard switch branch should parse");
        let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
            panic!("expected switch statement");
        };
        assert_eq!(cases[0].case_name.as_deref(), Some("success"));
        assert_eq!(cases[1].case_name, None);
        assert!(cases[1].payload_bindings.is_empty());
    }

    #[test]
    fn parses_discarded_enum_payloads() {
        let program = parse(
            "enum Response { case value(String, Int) } fn main() { const result = Response.value(\"ok\", 201) switch result { case .value(_, status) { print(status) } } }",
        )
        .expect("discarded enum payload should parse");
        let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
            panic!("expected switch statement");
        };
        assert!(matches!(
            cases[0].payload_bindings[0],
            BindingPattern::Discard { .. }
        ));
        assert!(matches!(
            &cases[0].payload_bindings[1],
            BindingPattern::Name { name, .. } if name == "status"
        ));
    }

    #[test]
    fn parses_nested_tuple_patterns_in_enum_payloads() {
        let program = parse(
            "enum Event { case record((String, (Int, Bool))) case empty } fn main() { const event = Event.record((\"item\", (3, true))) switch event { case .record((name, (count, _))) { print(name) print(count) } case .empty {} } }",
        )
        .expect("nested tuple payload patterns should parse");
        let Statement::Switch { cases, .. } = &program.functions[0].body.statements[1] else {
            panic!("expected switch statement");
        };
        let BindingPattern::Tuple { elements, .. } = &cases[0].payload_bindings[0] else {
            panic!("expected outer tuple pattern");
        };
        assert!(matches!(
            &elements[0],
            BindingPattern::Name { name, .. } if name == "name"
        ));
        let BindingPattern::Tuple { elements, .. } = &elements[1] else {
            panic!("expected nested tuple pattern");
        };
        assert!(matches!(
            &elements[0],
            BindingPattern::Name { name, .. } if name == "count"
        ));
        assert!(matches!(elements[1], BindingPattern::Discard { .. }));
    }

    #[test]
    fn rejects_empty_enums_and_switches() {
        assert!(parse("enum Empty {} fn main() {}").is_err());
        assert!(parse("fn main() { switch value {} }").is_err());
    }
}
