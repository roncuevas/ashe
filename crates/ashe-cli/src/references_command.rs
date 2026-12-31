//! `ashe references --format json <package-root> (--symbol <id> | --file <path>
//! --offset <byte>)`: read-only uses of one top-level declaration, parameter,
//! local or member (AI-2 slice 2, phases 2a, 2b-1 and 2b-2). The query lives in
//! `ashe-query`.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use ashe_query::{Place, QueryError, ReferenceQuery, References};
use serde_json::{Value, json};

use crate::response::{self, Format};
use crate::{diagnostics, module_loader, report_external_error, report_json, usage_error};

const COMMAND: &str = "references";

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Some((root, query, format)) = parse(arguments) else {
        return usage_error();
    };
    if !root.join("Package.ashe").is_file() {
        return usage_error();
    }
    let generated = &module_loader::discover_generated_modules;
    match ashe_query::package_references(&root, generated, &query) {
        Ok(found) => {
            response::print(&format.apply(render(&found)));
            ExitCode::SUCCESS
        }
        Err(error) => {
            report(&root, error);
            ExitCode::FAILURE
        }
    }
}

fn report(root: &std::path::Path, error: QueryError) {
    match error {
        QueryError::Load(error) => module_loader::report_load_error(error, COMMAND, true),
        QueryError::Semantic { errors, files } => {
            report_json(COMMAND, diagnostics::semantics_from_files(&errors, &files));
        }
        QueryError::UnknownSymbol(id) => report_external_error(
            root,
            COMMAND,
            true,
            "query.unknown_symbol",
            format!("no declaration, local or member has the id `{id}`"),
        ),
        QueryError::NoSymbolAtPosition { file, offset } => report_external_error(
            root,
            COMMAND,
            true,
            "query.no_symbol_at_position",
            format!("no declaration, local or member is named at byte {offset} of `{file}`"),
        ),
        QueryError::AmbiguousPosition {
            file,
            offset,
            candidates,
        } => {
            let message = format!(
                "byte {offset} of `{file}` names several declarations: {}",
                candidates.join(", ")
            );
            report_json(
                COMMAND,
                vec![diagnostics::ambiguous(root, message, candidates)],
            );
        }
        QueryError::UnknownFile(_)
        | QueryError::NoTypeAtPosition { .. }
        | QueryError::NotRecorded(_)
        | QueryError::NotTopLevel(_)
        | QueryError::NoDeclarationAtPosition { .. } => {
            unreachable!("`references` asks for no types, and records what it asks")
        }
    }
}

/// `--format json`, the root and one selector, with flags in any order.
fn parse(arguments: &[OsString]) -> Option<(PathBuf, ReferenceQuery, Format)> {
    let (mut root, mut format, mut symbol, mut file, mut offset) = (None, None, None, None, None);
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let slot = match argument.to_str() {
            Some("--format") => &mut format,
            Some("--symbol") => &mut symbol,
            Some("--file") => &mut file,
            Some("--offset") => &mut offset,
            Some(flag) if flag.starts_with("--") => return None,
            _ if root.is_none() => {
                root = Some(PathBuf::from(argument));
                continue;
            }
            _ => return None,
        };
        if slot.replace(rest.next()?.to_str()?.to_owned()).is_some() {
            return None;
        }
    }
    let format = Format::parse(format.as_deref()?)?;
    let query = match (symbol, file, offset) {
        (Some(id), None, None) => ReferenceQuery::Symbol(id),
        (None, Some(file), Some(offset)) => ReferenceQuery::Position {
            file,
            offset: offset.parse().ok()?,
        },
        _ => return None,
    };
    Some((root?, query, format))
}

fn render(found: &References) -> String {
    let mut target = place_value(&found.definition);
    target["id"] = found.target.id.clone().into();
    target["kind"] = found.target.kind.into();
    target["name"] = found.target.name.clone().into();
    let mut document = json!({
        "schemaVersion": 1,
        "command": COMMAND,
        "success": true,
        "target": target,
        "references": [],
        "files": found
            .files
            .iter()
            .map(|(file, sha256)| json!({ "file": file, "sha256": sha256 }))
            .collect::<Vec<_>>(),
    });
    if let Some(related) = &found.related {
        document["relatedTo"] = related
            .iter()
            .map(|entry| {
                let mut value = place_value(&entry.definition);
                value["relation"] = entry.relation.into();
                value["id"] = entry.target.id.clone().into();
                value["kind"] = entry.target.kind.into();
                value["name"] = entry.target.name.clone().into();
                value
            })
            .collect::<Vec<_>>()
            .into();
    }
    with_references(&pretty(&document), &found.references)
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("reference document serializes")
}

/// Fills the empty `references` array one place at a time, so the uses of a
/// declaration are never held as JSON values. The result is what printing
/// the whole document at once gives.
fn with_references(document: &str, references: &[Place]) -> String {
    // The quotes of a string are escaped, so only the key can match.
    const EMPTY: &str = "\n  \"references\": []";
    let (head, tail) = document
        .split_once(EMPTY)
        .expect("the document has an empty `references` array");
    if references.is_empty() {
        return document.to_owned();
    }
    let mut out = String::from(head);
    out.push_str("\n  \"references\": [");
    for (index, place) in references.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        push_place(&mut out, place);
    }
    out.push_str("\n  ]");
    out.push_str(tail);
    out
}

/// One element of `references`, written as `place_value` prints at that depth
/// (keys sorted) without building the value.
fn push_place(out: &mut String, place: &Place) {
    let file = serde_json::to_string(&place.file).expect("a string serializes");
    write!(
        out,
        r#"
    {{
      "file": {file},
      "location": {{
        "column": {column},
        "line": {line}
      }},
      "origin": "{origin}",
      "range": {{
        "end": {end},
        "start": {start}
      }}
    }}"#,
        column = place.location.column,
        line = place.location.line,
        origin = place.origin.as_str(),
        end = place.range.end,
        start = place.range.start,
    )
    .expect("a String accepts writes");
}

fn place_value(place: &Place) -> Value {
    json!({
        "file": place.file,
        "range": { "start": place.range.start, "end": place.range.end },
        "location": { "line": place.location.line, "column": place.location.column },
        "origin": place.origin.as_str(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamed_references_print_as_the_whole_document_would() {
        let place = |offset: usize| Place {
            // Text that would confuse a naive splice or re-indent.
            file: "a \"references\": []\n\t\u{e9}.ashe".into(),
            range: ashe_ir::Span {
                start: offset,
                end: offset + 1,
            },
            location: ashe_query::Location {
                line: 1,
                column: offset + 1,
            },
            origin: ashe_query::Origin::Source,
        };
        for count in [0, 1, 3] {
            let references: Vec<Place> = (0..count).map(place).collect();
            let values: Vec<Value> = references.iter().map(place_value).collect();
            let whole =
                json!({ "command": "x\n  \"references\": []", "references": values, "z": 1 });
            let mut empty = whole.clone();
            empty["references"] = json!([]);
            assert_eq!(
                with_references(&pretty(&empty), &references),
                pretty(&whole),
                "{count}"
            );
        }
    }

    #[test]
    fn accepts_one_selector_and_rejects_the_rest() {
        let parse = |line: &str| {
            parse(&line.split(' ').map(OsString::from).collect::<Vec<_>>()).map(|(_, q, _)| q)
        };
        assert_eq!(
            parse("--format json pkg --symbol a.b#struct:C"),
            Some(ReferenceQuery::Symbol("a.b#struct:C".into()))
        );
        assert_eq!(
            parse("pkg --offset 3 --file Sources/main.ashe --format json"),
            Some(ReferenceQuery::Position {
                file: "Sources/main.ashe".into(),
                offset: 3
            })
        );
        for rejected in [
            "--format json pkg",
            "pkg --symbol x",
            "--format json pkg --symbol x --file f --offset 1",
            "--format json pkg --file f",
            "--format json pkg --file f --offset -1",
            "--format json pkg other --symbol x",
            "--format json pkg --symbol x --symbol y",
        ] {
            assert_eq!(parse(rejected), None, "{rejected}");
        }
    }
}
