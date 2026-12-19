//! Exact-plan validation and normalized signature checks for G2.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::files::json_string;
use super::render::validate_rust_path;
use super::{ErrorEnum, Function, Scalar, Signature};

pub(super) fn plan_functions(plan: &Value) -> Result<Vec<Function>, String> {
    let bindings = plan
        .get("bindings")
        .and_then(Value::as_array)
        .ok_or("G1 plan is missing its bindings array")?;
    let mut output = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let throws = binding
            .get("throws")
            .ok_or("binding has no throws identity")?;
        let statuses = binding
            .get("status_to_error")
            .and_then(Value::as_array)
            .ok_or("binding has no status mapping")?;
        let mut status_to_error = Vec::with_capacity(statuses.len());
        for mapping in statuses {
            let status = match mapping.get("status") {
                Some(Value::Number(number)) => Some(
                    i32::try_from(number.as_i64().ok_or("status is not an integer")?)
                        .map_err(|_| "status is outside the i32 range")?,
                ),
                Some(Value::String(name)) if name == "unknown_nonzero" => None,
                _ => return Err("binding status mapping has an unknown status form".into()),
            };
            status_to_error.push((status, json_string(mapping, "case")?.to_owned()));
        }
        output.push(Function {
            rust_item: json_string(binding, "rust_item")?.to_owned(),
            ashe_name: json_string(binding, "ashe_name")?.to_owned(),
            signature: json_string(binding, "signature")?.to_owned(),
            classification: json_string(binding, "classification")?.to_owned(),
            adapter: json_string(binding, "adapter")?.to_owned(),
            throws_name: json_string(throws, "name")?.to_owned(),
            throws_type: json_string(throws, "qualified_name")?.to_owned(),
            status_to_error,
        });
    }
    if output.is_empty() {
        return Err("G1 plan has no selected functions".into());
    }
    Ok(output)
}

pub(super) fn plan_errors(plan: &Value) -> Result<Vec<ErrorEnum>, String> {
    let errors = plan
        .get("throws_enums")
        .and_then(Value::as_array)
        .ok_or("G1 plan is missing its throws_enums array")?;
    errors
        .iter()
        .map(|error| {
            let cases = error
                .get("cases")
                .and_then(Value::as_array)
                .ok_or("generated error enum has no cases")?
                .iter()
                .map(|case| {
                    case.as_str()
                        .map(str::to_owned)
                        .ok_or("error case must be a string")
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ErrorEnum {
                name: json_string(error, "name")?.to_owned(),
                qualified_name: json_string(error, "qualified_name")?.to_owned(),
                cases,
            })
        })
        .collect()
}

pub(super) fn validate_plan_functions(
    module: &str,
    crate_root: &str,
    functions: &[Function],
    errors: &[ErrorEnum],
) -> Result<(), String> {
    let enum_cases = errors
        .iter()
        .map(|error| {
            (
                error.qualified_name.as_str(),
                error
                    .cases
                    .iter()
                    .map(String::as_str)
                    .collect::<BTreeSet<_>>(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut ashe_names = BTreeSet::new();
    let mut rust_items = BTreeSet::new();
    for function in functions {
        if !ashe_names.insert(function.ashe_name.as_str())
            || !rust_items.insert(function.rust_item.as_str())
        {
            return Err("G1 plan contains duplicate Rust or Ashe binding identities".into());
        }
        validate_ashe_identifier(&function.ashe_name)?;
        if function.throws_type != format!("{module}::{}", function.throws_name) {
            return Err(format!(
                "{} has a non-exact throws identity",
                function.rust_item
            ));
        }
        let prefix = format!("{crate_root}::");
        let suffix = function.rust_item.strip_prefix(&prefix).ok_or_else(|| {
            format!(
                "{} is not rooted at discovered library `{crate_root}`",
                function.rust_item
            )
        })?;
        validate_rust_path(suffix, &function.rust_item)?;
        let expected_statuses = match (function.classification.as_str(), function.adapter.as_str())
        {
            ("automatic", "RustScalarStatus") => {
                parse_scalar_signature(&function.signature, &function.rust_item)?;
                BTreeMap::from([
                    (Some(1), "invalidArgument"),
                    (Some(256), "panicked"),
                    (None, "adapterFailure"),
                ])
            }
            ("metadata_required", "ashe.string.v1")
                if function.signature == "fn(&str) -> String" =>
            {
                BTreeMap::from([
                    (Some(1), "invalidArgument"),
                    (Some(2), "invalidUtf8"),
                    (Some(3), "lengthOutOfRange"),
                    (Some(256), "panicked"),
                    (None, "adapterFailure"),
                ])
            }
            _ => {
                return Err(format!(
                    "{} has an unsupported discovered class or adapter",
                    function.rust_item
                ));
            }
        };
        let actual_statuses = function
            .status_to_error
            .iter()
            .map(|(status, case)| (*status, case.as_str()))
            .collect::<BTreeMap<_, _>>();
        if actual_statuses.len() != function.status_to_error.len()
            || actual_statuses != expected_statuses
        {
            return Err(format!(
                "{} has invalid typed status mappings",
                function.rust_item
            ));
        }
        let cases = enum_cases
            .get(function.throws_type.as_str())
            .ok_or_else(|| {
                format!(
                    "{} references missing exact throws enum `{}`",
                    function.rust_item, function.throws_type
                )
            })?;
        if function
            .status_to_error
            .iter()
            .any(|(_, case)| !cases.contains(case.as_str()))
        {
            return Err(format!(
                "{} maps a status to a missing error case",
                function.rust_item
            ));
        }
    }
    for error in errors {
        if error.qualified_name != format!("{module}::{}", error.name)
            || error.cases.is_empty()
            || error
                .cases
                .iter()
                .any(|case| validate_ashe_identifier(case).is_err())
        {
            return Err(format!(
                "invalid generated error enum `{}`",
                error.qualified_name
            ));
        }
    }
    Ok(())
}

pub(super) fn parse_scalar_signature(
    signature: &str,
    rust_item: &str,
) -> Result<Signature, String> {
    let inner = signature
        .strip_prefix("fn(")
        .ok_or_else(|| format!("{rust_item} has a malformed normalized signature"))?;
    let (parameters, result) = inner
        .split_once(") -> ")
        .ok_or_else(|| format!("{rust_item} has a malformed normalized signature"))?;
    let parameters =
        if parameters.is_empty() {
            Vec::new()
        } else {
            parameters
                .split(", ")
                .map(|parameter| {
                    scalar_type(parameter).ok_or_else(|| {
                format!("{rust_item} contains unsupported normalized parameter type `{parameter}`")
            })
                })
                .collect::<Result<Vec<_>, _>>()?
        };
    let result = scalar_type(result).ok_or_else(|| {
        format!("{rust_item} contains unsupported normalized return type `{result}`")
    })?;
    if parameters.contains(&Scalar::Unit) {
        return Err(format!("{rust_item} has an unsupported unit parameter"));
    }
    Ok(Signature { parameters, result })
}

pub(super) fn scalar_type(name: &str) -> Option<Scalar> {
    match name {
        "i64" => Some(Scalar::I64),
        "f64" => Some(Scalar::F64),
        "()" => Some(Scalar::Unit),
        _ => None,
    }
}

impl Scalar {
    pub(super) fn rust_type(self) -> &'static str {
        match self {
            Self::I64 => "i64",
            Self::F64 => "f64",
            Self::Unit => "()",
        }
    }
    pub(super) fn ashe_type(self) -> &'static str {
        match self {
            Self::I64 => "Int",
            Self::F64 => "Float64",
            Self::Unit => "Void",
        }
    }
    pub(super) fn zero(self) -> &'static str {
        match self {
            Self::I64 => "0",
            Self::F64 => "0.0",
            Self::Unit => "()",
        }
    }
    pub(super) fn ashe_zero(self) -> &'static str {
        match self {
            Self::I64 => "0",
            Self::F64 => "0.0",
            Self::Unit => "",
        }
    }
}

pub(super) fn validate_ashe_identifier(value: &str) -> Result<(), String> {
    crate::bridge_recipe::require_identifier("generated Ashe identifier", value)
        .map_err(|error| error.to_string())
}
