//! Output formats and the response budget shared by the query commands
//! (AI-5.1, `docs/AI_NATIVE_AI5_1_DESIGN.md`).
//!
//! Each command renders its JSON document as before. The other formats are
//! transformations of that document, so they carry the same data.

#[cfg(test)]
mod decode;
pub(crate) mod text;

use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Format {
    Json,
    JsonMin,
    Text,
}

impl Format {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "json" => Some(Self::Json),
            "json-min" => Some(Self::JsonMin),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    /// The pretty JSON document `json` in this format.
    pub(crate) fn apply(self, json: String) -> String {
        match self {
            Self::Json => json,
            Self::JsonMin => minify(&json),
            Self::Text => {
                text::from_json(&serde_json::from_str(&json).expect("a rendered document is JSON"))
            }
        }
    }
}

/// Removes the layout of a JSON document and nothing else.
fn minify(json: &str) -> String {
    let mut out = Vec::with_capacity(json.len() / 2);
    let (mut in_string, mut escaped) = (false, false);
    // Every byte that matters is ASCII, so the rest is copied as it is.
    for &byte in json.as_bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else if byte == b'"' {
            in_string = true;
        } else if matches!(byte, b' ' | b'\n' | b'\r' | b'\t') {
            continue;
        }
        out.push(byte);
    }
    String::from_utf8(out).expect("only ASCII bytes were removed")
}

/// Fills the empty top-level array `key` of a pretty-printed document. Elements
/// are serialized one at a time, so the whole array is never one JSON tree; the
/// result is what printing the whole document at once gives.
pub(crate) fn fill(document: &str, key: &str, elements: impl Iterator<Item = String>) -> String {
    // The quotes of a string are escaped, so only the key can match.
    let empty = format!("\n  \"{key}\": []");
    let (head, tail) = document
        .split_once(&empty)
        .expect("the document has the empty array");
    let mut out = format!("{head}\n  \"{key}\": [");
    let mut separator = "";
    for text in elements {
        out.push_str(separator);
        for line in text.lines() {
            out.push_str("\n    ");
            out.push_str(line);
        }
        separator = ",";
    }
    if !separator.is_empty() {
        out.push_str("\n  ");
    }
    out.push(']');
    out.push_str(tail);
    out
}

pub(crate) fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("a document serializes")
}

/// The unit `--max-response` counts: UTF-8 bytes of the whole of stdout.
pub(crate) const RESPONSE_UNIT: &str = "utf8ResponseBytes";

/// The bytes `response` takes on stdout, with its final line break.
pub(crate) fn size(response: &str) -> usize {
    response.len() + usize::from(!response.ends_with('\n'))
}

/// Prints one response, ending with exactly one line break.
pub(crate) fn print(response: &str) {
    if response.ends_with('\n') {
        print!("{response}");
    } else {
        println!("{response}");
    }
}

/// The largest `n` in `low..=high` whose response fits, or `None` when not even
/// `low` does. The size must not shrink as `n` grows.
pub(crate) fn largest_fitting(
    low: usize,
    high: usize,
    limit: usize,
    mut render: impl FnMut(usize) -> String,
) -> Option<usize> {
    if size(&render(low)) > limit {
        return None;
    }
    let (mut fits, mut beyond) = (low, high + 1);
    while beyond - fits > 1 {
        let middle = fits + (beyond - fits) / 2;
        if size(&render(middle)) <= limit {
            fits = middle;
        } else {
            beyond = middle;
        }
    }
    Some(fits)
}

/// The smallest limit that holds the smallest response, which states its limit
/// and so grows with the digits of it.
pub(crate) fn needed(mut render: impl FnMut(usize) -> String) -> usize {
    let mut limit = size(&render(0));
    loop {
        let next = size(&render(limit));
        if next <= limit {
            return limit;
        }
        limit = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_keeps_values_that_could_be_taken_for_structure() {
        // A path with spaces, names and types that need quoting, and source
        // that looks like the lines around it, in two languages of bytes.
        let source = "f() {\n\nitem 0 source F0 1 2 source - - 3 x\nomitted 1 2 y\r\n// é 🦀 \"\n}";
        let span = json!({ "start": 1, "end": 9 });
        let context = json!({
            "schemaVersion": 1, "command": "context", "success": true,
            "budget": { "unit": "utf8CodeBytes", "limit": 900, "used": source.len() },
            "target": "P.a#function:f", "truncated": true,
            "responseBudget": { "unit": RESPONSE_UNIT, "limit": 4000 }, "omittedCount": 3,
            "items": [{
                "tier": 0, "form": "source", "id": "P.a#function:f", "text": source,
                "file": "Sources/a b/\"c\".ashe", "range": span, "origin": "source",
                "visibility": null, "uses": [span, span],
            }],
            "omitted": [{ "id": "P.a#function:g", "tier": 2, "bytes": 5 }],
            "files": [{ "file": "Sources/a b/\"c\".ashe", "sha256": "ab" }],
        });
        let types = json!({
            "schemaVersion": 1, "command": "types", "success": true,
            "total": 3, "truncated": false,
            "files": [{ "file": " leading and trailing ", "sha256": "ab" }],
            "types": [
                { "range": span, "location": { "line": 1, "column": 2 },
                  "type": "(Int, Array<Int>)", "symbols": [] },
                { "range": span, "location": { "line": 1, "column": 2 },
                  "type": "-", "symbols": ["P.a#struct:S", "with space, and -"] },
                { "range": span, "location": { "line": 1, "column": 2 },
                  "type": "\"q\"\n", "symbols": ["P.a#struct:S"] },
            ],
        });
        for document in [context, types] {
            let text = text::from_json(&document);
            assert_eq!(decode::decode(&text), document, "{text}");
        }
    }

    #[test]
    fn minify_keeps_every_value() {
        let value = json!({
            "a \" \\ b": [" \n\t{} [] \" \\", "é 🦀", null, -1.5, true, {}, []],
            "c": { "d": "" },
        });
        assert_eq!(
            minify(&pretty(&value)),
            serde_json::to_string(&value).unwrap()
        );
    }

    #[test]
    fn finds_the_largest_response_that_fits() {
        let render = |n: usize| "x".repeat(n);
        // One byte is the line break.
        assert_eq!(largest_fitting(1, 10, 1, render), None);
        assert_eq!(largest_fitting(1, 10, 2, render), Some(1));
        assert_eq!(largest_fitting(1, 10, 5, render), Some(4));
        assert_eq!(largest_fitting(1, 10, 99, render), Some(10));
        assert_eq!(largest_fitting(0, 0, 1, render), Some(0));
    }
}
