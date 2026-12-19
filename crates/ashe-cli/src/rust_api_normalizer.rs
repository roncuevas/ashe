//! Exact rustdoc item identity and signature normalization for C2 discovery.

use serde_json::{Value, json};

use crate::rust_api_recipe::{Binding, RustApiRecipe};

#[derive(Clone, Debug, PartialEq, Eq)]
enum AbiType {
    I64,
    F64,
    Unit,
    BorrowedStr,
    OwnedString,
    Other(String),
}

pub(super) fn validate_rustdoc_format(document: &Value, expected: u64) -> Result<(), String> {
    let format_version = document
        .get("format_version")
        .and_then(Value::as_u64)
        .ok_or("rustdoc JSON is missing an integer format_version")?;
    if format_version != expected {
        return Err(format!(
            "unsupported rustdoc JSON format version {format_version}; recipe pins {expected}"
        ));
    }
    Ok(())
}

pub(super) fn normalize_inventory(
    recipe: &RustApiRecipe,
    package: &Value,
    metadata: &Value,
    rustdoc: &Value,
    cargo_lock_sha256: &str,
) -> Result<String, String> {
    let package_id = package
        .get("id")
        .and_then(Value::as_str)
        .ok_or("resolved dependency has no package identity")?;
    let node = metadata
        .get("resolve")
        .and_then(|resolve| resolve.get("nodes"))
        .and_then(Value::as_array)
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|node| node.get("id").and_then(Value::as_str) == Some(package_id))
        })
        .ok_or("Cargo metadata did not report the resolved dependency feature set")?;
    let mut resolved_features = node
        .get("features")
        .and_then(Value::as_array)
        .ok_or("Cargo metadata dependency node has no features")?
        .iter()
        .map(|feature| {
            feature
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "Cargo metadata returned an invalid feature name".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    resolved_features.sort();

    let root_name = package
        .get("targets")
        .and_then(Value::as_array)
        .and_then(|targets| {
            targets
                .iter()
                .find(|target| crate::rust_api_discovery::is_library_target(target))
        })
        .and_then(|target| target.get("name"))
        .and_then(Value::as_str)
        .ok_or("resolved dependency has no library crate name")?;
    let documented_version = rustdoc
        .get("crate_version")
        .and_then(Value::as_str)
        .ok_or("rustdoc JSON has no crate_version")?;
    if documented_version != recipe.dependency.version.trim_start_matches('=') {
        return Err(format!(
            "rustdoc documented crate version {documented_version}, recipe pins {}",
            recipe.dependency.version
        ));
    }
    let documented_target = rustdoc
        .get("target")
        .and_then(|target| target.get("triple"))
        .and_then(Value::as_str)
        .ok_or("rustdoc JSON has no target triple")?;
    if documented_target != recipe.target {
        return Err(format!(
            "rustdoc documented target {documented_target}, recipe pins {}",
            recipe.target
        ));
    }
    let index = rustdoc
        .get("index")
        .and_then(Value::as_object)
        .ok_or("rustdoc JSON is missing its item index")?;
    let paths = rustdoc
        .get("paths")
        .and_then(Value::as_object)
        .ok_or("rustdoc JSON is missing its path index")?;

    let mut results = Vec::with_capacity(recipe.bindings.len());
    for binding in &recipe.bindings {
        results.push(classify_binding(binding, root_name, index, paths)?);
    }
    let output = json!({
        "format": "ashe-rust-api-inventory",
        "version": 1,
        "identity": recipe.plan().identity,
        "crate": {
            "name": recipe.dependency.name,
            "version": recipe.dependency.version.trim_start_matches('='),
            "source": package.get("source"),
            "library": root_name,
            "resolved_features": resolved_features,
        },
        "cargo_lock_sha256": cargo_lock_sha256,
        "configuration": {
            "target": recipe.target,
            "toolchain": recipe.toolchain,
            "cargo_version": recipe.cargo_version,
            "rustdoc_version": recipe.rustdoc_version,
            "rustdoc_format_version": recipe.rustdoc_format_version,
        },
        "bindings": results,
    });
    serde_json::to_string_pretty(&output)
        .map_err(|error| format!("cannot serialize normalized rustdoc inventory: {error}"))
}

fn classify_binding(
    binding: &Binding,
    crate_name: &str,
    index: &serde_json::Map<String, Value>,
    paths: &serde_json::Map<String, Value>,
) -> Result<Value, String> {
    let matching = paths
        .iter()
        .filter(|(_, path)| {
            path.get("path")
                .and_then(Value::as_array)
                .is_some_and(|parts| {
                    parts
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("::")
                        == binding.rust_item
                })
        })
        .map(|(id, _)| id.as_str())
        .collect::<Vec<_>>();
    if matching.len() != 1 {
        return Ok(classification(
            binding,
            None,
            "rejected",
            "exact public function was not present for the selected target and feature set; verify the item path, cfg, and features",
        ));
    }
    let item = index.get(matching[0]).ok_or_else(|| {
        format!(
            "rustdoc path index refers to missing item `{}`",
            binding.rust_item
        )
    })?;
    let kind = paths
        .get(matching[0])
        .and_then(|path| path.get("kind"))
        .and_then(Value::as_str)
        .ok_or("rustdoc item path has no kind")?;
    if kind != "function" {
        return Ok(classification(
            binding,
            None,
            "rejected",
            &format!("selected item kind `{kind}` is not a free function"),
        ));
    }
    if item.get("crate_id").and_then(Value::as_u64) != Some(0) {
        return Ok(classification(
            binding,
            None,
            "rejected",
            "selected item is not defined by the requested crate",
        ));
    }
    if item.get("visibility").and_then(Value::as_str) != Some("public") {
        return Ok(classification(
            binding,
            None,
            "rejected",
            "selected function is not publicly visible",
        ));
    }
    if !public_module_chain(binding, crate_name, index, paths)? {
        return Ok(classification(
            binding,
            None,
            "rejected",
            "selected function is inside a non-public or non-module path",
        ));
    }
    let function = match item.get("inner").and_then(|inner| inner.get("function")) {
        Some(function) => function,
        None => {
            return Ok(classification(
                binding,
                None,
                "rejected",
                "selected rustdoc item is not a free function",
            ));
        }
    };
    let signature = signature(function, paths)?;
    let header = function
        .get("header")
        .ok_or("rustdoc function has no header")?;
    if header.get("is_unsafe").and_then(Value::as_bool) != Some(false) {
        return Ok(classification(
            binding,
            Some(signature.clone()),
            "rejected",
            "unsafe functions are outside the initial automatic subset",
        ));
    }
    if header.get("is_async").and_then(Value::as_bool) != Some(false) {
        return Ok(classification(
            binding,
            Some(signature.clone()),
            "rejected",
            "async functions are outside the initial synchronous subset",
        ));
    }
    if header.get("abi").and_then(Value::as_str) != Some("Rust") {
        return Ok(classification(
            binding,
            Some(signature.clone()),
            "rejected",
            "only the Rust ABI of a safe Rust function is discoverable in this slice",
        ));
    }
    let generics = function
        .get("generics")
        .ok_or("rustdoc function has no generics metadata")?;
    let generic_params = generics
        .get("params")
        .and_then(Value::as_array)
        .ok_or("rustdoc function has malformed generic parameters")?;
    let where_predicates = generics
        .get("where_predicates")
        .and_then(Value::as_array)
        .ok_or("rustdoc function has malformed where predicates")?;
    if !generic_params.is_empty() || !where_predicates.is_empty() {
        return Ok(classification(
            binding,
            Some(signature.clone()),
            "rejected",
            "generic functions and functions with where predicates are outside the initial subset",
        ));
    }
    let input_types = function
        .get("sig")
        .and_then(|signature| signature.get("inputs"))
        .and_then(Value::as_array)
        .ok_or("rustdoc function has malformed input signature")?
        .iter()
        .map(|input| {
            input
                .as_array()
                .and_then(|fields| fields.get(1))
                .ok_or_else(|| "rustdoc function has malformed input parameter".to_owned())
                .and_then(|ty| parse_type(ty, paths))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let output_type = match function
        .get("sig")
        .and_then(|signature| signature.get("output"))
    {
        None | Some(Value::Null) => AbiType::Unit,
        Some(value) => parse_type(value, paths)?,
    };
    let automatic = input_types
        .iter()
        .all(|ty| matches!(ty, AbiType::I64 | AbiType::F64))
        && matches!(output_type, AbiType::I64 | AbiType::F64 | AbiType::Unit);
    if automatic {
        if binding.string_abi.is_some() {
            return Ok(classification(
                binding,
                Some(signature),
                "rejected",
                "string_abi metadata is valid only for the exact `&str -> String` shape",
            ));
        }
        return Ok(classification(
            binding,
            Some(signature),
            "automatic",
            "public safe concrete synchronous scalar signature is supported",
        ));
    }
    if input_types == [AbiType::BorrowedStr] && output_type == AbiType::OwnedString {
        return Ok(classification(
            binding,
            Some(signature),
            "metadata_required",
            if binding.string_abi.as_deref() == Some("ashe.string.v1") {
                "String conversion has explicit ABI metadata; wrapper generation is a later slice"
            } else {
                "the exact `&str -> String` conversion requires `string_abi = \"ashe.string.v1\"`"
            },
        ));
    }
    Ok(classification(
        binding,
        Some(signature),
        "rejected",
        "one or more parameter/result types are outside i64, f64, and unit; no conversion is inferred",
    ))
}

fn public_module_chain(
    binding: &Binding,
    crate_name: &str,
    index: &serde_json::Map<String, Value>,
    paths: &serde_json::Map<String, Value>,
) -> Result<bool, String> {
    let parts = binding.rust_item.split("::").collect::<Vec<_>>();
    if parts.first().copied() != Some(crate_name) {
        return Ok(false);
    }
    for end in 2..parts.len() {
        let prefix = parts[..end].join("::");
        let ids = paths
            .iter()
            .filter(|(_, path)| {
                path.get("path")
                    .and_then(Value::as_array)
                    .is_some_and(|path| {
                        path.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("::")
                            == prefix
                    })
            })
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>();
        if ids.len() != 1 {
            return Ok(false);
        }
        let module = index
            .get(ids[0])
            .ok_or("rustdoc module path points to missing item")?;
        if module.get("visibility").and_then(Value::as_str) != Some("public")
            || module
                .get("inner")
                .and_then(|inner| inner.get("module"))
                .is_none()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn signature(function: &Value, paths: &serde_json::Map<String, Value>) -> Result<String, String> {
    let inputs = function
        .get("sig")
        .and_then(|signature| signature.get("inputs"))
        .and_then(Value::as_array)
        .ok_or("rustdoc function has malformed input signature")?;
    let mut types = Vec::with_capacity(inputs.len());
    for input in inputs {
        let ty = input
            .as_array()
            .and_then(|fields| fields.get(1))
            .ok_or("rustdoc function has malformed input parameter")?;
        types.push(signature_type(ty, paths)?);
    }
    let output = match function
        .get("sig")
        .and_then(|signature| signature.get("output"))
    {
        None | Some(Value::Null) => "()".to_owned(),
        Some(ty) => signature_type(ty, paths)?,
    };
    Ok(format!("fn({}) -> {output}", types.join(", ")))
}

/// Render the supported rustdoc type shapes as Rust-like signatures. For
/// shapes outside the scalar subset, retain the complete normalized rustdoc
/// type node so lifetimes, mutability, generic arguments, and new type forms
/// cannot collapse to the same lossy display name.
fn signature_type(ty: &Value, paths: &serde_json::Map<String, Value>) -> Result<String, String> {
    if let Some(primitive) = ty.get("primitive").and_then(Value::as_str) {
        return Ok(primitive.to_owned());
    }
    if let Some(tuple) = ty.get("tuple").and_then(Value::as_array) {
        let types = tuple
            .iter()
            .map(|item| signature_type(item, paths))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(match types.as_slice() {
            [] => "()".to_owned(),
            [single] => format!("({single},)"),
            _ => format!("({})", types.join(", ")),
        });
    }
    if let Some(reference) = ty.get("borrowed_ref") {
        let inner = reference
            .get("type")
            .ok_or("rustdoc borrowed reference has no type")?;
        let lifetime = match reference.get("lifetime") {
            Some(Value::Null) => String::new(),
            Some(Value::String(name)) => format!("{name} "),
            Some(_) => return Err("rustdoc borrowed reference has invalid lifetime".into()),
            None => return Err("rustdoc borrowed reference has no lifetime field".into()),
        };
        let mutability = match reference.get("is_mutable").and_then(Value::as_bool) {
            Some(true) => "mut ",
            Some(false) => "",
            None => return Err("rustdoc borrowed reference has invalid mutability".into()),
        };
        return Ok(format!(
            "&{lifetime}{mutability}{}",
            signature_type(inner, paths)?
        ));
    }
    if let Some(path) = ty.get("resolved_path") {
        let id = path
            .get("id")
            .and_then(Value::as_u64)
            .ok_or("rustdoc resolved path has no item identity")?;
        let summary = paths
            .get(&id.to_string())
            .ok_or("rustdoc resolved path identity is absent from the path index")?;
        let canonical = summary
            .get("path")
            .and_then(Value::as_array)
            .ok_or("rustdoc resolved path has no canonical path")?
            .iter()
            .map(|part| {
                part.as_str().ok_or_else(|| {
                    "rustdoc canonical path contains a non-string component".to_owned()
                })
            })
            .collect::<Result<Vec<_>, _>>()?
            .join("::");
        let display_path = match canonical.as_str() {
            "std::string::String" | "alloc::string::String" => "String",
            _ => canonical.as_str(),
        };
        return match path.get("args") {
            None | Some(Value::Null) => Ok(display_path.to_owned()),
            Some(args) => match args
                .get("angle_bracketed")
                .and_then(|args| args.get("args"))
                .and_then(Value::as_array)
            {
                Some(arguments) => {
                    let rendered = arguments
                        .iter()
                        .map(|argument| match argument.get("type") {
                            Some(argument_type) => signature_type(argument_type, paths),
                            None => Ok(format!("<rustdoc-arg:{}>", compact_json(argument)?)),
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let constraints = args
                        .get("angle_bracketed")
                        .and_then(|args| args.get("constraints"))
                        .and_then(Value::as_array)
                        .filter(|constraints| !constraints.is_empty());
                    if constraints.is_some() {
                        Ok(format!(
                            "{display_path}<rustdoc-args:{}>",
                            compact_json(args)?
                        ))
                    } else {
                        Ok(format!("{display_path}<{}>", rendered.join(", ")))
                    }
                }
                None => Ok(format!(
                    "{display_path}<rustdoc-args:{}>",
                    compact_json(args)?
                )),
            },
        };
    }
    if let Some(generic) = ty.get("generic").and_then(Value::as_str) {
        return Ok(generic.to_owned());
    }
    Ok(format!("<rustdoc-type:{}>", compact_json(ty)?))
}

fn compact_json(value: &Value) -> Result<String, String> {
    serde_json::to_string(value)
        .map_err(|error| format!("cannot normalize rustdoc type metadata: {error}"))
}

fn parse_type(ty: &Value, paths: &serde_json::Map<String, Value>) -> Result<AbiType, String> {
    if let Some(primitive) = ty.get("primitive").and_then(Value::as_str) {
        return Ok(match primitive {
            "i64" => AbiType::I64,
            "f64" => AbiType::F64,
            "str" => AbiType::Other("str".into()),
            primitive => AbiType::Other(primitive.into()),
        });
    }
    if let Some(tuple) = ty.get("tuple").and_then(Value::as_array) {
        return Ok(if tuple.is_empty() {
            AbiType::Unit
        } else {
            AbiType::Other("tuple".into())
        });
    }
    if let Some(reference) = ty.get("borrowed_ref") {
        let inner = reference
            .get("type")
            .ok_or("rustdoc borrowed reference has no type")?;
        return Ok(
            if reference.get("lifetime").is_some_and(Value::is_null)
                && inner.get("primitive").and_then(Value::as_str) == Some("str")
                && reference.get("is_mutable").and_then(Value::as_bool) == Some(false)
            {
                AbiType::BorrowedStr
            } else {
                AbiType::Other("reference".into())
            },
        );
    }
    if let Some(path) = ty.get("resolved_path") {
        let id = path
            .get("id")
            .and_then(Value::as_u64)
            .ok_or("rustdoc resolved path has no item identity")?;
        let summary = paths
            .get(&id.to_string())
            .ok_or("rustdoc resolved path identity is absent from the path index")?;
        let canonical = summary
            .get("path")
            .and_then(Value::as_array)
            .ok_or("rustdoc resolved path has no canonical path")?
            .iter()
            .map(|part| {
                part.as_str().ok_or_else(|| {
                    "rustdoc canonical path contains a non-string component".to_owned()
                })
            })
            .collect::<Result<Vec<_>, _>>()?
            .join("::");
        let no_arguments = path.get("args").is_none_or(Value::is_null);
        return Ok(
            if no_arguments
                && matches!(
                    canonical.as_str(),
                    "std::string::String" | "alloc::string::String"
                )
            {
                AbiType::OwnedString
            } else {
                AbiType::Other(canonical)
            },
        );
    }
    if let Some(generic) = ty.get("generic").and_then(Value::as_str) {
        return Ok(AbiType::Other(format!("generic {generic}")));
    }
    Ok(AbiType::Other("unknown rustdoc type".into()))
}

fn classification(
    binding: &Binding,
    signature: Option<String>,
    class: &str,
    reason: &str,
) -> Value {
    json!({
        "rust_item": binding.rust_item,
        "ashe_name": binding.ashe_name,
        "string_abi": binding.string_abi,
        "signature": signature,
        "classification": class,
        "reason": reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rustdoc_json_format_must_match_the_explicit_pin() {
        assert!(validate_rustdoc_format(&json!({"format_version": 61}), 61).is_ok());
        assert!(
            validate_rustdoc_format(&json!({"format_version": 60}), 61)
                .unwrap_err()
                .contains("unsupported rustdoc JSON format version 60")
        );
        assert!(
            validate_rustdoc_format(&json!({"format_version": "61"}), 61)
                .unwrap_err()
                .contains("missing an integer format_version")
        );
    }

    #[test]
    fn incomplete_reference_metadata_is_rejected() {
        let empty_paths = serde_json::Map::new();
        let missing_lifetime = json!({
            "borrowed_ref": {
                "is_mutable": false,
                "type": {"primitive": "str"}
            }
        });
        assert!(
            signature_type(&missing_lifetime, &empty_paths)
                .unwrap_err()
                .contains("no lifetime field")
        );
        assert!(matches!(
            parse_type(&missing_lifetime, &empty_paths).unwrap(),
            AbiType::Other(_)
        ));
    }
}
