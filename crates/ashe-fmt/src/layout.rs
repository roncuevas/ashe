//! Writes the source again, line by line.

use ashe_lexer::{Lossless, Piece, PieceKind, TokenKind};
use ashe_parser::TokenRoles;

use crate::spacing::{Code, space};

const INDENT: &str = "    ";

/// Where the writer puts its text: nowhere, to size it, or into a `String`.
trait Sink {
    fn text(&mut self, text: &str);
    fn indent(&mut self, levels: usize);
}

/// The length the text would have. It takes no memory and no time per level.
struct Length(usize);

impl Sink for Length {
    fn text(&mut self, text: &str) {
        self.0 = self.0.saturating_add(text.len());
    }

    fn indent(&mut self, levels: usize) {
        self.0 = self.0.saturating_add(levels.saturating_mul(INDENT.len()));
    }
}

impl Sink for String {
    fn text(&mut self, text: &str) {
        self.push_str(text);
    }

    fn indent(&mut self, levels: usize) {
        for _ in 0..levels {
            self.push_str(INDENT);
        }
    }
}

pub(crate) struct LaidOut {
    pub text: String,
    /// The starts of the source tokens a comma was added after, in order.
    pub commas_after: Vec<usize>,
}

struct Writer<'a, 'source, S> {
    source: &'source str,
    /// Every token of the source, in order, without `Eof`.
    code: &'a [Code<'source>],
    switch_labels: &'a [usize],
    commas_after: &'a [usize],
    /// For each delimiter still open, the indentation its closer returns to.
    open: Vec<usize>,
    /// How many tokens of `code` are written.
    written: usize,
    out: S,
}

/// The new text, or the length it would have when that is over `limit`.
pub(crate) fn lay_out(
    view: &Lossless<'_>,
    mut roles: TokenRoles,
    limit: usize,
) -> Result<LaidOut, usize> {
    roles.generic_angles.sort_unstable();
    roles.switch_labels.sort_unstable();
    roles.open_list_ends.sort_unstable();
    let source = view.source();
    let code: Vec<Code<'_>> = view
        .pieces()
        .iter()
        .filter_map(|piece| match piece.kind {
            PieceKind::Token(kind) => Some(Code {
                kind,
                text: &source[piece.span.start..piece.span.end],
                start: piece.span.start,
                generic: roles
                    .generic_angles
                    .binary_search(&piece.span.start)
                    .is_ok(),
            }),
            _ => None,
        })
        .collect();
    // A list closed at the start of a line gets its comma after the element.
    let commas_after: Vec<usize> = code
        .windows(2)
        .filter(|pair| {
            let closer = pair[1].start;
            roles.open_list_ends.binary_search(&closer).is_ok()
                && source[..closer]
                    .trim_end_matches(|c: char| c != '\n' && c.is_whitespace())
                    .ends_with('\n')
        })
        .map(|pair| pair[0].start)
        .collect();
    let length = write(view, &code, &roles.switch_labels, &commas_after, Length(0)).0;
    if length > limit {
        return Err(length);
    }
    let text = write(
        view,
        &code,
        &roles.switch_labels,
        &commas_after,
        String::with_capacity(length),
    );
    Ok(LaidOut { text, commas_after })
}

fn write<S: Sink>(
    view: &Lossless<'_>,
    code: &[Code<'_>],
    switch_labels: &[usize],
    commas_after: &[usize],
    out: S,
) -> S {
    let mut writer = Writer {
        source: view.source(),
        code,
        switch_labels,
        commas_after,
        open: Vec::new(),
        written: 0,
        out,
    };
    for line in view
        .pieces()
        .split_inclusive(|piece| piece.kind == PieceKind::LineBreak)
    {
        writer.line(line);
    }
    writer.out
}

impl<'source, S: Sink> Writer<'_, 'source, S> {
    fn line(&mut self, pieces: &[Piece]) {
        let mut pieces = pieces;
        let mut line_break = "";
        if let Some((last, rest)) = pieces.split_last()
            && last.kind == PieceKind::LineBreak
        {
            line_break = &self.source[last.span.start..last.span.end];
            pieces = rest;
        }
        if pieces
            .iter()
            .any(|piece| piece.kind != PieceKind::Whitespace)
        {
            self.content(pieces);
        }
        self.out.text(line_break);
    }

    /// A line that holds a token or a comment.
    fn content(&mut self, pieces: &[Piece]) {
        // How many closing delimiters this line begins with.
        let closers = pieces
            .iter()
            .filter(|piece| piece.kind != PieceKind::Whitespace)
            .take_while(|piece| {
                matches!(
                    piece.kind,
                    PieceKind::Token(
                        TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace
                    )
                )
            })
            .count();
        let (indent, base) = self.indentation(closers);
        self.out.indent(indent);
        let mut first = true;
        let mut gap = "";
        for piece in pieces {
            let text = &self.source[piece.span.start..piece.span.end];
            match piece.kind {
                PieceKind::Whitespace => gap = text,
                PieceKind::Comment => {
                    if !first {
                        // The author's alignment of a trailing comment stays.
                        self.out.text(if gap.is_empty() { " " } else { gap });
                    }
                    self.out.text(text);
                    first = false;
                    gap = "";
                }
                PieceKind::Token(kind) => {
                    let token = self.code[self.written];
                    if !first {
                        let left = self.code[self.written - 1];
                        let before = self.written.checked_sub(2).map(|i| self.code[i]);
                        if space(before, left, token) {
                            self.out.text(" ");
                        }
                    }
                    self.out.text(text);
                    if self.commas_after.binary_search(&token.start).is_ok() {
                        self.out.text(",");
                    }
                    if token.opens() {
                        self.open.push(base);
                    } else if token.closes() {
                        self.open.pop();
                    }
                    debug_assert_eq!(kind, token.kind);
                    self.written += 1;
                    first = false;
                    gap = "";
                }
                PieceKind::LineBreak | PieceKind::Error => {}
            }
        }
    }

    /// The indentation of the line about to be written, and the one that a
    /// delimiter opened on it returns to. A comment line is indented as the
    /// code that follows it, or as the inside of the block it ends.
    fn indentation(&self, closers: usize) -> (usize, usize) {
        let inside = self.open.last().map_or(0, |base| base + 1);
        let Some(next) = self.code.get(self.written).copied() else {
            return (inside, inside);
        };
        if next.closes() {
            // A comment line stays inside the block that the next line ends.
            if closers == 0 {
                return (inside, inside);
            }
            // As the line that opened the last delimiter closed up front.
            let at = self.open.len().saturating_sub(closers);
            let base = self.open.get(at).copied().unwrap_or(0);
            return (base, base);
        }
        if self.switch_labels.binary_search(&next.start).is_ok() {
            let base = self.open.last().copied().unwrap_or(0);
            return (base, base);
        }
        let Some(previous) = self.written.checked_sub(1).map(|i| self.code[i]) else {
            return (inside, inside);
        };
        use TokenKind::{Arrow, Dot, Equal};
        let member = next.kind == Dot && previous.ends_operand();
        let operator = (next.is_binary() && previous.ends_operand())
            || next.kind == Arrow
            || previous.is_binary()
            || matches!(previous.kind, Equal | Arrow);
        if member {
            (inside + 1, inside + 1)
        } else if operator {
            // A block opened on a continued condition closes with its `if`.
            (inside + 1, inside)
        } else {
            (inside, inside)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Length, Sink};

    #[test]
    fn a_length_stays_at_the_maximum_instead_of_wrapping() {
        let mut length = Length(1);
        length.indent(usize::MAX);
        assert_eq!(length.0, usize::MAX);
        length.text("more");
        assert_eq!(length.0, usize::MAX);
    }
}
