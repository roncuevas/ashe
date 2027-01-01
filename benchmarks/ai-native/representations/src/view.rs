//! The text with the handle of each unit in a margin, whole or one declaration.

use std::ops::Range;

use ashe_parser::{CommentOwner, NameRole, NodeIndex};
use serde::Serialize;

use crate::Refusal;
use crate::source::Source;
use crate::units::{digest, is_unit, kind_name, line_of, unit_parent};

/// What to show.
pub enum Selection<'a> {
    Whole,
    /// A top-level declaration, or `Type.member`.
    Declaration(&'a str),
    /// A node of the text with this digest.
    Node {
        id: usize,
        digest: &'a str,
    },
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Candidate {
    pub id: usize,
    pub kind: String,
    pub line: usize,
}

#[derive(Debug)]
pub enum ViewError {
    Source(Refusal),
    StaleDigest,
    UnknownNode(usize),
    /// No declaration, or more than one, has the name.
    Name {
        name: String,
        candidates: Vec<Candidate>,
    },
}

impl std::fmt::Display for ViewError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source(refusal) => write!(formatter, "edit.unsupported_source: {refusal}"),
            Self::StaleDigest => write!(
                formatter,
                "edit.stale_digest: the text is not the one the id comes from"
            ),
            Self::UnknownNode(id) => {
                write!(
                    formatter,
                    "edit.unknown_node: node {id} is not a unit of this text"
                )
            }
            Self::Name { name, candidates } => {
                let list = serde_json::to_string(candidates).map_err(|_| std::fmt::Error)?;
                let count = candidates.len();
                write!(formatter, "`{name}` names {count} declarations: {list}")
            }
        }
    }
}

impl std::error::Error for ViewError {}

/// The name a declaration or member introduces.
fn name<'a>(index: &NodeIndex<'a>, at: usize) -> Option<&'a str> {
    let range = index.nodes()[at].range;
    index
        .names_from(range.start)
        .iter()
        .take_while(|name| name.span.end <= range.end)
        .find(|name| name.role == NameRole::Declaration)
        .map(|name| index.text(name.span))
}

fn named(index: &NodeIndex<'_>, wanted: &str) -> Vec<usize> {
    let (outer, member) = match wanted.split_once('.') {
        Some((outer, member)) => (outer, Some(member)),
        None => (wanted, None),
    };
    let units = || {
        index
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, node)| is_unit(node))
            .map(|(at, _)| at)
    };
    let top =
        units().filter(|&at| unit_parent(index, at).is_none() && name(index, at) == Some(outer));
    match member {
        None => top.collect(),
        Some(member) => {
            let owners: Vec<_> = top.collect();
            units()
                .filter(|&at| {
                    unit_parent(index, at).is_some_and(|parent| owners.contains(&parent))
                        && name(index, at) == Some(member)
                })
                .collect()
        }
    }
}

/// The `file` and `digest` of a request, then the lines, each as its handles, a
/// tab and the original line.
pub fn view(file: &str, text: &str, selection: Selection<'_>) -> Result<String, ViewError> {
    let source = Source::read(text).map_err(ViewError::Source)?;
    let index = &source.index;
    let digest = digest(text);
    let node = match selection {
        Selection::Whole => None,
        Selection::Declaration(wanted) => {
            let found = named(index, wanted);
            let [only] = found[..] else {
                let candidates = found
                    .iter()
                    .map(|&at| Candidate {
                        id: at,
                        kind: kind_name(index.nodes()[at].kind),
                        line: line_of(text, index.nodes()[at].range.start),
                    })
                    .collect();
                let name = wanted.to_owned();
                return Err(ViewError::Name { name, candidates });
            };
            Some(only)
        }
        Selection::Node { id, digest: from } => {
            if from != digest {
                return Err(ViewError::StaleDigest);
            }
            if !index.nodes().get(id).is_some_and(is_unit) {
                return Err(ViewError::UnknownNode(id));
            }
            Some(id)
        }
    };
    let shown: Range<usize> = match node {
        None => 1..usize::MAX,
        Some(at) => {
            let range = index.nodes()[at].range;
            let leading = index.comments().into_iter().find(|comment| {
                matches!(comment.owner, CommentOwner::Leading(id)
                    if index.nodes()[id.index()].range.start == range.start)
            });
            let first = leading.map_or(range.start, |comment| comment.span.start);
            line_of(text, first)..line_of(text, range.end) + 1
        }
    };
    let mut margins: Vec<String> = vec![String::new(); line_of(text, text.len())];
    // Nodes come in the order of their text, so lines are counted once.
    let (mut line, mut counted) = (0, 0);
    for (at, node) in index.nodes().iter().enumerate() {
        if is_unit(node) {
            line += line_of(&text[counted..], node.range.start - counted) - 1;
            counted = node.range.start;
            let margin = &mut margins[line];
            if !margin.is_empty() {
                margin.push(' ');
            }
            margin.push_str(&format!("#{at}:{}", kind_name(node.kind)));
        }
    }
    let mut out = format!("file: {file}\ndigest: {digest}\n");
    for (at, line) in text.split_inclusive('\n').enumerate() {
        if shown.contains(&(at + 1)) {
            out.push_str(&margins[at]);
            out.push('\t');
            out.push_str(line);
        }
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}
