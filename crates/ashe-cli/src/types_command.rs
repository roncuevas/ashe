//! `ashe types --format json <package-root> --file <path> (--offset <byte> |
//! [--start <byte> --end <byte>] [--limit <count>])`: the types of expressions
//! (AI-2 slice 2c). The query lives in `ashe-query`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use ashe_query::{QueryError, TypeSelection, Types};
use serde_json::json;

use crate::response::{self, Format};
use crate::{diagnostics, module_loader, report_external_error, report_json, usage_error};

const COMMAND: &str = "types";

#[derive(Debug, Eq, PartialEq)]
struct Request {
    root: PathBuf,
    file: String,
    selection: TypeSelection,
    format: Format,
}

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Some(request) = parse(arguments) else {
        return usage_error();
    };
    let root = &request.root;
    if !root.join("Package.ashe").is_file() {
        return usage_error();
    }
    let generated = &module_loader::discover_generated_modules;
    match ashe_query::package_types(root, generated, &request.file, request.selection) {
        Ok(found) => {
            response::print(&request.format.apply(render(&found)));
            ExitCode::SUCCESS
        }
        Err(error) => {
            report(root, error);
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
        QueryError::UnknownFile(file) => report_external_error(
            root,
            COMMAND,
            true,
            "query.unknown_file",
            format!("`{file}` is not a source file of the package"),
        ),
        QueryError::NoTypeAtPosition { file, offset } => report_external_error(
            root,
            COMMAND,
            true,
            "query.no_type_at_position",
            format!("no typed expression holds byte {offset} of `{file}`"),
        ),
        QueryError::UnknownSymbol(_)
        | QueryError::NoSymbolAtPosition { .. }
        | QueryError::AmbiguousPosition { .. }
        | QueryError::NotRecorded(_)
        | QueryError::NotTopLevel(_)
        | QueryError::NoDeclarationAtPosition { .. } => {
            unreachable!("`types` selects no symbol, and records what it asks")
        }
    }
}

/// `--format json`, the root, `--file` and a selection, with flags in any order.
fn parse(arguments: &[OsString]) -> Option<Request> {
    let (mut root, mut format, mut file) = (None, None, None);
    let (mut offset, mut start, mut end, mut limit) = (None, None, None, None);
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let slot = match argument.to_str() {
            Some("--format") => &mut format,
            Some("--file") => &mut file,
            Some("--offset") => &mut offset,
            Some("--start") => &mut start,
            Some("--end") => &mut end,
            Some("--limit") => &mut limit,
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
    let number = |text: Option<String>| match text {
        Some(text) => text.parse::<usize>().ok().map(Some),
        None => Some(None),
    };
    let (offset, start) = (number(offset)?, number(start)?);
    let (end, limit) = (number(end)?, number(limit)?);
    let selection = match (offset, start, end, limit) {
        (Some(offset), None, None, None) => TypeSelection::At(offset),
        (None, _, _, Some(0)) => return None,
        (None, None, None, limit) => TypeSelection::Within {
            within: None,
            limit,
        },
        (None, Some(start), Some(end), limit) if start <= end => TypeSelection::Within {
            within: Some((start, end)),
            limit,
        },
        _ => return None,
    };
    Some(Request {
        root: root?,
        file: file?,
        selection,
        format,
    })
}

/// The document, with its entries serialized one at a time: a `Value` tree of
/// a whole file costs several times the memory of its text.
fn render(found: &Types) -> String {
    let (file, sha256) = &found.file;
    let mut document = pretty(&json!({
        "schemaVersion": 1,
        "command": COMMAND,
        "success": true,
        "total": found.total,
        "truncated": found.types.len() < found.total,
        "files": [{ "file": file, "sha256": sha256 }],
    }));
    document.truncate(document.len() - "\n}".len());
    document.push_str(",\n  \"types\": [");
    for (index, entry) in found.types.iter().enumerate() {
        let entry = pretty(&json!({
            "range": { "start": entry.range.start, "end": entry.range.end },
            "location": { "line": entry.location.line, "column": entry.location.column },
            "type": entry.type_text,
            "symbols": entry.symbols,
        }));
        document.push_str(if index == 0 { "\n    " } else { ",\n    " });
        // Strings escape their line breaks, so every one here is layout.
        document.push_str(&entry.replace('\n', "\n    "));
    }
    let close = if found.types.is_empty() {
        "]\n}"
    } else {
        "\n  ]\n}"
    };
    document.push_str(close);
    document
}

fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).expect("type document serializes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_one_selection_and_rejects_the_rest() {
        let parse = |line: &str| {
            parse(&line.split(' ').map(OsString::from).collect::<Vec<_>>()).map(|r| r.selection)
        };
        let within = |within, limit| Some(TypeSelection::Within { within, limit });
        let base = "--format json pkg --file f";
        assert_eq!(parse(base), within(None, None));
        assert_eq!(
            parse(&format!("{base} --offset 3")),
            Some(TypeSelection::At(3))
        );
        assert_eq!(
            parse(&format!("{base} --end 9 --start 2 --limit 1")),
            within(Some((2, 9)), Some(1))
        );
        assert_eq!(
            parse(&format!("{base} --start 4 --end 4")),
            within(Some((4, 4)), None)
        );
        for rejected in [
            "--offset 1 --limit 1",
            "--offset 1 --start 0 --end 2",
            "--start 1",
            "--end 1",
            "--start 2 --end 1",
            "--limit 0",
            "--limit -1",
            "--offset x",
            "--symbol a",
            "--file g",
            "other",
        ] {
            assert_eq!(parse(&format!("{base} {rejected}")), None, "{rejected}");
        }
        assert_eq!(parse("--format json pkg"), None);
        assert_eq!(parse("pkg --file f"), None);
    }
}
