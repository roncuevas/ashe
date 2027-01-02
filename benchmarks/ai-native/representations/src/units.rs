//! The units an edit names: the nodes that start a line of human source.

use ashe_ast::NodeKind;
use ashe_parser::{Node, NodeIndex};
use sha2::{Digest, Sha256};

use crate::source::starts_a_line;

/// What may stand where another unit stood.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Category {
    Import,
    Declaration,
    Field,
    EnumCase,
    Requirement,
    ForeignFunction,
    SwitchCase,
    Statement,
}

pub(crate) fn category(kind: NodeKind) -> Category {
    use NodeKind::*;
    match kind {
        Import => Category::Import,
        Function | Struct | Enum | Protocol | TypeAlias | ForeignBlock => Category::Declaration,
        Field => Category::Field,
        EnumCase => Category::EnumCase,
        Requirement => Category::Requirement,
        ForeignFunction => Category::ForeignFunction,
        SwitchCase => Category::SwitchCase,
        _ => Category::Statement,
    }
}

pub(crate) fn is_unit(node: &Node) -> bool {
    starts_a_line(node.kind, node.text)
}

/// The nearest unit around the `at`-th node.
pub(crate) fn unit_parent(index: &NodeIndex<'_>, at: usize) -> Option<usize> {
    let mut parent = index.nodes()[at].parent;
    while let Some(id) = parent {
        let node = &index.nodes()[id.index()];
        if is_unit(node) {
            return Some(id.index());
        }
        parent = node.parent;
    }
    None
}

/// The wire name of a node kind: `ExpressionStatement` is `expression_statement`.
pub(crate) fn kind_name(kind: NodeKind) -> String {
    let mut name = String::new();
    for c in format!("{kind:?}").chars() {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push('_');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

/// The identity of one text, as `context` and `references` spell it.
pub(crate) fn digest(text: &str) -> String {
    let mut out = String::from("sha256:");
    for byte in Sha256::digest(text.as_bytes()) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub(crate) fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |found| found + 1)
}

/// Past the line break of the line holding `at`, or the end of the text.
pub(crate) fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |found| at + found + 1)
}

pub(crate) fn line_of(text: &str, at: usize) -> usize {
    text.as_bytes()[..at]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

/// The spaces and tabs that open the line holding `at`.
pub(crate) fn indent(text: &str, at: usize) -> &str {
    let line = &text[line_start(text, at)..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}
