//! The check of the output before anyone sees it.

use ashe_ast::{Program, Span};
use ashe_lexer::{Lossless, PieceKind, TokenKind, lex_lossless};
use ashe_parser::parse;

use crate::FormatError;
use crate::layout::LaidOut;

/// Everything but the whitespace: tokens, comments and line breaks in order.
fn content<'source>(
    view: &Lossless<'source>,
) -> impl Iterator<Item = (PieceKind, &'source str, usize)> {
    let source = view.source();
    view.pieces()
        .iter()
        .filter(|piece| piece.kind != PieceKind::Whitespace)
        .map(move |piece| {
            (
                piece.kind,
                &source[piece.span.start..piece.span.end],
                piece.span.start,
            )
        })
}

pub(crate) fn verify(
    before: &Lossless<'_>,
    mut program: Program,
    laid_out: &LaidOut,
) -> Result<(), FormatError> {
    let after = lex_lossless(&laid_out.text);
    let mut written = content(&after).map(|(kind, text, _)| (kind, text));
    for (kind, text, start) in content(before) {
        if written.next() != Some((kind, text)) {
            return Err(FormatError::Unsafe("a token, a comment or a line break"));
        }
        if matches!(kind, PieceKind::Token(_))
            && laid_out.commas_after.binary_search(&start).is_ok()
            && written.next() != Some((PieceKind::Token(TokenKind::Comma), ","))
        {
            return Err(FormatError::Unsafe("an added comma"));
        }
    }
    if written.next().is_some() {
        return Err(FormatError::Unsafe("the end of the file"));
    }
    let mut reparsed =
        parse(&laid_out.text).map_err(|_| FormatError::Unsafe("whether the source parses"))?;
    let clear = &mut |span: &mut Span| *span = Span { start: 0, end: 0 };
    program.for_each_span(clear);
    reparsed.for_each_span(clear);
    if program != reparsed {
        return Err(FormatError::Unsafe("the structure of the program"));
    }
    Ok(())
}
