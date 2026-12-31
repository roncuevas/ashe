//! `ashe symbols --format json <package-root>`: read-only listing of a
//! package's top-level declarations (AI-2 slice 1). The query lives in
//! `ashe-query`; this module parses arguments and renders the JSON schema.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use ashe_query::{QueryError, SymbolRecord, visibility_text};
use serde_json::{Value, json};

use crate::response::{self, Format, RESPONSE_UNIT, fill, pretty};
use crate::{diagnostics, module_loader, report_external_error, report_json, usage_error};

const COMMAND: &str = "symbols";

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Some(Request {
        root,
        format,
        max_response,
    }) = parse(arguments)
    else {
        return usage_error();
    };
    if !root.join("Package.ashe").is_file() {
        return usage_error();
    }
    match ashe_query::package_symbols(&root, &module_loader::discover_generated_modules) {
        Ok(records) => match respond(&records, format, max_response) {
            Ok(text) => {
                response::print(&text);
                ExitCode::SUCCESS
            }
            Err(needed) => {
                report_external_error(
                    &root,
                    COMMAND,
                    true,
                    "query.response_budget_too_small",
                    format!(
                        "the smallest response takes {needed} bytes and `--max-response` is {}",
                        max_response.unwrap_or_default()
                    ),
                );
                ExitCode::FAILURE
            }
        },
        Err(QueryError::Load(error)) => {
            module_loader::report_load_error(error, COMMAND, true);
            ExitCode::FAILURE
        }
        Err(QueryError::Semantic { errors, files }) => {
            report_json(COMMAND, diagnostics::semantics_from_files(&errors, &files));
            ExitCode::FAILURE
        }
        Err(
            QueryError::UnknownSymbol(_)
            | QueryError::NoSymbolAtPosition { .. }
            | QueryError::AmbiguousPosition { .. }
            | QueryError::UnknownFile(_)
            | QueryError::NoTypeAtPosition { .. }
            | QueryError::NotRecorded(_)
            | QueryError::NotTopLevel(_)
            | QueryError::NoDeclarationAtPosition { .. },
        ) => {
            unreachable!("a listing selects no symbol")
        }
    }
}

struct Request {
    root: PathBuf,
    format: Format,
    max_response: Option<usize>,
}

/// `--format`, the root and `--max-response`, with flags in any order.
fn parse(arguments: &[OsString]) -> Option<Request> {
    let (mut root, mut format, mut max_response) = (None, None, None);
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let slot = match argument.to_str() {
            Some("--format") => &mut format,
            Some("--max-response") => &mut max_response,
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
    Some(Request {
        root: root?,
        format: Format::parse(format.as_deref()?)?,
        max_response: match max_response {
            Some(bytes) => Some(bytes.parse().ok()?),
            None => None,
        },
    })
}

/// The response, or the bytes the smallest one needs.
fn respond(
    records: &[SymbolRecord],
    format: Format,
    max_response: Option<usize>,
) -> Result<String, usize> {
    if max_response.is_none() && format != Format::Text {
        return Ok(format.apply(render(records)));
    }
    // The text form is written from the records themselves: printing a large
    // listing as JSON to parse it again cost 15 % more time than printing it.
    let values = records.iter().map(symbol_value).collect::<Vec<Value>>();
    let Some(limit) = max_response else {
        return Ok(response::text::symbols(&head(), &values));
    };
    // Each record is serialized once; a candidate response only joins them.
    let pieces = match format {
        Format::Text => Vec::new(),
        Format::Json | Format::JsonMin => values.iter().map(pretty).collect::<Vec<_>>(),
    };
    let candidate = |count: usize, limit: usize| {
        let omitted = records.len() - count;
        let mut head = head();
        head["responseBudget"] = json!({ "unit": RESPONSE_UNIT, "limit": limit });
        head["truncated"] = (omitted > 0).into();
        head["omittedCount"] = omitted.into();
        if format == Format::Text {
            return response::text::symbols(&head, &values[..count]);
        }
        head["symbols"] = json!([]);
        format.apply(fill(
            &pretty(&head),
            "symbols",
            pieces[..count].iter().cloned(),
        ))
    };
    // A listing that names no declaration of a package that has some is useless.
    let least = records.len().min(1);
    match response::largest_fitting(least, records.len(), limit, |n| candidate(n, limit)) {
        Some(count) => Ok(candidate(count, limit)),
        None => Err(response::needed(|limit| candidate(least, limit))),
    }
}

/// The document without its records.
fn head() -> Value {
    json!({ "schemaVersion": 1, "command": COMMAND, "success": true })
}

fn render(records: &[SymbolRecord]) -> String {
    let symbols = records.iter().map(symbol_value).collect::<Vec<Value>>();
    let document = json!({
        "schemaVersion": 1,
        "command": COMMAND,
        "success": true,
        "symbols": symbols,
    });
    serde_json::to_string_pretty(&document).expect("symbol document serializes")
}

fn symbol_value(record: &SymbolRecord) -> Value {
    json!({
        "id": record.id.canonical(),
        "package": record.id.package,
        "module": record.id.module_text(),
        "namespace": record.id.namespace.as_str(),
        "kind": record.id.kind.as_str(),
        "name": record.id.name,
        "visibility": record.visibility.map(visibility_text),
        "signature": record.signature,
        "abi": record.abi,
        "library": record.library,
        "file": record.file,
        "range": { "start": record.range.start, "end": record.range.end },
        "location": { "line": record.location.line, "column": record.location.column },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_flags_in_any_order_and_rejects_the_rest() {
        let parse = |line: &str| parse(&line.split(' ').map(OsString::from).collect::<Vec<_>>());
        for accepted in [
            "--format json pkg",
            "pkg --format json-min",
            "--max-response 10 pkg --format text",
        ] {
            assert!(parse(accepted).is_some(), "{accepted}");
        }
        for rejected in [
            "pkg",
            "--format yaml pkg",
            "--format json",
            "--format json pkg other",
            "--format json pkg --max-response",
            "--format json pkg --max-response -1",
            "--format json --format json pkg",
        ] {
            assert!(parse(rejected).is_none(), "{rejected}");
        }
    }
}
