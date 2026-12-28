//! `ashe symbols --format json <package-root>`: read-only listing of a
//! package's top-level declarations (AI-2 slice 1). The query lives in
//! `ashe-query`; this module parses arguments and renders the JSON schema.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use ashe_query::{QueryError, SymbolRecord, visibility_text};
use serde_json::{Value, json};

use crate::{diagnostics, module_loader, report_json, usage_error};

const COMMAND: &str = "symbols";

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let Some(root) = package_root(arguments) else {
        return usage_error();
    };
    if !root.join("Package.ashe").is_file() {
        return usage_error();
    }
    match ashe_query::package_symbols(&root, &module_loader::discover_generated_modules) {
        Ok(records) => {
            println!("{}", render(&records));
            ExitCode::SUCCESS
        }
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

/// Accepts `--format json <root>` or `<root> --format json`; any other form is a usage error.
fn package_root(arguments: &[OsString]) -> Option<PathBuf> {
    let format = OsString::from("--format");
    let json = OsString::from("json");
    match arguments {
        [flag, value, root] if *flag == format && *value == json => Some(PathBuf::from(root)),
        [root, flag, value] if *flag == format && *value == json => Some(PathBuf::from(root)),
        _ => None,
    }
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
    fn accepts_only_the_two_flag_positions() {
        let os = |value: &str| OsString::from(value);
        assert_eq!(
            package_root(&[os("--format"), os("json"), os("pkg")]),
            Some(PathBuf::from("pkg"))
        );
        assert_eq!(
            package_root(&[os("pkg"), os("--format"), os("json")]),
            Some(PathBuf::from("pkg"))
        );
        assert_eq!(package_root(&[os("pkg")]), None);
        assert_eq!(package_root(&[os("--format"), os("text"), os("pkg")]), None);
        assert_eq!(package_root(&[os("--format"), os("json")]), None);
    }
}
