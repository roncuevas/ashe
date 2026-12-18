use ashe_lexer::{Token, TokenKind, lex};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub path: String,
    pub span: ashe_lexer::Span,
    pub path_span: ashe_lexer::Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub dependencies: Vec<Dependency>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManifestError {
    pub span: ashe_lexer::Span,
    pub message: String,
}

pub fn parse_manifest(source: &str) -> Result<Manifest, Vec<ManifestError>> {
    let tokens = lex(source).map_err(|errors| {
        errors
            .into_iter()
            .map(|error| ManifestError {
                span: error.span,
                message: format!("invalid manifest token: {:?}", error.kind),
            })
            .collect::<Vec<_>>()
    })?;
    Parser {
        source,
        tokens: &tokens,
        position: 0,
    }
    .parse()
}

struct Parser<'source, 'tokens> {
    source: &'source str,
    tokens: &'tokens [Token],
    position: usize,
}

impl Parser<'_, '_> {
    fn parse(mut self) -> Result<Manifest, Vec<ManifestError>> {
        let start = self.expect(TokenKind::Package, "expected `package`")?;
        let (name, _) = self.string("package name")?;
        if !valid_identifier(&name) {
            return Err(self.error(
                start.span,
                "package name must be a portable Ashe identifier",
            ));
        }
        self.expect(TokenKind::LeftBrace, "expected `{` after package name")?;
        self.expect_identifier("version")?;
        let (version, _) = self.string("package version")?;
        if version.is_empty() || version.chars().any(char::is_control) {
            return Err(self.error(
                self.previous().span,
                "package version must be non-empty and contain no control characters",
            ));
        }

        let mut dependencies = Vec::new();
        if self.peek_identifier("dependencies") {
            self.advance();
            self.expect(TokenKind::LeftBrace, "expected `{` after `dependencies`")?;
            while !self.check(TokenKind::RightBrace) {
                self.expect(TokenKind::Package, "expected `package` dependency")?;
                let (dependency_name, name_span) = self.string("dependency package name")?;
                if !valid_identifier(&dependency_name) {
                    return Err(self.error(
                        name_span,
                        "dependency name must be a portable Ashe identifier",
                    ));
                }
                self.expect_identifier("path")?;
                let (path, path_span) = self.string("dependency path")?;
                if path.is_empty() {
                    return Err(self.error(path_span, "dependency path cannot be empty"));
                }
                if path.chars().any(char::is_control) {
                    return Err(self.error(
                        path_span,
                        "dependency path cannot contain control characters",
                    ));
                }
                if let Some(previous) = dependencies
                    .iter()
                    .find(|item: &&Dependency| item.name == dependency_name)
                {
                    return Err(self.error(
                        name_span,
                        format!("dependency `{dependency_name}` is declared more than once (first at byte {})", previous.span.start),
                    ));
                }
                dependencies.push(Dependency {
                    name: dependency_name,
                    path,
                    span: name_span,
                    path_span,
                });
            }
            self.advance();
        }
        self.expect(
            TokenKind::RightBrace,
            "expected `}` after package declaration",
        )?;
        self.expect(
            TokenKind::Eof,
            "unexpected content after package declaration",
        )?;
        Ok(Manifest {
            name,
            version,
            dependencies,
        })
    }

    fn expect_identifier(&mut self, expected: &str) -> Result<Token, Vec<ManifestError>> {
        let token = self.current();
        if token.kind == TokenKind::Identifier && self.text(token) == expected {
            self.advance();
            Ok(token)
        } else {
            Err(self.error(token.span, format!("expected `{expected}`")))
        }
    }

    fn string(
        &mut self,
        description: &str,
    ) -> Result<(String, ashe_lexer::Span), Vec<ManifestError>> {
        let token = self.current();
        if token.kind != TokenKind::StringLiteral {
            return Err(self.error(token.span, format!("expected quoted {description}")));
        }
        let raw = self.text(token);
        let decoded = decode_string(raw).map_err(|(offset, message)| {
            vec![ManifestError {
                span: ashe_lexer::Span {
                    start: token.span.start + offset,
                    end: (token.span.start + offset + 1).min(token.span.end),
                },
                message,
            }]
        })?;
        self.advance();
        Ok((decoded, token.span))
    }

    fn expect(&mut self, kind: TokenKind, message: &str) -> Result<Token, Vec<ManifestError>> {
        let token = self.current();
        if token.kind == kind {
            self.advance();
            Ok(token)
        } else {
            Err(self.error(token.span, message))
        }
    }

    fn peek_identifier(&self, text: &str) -> bool {
        let token = self.current();
        token.kind == TokenKind::Identifier && self.text(token) == text
    }

    fn check(&self, kind: TokenKind) -> bool {
        self.current().kind == kind
    }

    fn current(&self) -> Token {
        self.tokens[self.position]
    }

    fn previous(&self) -> Token {
        self.tokens[self.position - 1]
    }

    fn advance(&mut self) -> Token {
        let token = self.current();
        self.position += 1;
        token
    }

    fn text(&self, token: Token) -> &str {
        &self.source[token.span.start..token.span.end]
    }

    fn error(&self, span: ashe_lexer::Span, message: impl Into<String>) -> Vec<ManifestError> {
        vec![ManifestError {
            span,
            message: message.into(),
        }]
    }
}

fn valid_identifier(name: &str) -> bool {
    let Ok(tokens) = lex(name) else {
        return false;
    };
    tokens.len() == 2
        && tokens[0].kind == TokenKind::Identifier
        && tokens[0].span.start == 0
        && tokens[0].span.end == name.len()
        && tokens[1].kind == TokenKind::Eof
}

fn decode_string(raw: &str) -> Result<String, (usize, String)> {
    if raw.len() < 2 || !raw.starts_with('"') || !raw.ends_with('"') || raw.starts_with("\"\"\"") {
        return Err((
            0,
            "manifest values must use single-line quoted strings".into(),
        ));
    }
    let content = &raw[1..raw.len() - 1];
    let mut output = String::with_capacity(content.len());
    let mut characters = content.char_indices();
    while let Some((offset, character)) = characters.next() {
        if character != '\\' {
            if character.is_control() {
                return Err((
                    offset + 1,
                    "literal control characters are not allowed in manifest strings".into(),
                ));
            }
            output.push(character);
            continue;
        }
        let Some((_, escaped)) = characters.next() else {
            return Err((offset + 1, "unterminated escape in manifest string".into()));
        };
        match escaped {
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            '\\' => output.push('\\'),
            '"' => output.push('"'),
            '(' => {
                return Err((
                    offset + 1,
                    "string interpolation is not allowed in a manifest".into(),
                ));
            }
            other => return Err((offset + 1, format!("unknown string escape `\\{other}`"))),
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_native_manifest_and_local_dependencies() {
        let parsed = parse_manifest(
            r#"package "Demo" {
    version "0.1.0"
    dependencies {
        package "Shared" path "../Shared"
    }
}"#,
        )
        .expect("valid manifest");
        assert_eq!(parsed.name, "Demo");
        assert_eq!(parsed.version, "0.1.0");
        assert_eq!(parsed.dependencies[0].name, "Shared");
        assert_eq!(parsed.dependencies[0].path, "../Shared");
    }

    #[test]
    fn rejects_executable_or_duplicate_manifest_content() {
        let unknown = parse_manifest("package \"Demo\" { version \"1\" fn main() {} }")
            .expect_err("manifest is declarative");
        assert!(unknown[0].message.contains("expected `}`"));

        let duplicate = parse_manifest(
            "package \"Demo\" { version \"1\" dependencies { package \"Lib\" path \"../a\" package \"Lib\" path \"../b\" } }",
        )
        .expect_err("duplicate names are rejected");
        assert!(duplicate[0].message.contains("more than once"));
        assert!(parse_manifest("package \"if\" { version \"1\" }").is_err());
    }

    #[test]
    fn decodes_ashe_escapes_and_rejects_interpolation_or_unknown_escapes() {
        let parsed = parse_manifest(r#"package "Demo" { version "quote\"backslash\\end" }"#)
            .expect("escaped quote and backslash are supported");
        assert_eq!(parsed.version, "quote\"backslash\\end");
        assert!(parse_manifest(r#"package "Demo" { version "line\nend" }"#).is_err());
        assert!(parse_manifest(r#"package "Demo" { version "\(name)" }"#).is_err());
        assert!(parse_manifest(r#"package "Demo" { version "\q" }"#).is_err());
    }
}
