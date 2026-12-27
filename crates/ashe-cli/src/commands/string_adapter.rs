//! Controlled injection point for generated synchronous Rust adapters.

use ashe_ir::IntegerKind;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use ashe_ir::{ForeignAbi, ForeignFunction, ForeignStatusError, ParameterOwnership, Type};

use crate::BuildProfile;

#[derive(Default)]
struct AdapterManifest {
    kind: Option<AdapterKind>,
    module: Option<String>,
    function: Option<String>,
    symbol: Option<String>,
    library: Option<String>,
    error_type: Option<String>,
    unknown_case: Option<String>,
    qualified_function: Option<String>,
    qualified_error_type: Option<String>,
    signature: Option<String>,
    statuses: BTreeMap<i32, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AdapterKind {
    String,
    RustScalar,
}

pub(super) fn inject_for_source(
    source_path: &Path,
    ir: &mut ashe_ir::Program,
    command: &str,
    json_diagnostics: bool,
    profile: BuildProfile,
) -> bool {
    let package_root = crate::module_loader::project_root(source_path);
    let mut manifests = Vec::new();
    if let Some(root) = &package_root {
        let legacy = root.join("Sources/main.asheffi");
        if legacy.is_file() {
            manifests.push((legacy, None));
        }
        match crate::bridge_generator::discover_generated_modules(root) {
            Ok(generated) => manifests.extend(
                generated
                    .into_iter()
                    .map(|bridge| (bridge.source.with_extension("asheffi"), Some(bridge))),
            ),
            Err(error) => {
                crate::report_external_error(
                    source_path,
                    command,
                    json_diagnostics,
                    "bridge.generated_module_invalid",
                    error,
                );
                return false;
            }
        }
    } else {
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
        if manifest_path.is_file() {
            manifests.push((manifest_path, None));
        }
    }
    for (manifest_path, generated) in manifests {
        // Generated metadata was already read and hashed by discovery.
        let read = match &generated {
            Some(bridge) => String::from_utf8(bridge.metadata_bytes.clone())
                .map_err(|_| "stream did not contain valid UTF-8".to_owned()),
            None => fs::read_to_string(&manifest_path).map_err(|error| error.to_string()),
        };
        let manifest_text = match read {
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
        let library_override = if let Some(bridge) = generated {
            if manifest.module.as_deref() != Some(bridge.module.as_str()) {
                crate::report_external_error(
                    source_path,
                    command,
                    json_diagnostics,
                    "ffi.adapter_manifest_invalid",
                    "generated adapter module identity does not match its source directory".into(),
                );
                return false;
            }
            if command == "check" {
                None
            } else {
                let profile_directory = if matches!(profile, BuildProfile::Release) {
                    "release"
                } else {
                    "debug"
                };
                let extension = if cfg!(target_os = "macos") {
                    "dylib"
                } else {
                    "so"
                };
                let crate_name = format!("ashe_rust_adapter_{}", &bridge.identity[..24]);
                let path = match generated_library_path(
                    &bridge.root,
                    &crate_name,
                    profile_directory,
                    extension,
                ) {
                    Ok(path) => path,
                    Err(error) => {
                        crate::report_external_error(
                            source_path,
                            command,
                            json_diagnostics,
                            "bridge.generated_sidecar_invalid",
                            error,
                        );
                        return false;
                    }
                };
                if !regular_file_without_symlink(&path) {
                    crate::report_external_error(
                        source_path,
                        command,
                        json_diagnostics,
                        "bridge.generated_sidecar_missing",
                        format!(
                            "generated Rust sidecar is missing at {}; run `ashe bridge build` first",
                            path.display()
                        ),
                    );
                    return false;
                }
                Some(path.to_string_lossy().into_owned())
            }
        } else {
            None
        };
        let exact_target = if let (Some(root), Some(module)) =
            (package_root.as_deref(), manifest.module.as_deref())
        {
            let package_name = match crate::module_loader::package_name(root) {
                Ok(name) => name,
                Err(error) => {
                    crate::report_external_error(
                        source_path,
                        command,
                        json_diagnostics,
                        "package.manifest_invalid",
                        error,
                    );
                    return false;
                }
            };
            Some(format!(
                "__ashe.{package_name}.{module}.fn.{}",
                manifest.function.as_deref().unwrap_or_default()
            ))
        } else {
            None
        };
        if let Err(message) = apply_manifest(ir, manifest, library_override, exact_target) {
            crate::report_external_error(
                source_path,
                command,
                json_diagnostics,
                "ffi.adapter_signature_mismatch",
                message,
            );
            return false;
        }
    }
    if let Some(root) = package_root.as_deref() {
        match crate::rust_api_bindings::discover_active_generation(root) {
            Ok(Some(generated)) => {
                if let Err(message) = inject_rust_api_generation(ir, command, profile, &generated) {
                    crate::report_external_error(
                        source_path,
                        command,
                        json_diagnostics,
                        "ffi.adapter_signature_mismatch",
                        message,
                    );
                    return false;
                }
            }
            Ok(None) => {}
            Err(error) => {
                crate::report_external_error(
                    source_path,
                    command,
                    json_diagnostics,
                    "bridge.generated_module_invalid",
                    error,
                );
                return false;
            }
        }
    }
    true
}

fn inject_rust_api_generation(
    ir: &mut ashe_ir::Program,
    command: &str,
    _profile: BuildProfile,
    generated: &crate::rust_api_bindings::ActiveRustApiModule,
) -> Result<(), String> {
    let text = std::str::from_utf8(&generated.metadata_bytes)
        .map_err(|_| "G2 adapter metadata must be UTF-8")?;
    let document = text
        .parse::<toml::Table>()
        .map_err(|error| format!("invalid G2 adapter metadata: {error}"))?;
    let functions = document
        .get("functions")
        .and_then(toml::Value::as_array)
        .ok_or("G2 adapter metadata has no functions array")?;
    for entry in functions {
        let entry = entry
            .as_table()
            .ok_or("G2 adapter metadata function must be a table")?;
        let manifest = rust_api_function_manifest(&document, entry)?;
        let exact_target = manifest
            .qualified_function
            .clone()
            .ok_or("G2 adapter metadata is missing its exact Ashe function identity")?;
        let library_path = if command == "check" {
            None
        } else {
            Some(rust_api_library_path(generated)?)
        };
        apply_manifest(ir, manifest, library_path, Some(exact_target))?;
    }
    Ok(())
}

fn rust_api_function_manifest(
    document: &toml::Table,
    entry: &toml::Table,
) -> Result<AdapterManifest, String> {
    let module = required_toml_text(document, "module")?.to_owned();
    let abi = required_toml_text(entry, "abi")?;
    let kind = match abi {
        "RustScalarStatus" => AdapterKind::RustScalar,
        "ashe.string.v1" => AdapterKind::String,
        _ => return Err(format!("G2 adapter metadata has unsupported ABI `{abi}`")),
    };
    let qualified_error_type = required_toml_text(entry, "throws_type")?.to_owned();
    let error_type = qualified_error_type
        .rsplit_once(".enum.")
        .map(|(_, name)| name)
        .ok_or("G2 adapter metadata has an invalid qualified throws type")?
        .to_owned();
    let mut statuses = BTreeMap::new();
    let mut unknown_case = None;
    let mappings = entry
        .get("status_to_error")
        .and_then(toml::Value::as_array)
        .ok_or("G2 adapter metadata has no status_to_error array")?;
    for mapping in mappings {
        let mapping = mapping
            .as_table()
            .ok_or("G2 adapter status mapping must be a table")?;
        let case = required_toml_text(mapping, "case")?;
        if !valid_identifier(case) {
            return Err("G2 adapter status mapping has an invalid error case".into());
        }
        match mapping.get("status") {
            Some(toml::Value::Integer(status)) => {
                let status = i32::try_from(*status)
                    .map_err(|_| "G2 adapter status is outside the i32 range")?;
                if status == 0
                    || (status > 3 && status < 256)
                    || status < 0
                    || statuses.insert(status, case.to_owned()).is_some()
                {
                    return Err("G2 adapter metadata has an invalid or duplicate status".into());
                }
            }
            Some(toml::Value::String(status)) if status == "unknown_nonzero" => {
                if unknown_case.replace(case.to_owned()).is_some() {
                    return Err("G2 adapter metadata repeats its unknown status mapping".into());
                }
            }
            _ => return Err("G2 adapter metadata has an unknown status form".into()),
        }
    }
    let unknown_case = unknown_case.ok_or("G2 adapter metadata has no unknown status mapping")?;
    let expected_statuses = match kind {
        AdapterKind::RustScalar => [1, 256].as_slice(),
        AdapterKind::String => [1, 2, 3, 256].as_slice(),
    };
    if statuses.keys().copied().collect::<Vec<_>>() != expected_statuses {
        return Err("G2 adapter metadata has an incomplete status mapping".into());
    }
    let function = required_toml_text(entry, "ashe_name")?.to_owned();
    if !valid_identifier(&module) || !valid_identifier(&function) {
        return Err("G2 adapter metadata has an invalid module or function name".into());
    }
    Ok(AdapterManifest {
        kind: Some(kind),
        module: Some(module),
        function: Some(function),
        symbol: Some(required_toml_text(entry, "symbol")?.to_owned()),
        library: Some(required_toml_text(document, "library")?.to_owned()),
        error_type: Some(error_type),
        unknown_case: Some(unknown_case),
        qualified_function: Some(required_toml_text(entry, "qualified_ashe_name")?.to_owned()),
        qualified_error_type: Some(qualified_error_type),
        signature: Some(required_toml_text(entry, "signature")?.to_owned()),
        statuses,
    })
}

fn required_toml_text<'a>(table: &'a toml::Table, key: &str) -> Result<&'a str, String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .ok_or_else(|| format!("G2 adapter metadata field `{key}` must be a string"))
}

fn rust_api_library_path(
    generated: &crate::rust_api_bindings::ActiveRustApiModule,
) -> Result<String, String> {
    let host_os = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return Err("generated Rust adapters are supported only on macOS and Linux".into());
    };
    if !generated
        .target
        .starts_with(&format!("{}-", std::env::consts::ARCH))
        || !generated.target.contains(host_os)
    {
        return Err(format!(
            "generated Rust sidecar target `{}` does not match this host",
            generated.target
        ));
    }
    let extension = if generated.target.contains("apple-darwin") {
        "dylib"
    } else if generated.target.contains("linux") {
        "so"
    } else {
        return Err(format!(
            "unsupported generated Rust sidecar target `{}`",
            generated.target
        ));
    };
    let path = generated
        .root
        .join("target")
        .join(&generated.target)
        .join("debug")
        .join(format!("lib{}.{extension}", generated.library));
    if !regular_file_without_symlink(&path) {
        return Err(format!(
            "generated Rust sidecar is missing or invalid at {}; run `ashe bridge generate` first",
            path.display()
        ));
    }
    Ok(path.to_string_lossy().into_owned())
}

fn generated_library_path(
    root: &Path,
    crate_name: &str,
    profile: &str,
    extension: &str,
) -> Result<std::path::PathBuf, String> {
    let root = fs::canonicalize(root)
        .map_err(|error| format!("cannot resolve generated sidecar root: {error}"))?;
    let cargo_target = crate::bridge_generator::configured_cargo_target()?;
    let mut path = root.clone();
    let target_directory = cargo_target.as_deref();
    for component in std::iter::once("target")
        .chain(target_directory)
        .chain(std::iter::once(profile))
    {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "generated sidecar path {} is not a regular directory",
                    path.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(format!("cannot inspect generated sidecar path: {error}")),
        }
    }
    let mut library_directory = root.join("target");
    if let Some(target_directory) = target_directory {
        library_directory.push(target_directory);
    }
    Ok(library_directory
        .join(profile)
        .join(format!("lib{crate_name}.{extension}")))
}

fn regular_file_without_symlink(path: &Path) -> bool {
    let mut ancestors = path.ancestors().collect::<Vec<_>>();
    ancestors.reverse();
    for (index, ancestor) in ancestors.iter().enumerate() {
        let Ok(metadata) = fs::symlink_metadata(ancestor) else {
            return false;
        };
        if metadata.file_type().is_symlink()
            || if index + 1 == ancestors.len() {
                !metadata.is_file()
            } else {
                !metadata.is_dir()
            }
        {
            return false;
        }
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
            ["ashe-string-adapter", "1"] if !version_seen => {
                version_seen = true;
                manifest.kind = Some(AdapterKind::String);
            }
            ["ashe-rust-scalar-adapter", "1"] if !version_seen => {
                version_seen = true;
                manifest.kind = Some(AdapterKind::RustScalar);
            }
            ["module", name] if manifest.module.is_none() && valid_identifier(name) => {
                manifest.module = Some((*name).to_owned());
            }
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
        || manifest.kind.is_none()
        || manifest.function.is_none()
        || manifest.symbol.is_none()
        || manifest.library.is_none()
        || manifest.error_type.is_none()
        || manifest.unknown_case.is_none()
        || match manifest.kind {
            Some(AdapterKind::String) => ![1, 2, 3]
                .iter()
                .all(|status| manifest.statuses.contains_key(status)),
            Some(AdapterKind::RustScalar) => {
                !manifest.statuses.contains_key(&1)
                    || !manifest.statuses.contains_key(&256)
                    || manifest.statuses.contains_key(&2)
                    || manifest.statuses.contains_key(&3)
            }
            None => true,
        }
    {
        return Err("generated adapter metadata is incomplete".to_owned());
    }
    Ok(manifest)
}

fn apply_manifest(
    ir: &mut ashe_ir::Program,
    manifest: AdapterManifest,
    library_override: Option<String>,
    exact_target: Option<String>,
) -> Result<(), String> {
    let kind = manifest.kind.expect("required metadata version");
    let function_name = manifest.function.expect("required metadata field");
    let exact_target = manifest.qualified_function.clone().or(exact_target);
    let function_suffix = if let Some(module) = &manifest.module {
        format!(".{module}.fn.{function_name}")
    } else {
        format!(".fn.{function_name}")
    };
    let mut matches = ir.functions.iter().enumerate().filter(|(_, function)| {
        if let Some(exact_target) = exact_target.as_deref() {
            function.name == exact_target
        } else {
            function.name == function_name || function.name.ends_with(&function_suffix)
        }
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
            "generated adapter `{function_name}` must declare `throws {error_name}`"
        ));
    };
    let short_error_name = qualified_error_name
        .rsplit_once(".enum.")
        .map_or(qualified_error_name.as_str(), |(_, name)| name);
    let throws_matches = if let Some(qualified_error_type) = &manifest.qualified_error_type {
        qualified_error_type == qualified_error_name
    } else if exact_target.is_some() {
        let function_suffix = format!(".fn.{function_name}");
        function
            .name
            .strip_suffix(&function_suffix)
            .is_some_and(|module_identity| {
                qualified_error_name == &format!("{module_identity}.enum.{error_name}")
            })
    } else if let Some(module) = &manifest.module {
        qualified_error_name.ends_with(&format!(".{module}.enum.{error_name}"))
    } else {
        short_error_name == error_name
    };
    let signature_matches = match kind {
        AdapterKind::String => {
            function.parameters.len() == 1
                && function.parameters[0].type_ == Type::String
                && function.parameters[0].ownership == ParameterOwnership::Borrow
                && function.return_type == Type::String
        }
        AdapterKind::RustScalar => {
            function.parameters.iter().all(|parameter| {
                matches!(
                    &parameter.type_,
                    Type::Integer(IntegerKind::INT) | Type::Float64
                ) && parameter.ownership == ParameterOwnership::Borrow
            }) && matches!(
                &function.return_type,
                Type::Integer(IntegerKind::INT) | Type::Float64 | Type::Unit
            )
        }
    };
    if !signature_matches
        || !throws_matches
        || manifest
            .signature
            .as_deref()
            .is_some_and(|signature| !metadata_signature_matches(function, kind, signature))
    {
        return Err(format!(
            "generated adapter `{function_name}` signature does not match its declared ABI or exact `throws` type `{}`",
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
    if kind == AdapterKind::RustScalar
        && (manifest.statuses.get(&1).map(String::as_str) != Some("invalidArgument")
            || manifest.statuses.get(&256).map(String::as_str) != Some("panicked")
            || unknown_case != "adapterFailure")
    {
        return Err(format!(
            "Rust scalar adapter `{function_name}` must map statuses 1, 256, and unknown to `invalidArgument`, `panicked`, and `adapterFailure`"
        ));
    }
    let symbol = manifest.symbol.expect("required metadata field");
    let library =
        library_override.unwrap_or_else(|| manifest.library.expect("required metadata field"));
    let (abi, return_type) = match kind {
        AdapterKind::String => (ForeignAbi::AsheString, Type::String),
        AdapterKind::RustScalar => (ForeignAbi::RustScalarStatus, function.return_type.clone()),
    };
    let foreign = ForeignFunction {
        name: function.name.clone(),
        span: function.span,
        symbol,
        library,
        parameters: function.parameters.clone(),
        return_type,
        abi,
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

fn metadata_signature_matches(
    function: &ashe_ir::Function,
    kind: AdapterKind,
    signature: &str,
) -> bool {
    let expected = match kind {
        AdapterKind::String => {
            if function.parameters.len() != 1
                || function.parameters[0].type_ != Type::String
                || function.parameters[0].ownership != ParameterOwnership::Borrow
                || function.return_type != Type::String
            {
                return false;
            }
            "fn(&str) -> String".to_owned()
        }
        AdapterKind::RustScalar => {
            let Some(parameters) = function
                .parameters
                .iter()
                .map(|parameter| match (&parameter.type_, parameter.ownership) {
                    (Type::Integer(IntegerKind::INT), ParameterOwnership::Borrow) => Some("i64"),
                    (Type::Float64, ParameterOwnership::Borrow) => Some("f64"),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            let result = match &function.return_type {
                Type::Integer(IntegerKind::INT) => "i64",
                Type::Float64 => "f64",
                Type::Unit => "()",
                _ => return false,
            };
            format!("fn({}) -> {result}", parameters.join(", "))
        }
    };
    signature == expected
}

fn valid_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
