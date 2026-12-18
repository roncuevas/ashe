//! Controlled injection point for generated synchronous Rust String adapters.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use ashe_ir::{ForeignAbi, ForeignFunction, ForeignStatusError, ParameterOwnership, Type};

#[derive(Default)]
struct AdapterManifest {
    function: Option<String>,
    symbol: Option<String>,
    library: Option<String>,
    error_type: Option<String>,
    unknown_case: Option<String>,
    statuses: BTreeMap<i32, String>,
}

pub(super) fn inject_for_source(
    source_path: &Path,
    ir: &mut ashe_ir::Program,
    command: &str,
    json_diagnostics: bool,
) -> bool {
    let manifest_path = if source_path.is_dir()
        || source_path
            .file_name()
            .is_some_and(|name| name == "Package.ashe")
    {
        let root = if source_path.is_dir() {
            source_path
        } else {
            source_path.parent().unwrap_or(source_path)
        };
        root.join("Sources/main.asheffi")
    } else {
        source_path.with_extension("asheffi")
    };
    if !manifest_path.is_file() {
        return true;
    }
    let manifest_text = match fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(error) => {
            crate::report_external_error(
                source_path,
                command,
                json_diagnostics,
                "ffi.adapter_manifest_read",
                format!("cannot read generated adapter metadata: {error}"),
            );
            return false;
        }
    };
    let manifest = match parse_manifest(&manifest_text) {
        Ok(manifest) => manifest,
        Err(message) => {
            crate::report_external_error(
                source_path,
                command,
                json_diagnostics,
                "ffi.adapter_manifest_invalid",
                message,
            );
            return false;
        }
    };
    if let Err(message) = apply_manifest(ir, manifest) {
        crate::report_external_error(
            source_path,
            command,
            json_diagnostics,
            "ffi.adapter_signature_mismatch",
            message,
        );
        return false;
    }
    true
}

fn parse_manifest(text: &str) -> Result<AdapterManifest, String> {
    let mut manifest = AdapterManifest::default();
    let mut version_seen = false;
    for (line_index, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let fields = line.split_whitespace().collect::<Vec<_>>();
        let invalid = || {
            format!(
                "invalid generated adapter metadata at line {}",
                line_index + 1
            )
        };
        match fields.as_slice() {
            ["ashe-string-adapter", "1"] if !version_seen => version_seen = true,
            ["function", name] if manifest.function.is_none() && valid_identifier(name) => {
                manifest.function = Some((*name).to_owned());
            }
            ["symbol", name]
                if manifest.symbol.is_none()
                    && ashe_semantics::is_valid_portable_c_identifier(name) =>
            {
                manifest.symbol = Some((*name).to_owned());
            }
            ["library", name]
                if manifest.library.is_none()
                    && !name.starts_with('-')
                    && name
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-')) =>
            {
                manifest.library = Some((*name).to_owned());
            }
            ["throws", name] if manifest.error_type.is_none() && valid_identifier(name) => {
                manifest.error_type = Some((*name).to_owned());
            }
            ["unknown", name] if manifest.unknown_case.is_none() && valid_identifier(name) => {
                manifest.unknown_case = Some((*name).to_owned());
            }
            ["status", number, case] if valid_identifier(case) => {
                let status = number.parse::<i32>().map_err(|_| invalid())?;
                if status == 0
                    || (status > 3 && status < 256)
                    || status < 0
                    || manifest
                        .statuses
                        .insert(status, (*case).to_owned())
                        .is_some()
                {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    if !version_seen
        || manifest.function.is_none()
        || manifest.symbol.is_none()
        || manifest.library.is_none()
        || manifest.error_type.is_none()
        || manifest.unknown_case.is_none()
        || ![1, 2, 3]
            .iter()
            .all(|status| manifest.statuses.contains_key(status))
    {
        return Err("generated adapter metadata is incomplete".to_owned());
    }
    Ok(manifest)
}

fn apply_manifest(ir: &mut ashe_ir::Program, manifest: AdapterManifest) -> Result<(), String> {
    let function_name = manifest.function.expect("required metadata field");
    let function_suffix = format!(".fn.{function_name}");
    let mut matches = ir.functions.iter().enumerate().filter(|(_, function)| {
        function.name == function_name || function.name.ends_with(&function_suffix)
    });
    let (index, function) = matches
        .next()
        .ok_or_else(|| format!(
            "generated adapter function `{function_name}` has no Ashe signature; lowered functions: {}",
            ir.functions.iter().map(|function| function.name.as_str()).collect::<Vec<_>>().join(", ")
        ))?;
    if matches.next().is_some() {
        return Err(format!(
            "generated adapter function `{function_name}` is ambiguous"
        ));
    }
    let error_name = manifest.error_type.as_deref().expect("required error type");
    let Some(Type::Enum(qualified_error_name)) = function.throws_type.as_ref() else {
        return Err(format!(
            "generated adapter `{function_name}` must match `(borrow String) throws {} -> String`",
            error_name
        ));
    };
    let short_error_name = qualified_error_name
        .rsplit_once(".enum.")
        .map_or(qualified_error_name.as_str(), |(_, name)| name);
    let throws_matches = short_error_name == error_name;
    if function.parameters.len() != 1
        || function.parameters[0].type_ != Type::String
        || function.parameters[0].ownership != ParameterOwnership::Borrow
        || function.return_type != Type::String
        || !throws_matches
    {
        return Err(format!(
            "generated adapter `{function_name}` must match `(borrow String) throws {} -> String",
            manifest.error_type.as_deref().unwrap_or("<missing>")
        ));
    }
    let error_type = manifest.error_type.expect("required metadata field");
    let error_enum = ir
        .enums
        .iter()
        .find(|enum_| enum_.name == *qualified_error_name)
        .ok_or_else(|| {
            format!(
                "generated adapter error enum `{qualified_error_name}` for `{error_type}` is missing"
            )
        })?;
    let known_cases = error_enum
        .cases
        .iter()
        .map(|case| case.name.as_str())
        .collect::<std::collections::HashSet<_>>();
    let unknown_case = manifest.unknown_case.expect("required metadata field");
    if !known_cases.contains(unknown_case.as_str())
        || manifest
            .statuses
            .values()
            .any(|case| !known_cases.contains(case.as_str()))
        || error_enum.cases.iter().any(|case| {
            (case.name == unknown_case || manifest.statuses.values().any(|name| name == &case.name))
                && !case.payload_types.is_empty()
        })
    {
        return Err(format!(
            "generated adapter `{function_name}` maps to an unknown or payload-bearing `{error_type}` case"
        ));
    }
    let symbol = manifest.symbol.expect("required metadata field");
    let library = manifest.library.expect("required metadata field");
    let foreign = ForeignFunction {
        name: function.name.clone(),
        span: function.span,
        symbol,
        library,
        parameters: function.parameters.clone(),
        return_type: Type::String,
        abi: ForeignAbi::AsheString,
        throws_type: function.throws_type.clone(),
        status_errors: manifest
            .statuses
            .into_iter()
            .map(|(status, case)| ForeignStatusError { status, case })
            .collect(),
        unknown_status_error: Some(unknown_case),
    };
    ir.functions.remove(index);
    ir.foreign_functions.push(foreign);
    Ok(())
}

fn valid_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
