//! Where the line breaks go. Indentation and spacing are left to `ashe fmt`.

use std::collections::HashSet;

use ashe_ast::NodeKind;
use ashe_lexer::{TokenKind, lex};

use crate::source::{Comment, Source, Token, optional_comma, starts_a_line};

#[derive(Default)]
pub(crate) struct Text(pub String);

impl Text {
    pub fn new_line(&mut self) {
        if !self.0.is_empty() && !self.0.ends_with('\n') {
            self.0.push('\n');
        }
    }

    pub fn blank_line(&mut self) {
        self.new_line();
        if !self.0.is_empty() && !self.0.ends_with("\n\n") {
            self.0.push('\n');
        }
    }

    /// Writes comments where they were among the tokens. `blank` asks for an
    /// empty line above the first one that has its own line.
    pub fn comments(&mut self, comments: &[Comment<'_>], mut blank: bool) {
        for comment in comments {
            if comment.own_line {
                if blank || comment.blank_before {
                    self.blank_line();
                } else {
                    self.new_line();
                }
                blank = false;
            } else if !self.0.is_empty() {
                self.0.push(' ');
            }
            self.0.push_str(comment.text);
            // Nothing may follow a comment on its line.
            self.0.push('\n');
        }
    }
}

/// Whether the `at`-th token, on the line of `left`, needs a space before it
/// to stay itself. It depends on the tokens only, not on how they were spaced.
fn needs_space(tokens: &[Token<'_>], at: usize, left: &Token<'_>) -> bool {
    let kind = |back: usize| at.checked_sub(back).map(|i| tokens[i].kind);
    // `1 . 0` written together is one float; after a dot, as in `pair.0.1`,
    // the lexer reads three tokens.
    let float = tokens[at].kind == TokenKind::IntegerLiteral
        && kind(1) == Some(TokenKind::Dot)
        && kind(2) == Some(TokenKind::IntegerLiteral)
        && kind(3) != Some(TokenKind::Dot);
    float || !joins(left, tokens[at].text, tokens[at].kind)
}

/// Human layout: see [`crate::print`].
pub(crate) fn human(source: &Source<'_>) -> String {
    let mut starts = HashSet::new();
    // Starts of the top-level declarations, and of those that are imports.
    let mut top = HashSet::new();
    let mut imports = HashSet::new();
    let mut requirements = Vec::new();
    // Where `@export(...)` ends: the declaration goes on the next line.
    let mut attributes = HashSet::new();
    for node in source.index.nodes() {
        if node.kind == NodeKind::ExportAttribute {
            attributes.insert(node.range.end);
        }
        if !starts_a_line(node.kind, node.text) {
            continue;
        }
        starts.insert(node.range.start);
        let outer = node.parent.and_then(|id| source.index.node(id));
        if outer.is_some_and(|parent| parent.kind == NodeKind::Program) {
            top.insert(node.range.start);
            if node.kind == NodeKind::Import {
                imports.insert(node.range.start);
            }
        }
        if node.kind == NodeKind::Requirement {
            requirements.push(node.range);
        }
    }
    let mut text = Text::default();
    let mut previous: Option<&Token<'_>> = None;
    let mut last_top_was_import = false;
    for (at, token) in source.tokens.iter().enumerate() {
        // `ashe fmt` puts it back where the list is closed on its own line.
        if token.comments.is_empty() && optional_comma(&source.tokens, at) {
            continue;
        }
        let start = token.span.start;
        // `var id: Int { get }` stays on its line.
        let inline = requirements
            .iter()
            .any(|range| range.start < start && start < range.end);
        let after = previous.map(|token| token.kind);
        let breaks = starts.contains(&start)
            || previous.is_some_and(|previous| attributes.contains(&previous.span.end))
            || (!inline
                && (token.kind == TokenKind::RightBrace && after != Some(TokenKind::LeftBrace)
                    || after == Some(TokenKind::LeftBrace) && token.kind != TokenKind::RightBrace));
        let mut blank = false;
        if top.contains(&start) {
            let import = imports.contains(&start);
            blank = previous.is_some() && !(import && last_top_was_import);
            last_top_was_import = import;
        }
        let own_line = token.comments.iter().any(|comment| comment.own_line);
        text.comments(&token.comments, blank);
        if token.blank_after_comments || (blank && !own_line) {
            text.blank_line();
        } else if breaks || !token.comments.is_empty() {
            text.new_line();
        } else if previous.is_some_and(|left| needs_space(&source.tokens, at, left)) {
            // Only where needed: `ashe fmt` adds the rest.
            text.0.push(' ');
        }
        text.0.push_str(token.text);
        previous = Some(token);
    }
    text.comments(&source.rest, false);
    text.new_line();
    text.0
}

/// Whether `right` can follow `left` with nothing between.
fn joins(left: &Token<'_>, right: &str, kind: TokenKind) -> bool {
    let together = [left.text, right].concat();
    lex(&together).is_ok_and(|tokens| {
        tokens.len() == 3
            && tokens[0].kind == left.kind
            && tokens[0].span.end == left.text.len()
            && tokens[1].kind == kind
    })
}

/// The fewest bytes with the same tokens, comments and comment owners.
pub(crate) fn compact(source: &Source<'_>) -> String {
    let tokens = &source.tokens;
    let mut text = Text::default();
    let mut previous: Option<&Token<'_>> = None;
    for (at, token) in tokens.iter().enumerate() {
        // A comment written before the comma keeps it.
        if token.comments.is_empty() && optional_comma(tokens, at) {
            continue;
        }
        text.comments(&token.comments, false);
        if token.blank_after_comments {
            text.blank_line();
        }
        if token.comments.is_empty() && previous.is_some_and(|left| needs_space(tokens, at, left)) {
            text.0.push(' ');
        }
        text.0.push_str(token.text);
        previous = Some(token);
    }
    text.comments(&source.rest, false);
    text.new_line();
    text.0
}
