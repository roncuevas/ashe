//! `ashe context --format json <root> (--symbol <id> | --file <path> --offset
//! <byte>) --budget <bytes>`: the source around one declaration (AI-3). The
//! selection lives in `ashe-context`; this module parses arguments and renders
//! the JSON schema.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ashe_context::{Context, ContextError, FACTS, select};
use ashe_query::{DeclarationQuery, QueryError, Snapshot, visibility_text};
use serde_json::{Value, json};

use crate::{diagnostics, module_loader, report_external_error, report_json, usage_error};

const COMMAND: &str = "context";

struct Request {
    root: PathBuf,
    query: DeclarationQuery,
    budget: usize,
}

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Some(request) = parse(arguments) else {
        return usage_error();
    };
    if !request.root.join("Package.ashe").is_file() {
        return usage_error();
    }
    let answer = Snapshot::load(
        &request.root,
        &module_loader::discover_generated_modules,
        FACTS,
    )
    .map_err(ContextError::Query)
    .and_then(|snapshot| select(&snapshot, &request.query, request.budget));
    match answer {
        Ok(context) => {
            println!("{}", render(&context, request.budget));
            ExitCode::SUCCESS
        }
        Err(ContextError::BudgetTooSmall { needed }) => {
            report_external_error(
                &request.root,
                COMMAND,
                true,
                "context.budget_too_small",
                format!(
                    "the target alone takes {needed} bytes of source and `--budget` is {}",
                    request.budget
                ),
            );
            ExitCode::FAILURE
        }
        Err(ContextError::Query(error)) => {
            report(&request.root, error);
            ExitCode::FAILURE
        }
    }
}

fn report(root: &Path, error: QueryError) {
    let external = |code, message| report_external_error(root, COMMAND, true, code, message);
    match error {
        QueryError::Load(error) => module_loader::report_load_error(error, COMMAND, true),
        QueryError::Semantic { errors, files } => {
            report_json(COMMAND, diagnostics::semantics_from_files(&errors, &files));
        }
        QueryError::UnknownSymbol(id) => external(
            "query.unknown_symbol",
            format!("no declaration has the id `{id}`"),
        ),
        QueryError::UnknownFile(file) => external(
            "query.unknown_file",
            format!("`{file}` is not a source file of the package"),
        ),
        QueryError::NotTopLevel(id) => external(
            "context.unsupported_target",
            format!("`{id}` is not a top-level declaration"),
        ),
        QueryError::NoDeclarationAtPosition { file, offset } => external(
            "context.no_declaration_at_position",
            format!("no declaration holds byte {offset} of `{file}`"),
        ),
        QueryError::NoSymbolAtPosition { .. }
        | QueryError::AmbiguousPosition { .. }
        | QueryError::NoTypeAtPosition { .. }
        | QueryError::NotRecorded(_) => {
            unreachable!("`context` asks for a declaration, and records what it asks")
        }
    }
}

/// `--format json`, the root, one selector and `--budget`, in any order.
fn parse(arguments: &[OsString]) -> Option<Request> {
    let (mut root, mut format, mut symbol) = (None, None, None);
    let (mut file, mut offset, mut budget) = (None, None, None);
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let slot = match argument.to_str() {
            Some("--format") => &mut format,
            Some("--symbol") => &mut symbol,
            Some("--file") => &mut file,
            Some("--offset") => &mut offset,
            Some("--budget") => &mut budget,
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
    if format.as_deref() != Some("json") {
        return None;
    }
    let query = match (symbol, file, offset) {
        (Some(id), None, None) => DeclarationQuery::Symbol(id),
        (None, Some(file), Some(offset)) => DeclarationQuery::Position {
            file,
            offset: offset.parse().ok()?,
        },
        _ => return None,
    };
    Some(Request {
        root: root?,
        query,
        budget: budget?.parse().ok()?,
    })
}

/// The document, printed one element of `items` and `omitted` at a time so a
/// declaration with many users is never held as one JSON tree. The result is
/// what printing the whole document at once gives.
fn render(context: &Context, budget: usize) -> String {
    let range = |span: &ashe_context::Span| json!({ "start": span.start, "end": span.end });
    let document = json!({
        "schemaVersion": 1,
        "command": COMMAND,
        "success": true,
        "budget": { "unit": "utf8CodeBytes", "limit": budget, "used": context.used },
        "target": context.target,
        "truncated": !context.omitted.is_empty(),
        "items": [],
        "omitted": [],
        "files": context
            .files
            .iter()
            .map(|(file, sha256)| json!({ "file": file, "sha256": sha256 }))
            .collect::<Vec<_>>(),
    });
    let out = serde_json::to_string_pretty(&document).expect("context document serializes");
    let out = fill(
        &out,
        "items",
        context.items.iter().map(|item| {
            json!({
                "id": item.id,
                "tier": item.tier.number(),
                "form": item.form.as_str(),
                "text": item.text,
                "file": item.file,
                "range": range(&item.range),
                "origin": item.origin.as_str(),
                "visibility": item.visibility.map(visibility_text),
                "uses": item.uses.iter().map(range).collect::<Vec<_>>(),
            })
        }),
    );
    fill(
        &out,
        "omitted",
        context.omitted.iter().map(|omitted| {
            json!({
                "id": omitted.id,
                "tier": omitted.tier.number(),
                "bytes": omitted.bytes,
            })
        }),
    )
}

/// Fills the empty top-level array `key` of a pretty-printed document.
fn fill(document: &str, key: &str, elements: impl Iterator<Item = Value>) -> String {
    // The quotes of a string are escaped, so only the key can match.
    let empty = format!("\n  \"{key}\": []");
    let (head, tail) = document
        .split_once(&empty)
        .expect("the document has the empty array");
    let mut out = format!("{head}\n  \"{key}\": [");
    let mut separator = "";
    for element in elements {
        let text = serde_json::to_string_pretty(&element).expect("an element serializes");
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
