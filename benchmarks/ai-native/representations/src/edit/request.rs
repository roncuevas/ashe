//! Version 1 of the request. Unknown and duplicate keys and wrong types reject.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use super::{Code, Rejection};

pub const MAX_REQUEST: usize = 1 << 20;
const MAX_OPERATIONS: usize = 64;
const MAX_CODE: usize = 65536;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub version: u64,
    pub file: String,
    pub digest: String,
    pub operations: Vec<Operation>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Operation {
    Replace {
        node: NodeRef,
        code: String,
        #[serde(default, rename = "removeComments")]
        remove_comments: Vec<u32>,
    },
    Insert {
        anchor: NodeRef,
        position: Position,
        code: String,
    },
    Delete {
        node: NodeRef,
        #[serde(default, rename = "removeComments")]
        remove_comments: Vec<u32>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NodeRef {
    pub id: u64,
    pub kind: String,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Position {
    Before,
    After,
}

impl Operation {
    pub fn target(&self) -> &NodeRef {
        match self {
            Self::Replace { node, .. } | Self::Delete { node, .. } => node,
            Self::Insert { anchor, .. } => anchor,
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Replace { code, .. } | Self::Insert { code, .. } => Some(code),
            Self::Delete { .. } => None,
        }
    }

    pub fn authorized(&self) -> &[u32] {
        match self {
            Self::Replace {
                remove_comments, ..
            }
            | Self::Delete {
                remove_comments, ..
            } => remove_comments,
            Self::Insert { .. } => &[],
        }
    }
}

fn invalid(message: impl Into<String>) -> Rejection {
    Rejection::new(Code::InvalidRequest, message)
}

/// The derived readers also take an array for an object; the schema does not.
fn only_objects(value: &Value) -> bool {
    let object = |value: &Value| value.is_object();
    value.is_object()
        && value["operations"].as_array().is_some_and(|operations| {
            operations.iter().all(|operation| {
                object(operation)
                    && ["node", "anchor"]
                        .iter()
                        .all(|key| operation.get(key).is_none_or(object))
            })
        })
}

pub(super) fn read(bytes: &[u8]) -> Result<Request, Rejection> {
    if bytes.len() > MAX_REQUEST {
        return Err(invalid("the request is over 1 MiB"));
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    if let Some(version) = value.get("version").and_then(Value::as_u64)
        && version != 1
    {
        let message = format!("version {version} is not supported");
        return Err(Rejection::new(Code::UnsupportedVersion, message));
    }
    if !only_objects(&value) {
        return Err(invalid("expected an object"));
    }
    // Read from the bytes again: a `Value` keeps one of two equal keys silently.
    let request: Request = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    let hex = request.digest.strip_prefix("sha256:");
    let lower_hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    if !hex.is_some_and(|hex| hex.len() == 64 && hex.chars().all(lower_hex)) {
        return Err(invalid("`digest` is `sha256:` and 64 hex digits"));
    }
    if request.version != 1 || request.file.is_empty() {
        return Err(invalid("`version` is 1 and `file` is not empty"));
    }
    if !(1..=MAX_OPERATIONS).contains(&request.operations.len()) {
        return Err(invalid("1 to 64 operations"));
    }
    for (at, operation) in request.operations.iter().enumerate() {
        if let Some(code) = operation.code()
            && !(1..=MAX_CODE).contains(&code.chars().count())
        {
            return Err(invalid("`code` has 1 to 65536 characters").at(at));
        }
        let mut seen = HashSet::new();
        if !operation.authorized().iter().all(|id| seen.insert(id)) {
            return Err(invalid("`removeComments` repeats an id").at(at));
        }
    }
    Ok(request)
}
