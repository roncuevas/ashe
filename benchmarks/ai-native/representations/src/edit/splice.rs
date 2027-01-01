//! Puts the edits into the original bytes and remembers where each came from.

use std::ops::Range;

/// One replacement of bytes of the original: `prefix`, the code of an
/// operation and `suffix` instead of `start..end`.
#[derive(Debug)]
pub(super) struct Edit {
    pub start: usize,
    pub end: usize,
    pub prefix: String,
    pub suffix: String,
    /// The operation it comes from.
    pub operation: usize,
    /// Whether the code of the operation goes between the two.
    pub has_code: bool,
}

/// Where a stretch of the candidate comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// Bytes of the original, from this offset.
    Original(usize),
    /// The code of this operation.
    Code(usize),
    /// Line breaks, indentation and the comma around code.
    Glue,
}

pub(super) struct Candidate {
    pub text: String,
    /// In order, covering the text.
    pub segments: Vec<(Range<usize>, Origin)>,
    /// Where each operation landed: its code, or the point it removed.
    pub places: Vec<(usize, Range<usize>)>,
}

/// `edits` are sorted and do not overlap; `code[operation]` is what each writes.
pub(super) fn splice(original: &str, edits: &[Edit], code: &[String]) -> Candidate {
    let mut out = Candidate {
        text: String::with_capacity(original.len()),
        segments: Vec::new(),
        places: Vec::new(),
    };
    let mut last = 0;
    let push = |out: &mut Candidate, text: &str, origin| {
        let start = out.text.len();
        out.text.push_str(text);
        if !text.is_empty() {
            out.segments.push((start..out.text.len(), origin));
        }
        start..out.text.len()
    };
    for edit in edits {
        push(
            &mut out,
            &original[last..edit.start],
            Origin::Original(last),
        );
        push(&mut out, &edit.prefix, Origin::Glue);
        if edit.has_code {
            let place = push(
                &mut out,
                &code[edit.operation],
                Origin::Code(edit.operation),
            );
            out.places.push((edit.operation, place));
        } else if edit.start != edit.end {
            let at = out.text.len();
            out.places.push((edit.operation, at..at));
        }
        push(&mut out, &edit.suffix, Origin::Glue);
        last = edit.end;
    }
    push(&mut out, &original[last..], Origin::Original(last));
    out
}
