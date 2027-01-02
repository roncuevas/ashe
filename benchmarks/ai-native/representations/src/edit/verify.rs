//! Steps 5 to 8: the candidate parses, changes only what was asked, and checks
//! as `ashe check` would.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use ashe_parser::{CommentOwner, NodeIndex};

use super::plan::Plan;
use super::splice::{Candidate, Origin};
use super::{Code, Rejection};
use crate::source::Source;
use crate::units::{Category, category, is_unit, line_of, line_start, unit_parent};

fn absorbed(message: &str) -> Vec<Rejection> {
    vec![Rejection::new(Code::Absorbed, message)]
}

/// Where each token of the candidate comes from.
#[derive(Clone, Copy, PartialEq)]
enum From {
    Original(usize),
    Code(usize),
    Comma,
}

fn origin(candidate: &Candidate, range: Range<usize>) -> Option<(Origin, Range<usize>)> {
    let at = candidate
        .segments
        .partition_point(|(segment, _)| segment.end <= range.start);
    let (segment, origin) = candidate.segments.get(at)?;
    (range.end <= segment.end).then(|| (*origin, segment.clone()))
}

/// The candidate token made of each original token that survives, and the
/// origin of every candidate token.
fn trace(
    plan: &Plan,
    source: &Source<'_>,
    candidate: &Candidate,
    found: &Source<'_>,
) -> Option<(Vec<Option<usize>>, Vec<From>)> {
    let mut kept = vec![None; source.tokens.len()];
    let mut from = Vec::with_capacity(found.tokens.len());
    for (at, token) in found.tokens.iter().enumerate() {
        let (origin, segment) = origin(candidate, token.span.start..token.span.end)?;
        from.push(match origin {
            Origin::Original(start) => {
                let start = start + token.span.start - segment.start;
                let original = source
                    .tokens
                    .binary_search_by_key(&start, |token| token.span.start)
                    .ok()?;
                if source.tokens[original].text != token.text {
                    return None;
                }
                kept[original] = Some(at);
                From::Original(original)
            }
            Origin::Code(operation) => From::Code(operation),
            Origin::Glue if token.text == "," => From::Comma,
            Origin::Glue => return None,
        });
    }
    let survives = |start: usize| {
        !plan
            .edits
            .iter()
            .any(|edit| edit.start <= start && start < edit.end)
    };
    let complete = source
        .tokens
        .iter()
        .zip(&kept)
        .all(|(token, kept)| kept.is_some() || !survives(token.span.start));
    complete.then_some((kept, from))
}

fn tokens_in(source: &Source<'_>, range: ashe_ast::Span) -> Range<usize> {
    let first = source
        .tokens
        .partition_point(|token| token.span.start < range.start);
    let end = source
        .tokens
        .partition_point(|token| token.span.start < range.end);
    first..end
}

fn within(index: &NodeIndex<'_>, node: usize, outer: usize) -> bool {
    let mut at = Some(node);
    while let Some(node) = at {
        if node == outer {
            return true;
        }
        at = index.nodes()[node].parent.map(|id| id.index());
    }
    false
}

/// Step 6: the unit tree of the candidate is the original's with exactly the
/// requested changes.
fn structure(
    plan: &Plan,
    source: &Source<'_>,
    found: &Source<'_>,
    kept: &[Option<usize>],
    from: &[From],
) -> Result<(), Vec<Rejection>> {
    let (old, new) = (&source.index, &found.index);
    // Candidate units by kind and tokens.
    let mut units: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (at, node) in new.nodes().iter().enumerate() {
        if is_unit(node) {
            let tokens = tokens_in(found, node.range);
            units
                .entry((tokens.start, tokens.end))
                .or_default()
                .push(at);
        }
    }
    let mut code_tokens: Vec<Vec<usize>> = vec![Vec::new(); plan.targets.len()];
    for (at, origin) in from.iter().enumerate() {
        if let From::Code(operation) = origin {
            code_tokens[*operation].push(at);
        }
    }
    // The image of each original unit that stays.
    let mut image: HashMap<usize, usize> = HashMap::new();
    let mut matched = HashSet::new();
    for (at, node) in old.nodes().iter().enumerate() {
        let gone = plan
            .targets
            .iter()
            .any(|&(target, position, _)| position.is_none() && within(old, at, target));
        if !is_unit(node) || gone {
            continue;
        }
        // The first and last tokens it should have: what is left of its own,
        // and the code of the operations inside it.
        let own = &kept[tokens_in(source, node.range)];
        let mut first = own.iter().flatten().next().copied();
        let mut last = own.iter().rev().flatten().next().copied();
        for (operation, &(target, _, _)) in plan.targets.iter().enumerate() {
            if target != at && within(old, target, at) {
                let code = &code_tokens[operation];
                first = first.into_iter().chain(code.first().copied()).min();
                last = last.max(code.last().copied());
            }
        }
        let (Some(first), Some(last)) = (first, last) else {
            return Err(absorbed("a unit lost all its tokens"));
        };
        let same = units.get(&(first, last + 1)).and_then(|list| {
            list.iter()
                .find(|&&other| new.nodes()[other].kind == node.kind && !matched.contains(&other))
        });
        let Some(&same) = same else {
            return Err(absorbed("a unit that was not named changed"));
        };
        matched.insert(same);
        image.insert(at, same);
    }
    for (&old_unit, &new_unit) in &image {
        let expected = unit_parent(old, old_unit).and_then(|parent| image.get(&parent).copied());
        if unit_parent(new, new_unit) != expected {
            return Err(absorbed("a unit that was not named moved"));
        }
    }
    // What is left must be the new units, and must be all of the code.
    let mut tops: Vec<Vec<Range<usize>>> = vec![Vec::new(); plan.targets.len()];
    for (at, node) in new.nodes().iter().enumerate() {
        if !is_unit(node) || matched.contains(&at) {
            continue;
        }
        let tokens = tokens_in(found, node.range);
        let Some(From::Code(operation)) = from.get(tokens.start).copied() else {
            return Err(absorbed("`code` takes in text around it"));
        };
        if !from[tokens.clone()]
            .iter()
            .all(|o| *o == From::Code(operation))
        {
            return Err(absorbed("`code` takes in text around it"));
        }
        let parent = unit_parent(new, at);
        if parent.is_some_and(|parent| !matched.contains(&parent)) {
            continue;
        }
        let (target, _, _) = plan.targets[operation];
        let expected = unit_parent(old, target).and_then(|parent| image.get(&parent).copied());
        let kind = old.nodes()[target].kind;
        if parent != expected || category(node.kind) != category(kind) {
            let message = "`code` is not a unit of the category it goes with";
            return Err(vec![Rejection::new(Code::Absorbed, message).at(operation)]);
        }
        tops[operation].push(tokens);
    }
    for (operation, &(target, position, has_code)) in plan.targets.iter().enumerate() {
        if !has_code {
            continue;
        }
        let list = &tops[operation];
        let fields = category(old.nodes()[target].kind) == Category::Field;
        let covered = code_tokens[operation].iter().all(|&token| {
            list.iter().any(|unit| unit.contains(&token))
                || (fields && found.tokens[token].text == ",")
        });
        let count = position.is_some() || list.len() == 1;
        if list.is_empty() || !covered || !count {
            let message = if position.is_some() {
                "`code` is not one or more whole units"
            } else {
                "`code` is not exactly one unit"
            };
            return Err(vec![Rejection::new(Code::Absorbed, message).at(operation)]);
        }
    }
    Ok(())
}

/// No comment that stays may change what it is: one above stays above the same
/// token (or the code that replaced it), one at the end of a line stays one,
/// and a free one stays free.
fn comment_owners(
    plan: &Plan,
    source: &Source<'_>,
    candidate: &Candidate,
    found: &Source<'_>,
    kept: &[Option<usize>],
) -> Result<(), Vec<Rejection>> {
    let new = &found.owners;
    let at: HashMap<usize, CommentOwner> = new
        .iter()
        .map(|comment| (comment.span.start, comment.owner))
        .collect();
    let moved = || absorbed("a comment would change its owner");
    for comment in &source.owners {
        let start = comment.span.start;
        let removed = |edit: &super::splice::Edit| edit.start <= start && start < edit.end;
        if plan.edits.iter().any(removed) {
            continue;
        }
        let place = candidate.segments.iter().find_map(|(segment, origin)| {
            let Origin::Original(from) = *origin else {
                return None;
            };
            (from <= start && start - from < segment.len()).then(|| segment.start + start - from)
        });
        let Some(place) = place else {
            return Err(moved());
        };
        let tokens = &source.tokens;
        let next = tokens.partition_point(|token| token.span.start < start);
        let same = match (comment.owner, at.get(&place)) {
            (CommentOwner::Free(_), Some(CommentOwner::Free(_))) => true,
            // The token under it is the same one, or the new unit that took its place.
            (CommentOwner::Leading(_), Some(CommentOwner::Leading(_))) => {
                kept.get(next).copied().flatten().is_none_or(|token| {
                    let after = found.tokens.partition_point(|t| t.span.start < place);
                    after == token
                })
            }
            (CommentOwner::Trailing(_), Some(CommentOwner::Trailing(_))) => true,
            _ => false,
        };
        if !same {
            return Err(moved());
        }
    }
    Ok(())
}

fn position_of(text: &str, offset: usize) -> (usize, usize) {
    let column = text[line_start(text, offset)..offset].chars().count() + 1;
    (line_of(text, offset), column)
}

fn failed(stage: &'static str, message: String, line: usize, column: usize) -> Rejection {
    let mut rejection = Rejection::new(Code::CheckFailed, message);
    rejection.stage = Some(stage);
    rejection.line = Some(line);
    rejection.column = Some(column);
    rejection
}

/// The steps of `ashe check` before code is generated: analysis and lowering.
pub(crate) fn lower(
    library: bool,
    text: &str,
    program: &ashe_ast::Program,
) -> Result<ashe_ir::Program, Vec<Rejection>> {
    let analysis = if library {
        ashe_semantics::analyze_library(text, program)
    } else {
        ashe_semantics::analyze(text, program)
    };
    let analysis = analysis.map_err(|errors| {
        errors
            .iter()
            .map(|e| failed("analyze", e.message(), e.line, e.column))
            .collect::<Vec<_>>()
    })?;
    ashe_ir::lower(program, &analysis).map_err(|errors| {
        errors
            .iter()
            .map(|e| {
                let (line, column) = position_of(text, e.span.start);
                failed("lower", format!("{:?}", e.kind), line, column)
            })
            .collect::<Vec<_>>()
    })
}

/// Step 8, the sequence of `ashe check`. Whether the file is a library is read
/// from the original, so removing `main` does not turn it into one.
pub(crate) fn check(
    library: bool,
    text: &str,
    program: &ashe_ast::Program,
) -> Result<(), Vec<Rejection>> {
    let ir = lower(library, text, program)?;
    ashe_codegen_llvm::emit(&ir).map_err(|errors| {
        errors
            .iter()
            .map(|e| {
                let (line, column) = position_of(text, e.span.start);
                failed("emit", format!("{:?}", e.kind), line, column)
            })
            .collect::<Vec<_>>()
    })?;
    Ok(())
}

/// Steps 5 to 7. It gives back the program alone, so that the two indexes are
/// gone before the memory `check` needs is taken.
pub(super) fn frames(
    plan: &Plan,
    source: Source<'_>,
    candidate: &Candidate,
) -> Result<ashe_ast::Program, Vec<Rejection>> {
    let found = Source::read(&candidate.text).map_err(|refusal| {
        let message = format!("the result does not read: {refusal}");
        vec![Rejection::new(Code::Unparsable, message)]
    })?;
    let Some((kept, from)) = trace(plan, &source, candidate, &found) else {
        return Err(absorbed("the text around an edit reads differently"));
    };
    structure(plan, &source, &found, &kept, &from)?;
    comment_owners(plan, &source, candidate, &found, &kept)?;
    Ok(found.program)
}
