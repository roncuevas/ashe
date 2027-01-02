//! AI-5.2b: `replace`, `insert` and `delete` over one text, by node handle
//! (`docs/AI_NATIVE_AI5_2B_PROTOCOL.md`). Nothing is written: the new text is
//! returned, and only when every check passes.

mod layout;
#[cfg(test)]
mod parity;
mod plan;
mod request;
mod splice;
mod verify;

pub(crate) use verify::{check, lower};

use serde::Serialize;

pub use request::MAX_REQUEST;

use crate::units::digest;

/// Why a request is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Code {
    #[serde(rename = "edit.invalid_request")]
    InvalidRequest,
    #[serde(rename = "edit.unsupported_version")]
    UnsupportedVersion,
    #[serde(rename = "edit.wrong_file")]
    WrongFile,
    #[serde(rename = "edit.stale_digest")]
    StaleDigest,
    #[serde(rename = "edit.unsupported_source")]
    UnsupportedSource,
    #[serde(rename = "edit.imports_unsupported")]
    ImportsUnsupported,
    #[serde(rename = "edit.unknown_node")]
    UnknownNode,
    #[serde(rename = "edit.kind_mismatch")]
    KindMismatch,
    #[serde(rename = "edit.overlap")]
    Overlap,
    #[serde(rename = "edit.ambiguous_position")]
    AmbiguousPosition,
    #[serde(rename = "edit.comment_loss")]
    CommentLoss,
    #[serde(rename = "edit.unknown_comment")]
    UnknownComment,
    #[serde(rename = "edit.unparsable")]
    Unparsable,
    #[serde(rename = "edit.absorbed")]
    Absorbed,
    #[serde(rename = "edit.check_failed")]
    CheckFailed,
}

/// A comment an operation removes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Removed {
    pub id: u32,
    /// `documentation`, `node` or `free`.
    pub class: &'static str,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Rejection {
    pub code: Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<usize>,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<Removed>,
    /// `analyze`, `lower` or `emit`, for `edit.check_failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}

impl Rejection {
    pub(crate) fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            operation: None,
            message: message.into(),
            comments: Vec::new(),
            stage: None,
            line: None,
            column: None,
        }
    }

    pub(crate) fn at(mut self, operation: usize) -> Self {
        self.operation = Some(operation);
        self
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub operation: usize,
    pub first_line: usize,
    pub last_line: usize,
}

/// A byte changed outside what the request names: the comma of section 3.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Adjustment {
    pub operation: usize,
    pub kind: &'static str,
    /// Byte of the original.
    pub offset: usize,
    /// Line of the original.
    pub line: usize,
    pub added: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub digest_before: String,
    pub digest_after: String,
    pub source: String,
    pub changed: Vec<Changed>,
    pub removed_comments: Vec<Removed>,
    pub adjustments: Vec<Adjustment>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Outcome {
    Applied(Box<Applied>),
    Rejected { errors: Vec<Rejection> },
}

#[derive(Debug, Serialize)]
pub struct Response {
    pub version: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

impl Response {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a response has no map with other keys") + "\n"
    }
}

/// Applies `request` to `text`, which the caller read under the name `file`.
pub fn apply(file: &str, text: &str, request: &[u8]) -> Response {
    let outcome = match run(file, text, request) {
        Ok(applied) => Outcome::Applied(Box::new(applied)),
        Err(errors) => Outcome::Rejected { errors },
    };
    Response {
        version: 1,
        outcome,
    }
}

fn run(file: &str, text: &str, request: &[u8]) -> Result<Applied, Vec<Rejection>> {
    let one = |rejection| vec![rejection];
    let request = request::read(request).map_err(one)?;
    if request.file != file {
        let message = format!("the request is for `{}`", request.file);
        return Err(one(Rejection::new(Code::WrongFile, message)));
    }
    let before = digest(text);
    if request.digest != before {
        let message = "the text is not the one the handles come from";
        return Err(one(Rejection::new(Code::StaleDigest, message)));
    }
    let (source, plan) = plan::plan(text, &request.operations).map_err(one)?;
    let formatted = layout::format(text, &source, &plan).map_err(one)?;
    let candidate = splice::splice(text, &plan.edits, &formatted);
    let program = verify::frames(&plan, source, &candidate)?;
    verify::check(plan.library, &candidate.text, &program)?;
    let lines = |range: &std::ops::Range<usize>| {
        let first = crate::units::line_of(&candidate.text, range.start);
        let last = crate::units::line_of(&candidate.text, range.end);
        (first, last)
    };
    let mut changed: Vec<Changed> = candidate
        .places
        .iter()
        .map(|(operation, range)| {
            let (first_line, last_line) = lines(range);
            Changed {
                operation: *operation,
                first_line,
                last_line,
            }
        })
        .collect();
    changed.sort_by_key(|changed| changed.operation);
    Ok(Applied {
        digest_before: before,
        digest_after: digest(&candidate.text),
        changed,
        removed_comments: plan.removed,
        adjustments: plan.adjustments,
        source: candidate.text,
    })
}
