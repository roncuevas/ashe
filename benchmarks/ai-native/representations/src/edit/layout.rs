//! Step 1 of section 7: the new units in the layout of 5.2a. Only their lines
//! are taken; the rest of the file stays as it was written.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;

use ashe_lexer::{PieceKind, TokenKind, lex_lossless};

use super::plan::Plan;
use super::splice::{Candidate, Origin, splice};
use super::{Code, Rejection};
use crate::Refusal;
use crate::source::Source;
use crate::units::{indent, unit_parent};

/// A token or a comment.
struct Item {
    span: Range<usize>,
    kind: Option<TokenKind>,
}

/// The tokens and comments, without the commas that may be left out: `print`
/// keeps all the others in the same order.
fn items(text: &str) -> Vec<Item> {
    let mut all: Vec<Item> = lex_lossless(text)
        .pieces()
        .iter()
        .filter_map(|piece| {
            let kind = match piece.kind {
                PieceKind::Comment => None,
                PieceKind::Token(kind) => Some(kind),
                _ => return None,
            };
            Some(Item {
                span: piece.span.start..piece.span.end,
                kind,
            })
        })
        .collect();
    let mut closer = false;
    let mut optional = vec![false; all.len()];
    for (at, item) in all.iter().enumerate().rev() {
        let Some(kind) = item.kind else { continue };
        optional[at] = kind == TokenKind::Comma && closer;
        closer = matches!(
            kind,
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace
        );
    }
    let mut optional = optional.into_iter();
    all.retain(|_| !optional.next().unwrap_or_default());
    all
}

/// The slice of `printed` with its later lines moved from its own indentation to
/// `target`. Lines that start inside a string are part of its value.
fn shift(
    printed: &str,
    slice: Range<usize>,
    strings: &[Range<usize>],
    target: &str,
    eol: &str,
) -> String {
    let from = indent(printed, slice.start);
    let mut out = String::new();
    let mut at = slice.start;
    for line in printed[slice].split_inclusive('\n') {
        let quoted = strings.iter().any(|s| s.start < at && at < s.end);
        let body = line.strip_suffix('\n');
        let text = body.unwrap_or(line);
        if at == 0 || out.is_empty() || quoted {
            out.push_str(text);
        } else if !text.is_empty() {
            out.push_str(target);
            out.push_str(text.strip_prefix(from).unwrap_or(text));
        }
        if body.is_some() {
            let inside = strings
                .iter()
                .any(|s| s.start < at + text.len() && at + text.len() < s.end);
            out.push_str(if inside { "\n" } else { eol });
        }
        at += line.len();
    }
    out
}

/// What a fragment is laid out from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Fragment {
    Declaration(usize),
    Code(usize),
}

/// A stretch of the candidate and its layout.
struct Laid {
    /// Where the stretch starts in the candidate.
    start: usize,
    raw: String,
    printed: String,
    before: Vec<Item>,
    after: Vec<Item>,
}

/// `print` without its check of the whole result: the tokens and comments are
/// compared by the caller, and `verify` judges the candidate that keeps them.
fn lay_out(text: &str) -> Result<String, Refusal> {
    let source = Source::read(text)?;
    ashe_fmt::format(&crate::layout::human(&source)).map_err(Refusal::Format)
}

impl Laid {
    /// A declaration reads alone, as a file of one. Should one not, the whole
    /// candidate is laid out instead: the result is the same and costs more.
    fn new(candidate: &str, range: Range<usize>) -> Result<Self, Rejection> {
        let (start, raw, printed) = match lay_out(&candidate[range.clone()]) {
            Ok(printed) => (range.start, candidate[range].to_owned(), printed),
            Err(_) => {
                let printed = lay_out(candidate).map_err(|refusal| {
                    let code = match refusal {
                        Refusal::TooDeep { .. } => Code::InvalidRequest,
                        _ => Code::Unparsable,
                    };
                    Rejection::new(code, format!("the result does not read: {refusal}"))
                })?;
                (0, candidate.to_owned(), printed)
            }
        };
        let (before, after) = (items(&raw), items(&printed));
        Ok(Self {
            start,
            raw,
            printed,
            before,
            after,
        })
    }
}

/// The stretch of the candidate to lay out for an operation: its code alone
/// when that is a top-level declaration, else the declaration around it.
fn fragment(
    source: &Source<'_>,
    plan: &Plan,
    raw: &Candidate,
    operation: usize,
    place: &Range<usize>,
) -> (Fragment, Range<usize>) {
    let mut top = plan.targets[operation].0;
    let target = top;
    while let Some(parent) = unit_parent(&source.index, top) {
        top = parent;
    }
    if top == target {
        return (Fragment::Code(operation), place.clone());
    }
    let range = source.index.nodes()[top].range;
    // Where bytes of the original landed; a declaration starts and ends with
    // its own, which no edit inside it touches.
    let moved = |offset: usize| {
        raw.segments
            .iter()
            .find_map(|(segment, origin)| match *origin {
                Origin::Original(from) if from <= offset && offset - from < segment.len() => {
                    Some(segment.start + offset - from)
                }
                _ => None,
            })
    };
    match (moved(range.start), moved(range.end - 1)) {
        (Some(start), Some(last)) => (Fragment::Declaration(top), start..last + 1),
        _ => (Fragment::Declaration(top), 0..raw.text.len()),
    }
}

/// The code of each operation as `print` writes it where it goes.
pub(super) fn format(
    original: &str,
    source: &Source<'_>,
    plan: &Plan,
) -> Result<Vec<String>, Rejection> {
    let mut formatted = plan.code.clone();
    if plan.edits.iter().all(|edit| !edit.has_code) {
        return Ok(formatted);
    }
    let raw = splice(original, &plan.edits, &plan.code);
    // The text each declaration is laid out from, once: the original's by its
    // node, or the code alone when it is a declaration itself.
    let mut done: HashMap<Fragment, Laid> = HashMap::new();
    let eol = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    for (operation, place) in &raw.places {
        if !plan.targets[*operation].2 {
            continue;
        }
        let target = plan.targets[*operation].0;
        let (key, range) = fragment(source, plan, &raw, *operation, place);
        let laid = match done.entry(key) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(free) => free.insert(Laid::new(&raw.text, range)?),
        };
        let Laid {
            start,
            raw: text,
            printed,
            before,
            after,
        } = laid;
        let place = place.start - *start..place.end - *start;
        let first = before.partition_point(|item| item.span.start < place.start);
        let end = before.partition_point(|item| item.span.start < place.end);
        let slice = before.get(first..end).unwrap_or_default();
        let fail = |code, message: &str| Rejection::new(code, message).at(*operation);
        if !slice.iter().any(|item| item.kind.is_some()) {
            return Err(fail(Code::Unparsable, "`code` has no token"));
        }
        let glued = |item: &Item| item.span.start < place.start && item.span.end > place.start;
        if before.iter().any(glued) || slice.iter().any(|item| item.span.end > place.end) {
            return Err(fail(Code::Absorbed, "`code` joins the text around it"));
        }
        let word = |text: &str, item: &Item| text[item.span.clone()].to_owned();
        if after.len() != before.len()
            || (first..end).any(|at| word(text, &before[at]) != word(printed, &after[at]))
        {
            return Err(fail(Code::Unparsable, "the layout lost a token"));
        }
        let from = after[first].span.start..after[end - 1].span.end;
        let target = indent(original, source.index.nodes()[target].range.start);
        let strings: Vec<_> = after
            .iter()
            .filter(|item| item.kind == Some(TokenKind::StringLiteral))
            .map(|item| item.span.clone())
            .collect();
        let mut text = shift(printed, from, &strings, target, eol);
        // A comma the layout may drop is still the sender's.
        let sent = &plan.code[*operation];
        let last = lex_lossless(sent)
            .pieces()
            .iter()
            .rev()
            .find(|piece| !matches!(piece.kind, PieceKind::Whitespace | PieceKind::LineBreak))
            .map(|piece| piece.kind);
        if last == Some(PieceKind::Token(TokenKind::Comma)) && !text.ends_with(',') {
            text.push(',');
        }
        formatted[*operation] = text;
    }
    Ok(formatted)
}
