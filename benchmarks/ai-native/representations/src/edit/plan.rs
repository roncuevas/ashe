//! Steps 2 to 4: handles, the operation set and comments, down to byte edits.

use std::collections::{HashMap, HashSet};

use ashe_ast::{NodeKind, Span};
use ashe_parser::{Comment, CommentOwner, Node, NodeIndex};

use super::request::{Operation, Position};
use super::splice::Edit;
use super::{Adjustment, Code, Rejection, Removed};
use crate::source::Source;
use crate::units::{Category, category, indent, is_unit, kind_name, line_end, line_of, line_start};

pub(super) struct Plan {
    /// The original has no `fn main`.
    pub library: bool,
    /// The node each operation names, and what it does with it.
    pub targets: Vec<(usize, Option<Position>, bool)>,
    /// Sorted by where they start.
    pub edits: Vec<Edit>,
    /// The code of each operation, as sent; empty for `delete`.
    pub code: Vec<String>,
    pub removed: Vec<Removed>,
    pub adjustments: Vec<Adjustment>,
}

fn reject(code: Code, message: impl Into<String>, operation: usize) -> Rejection {
    Rejection::new(code, message).at(operation)
}

fn resolve(index: &NodeIndex<'_>, operation: &Operation, at: usize) -> Result<usize, Rejection> {
    let target = operation.target();
    let found = usize::try_from(target.id)
        .ok()
        .filter(|&id| index.nodes().get(id).is_some_and(is_unit));
    let Some(id) = found else {
        let message = format!("node {} is not a unit of this text", target.id);
        return Err(reject(Code::UnknownNode, message, at));
    };
    let kind = kind_name(index.nodes()[id].kind);
    if kind != target.kind {
        let message = format!("node {id} is a {kind}, not a {}", target.kind);
        return Err(reject(Code::KindMismatch, message, at));
    }
    Ok(id)
}

/// Section 4: no two operations on one node, inside one another or in one gap.
fn operation_set(
    index: &NodeIndex<'_>,
    targets: &[(usize, Option<Position>, bool)],
) -> Result<(), Rejection> {
    let nodes = index.nodes();
    let mut named = HashSet::new();
    for (at, &(node, _, _)) in targets.iter().enumerate() {
        if !named.insert(node) {
            return Err(reject(Code::Overlap, "a node is named twice", at));
        }
    }
    for (at, &(node, _, _)) in targets.iter().enumerate() {
        let mut parent = nodes[node].parent;
        while let Some(id) = parent {
            // Inside something that is replaced or deleted.
            let removed = |&(other, position, _): &(usize, Option<Position>, bool)| {
                other == id.index() && position.is_none()
            };
            if targets.iter().any(removed) {
                let message = "the node lies inside one that is replaced or deleted";
                return Err(reject(Code::Overlap, message, at));
            }
            parent = nodes[id.index()].parent;
        }
    }
    let mut gaps = HashSet::new();
    for (at, &(node, position, _)) in targets.iter().enumerate() {
        let Some(position) = position else { continue };
        let parent = nodes[node].parent;
        let earlier = nodes[..node]
            .iter()
            .filter(|other| other.parent == parent && is_unit(other))
            .count();
        let gap = earlier + usize::from(position == Position::After);
        if !gaps.insert((parent, gap)) {
            let message = "two insertions in one gap";
            return Err(reject(Code::AmbiguousPosition, message, at));
        }
    }
    Ok(())
}

/// Where a node stands on its lines.
struct Place<'a> {
    text: &'a str,
    start: usize,
    end: usize,
    /// Where its first leading comment starts, or itself.
    top: usize,
    /// Nothing but space stands before it on its first line.
    opens: bool,
    /// Nothing but a comment or its own comma follows it on its last line.
    closes: bool,
    /// Past its own comma, or its end.
    after_comma: usize,
}

impl<'a> Place<'a> {
    fn new(text: &'a str, source: &Source<'_>, comments: &[Comment], node: &Node) -> Self {
        let Span { start, end } = node.range;
        let leading = comments.iter().find(|comment| {
            matches!(comment.owner, CommentOwner::Leading(id)
                if source.index.nodes()[id.index()].range.start == start)
        });
        let next = source.tokens.iter().find(|token| token.span.start >= end);
        let after_comma = match next {
            Some(token) if node.kind == NodeKind::Field && token.text == "," => token.span.end,
            _ => end,
        };
        let rest = &text[after_comma..line_end(text, after_comma)];
        let rest = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        Self {
            text,
            start,
            end,
            top: leading.map_or(start, |comment| comment.span.start),
            opens: text[line_start(text, start)..start].trim().is_empty(),
            closes: rest.is_empty() || rest.starts_with("//"),
            after_comma,
        }
    }

    /// The bytes `delete` takes out.
    fn deleted(&self) -> (usize, usize) {
        let from = if self.top < self.start {
            line_start(self.text, self.top)
        } else if self.opens && self.closes {
            line_start(self.text, self.start)
        } else {
            self.start
        };
        let to = if self.opens && self.closes {
            line_end(self.text, self.after_comma)
        } else {
            self.after_comma
        };
        (from, to)
    }

    /// The point, prefix and suffix that put code above or below the node.
    fn inserted(&self, position: Position, eol: &str, apart: bool) -> (usize, String, String) {
        let indent = indent(self.text, self.start);
        let gap = if apart { eol } else { "" };
        match position {
            Position::Before if self.opens => (
                line_start(self.text, self.top),
                indent.to_owned(),
                format!("{eol}{gap}"),
            ),
            Position::Before => (self.start, String::new(), format!("{eol}{indent}")),
            Position::After => {
                let at = if self.closes {
                    let end = line_end(self.text, self.after_comma);
                    let line = &self.text[..end];
                    let line = line.strip_suffix('\n').unwrap_or(line);
                    line.strip_suffix('\r').unwrap_or(line).len()
                } else {
                    self.after_comma
                };
                (at, format!("{eol}{gap}{indent}"), String::new())
            }
        }
    }
}

fn class(index: &NodeIndex<'_>, owner: CommentOwner) -> &'static str {
    let declared = |id: ashe_parser::NodeId| {
        !matches!(
            category(index.nodes()[id.index()].kind),
            Category::Statement | Category::SwitchCase
        )
    };
    match owner {
        CommentOwner::Free(_) => "free",
        CommentOwner::Leading(id) if declared(id) => "documentation",
        CommentOwner::Leading(_) | CommentOwner::Trailing(_) => "node",
    }
}

/// Section 6: what a removed range holds and `code` does not repeat must be
/// named, comment by comment.
fn removed_comments(
    text: &str,
    source: &Source<'_>,
    range: (usize, usize),
    operation: &Operation,
    at: usize,
) -> Result<Vec<Removed>, Rejection> {
    let mut repeated: HashMap<&str, usize> = HashMap::new();
    if let Some(code) = operation.code() {
        for piece in ashe_lexer::lex_lossless(code).pieces() {
            if piece.kind == ashe_lexer::PieceKind::Comment {
                *repeated
                    .entry(&code[piece.span.start..piece.span.end])
                    .or_default() += 1;
            }
        }
    }
    let mut removed = Vec::new();
    for (id, comment) in source.owners.iter().enumerate() {
        let Span { start, end } = comment.span;
        if start < range.0 || start >= range.1 {
            continue;
        }
        match repeated.get_mut(&text[start..end]) {
            Some(left) if *left > 0 => *left -= 1,
            _ => removed.push(Removed {
                id: u32::try_from(id).expect("fewer than 2^32 comments"),
                class: class(&source.index, comment.owner),
                line: line_of(text, start),
                text: text[start..end].to_owned(),
            }),
        }
    }
    let authorized = operation.authorized();
    if let Some(id) = authorized
        .iter()
        .find(|id| !removed.iter().any(|comment| comment.id == **id))
    {
        let message = format!("this operation does not remove comment {id}");
        return Err(reject(Code::UnknownComment, message, at));
    }
    if removed
        .iter()
        .any(|comment| !authorized.contains(&comment.id))
    {
        let verb = if operation.code().is_some() {
            "replace"
        } else {
            "delete"
        };
        let message = format!("{verb} would remove {} comment(s)", removed.len());
        let mut rejection = reject(Code::CommentLoss, message, at);
        rejection.comments = removed;
        return Err(rejection);
    }
    Ok(removed)
}

/// The comma that `insert after` the last field of a struct needs.
fn field_comma(source: &Source<'_>, node: usize) -> Option<usize> {
    let nodes = source.index.nodes();
    let field = &nodes[node];
    let last = field.kind == NodeKind::Field
        && !nodes[node + 1..]
            .iter()
            .any(|other| other.kind == NodeKind::Field && other.parent == field.parent);
    let next = source
        .tokens
        .iter()
        .find(|token| token.span.start >= field.range.end);
    (last && next.is_none_or(|token| token.text != ",")).then_some(field.range.end)
}

pub(super) fn plan<'a>(
    text: &'a str,
    operations: &[Operation],
) -> Result<(Source<'a>, Plan), Rejection> {
    let mut source = Source::read(text)
        .map_err(|refusal| Rejection::new(Code::UnsupportedSource, refusal.to_string()))?;
    if !source.program.imports.is_empty() {
        let message = "version 1 reads one file without `import`";
        return Err(Rejection::new(Code::ImportsUnsupported, message));
    }
    let targets = operations
        .iter()
        .enumerate()
        .map(|(at, operation)| {
            let node = resolve(&source.index, operation, at)?;
            let position = match operation {
                Operation::Insert { position, .. } => Some(*position),
                _ => None,
            };
            Ok((node, position, operation.code().is_some()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    operation_set(&source.index, &targets)?;

    let comments = &source.owners;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut edits = Vec::new();
    let mut removed = Vec::new();
    let mut adjustments = Vec::new();
    for (at, operation) in operations.iter().enumerate() {
        let (node, position, has_code) = targets[at];
        let node_of = &source.index.nodes()[node];
        let place = Place::new(text, &source, comments, node_of);
        let (start, end, prefix, suffix) = match (position, has_code) {
            (Some(position), _) => {
                // One empty line between declarations, as 5.2a writes them.
                let apart = category(node_of.kind) == Category::Declaration;
                let (point, prefix, suffix) = place.inserted(position, eol, apart);
                if position == Position::After
                    && let Some(offset) = field_comma(&source, node)
                {
                    edits.push(Edit {
                        start: offset,
                        end: offset,
                        prefix: ",".into(),
                        suffix: String::new(),
                        operation: at,
                        has_code: false,
                    });
                    adjustments.push(Adjustment {
                        operation: at,
                        kind: "field_comma",
                        offset,
                        line: line_of(text, offset),
                        added: ",",
                    });
                }
                (point, point, prefix, suffix)
            }
            (None, true) => (place.start, place.end, String::new(), String::new()),
            (None, false) => {
                let (from, to) = place.deleted();
                (from, to, String::new(), String::new())
            }
        };
        if position.is_none() {
            let range = (start, end);
            removed.extend(removed_comments(text, &source, range, operation, at)?);
        }
        edits.push(Edit {
            start,
            end,
            prefix,
            suffix,
            operation: at,
            has_code,
        });
    }
    // Stable, so a comma stays ahead of code put at the same point.
    edits.sort_by_key(|edit| (edit.start, edit.end));
    if let Some(pair) = edits.windows(2).find(|pair| pair[0].end > pair[1].start) {
        let message = "two operations touch the same bytes";
        return Err(reject(Code::Overlap, message, pair[1].operation));
    }
    removed.sort_by_key(|comment| comment.id);
    let code = operations
        .iter()
        .map(|operation| operation.code().unwrap_or_default().to_owned())
        .collect();
    let library = !source.program.functions.iter().any(|f| f.name == "main");
    let plan = Plan {
        library,
        targets,
        edits,
        code,
        removed,
        adjustments,
    };
    // Nothing reads the original's tree again, and `check` needs the memory.
    source.program.functions = Vec::new();
    source.program.structs = Vec::new();
    source.program.enums = Vec::new();
    Ok((source, plan))
}
