use ashe_ast::*;
use ashe_lexer::TokenKind;

use super::{NameRole, ParseError, ParseErrorKind, Parser, ast_span};

impl Parser<'_, '_> {
    pub(super) fn foreign_block(&mut self) -> Result<ashe_ast::ForeignBlockDecl, ParseError> {
        let start = self.expect(TokenKind::Foreign, "`foreign`")?.span.start;
        let (abi, _) = self.plain_string_literal("foreign ABI")?;
        let (from, from_start, from_end) = self.identifier("`from` after foreign ABI")?;
        if from != "from" {
            return Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected: "`from` after foreign ABI",
                    found: TokenKind::Identifier,
                },
                Span {
                    start: from_start,
                    end: from_end,
                },
            ));
        }
        let (library, _) = self.plain_string_literal("foreign library name")?;
        self.expect(
            TokenKind::LeftBrace,
            "`{` before foreign function declarations",
        )?;
        let mut functions = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.check(TokenKind::Eof) {
            let async_span = self.take(TokenKind::Async).then(|| {
                let token = self.tokens[self.current - 1];
                Span {
                    start: token.span.start,
                    end: token.span.end,
                }
            });
            functions.push(self.function_signature(async_span)?);
        }
        let end = self
            .expect(TokenKind::RightBrace, "`}` after foreign declarations")?
            .span
            .end;
        Ok(ashe_ast::ForeignBlockDecl {
            abi,
            library,
            functions,
            span: Span { start, end },
        })
    }

    pub(super) fn export_attribute(&mut self) -> Result<ashe_ast::ExportAttribute, ParseError> {
        let start = self
            .expect(TokenKind::At, "`@` before export annotation")?
            .span
            .start;
        let (name, name_start, name_end) = self.identifier("`export` annotation")?;
        if name != "export" {
            return Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected: "`@export` annotation",
                    found: TokenKind::Identifier,
                },
                Span {
                    start: name_start,
                    end: name_end,
                },
            ));
        }
        self.expect(TokenKind::LeftParen, "`(` after `@export`")?;
        let (abi_label, _, _) = self.identifier("`abi` argument")?;
        if abi_label != "abi" {
            return Err(self.unexpected("`abi` argument"));
        }
        self.expect(TokenKind::Colon, "`:` after `abi`")?;
        let (abi, _) = self.plain_string_literal("export ABI")?;
        self.expect(TokenKind::Comma, "`,` between export arguments")?;
        let (name_label, _, _) = self.identifier("`name` argument")?;
        if name_label != "name" {
            return Err(self.unexpected("`name` argument"));
        }
        self.expect(TokenKind::Colon, "`:` after `name`")?;
        let (symbol, _) = self.plain_string_literal("export symbol name")?;
        let end = self
            .expect(TokenKind::RightParen, "`)` after `@export` arguments")?
            .span
            .end;
        Ok(ashe_ast::ExportAttribute {
            abi,
            name: symbol,
            span: Span { start, end },
        })
    }

    fn plain_string_literal(
        &mut self,
        expected: &'static str,
    ) -> Result<(String, Span), ParseError> {
        if !self.check(TokenKind::StringLiteral) {
            return Err(self.unexpected(expected));
        }
        let expression = self.string_literal()?;
        match expression.kind {
            ashe_ast::ExpressionKind::StringLiteral(value) => Ok((value, expression.span)),
            _ => Err(self.error_at(
                ParseErrorKind::UnexpectedToken {
                    expected,
                    found: TokenKind::StringLiteral,
                },
                expression.span,
            )),
        }
    }

    pub(super) fn import_declaration(&mut self) -> Result<ImportDecl, ParseError> {
        let start = self.expect(TokenKind::Import, "`import`")?.span.start;
        let mut path = vec![self.name(NameRole::Path, "module path")?.0];
        while self.take(TokenKind::Dot) {
            path.push(
                self.name(NameRole::Path, "module path component after `.`")?
                    .0,
            );
        }
        let end = self.previous_token().span.end;
        Ok(ImportDecl {
            path,
            span: Span { start, end },
        })
    }

    pub(super) fn type_alias_declaration(
        &mut self,
        visibility: Visibility,
    ) -> Result<TypeAliasDecl, ParseError> {
        let start = self.expect(TokenKind::TypeAlias, "`typealias`")?.span.start;
        let (name, _, _) = self.name(NameRole::Declaration, "type alias name")?;
        self.expect(TokenKind::Equal, "`=` after type alias name")?;
        let type_name = self.type_name()?;
        Ok(TypeAliasDecl {
            name,
            span: Span {
                start,
                end: type_name.span.end,
            },
            type_name,
            visibility,
        })
    }

    pub(super) fn protocol_declaration(
        &mut self,
        visibility: Visibility,
    ) -> Result<ProtocolDecl, ParseError> {
        let start = self.expect(TokenKind::Protocol, "`protocol`")?.span.start;
        let (name, _, _) = self.name(NameRole::Declaration, "protocol name")?;
        self.expect(TokenKind::LeftBrace, "`{` after protocol name")?;
        let mut properties = Vec::new();
        while !self.check(TokenKind::RightBrace) {
            let property_start = self
                .expect(TokenKind::Var, "`var` property requirement")?
                .span
                .start;
            let (property_name, _, _) =
                self.name(NameRole::Declaration, "property requirement name")?;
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
            visibility,
            span: Span { start, end },
        })
    }

    pub(super) fn struct_declaration(
        &mut self,
        visibility: Visibility,
    ) -> Result<StructDecl, ParseError> {
        let start = self.expect(TokenKind::Struct, "`struct`")?.span.start;
        let (name, _, _) = self.name(NameRole::Declaration, "struct name")?;
        let type_parameters = self.generic_type_parameters()?;
        let conformances = self.type_conformances()?;
        self.expect(TokenKind::LeftBrace, "`{` after struct name")?;
        let mut fields = Vec::new();
        while !self.check(TokenKind::RightBrace) {
            let (field_name, field_start, _) =
                self.name(NameRole::Declaration, "stored field name")?;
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
        self.note_list_end(TokenKind::RightBrace);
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
            type_parameters,
            conformances,
            fields,
            visibility,
            span: Span { start, end },
        })
    }

    pub(super) fn enum_declaration(
        &mut self,
        visibility: Visibility,
    ) -> Result<EnumDecl, ParseError> {
        let start = self.expect(TokenKind::Enum, "`enum`")?.span.start;
        let (name, _, _) = self.name(NameRole::Declaration, "enum name")?;
        let type_parameters = self.generic_type_parameters()?;
        let conformances = self.type_conformances()?;
        self.expect(TokenKind::LeftBrace, "`{` after enum name")?;
        let mut cases = Vec::new();
        while self.check(TokenKind::Case) {
            let keyword_start = self.current_token().span.start;
            self.advance();
            let (case_name, case_start, case_end) =
                self.name(NameRole::Declaration, "enum case name")?;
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
                self.note_list_end(TokenKind::RightParen);
                end = self
                    .expect(TokenKind::RightParen, "`)` after enum payload types")?
                    .span
                    .end;
            }
            self.note_extent(
                Span {
                    start: case_start,
                    end,
                },
                keyword_start,
                end,
            );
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
            type_parameters,
            conformances,
            cases,
            visibility,
            span: Span { start, end },
        })
    }

    fn type_conformances(&mut self) -> Result<Vec<String>, ParseError> {
        let mut conformances = Vec::new();
        if self.take(TokenKind::Colon) {
            loop {
                conformances.push(self.name(NameRole::Conformance, "protocol name")?.0);
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
        }
        Ok(conformances)
    }

    pub(super) fn function(
        &mut self,
        visibility: Visibility,
        async_span: Option<Span>,
        export: Option<ashe_ast::ExportAttribute>,
    ) -> Result<FunctionDecl, ParseError> {
        let signature = self.function_signature(async_span)?;
        let start = signature.span.start;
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
            name: signature.name,
            export,
            visibility,
            async_span: signature.async_span,
            type_parameters: signature.type_parameters,
            parameters: signature.parameters,
            return_type: signature.return_type,
            expression_body,
            throws_type: signature.throws_type,
            span: Span {
                start,
                end: body.span.end,
            },
            body,
        })
    }

    /// Parses an optional `<T, U: A & B>` list after a declaration name.
    /// Shared by functions, structs and enums; an absent list is empty.
    pub(super) fn generic_type_parameters(
        &mut self,
    ) -> Result<Vec<ashe_ast::TypeParameter>, ParseError> {
        let mut type_parameters = Vec::new();
        if self.take(TokenKind::Less) {
            self.note_generic_angle(self.previous_token().span.start);
            loop {
                let (name, start, end) =
                    self.name(NameRole::Declaration, "generic type parameter")?;
                let constraints = if self.take(TokenKind::Colon) {
                    let mut constraints =
                        vec![self.name(NameRole::Constraint, "protocol constraint")?.0];
                    while self.take(TokenKind::Ampersand) {
                        constraints.push(
                            self.name(NameRole::Constraint, "protocol constraint after `&`")?
                                .0,
                        );
                    }
                    constraints
                } else {
                    Vec::new()
                };
                // The constraints follow the parameter's span.
                self.note_extent(Span { start, end }, start, self.previous_token().span.end);
                type_parameters.push(ashe_ast::TypeParameter {
                    name,
                    constraints,
                    span: Span { start, end },
                });
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
            self.expect_generic_close("`>` after generic type parameters")?;
        }
        Ok(type_parameters)
    }

    fn function_signature(
        &mut self,
        async_span: Option<Span>,
    ) -> Result<ashe_ast::ForeignFunctionDecl, ParseError> {
        let function_start = self.expect(TokenKind::Fn, "`fn`")?.span.start;
        let start = async_span.map_or(function_start, |span| span.start);
        let name = self.name(NameRole::Declaration, "function name")?.0;
        let type_parameters = self.generic_type_parameters()?;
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
        self.note_list_end(TokenKind::RightParen);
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
        let end = self.previous_token().span.end;
        Ok(ashe_ast::ForeignFunctionDecl {
            symbol: name.clone(),
            name,
            async_span,
            type_parameters,
            parameters,
            return_type,
            throws_type,
            span: Span { start, end },
        })
    }

    fn parameter(&mut self) -> Result<Parameter, ParseError> {
        let (first_name, start, first_end) = self.identifier("parameter name")?;
        let (external_label, name, end) = if self.check(TokenKind::Identifier) {
            let (name, _, end) = self.name(NameRole::Parameter, "internal parameter name")?;
            if first_name != "_" {
                self.note_name(NameRole::Label, start, first_end);
            }
            let label = (first_name != "_").then_some(first_name);
            (label, name, end)
        } else {
            self.note_name(NameRole::Parameter, start, first_end);
            (None, first_name, first_end)
        };
        self.expect(TokenKind::Colon, "`:` after parameter name")?;
        let ownership = if self.current_text() == "borrow" {
            self.advance();
            if self.current_text() == "mutable" {
                self.advance();
                ashe_ast::ParameterOwnership::BorrowMutable
            } else {
                ashe_ast::ParameterOwnership::Borrow
            }
        } else if self.current_text() == "own" {
            self.advance();
            ashe_ast::ParameterOwnership::Own
        } else if self.current_text() == "copy" {
            self.advance();
            ashe_ast::ParameterOwnership::Copy
        } else {
            ashe_ast::ParameterOwnership::Borrow
        };
        let type_name = self.type_name()?;
        Ok(Parameter {
            external_label,
            name,
            ownership,
            span: Span {
                start,
                end: type_name.span.end.max(end),
            },
            type_name,
        })
    }

    pub(super) fn type_name(&mut self) -> Result<TypeName, ParseError> {
        if self.check(TokenKind::LeftParen) {
            return self.tuple_type_name();
        }
        let (name, start, mut end) = self.name(NameRole::Reference, "type name")?;
        let mut arguments = Vec::new();
        if self.take(TokenKind::Less) {
            self.note_generic_angle(self.previous_token().span.start);
            loop {
                arguments.push(self.type_name()?);
                if !self.take(TokenKind::Comma) {
                    break;
                }
            }
            end = self
                .expect_generic_close("`>` after generic arguments")?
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
        if is_tuple {
            self.note_list_end(TokenKind::RightParen);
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
            self.note_parentheses(grouped.span);
            if optional {
                grouped.optional = true;
            }
            Ok(grouped)
        }
    }
}
