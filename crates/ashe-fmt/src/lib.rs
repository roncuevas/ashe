//! The formatter behind `ashe fmt` (AI-4B).
//!
//! It only rewrites the space between tokens, the indentation, and the
//! trailing comma of a list that is closed on its own line. Line breaks,
//! comments and the text of every token are the author's. Before returning, it
//! checks its own output: the same tokens, comments and line breaks in the
//! same order, and a program that is equal apart from positions.
//!
//! It reads no files and runs nothing: [`format`] is a function of the text.

mod layout;
mod spacing;
mod verify;

use std::fmt;

use ashe_lexer::{PieceKind, lex_lossless};
use ashe_parser::{FrontendError, parse_with_roles};

/// Why a source is not formatted. The source is never partly formatted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FormatError {
    /// The source does not lex or parse.
    Invalid(FrontendError),
    /// Valid Ashe holding a character that looks like a line break but is not
    /// one for the lexer, so keeping the lines cannot be promised.
    LineBreakCharacter { line: usize, character: char },
    /// The formatted text would be longer than [`MAX_OUTPUT_BYTES`]. Every
    /// level of nesting indents every line inside it, so deeply nested code
    /// grows with the square of its depth.
    TooLarge { bytes: usize },
    /// The formatter's own output failed a check. A defect of the formatter;
    /// the check names what differed.
    Unsafe(&'static str),
}

impl fmt::Display for FormatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => write!(formatter, "{error}"),
            Self::LineBreakCharacter { line, character } => write!(
                formatter,
                "{line}: unsupported line break character U+{:04X}",
                u32::from(*character)
            ),
            Self::TooLarge { bytes } => write!(
                formatter,
                "the formatted text would be {bytes} bytes, over the formatter's limit of {MAX_OUTPUT_BYTES}; deeply nested blocks make every line long"
            ),
            Self::Unsafe(what) => write!(
                formatter,
                "internal formatter error: the output would change {what}"
            ),
        }
    }
}

impl std::error::Error for FormatError {}

/// The longest text the formatter writes. It bounds the formatter only: the
/// language and the other commands accept what it refuses.
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024 * 1024;

/// The formatted text of `source`. Formatting it again gives the same text.
pub fn format(source: &str) -> Result<String, FormatError> {
    format_within(source, MAX_OUTPUT_BYTES)
}

fn format_within(source: &str, limit: usize) -> Result<String, FormatError> {
    let (program, roles) = parse_with_roles(source).map_err(FormatError::Invalid)?;
    let view = lex_lossless(source);
    let mut line = 1;
    for piece in view.pieces() {
        let text = &source[piece.span.start..piece.span.end];
        match piece.kind {
            PieceKind::LineBreak => line += 1,
            PieceKind::Whitespace => {
                if let Some(character) = text.chars().find(|&c| {
                    matches!(
                        c,
                        '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                    )
                }) {
                    return Err(FormatError::LineBreakCharacter { line, character });
                }
            }
            PieceKind::Token(_) => line += text.matches('\n').count(),
            PieceKind::Comment | PieceKind::Error => {}
        }
    }
    let laid_out =
        layout::lay_out(&view, roles, limit).map_err(|bytes| FormatError::TooLarge { bytes })?;
    verify::verify(&view, program, &laid_out)?;
    Ok(laid_out.text)
}

#[cfg(test)]
mod tests;
