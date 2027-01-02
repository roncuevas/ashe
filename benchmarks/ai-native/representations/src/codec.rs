//! The contract of an agent representation (AI-5.2c): [`encode`], [`decode`]
//! to Ashe tokens with their places, and [`check_agent`]. The grammar is
//! [`crate::g1c`]; the syntax and the meaning are the compiler's.

use std::collections::HashSet;
use std::fmt;

use ashe_ast::Program;
use ashe_lexer::{PieceKind, TokenKind, lex_lossless};
use ashe_parser::FrontendError;

use crate::g1c::{Next, State, reserved, spelling};
use crate::layout::Text;
use crate::source::{Source, optional_comma, starts_a_line};
use crate::{Refusal, check, edit};

/// An error of agent text, at its place in that text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    /// The rule of the form that failed (`lexical`, `escape`, `separator`),
    /// `parse`, `limit`, or the step of `ashe check`: `analyze`, `lower`, `emit`.
    pub stage: &'static str,
    pub line: usize,
    /// In characters, from 1.
    pub column: usize,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            stage,
            line,
            column,
            message,
        } = self;
        write!(formatter, "{line}:{column}: {stage}: {message}")
    }
}

/// Agent text as Ashe. Only tokens are replaced, so both have the same lines.
#[derive(Debug)]
pub struct Decoded {
    pub source: String,
    /// Where each piece of `source` starts, where it came from, and how much of
    /// it is the same text there.
    map: Vec<(usize, usize, usize)>,
    /// Where the agent text ends.
    end: usize,
}

impl Decoded {
    /// The offset in the agent text of `offset` of [`Self::source`]: the same
    /// place inside what both write alike, such as a string, a comment or the
    /// space between tokens; past it, its end; and in a token written otherwise,
    /// the start of the token. The end of one text is the end of the other.
    pub fn agent_offset(&self, offset: usize) -> usize {
        if offset >= self.source.len() {
            return self.end;
        }
        let at = self.map.partition_point(|&(start, ..)| start <= offset);
        at.checked_sub(1).map_or(0, |at| {
            let (start, from, same) = self.map[at];
            from + (offset - start).min(same)
        })
    }
}

fn place(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let line = before.matches('\n').count() + 1;
    (line, before[start..].chars().count() + 1)
}

fn diagnostic(stage: &'static str, text: &str, offset: usize, message: &str) -> Diagnostic {
    let (line, column) = place(text, offset);
    Diagnostic {
        stage,
        line,
        column,
        message: message.into(),
    }
}

/// The offset of `line` and `column` of `text`.
fn offset_of(text: &str, line: usize, column: usize) -> usize {
    let start: usize = text
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(str::len)
        .sum();
    text[start..]
        .char_indices()
        .nth(column.saturating_sub(1))
        .map_or(text.len(), |(at, _)| start + at)
}

/// The kind the lexer gives `word`, or `None` for what only the form writes.
fn lexed(word: &str) -> Option<TokenKind> {
    match lex_lossless(word).pieces() {
        [piece] => match piece.kind {
            PieceKind::Token(kind) => Some(kind),
            _ => None,
        },
        _ => None,
    }
}

/// How Ashe writes the tokens the form writes otherwise.
fn ashe(kind: TokenKind) -> Option<&'static str> {
    use TokenKind::*;
    match kind {
        Fn => Some("fn"),
        Enum => Some("enum"),
        Throws => Some("throws"),
        Arrow => Some("->"),
        If => Some("if"),
        Throw => Some("throw"),
        Return => Some("return"),
        Do => Some("do"),
        Const => Some("const"),
        Try => Some("try"),
        Catch => Some("catch"),
        Case => Some("case"),
        Greater => Some(">"),
        Equal => Some("="),
        _ => None,
    }
}

struct Output {
    source: String,
    map: Vec<(usize, usize, usize)>,
    /// How many tokens have been written.
    tokens: usize,
    state: State,
}

impl Output {
    /// Writes what is not a token, as the agent wrote it at `from`.
    fn copy(&mut self, text: &str, from: usize) {
        self.map.push((self.source.len(), from, text.len()));
        self.source.push_str(text);
    }

    /// `same` is the length of `text` when the agent wrote it so, and 0 if not.
    fn token(&mut self, kind: TokenKind, text: &str, from: usize, same: usize, next: Next) {
        if !self.source.is_empty() && !self.source.ends_with(char::is_whitespace) {
            self.source.push(' ');
        }
        self.map.push((self.source.len(), from, same));
        self.tokens += 1;
        self.source.push_str(text);
        self.state.advance(kind, text, next);
    }
}

/// The agent text as Ashe, and for each `;` the token of the result after it.
fn translate(agent: &str) -> Result<(Decoded, Vec<(usize, usize)>), Diagnostic> {
    let lossless = lex_lossless(agent);
    let pieces = lossless.pieces();
    let code: Vec<usize> = (0..pieces.len())
        .filter(|&at| matches!(pieces[at].kind, PieceKind::Token(_) | PieceKind::Error))
        .collect();
    let text = |at: usize| &agent[pieces[at].span.start..pieces[at].span.end];
    let mut out = Output {
        source: String::with_capacity(agent.len() * 2),
        map: Vec::new(),
        tokens: 0,
        state: State::new(),
    };
    // Each `;`: where it stands, and how many tokens came before it.
    let mut separators = Vec::new();
    let mut escaped = false;
    let mut following = code.iter().copied().enumerate().peekable();
    for (at, piece) in pieces.iter().enumerate() {
        let word = text(at);
        if following.peek().is_none_or(|&(_, next)| next != at) {
            out.copy(word, piece.span.start);
            continue;
        }
        let Some((nth, _)) = following.next() else {
            continue;
        };
        let from = piece.span.start;
        let after = code.get(nth + 1).map(|&at| (pieces[at].kind, text(at)));
        let next = Next {
            word: matches!(after, Some((PieceKind::Token(TokenKind::Identifier), _))),
            colon: matches!(after, Some((PieceKind::Token(TokenKind::Colon), _))),
        };
        let fail = |stage, message| Err(diagnostic(stage, agent, from, message));
        match piece.kind {
            PieceKind::Token(kind) => {
                let read = if std::mem::take(&mut escaped) {
                    (kind, None)
                } else {
                    out.state.read(kind, word, next)
                };
                if read.0 == TokenKind::Identifier
                    && out.state.bare_case()
                    && !out.state.follows_case()
                {
                    out.token(TokenKind::Case, "case", from, 0, next);
                }
                let changed = read.0 != kind || read.1.is_some();
                let first = ashe(read.0).filter(|_| changed).unwrap_or(word);
                let same = if changed { 0 } else { word.len() };
                out.token(read.0, first, from, same, next);
                if let Some(second) = read.1 {
                    out.token(second, ashe(second).unwrap_or_default(), from, 0, next);
                }
            }
            _ if word == ";" => {
                separators.push((from, out.tokens));
                out.state.separator();
            }
            _ if word == "`" => {
                let name = after.is_some_and(|(kind, word)| {
                    kind == PieceKind::Token(TokenKind::Identifier) && reserved(word)
                }) && code
                    .get(nth + 1)
                    .is_some_and(|&at| pieces[at].span.start == piece.span.end);
                if !name {
                    return fail("escape", "`` ` `` goes right before E, f, c, d or k");
                }
                escaped = true;
            }
            _ if word == "$" => out.token(TokenKind::Try, "try", from, 0, next),
            _ => return fail("lexical", "not a token of the form"),
        }
    }
    let Output { source, map, .. } = out;
    let end = agent.len();
    Ok((Decoded { source, map, end }, separators))
}

/// [`translate`], and what only the parser can tell: the result parses, and
/// every `;` stands where a statement, member or declaration ends.
fn read(agent: &str) -> Result<(Decoded, Program), Diagnostic> {
    let (decoded, separators) = translate(agent)?;
    let failed = |stage, offset: usize, message: &str| {
        diagnostic(stage, agent, decoded.agent_offset(offset), message)
    };
    let source = match Source::read(&decoded.source) {
        Ok(source) => source,
        Err(Refusal::Invalid(FrontendError::Syntax(error))) => {
            return Err(failed(
                "parse",
                error.span.start,
                &format!("{:?}", error.kind),
            ));
        }
        Err(Refusal::Invalid(FrontendError::Lexical(errors))) => {
            let offset = errors.first().map_or(0, |error| error.span.start);
            return Err(failed("lexical", offset, "not a token of Ashe"));
        }
        // `#139` and `#218`: both name a line, which the two texts share.
        Err(Refusal::TooDeep { line } | Refusal::InterpolationComment { line }) => {
            return Err(Diagnostic {
                stage: "limit",
                line,
                column: 1,
                message: "nested too deep, or a comment inside an interpolation".into(),
            });
        }
        Err(refusal) => return Err(failed("parse", 0, &refusal.to_string())),
    };
    let starts: HashSet<usize> = source
        .index
        .nodes()
        .iter()
        .filter(|node| starts_a_line(node.kind, node.text))
        .map(|node| node.range.start)
        .collect();
    for (from, before) in separators {
        let Some(next) = source.tokens.get(before) else {
            continue;
        };
        let default = next.text == "default"
            && source
                .tokens
                .get(before + 1)
                .is_some_and(|after| after.kind == TokenKind::Colon);
        if !matches!(next.kind, TokenKind::RightBrace | TokenKind::Case)
            && !default
            && !starts.contains(&next.span.start)
        {
            let message = "`;` does not end a statement here";
            return Err(diagnostic("separator", agent, from, message));
        }
    }
    let program = source.program;
    Ok((decoded, program))
}

/// Agent text as Ashe source with the same tokens and comments.
pub fn decode(agent: &str) -> Result<Decoded, Diagnostic> {
    read(agent).map(|(decoded, _)| decoded)
}

/// How far [`check_agent`] and [`check_source`] go.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Steps {
    /// Analysis and lowering: no code is generated. What C10 measures.
    Check,
    /// The three steps of `ashe check`, code emission included.
    All,
}

/// `steps` on a program already parsed from `source`, each error placed by
/// `report`.
fn analyze(
    source: &str,
    program: &Program,
    steps: Steps,
    report: impl Fn(&'static str, usize, &str) -> Diagnostic,
) -> Result<(), Vec<Diagnostic>> {
    let library = !program.functions.iter().any(|f| f.name == "main");
    let checked = match steps {
        Steps::Check => edit::lower(library, source, program).map(drop),
        Steps::All => edit::check(library, source, program),
    };
    checked.map_err(|rejections| {
        rejections
            .into_iter()
            .map(|rejection| {
                let line = rejection.line.unwrap_or(1);
                let offset = offset_of(source, line, rejection.column.unwrap_or(1));
                let stage = rejection.stage.unwrap_or("analyze");
                report(stage, offset, &rejection.message)
            })
            .collect()
    })
}

/// What `ashe check` says of agent text, at its places.
pub fn check_agent(agent: &str, steps: Steps) -> Result<(), Vec<Diagnostic>> {
    let (decoded, program) = read(agent).map_err(|error| vec![error])?;
    analyze(
        &decoded.source,
        &program,
        steps,
        |stage, offset, message| diagnostic(stage, agent, decoded.agent_offset(offset), message),
    )
}

/// [`check_agent`] for Ashe source: the same reading and the same steps without
/// the decoder, which is what the decoder is measured against.
pub fn check_source(text: &str, steps: Steps) -> Result<(), Vec<Diagnostic>> {
    let source = Source::read(text).map_err(|refusal| {
        let (stage, offset) = match &refusal {
            Refusal::Invalid(FrontendError::Syntax(error)) => ("parse", error.span.start),
            Refusal::Invalid(FrontendError::Lexical(errors)) => (
                "lexical",
                errors.first().map_or(0, |error| error.span.start),
            ),
            Refusal::TooDeep { line } | Refusal::InterpolationComment { line } => {
                ("limit", offset_of(text, *line, 1))
            }
            _ => ("parse", 0),
        };
        vec![diagnostic(stage, text, offset, &refusal.to_string())]
    })?;
    analyze(text, &source.program, steps, |stage, offset, message| {
        diagnostic(stage, text, offset, message)
    })
}

/// Whether the two words would be read as other than two tokens.
fn fuses(left: &str, right: &str) -> bool {
    let together = [left, right].concat();
    let lossless = lex_lossless(&together);
    !matches!(lossless.pieces(), [first, _] if first.span.end == left.len())
}

#[derive(Default)]
struct Writer {
    text: Text,
    last: String,
}

impl Writer {
    fn word(&mut self, word: &str, apart: Option<bool>) {
        let open = !self.text.0.is_empty() && !self.text.0.ends_with('\n');
        if open && apart.unwrap_or_else(|| fuses(&self.last, word)) {
            self.text.0.push(' ');
        }
        self.text.0.push_str(word);
        word.clone_into(&mut self.last);
    }
}

/// The canonical agent text: the compact layout with the spellings of the form.
fn render(source: &Source<'_>) -> String {
    let bare: HashSet<usize> = source
        .index
        .nodes()
        .iter()
        .filter(|node| {
            node.kind == ashe_parser::NodeKind::Return && node.range.end - node.range.start == 6
        })
        .map(|node| node.range.start)
        .collect();
    let written: Vec<usize> = (0..source.tokens.len())
        .filter(|&at| !source.tokens[at].comments.is_empty() || !optional_comma(&source.tokens, at))
        .collect();
    let token = |nth: usize| written.get(nth).map(|&at| &source.tokens[at]);
    let next = |nth: usize| {
        let following = token(nth + 1);
        Next {
            word: following.is_some_and(|following| {
                let word = spelling(following.kind).unwrap_or(following.text);
                lexed(word) == Some(TokenKind::Identifier)
            }),
            colon: following.is_some_and(|following| following.kind == TokenKind::Colon),
        }
    };
    let mut state = State::new();
    let mut out = Writer::default();
    for (nth, &at) in written.iter().enumerate() {
        let token_at = &source.tokens[at];
        let (kind, next) = (token_at.kind, next(nth));
        let word = spelling(kind).unwrap_or(token_at.text);
        // Kept when a comment stands before the name: without it the comment
        // would lead the case and no longer stand inside it.
        let commented = token(nth + 1).is_some_and(|name| !name.comments.is_empty());
        if kind == TokenKind::Case && state.bare_case() && !commented {
            out.text.comments(&token_at.comments, false);
            if token_at.blank_after_comments {
                out.text.blank_line();
            }
            state.advance(kind, token_at.text, next);
            continue;
        }
        // `$` is not a token of Ashe, and means `try` wherever it stands.
        let lexed = lexed(word);
        let misread =
            |state: &State| lexed.is_some_and(|l| state.read(l, word, next) != (kind, None));
        if misread(&state) && spelling(kind).is_some() {
            out.word(";", None);
            state.separator();
        }
        out.text.comments(&token_at.comments, false);
        if token_at.blank_after_comments {
            out.text.blank_line();
        }
        // `1 . 0` written together is one float.
        let back = |by: usize| at.checked_sub(by).map(|i| source.tokens[i].kind);
        let float = kind == TokenKind::IntegerLiteral
            && back(1) == Some(TokenKind::Dot)
            && back(2) == Some(TokenKind::IntegerLiteral)
            && back(3) != Some(TokenKind::Dot);
        if misread(&state) && reserved(word) {
            out.word("`", None);
            out.text.0.push_str(word);
            word.clone_into(&mut out.last);
        } else {
            let joined = out.last == ">" && state.joins_generic_close(kind);
            out.word(word, float.then_some(true).or(joined.then_some(false)));
        }
        state.advance(kind, token_at.text, next);
        let ends = token(nth + 1).is_none_or(|following| {
            matches!(following.kind, TokenKind::RightBrace | TokenKind::Case)
                || following.text == "default"
                    && token(nth + 2).is_some_and(|after| after.kind == TokenKind::Colon)
        });
        if bare.contains(&token_at.span.start) && !ends {
            out.word(";", None);
            state.separator();
        }
    }
    out.text.comments(&source.rest, false);
    out.text.new_line();
    out.text.0
}

/// G1-complete for `input`, returned only if decoding it says what `input` says.
pub fn encode(input: &str) -> Result<String, Refusal> {
    let source = Source::read(input)?;
    let agent = render(&source);
    let decoded = decode(&agent).map_err(Refusal::Agent)?;
    check::verify(source, &decoded.source)?;
    Ok(agent)
}
