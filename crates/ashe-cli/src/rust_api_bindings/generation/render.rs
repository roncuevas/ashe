//! Deterministic Rust, Ashe, and metadata renderers for G2.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::files::plan_string;
use super::plan::parse_scalar_signature;
use super::{DEPENDENCY_ALIAS, ErrorEnum, Function, Scalar, Signature};
use crate::rust_api_recipe::RustApiRecipe;

pub(super) fn render_files(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &Value,
    functions: &[Function],
    errors: &[ErrorEnum],
    library_name: &str,
    dependency_path: Option<&str>,
) -> Result<BTreeMap<PathBuf, Vec<u8>>, String> {
    let fingerprint = plan_string(plan, "generation_fingerprint")?;
    let mut files = BTreeMap::new();
    files.insert(
        PathBuf::from("Cargo.toml"),
        render_manifest(recipe, library_name, dependency_path).into_bytes(),
    );
    files.insert(
        PathBuf::from("src/lib.rs"),
        render_rust_source(plan, functions, library_name, fingerprint)?.into_bytes(),
    );
    files.insert(
        PathBuf::from("Sources").join(format!("{}.ashe", recipe.module)),
        render_ashe_source(recipe, functions, errors)?.into_bytes(),
    );
    files.insert(
        PathBuf::from("Sources").join(format!("{}.asheffi", recipe.module)),
        render_metadata(
            package_root,
            recipe,
            plan,
            functions,
            library_name,
            fingerprint,
        )?
        .into_bytes(),
    );
    Ok(files)
}

fn render_manifest(
    recipe: &RustApiRecipe,
    library_name: &str,
    dependency_path: Option<&str>,
) -> String {
    let mut dependency = vec![
        format!("package = {}", toml_string(&recipe.dependency.name)),
        format!("version = {}", toml_string(&recipe.dependency.version)),
    ];
    if let Some(path) = dependency_path {
        dependency.push(format!("path = {}", toml_string(path)));
    }
    dependency.push(format!(
        "default-features = {}",
        recipe.dependency.default_features
    ));
    let features = recipe
        .dependency
        .features
        .iter()
        .map(|feature| toml_string(feature))
        .collect::<Vec<_>>()
        .join(", ");
    dependency.push(format!("features = [{features}]"));
    format!(
        "[package]\nname = {package}\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\nname = {library}\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n{alias} = {{ {dependency} }}\n\n[workspace]\n\n[profile.dev]\npanic = \"unwind\"\n\n[profile.release]\npanic = \"unwind\"\n",
        package = toml_string(library_name),
        library = toml_string(library_name),
        alias = DEPENDENCY_ALIAS,
        dependency = dependency.join(", "),
    )
}

fn render_rust_source(
    plan: &Value,
    functions: &[Function],
    library_name: &str,
    fingerprint: &str,
) -> Result<String, String> {
    let crate_root = plan
        .get("dependency")
        .and_then(|dependency| dependency.get("library"))
        .and_then(Value::as_str)
        .ok_or("G1 plan has no discovered dependency library name")?;
    validate_rust_identifier(crate_root)?;
    let mut source = String::from(
        "#![deny(unsafe_op_in_unsafe_fn)]\n\n#[cfg(panic = \"abort\")]\ncompile_error!(\"Ashe generated Rust adapters require panic=unwind\");\n\nuse std::{panic::{catch_unwind, UnwindSafe, AssertUnwindSafe}, ptr, slice, str};\n\nconst STATUS_INVALID_ARGUMENT: i32 = 1;\nconst STATUS_INVALID_UTF8: i32 = 2;\nconst STATUS_LENGTH_OUT_OF_RANGE: i32 = 3;\nconst STATUS_PANICKED: i32 = 256;\nconst MAX_INPUT_BYTES: u64 = isize::MAX as u64;\n\nfn catch_adapter<T>(operation: impl FnOnce() -> T + UnwindSafe) -> Result<T, ()> {\n    match catch_unwind(operation) {\n        Ok(value) => Ok(value),\n        Err(payload) => {\n            if let Err(drop_panic) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {\n                // Panic payload trait objects are not UnwindSafe; isolate this assertion to their potentially panicking destructor.\n                // The partially dropped payload is not retried, and the secondary payload is forgotten to prevent another unwind.\n                std::mem::forget(drop_panic);\n            }\n            Err(())\n        }\n    }\n}\n\n",
    );
    source.push_str(&format!(
        "const _: &str = {};\nconst _: &str = {};\n\n",
        rust_string(library_name),
        rust_string(fingerprint)
    ));
    for function in functions {
        let symbol = symbol_name(fingerprint, &function.ashe_name);
        let suffix = function
            .rust_item
            .strip_prefix(&format!("{crate_root}::"))
            .ok_or_else(|| {
                format!(
                    "{} is not rooted at the discovered library `{crate_root}`",
                    function.rust_item
                )
            })?;
        validate_rust_path(suffix, &function.rust_item)?;
        let target = format!("{DEPENDENCY_ALIAS}::{suffix}");
        if function.adapter == "RustScalarStatus" {
            let signature = parse_scalar_signature(&function.signature, &function.rust_item)?;
            source.push_str(&render_scalar_adapter(&symbol, &target, &signature));
        } else if function.adapter == "ashe.string.v1" {
            if function.signature != "fn(&str) -> String" {
                return Err(format!(
                    "{} has an unsupported String signature",
                    function.rust_item
                ));
            }
            source.push_str(&render_string_adapter(&symbol, &target));
        } else {
            return Err(format!(
                "{} uses unsupported adapter `{}`",
                function.rust_item, function.adapter
            ));
        }
        source.push('\n');
    }
    Ok(source)
}

fn render_scalar_adapter(symbol: &str, target: &str, signature: &Signature) -> String {
    let mut args = signature
        .parameters
        .iter()
        .enumerate()
        .map(|(index, scalar)| format!("arg{index}: {}", scalar.rust_type()))
        .collect::<Vec<_>>();
    let call_args = (0..signature.parameters.len())
        .map(|index| format!("arg{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    match signature.result {
        Scalar::Unit => format!(
            "#[unsafe(no_mangle)]\npub extern \"C\" fn {symbol}({}) -> i32 {{\n    match catch_adapter(|| {target}({call_args})) {{\n        Ok(()) => 0,\n        Err(()) => STATUS_PANICKED,\n    }}\n}}\n",
            args.join(", ")
        ),
        result => {
            let output_type = result.rust_type();
            let zero = result.zero();
            args.push(format!("output: *mut {output_type}"));
            format!(
                "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn {symbol}({}) -> i32 {{\n    if output.is_null() {{ return STATUS_INVALID_ARGUMENT; }}\n    // SAFETY: the private adapter contract requires a live, aligned, writable output slot.\n    unsafe {{ output.write({zero}); }}\n    match catch_adapter(|| {target}({call_args})) {{\n        Ok(value) => {{\n            // SAFETY: this is the same output slot initialized above.\n            unsafe {{ output.write(value); }}\n            0\n        }}\n        Err(()) => STATUS_PANICKED,\n    }}\n}}\n",
                args.join(", ")
            )
        }
    }
}

fn render_string_adapter(symbol: &str, target: &str) -> String {
    format!(
        r#"
#[unsafe(no_mangle)]
pub unsafe extern "C" fn {symbol}(
    input_data: *const u8,
    input_length: u64,
    output_data: *mut *mut u8,
    output_length: *mut u64,
) -> i32 {{
    if !output_data.is_null() {{
        // SAFETY: a non-null slot is required to be aligned and writable by the caller.
        unsafe {{ output_data.write(ptr::null_mut()); }}
    }}
    if !output_length.is_null() {{
        // SAFETY: a non-null slot is required to be aligned and writable by the caller.
        unsafe {{ output_length.write(0); }}
    }}
    if output_data.is_null() || output_length.is_null() {{ return STATUS_INVALID_ARGUMENT; }}
    if input_length > MAX_INPUT_BYTES {{ return STATUS_LENGTH_OUT_OF_RANGE; }}
    if input_length != 0 && input_data.is_null() {{ return STATUS_INVALID_ARGUMENT; }}
    let Ok(length) = usize::try_from(input_length) else {{ return STATUS_LENGTH_OUT_OF_RANGE; }};

    let result = catch_adapter(|| -> Result<Option<(*mut u8, u64)>, i32> {{
        let bytes: &[u8] = if length == 0 {{
            &[]
        }} else {{
            // SAFETY: the synchronous ABI caller lends `length` readable bytes for this call.
            unsafe {{ slice::from_raw_parts(input_data, length) }}
        }};
        let input = str::from_utf8(bytes).map_err(|_| STATUS_INVALID_UTF8)?;
        let output: String = {target}(input);
        if output.len() as u64 > MAX_INPUT_BYTES {{ return Err(STATUS_LENGTH_OUT_OF_RANGE); }}
        if output.is_empty() {{ return Ok(None); }}
        let length = u64::try_from(output.len()).map_err(|_| STATUS_LENGTH_OUT_OF_RANGE)?;
        let boxed = output.into_bytes().into_boxed_slice();
        let data = Box::into_raw(boxed) as *mut u8;
        Ok(Some((data, length)))
    }});

    match result {{
        Ok(Ok(Some((data, length)))) => {{
            // SAFETY: both slots were validated and initialized before calling Rust.
            unsafe {{ output_data.write(data); output_length.write(length); }}
            0
        }}
        Ok(Ok(None)) => 0,
        Ok(Err(status)) => status,
        Err(()) => STATUS_PANICKED,
    }}
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn {symbol}_release(data: *mut u8, length: u64) {{
    if data.is_null() && length == 0 {{ return; }}
    if data.is_null() || length == 0 || length > MAX_INPUT_BYTES {{ return; }}
    let Ok(length) = usize::try_from(length) else {{ return; }};
    let slice = ptr::slice_from_raw_parts_mut(data, length);
    // SAFETY: this exact pointer and length were returned by `{symbol}` and have not been released.
    unsafe {{ drop(Box::from_raw(slice)); }}
}}
"#,
    )
}

fn render_ashe_source(
    recipe: &RustApiRecipe,
    functions: &[Function],
    errors: &[ErrorEnum],
) -> Result<String, String> {
    let mut output = String::new();
    for error in errors {
        if error.qualified_name != format!("{}::{}", recipe.module, error.name)
            || error.cases.is_empty()
        {
            return Err(format!(
                "invalid generated error identity `{}`",
                error.qualified_name
            ));
        }
        output.push_str(&format!("public enum {} {{\n", error.name));
        for case in &error.cases {
            validate_ashe_identifier(case)?;
            output.push_str(&format!("    case {case}\n"));
        }
        output.push_str("}\n\n");
    }
    for function in functions {
        validate_ashe_identifier(&function.ashe_name)?;
        let signature = if function.adapter == "RustScalarStatus" {
            parse_scalar_signature(&function.signature, &function.rust_item)?
        } else if function.adapter == "ashe.string.v1" {
            if function.signature != "fn(&str) -> String" {
                return Err(format!(
                    "{} has an unsupported String signature",
                    function.rust_item
                ));
            }
            Signature {
                parameters: vec![],
                result: Scalar::Unit,
            }
        } else {
            return Err(format!(
                "{} uses unsupported adapter `{}`",
                function.rust_item, function.adapter
            ));
        };
        if function.adapter == "ashe.string.v1" {
            output.push_str(&format!(
                "public fn {}(input: borrow String) throws {} -> String {{ return \"\" }}\n",
                function.ashe_name, function.throws_name
            ));
        } else {
            let parameters = signature
                .parameters
                .iter()
                .enumerate()
                .map(|(index, scalar)| format!("arg{index}: {}", scalar.ashe_type()))
                .collect::<Vec<_>>()
                .join(", ");
            match signature.result {
                Scalar::Unit => output.push_str(&format!(
                    "public fn {}({parameters}) throws {} {{}}\n",
                    function.ashe_name, function.throws_name
                )),
                result => output.push_str(&format!(
                    "public fn {}({parameters}) throws {} -> {} {{ return {} }}\n",
                    function.ashe_name,
                    function.throws_name,
                    result.ashe_type(),
                    result.ashe_zero()
                )),
            }
        }
    }
    Ok(output)
}

fn render_metadata(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &Value,
    functions: &[Function],
    library_name: &str,
    fingerprint: &str,
) -> Result<String, String> {
    let package_name = crate::module_loader::package_name(package_root)?;
    let mut output = format!(
        "format = \"ashe-rust-adapter\"\nversion = 1\nmodule = {}\nlibrary = {}\ngeneration_fingerprint = {}\nresolved_input_fingerprint = {}\ntarget = {}\n",
        toml_string(&recipe.module),
        toml_string(library_name),
        toml_string(fingerprint),
        toml_string(plan_string(plan, "resolved_input_fingerprint")?),
        toml_string(&recipe.target),
    );
    for function in functions {
        output.push_str(&format!(
            "\n[[functions]]\nrust_item = {}\nashe_name = {}\nqualified_ashe_name = {}\nsymbol = {}\nabi = {}\nsignature = {}\nthrows_type = {}\n",
            toml_string(&function.rust_item),
            toml_string(&function.ashe_name),
            toml_string(&format!(
                "__ashe.{package_name}.{}.fn.{}",
                recipe.module, function.ashe_name
            )),
            toml_string(&symbol_name(fingerprint, &function.ashe_name)),
            toml_string(&function.adapter),
            toml_string(&function.signature),
            toml_string(&format!(
                "__ashe.{package_name}.{}.enum.{}",
                recipe.module, function.throws_name
            )),
        ));
        for (status, case) in &function.status_to_error {
            let status = status.map_or_else(
                || toml_string("unknown_nonzero"),
                |status| status.to_string(),
            );
            output.push_str(&format!(
                "\n[[functions.status_to_error]]\nstatus = {status}\ncase = {}\n",
                toml_string(case)
            ));
        }
    }
    Ok(output)
}

pub(super) fn validate_rust_path(path: &str, item: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err(format!("{item} is not a callable Rust path"));
    }
    for segment in path.split("::") {
        validate_rust_identifier(segment)
            .map_err(|_| format!("{item} contains an unsupported Rust path segment `{segment}`"))?;
    }
    Ok(())
}

pub(super) fn validate_rust_identifier(value: &str) -> Result<(), String> {
    let mut bytes = value.bytes();
    if !bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(format!("invalid Rust identifier `{value}`"));
    }
    Ok(())
}

fn validate_ashe_identifier(value: &str) -> Result<(), String> {
    crate::bridge_recipe::require_identifier("generated Ashe identifier", value)
        .map_err(|error| error.to_string())
}

pub(super) fn symbol_name(fingerprint: &str, ashe_name: &str) -> String {
    format!("ashe_rust_g2_{}_{}", &fingerprint[..24], ashe_name)
}

pub(super) fn toml_string(value: &str) -> String {
    serde_json::to_string(value).expect("string serialization is infallible")
}
pub(super) fn rust_string(value: &str) -> String {
    format!("{:?}", value)
}
