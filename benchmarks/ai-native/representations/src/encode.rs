//! The canonical text of a form: the compact layout of the Ashe tokens with the
//! spellings of G1-complete, and the terminators and closing names the form asks
//! for.

use std::collections::HashSet;

use ashe_lexer::{PieceKind, TokenKind, lex_lossless};
use ashe_parser::NodeKind;

use crate::codec::{Form, decode, ends};
use crate::g1c::{Next, State, reserved, spelling};
use crate::layout::Text;
use crate::source::{Source, optional_comma};
use crate::{Refusal, check};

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

/// The canonical agent text of `source`.
fn render(source: &Source<'_>, form: Form) -> String {
    // Where a `;` follows the last token of a statement.
    let terminated: HashSet<usize> = source
        .index
        .nodes()
        .iter()
        .filter(|node| form.ends && ends(node.kind))
        .map(|node| node.range.end)
        .collect();
    let bare: HashSet<usize> = source
        .index
        .nodes()
        .iter()
        .filter(|node| node.kind == NodeKind::Return && node.range.end - node.range.start == 6)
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
        if !form.ends && misread(&state) && spelling(kind).is_some() {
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
        let closed = token(nth + 1).is_none_or(|following| {
            matches!(following.kind, TokenKind::RightBrace | TokenKind::Case)
                || following.text == "default"
                    && token(nth + 2).is_some_and(|after| after.kind == TokenKind::Colon)
        });
        let bare = !form.ends && bare.contains(&token_at.span.start) && !closed;
        if bare || terminated.contains(&token_at.span.end) {
            out.word(";", None);
            state.separator();
        }
        if form.closers
            && let Some(name) = state.take_closer()
        {
            out.word(&name, None);
        }
    }
    out.text.comments(&source.rest, false);
    out.text.new_line();
    out.text.0
}

/// `form` of `input`, returned only if decoding it says what `input` says.
pub fn encode(input: &str, form: Form) -> Result<String, Refusal> {
    let source = Source::read(input)?;
    let agent = render(&source, form);
    let decoded = decode(&agent, form).map_err(Refusal::Agent)?;
    check::verify(source, &decoded.source)?;
    Ok(agent)
}
