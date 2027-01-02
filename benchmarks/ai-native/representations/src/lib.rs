//! AI-5.2a: the bridge between Ashe tokens and human source
//! (`docs/AI_NATIVE_AI5_2_DESIGN.md`, sections 5, 6 and 11).
//!
//! The form exchanged with a later agent representation is Ashe tokens in any
//! layout. [`print`] writes them as human source and [`compact`] as the fewest
//! bytes. Neither builds an AST of its own: both write text the existing parser
//! reads, and nothing is returned unless [`check`] accepts it.
//!
//! [`view`] and [`apply`] are AI-5.2b: edits by node handle over one text.
//!
//! [`encode`], [`decode`] and [`check_agent`] are AI-5.2c: G1-complete and the
//! additions of G1.1-E ([`Form`]), experimental agent forms that become Ashe
//! tokens for the existing parser.

mod check;
mod codec;
mod edit;
mod encode;
mod g1c;
mod layout;
mod source;
mod units;
mod view;

use std::fmt;

use ashe_fmt::FormatError;
use ashe_parser::FrontendError;

pub use check::{Difference, check};
pub use codec::{Decoded, Diagnostic, Form, Steps, check_agent, check_source, decode};
pub use edit::{
    Adjustment, Applied, Changed, Code, MAX_REQUEST, Outcome, Rejection, Removed, Response, apply,
};
pub use encode::encode;
pub use source::MAX_NESTING;
pub use view::{Candidate, Selection, ViewError, view};

/// Why nothing is written.
#[derive(Debug)]
pub enum Refusal {
    /// The input does not lex or parse.
    Invalid(FrontendError),
    /// A comment inside a string interpolation is mis-scanned (issue #218).
    InterpolationComment { line: usize },
    /// Brackets nested past [`MAX_NESTING`] (issue #139).
    TooDeep { line: usize },
    /// The formatter refused the text the printer gave it.
    Format(FormatError),
    /// The result does not say what the input says.
    Differs(Difference),
    /// The agent text written does not decode.
    Agent(Diagnostic),
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => write!(formatter, "{error}"),
            Self::InterpolationComment { line } => write!(
                formatter,
                "{line}: comment inside a string interpolation (#218)"
            ),
            Self::TooDeep { line } => write!(
                formatter,
                "{line}: brackets nested past {MAX_NESTING} levels (#139)"
            ),
            Self::Format(error) => write!(formatter, "{error}"),
            Self::Differs(difference) => write!(formatter, "conversion differs: {difference}"),
            Self::Agent(error) => write!(formatter, "agent text: {error}"),
        }
    }
}

impl std::error::Error for Refusal {}

/// Human source for `input`: one statement, member or declaration per line,
/// indented and spaced by `ashe fmt`. It depends on the tokens, the comments
/// and the blank lines beside comments, not on the rest of the input's layout.
pub fn print(input: &str) -> Result<String, Refusal> {
    let source = source::Source::read(input)?;
    let printed = ashe_fmt::format(&layout::human(&source)).map_err(Refusal::Format)?;
    check::verify(source, &printed)?;
    Ok(printed)
}

/// The same tokens and comments with only what keeps them apart. Optional
/// trailing commas are dropped.
pub fn compact(input: &str) -> Result<String, Refusal> {
    let source = source::Source::read(input)?;
    let written = layout::compact(&source);
    check::verify(source, &written)?;
    Ok(written)
}
