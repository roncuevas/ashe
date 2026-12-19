//! Validation and deterministic planning for the opt-in C2 binding overlay.

mod consumer;
mod fingerprint;
mod generation;
mod recipe;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};

use self::fingerprint::{
    GenerationFingerprintInputs, cargo_build_rustflags, cargo_config_fingerprint,
    generation_fingerprint, generator_fingerprint, linker_identity, normalized_dependency_graph,
    pinned_rustc_version, resolved_input_fingerprint,
};
use self::recipe::{BindingsRecipe, canonical_overlay};
use crate::rust_api_recipe::RustApiRecipe;

const PLAN_VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PlannedFunction {
    rust_item: String,
    ashe_name: String,
    signature: String,
    classification: String,
    adapter: String,
    throws: String,
    throws_type: String,
    status_to_error: Vec<StatusMapping>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StatusMapping {
    status: Option<i32>,
    error_case: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PlannedError {
    name: String,
    qualified_name: String,
    cases: Vec<String>,
}

pub(super) fn run_plan(arguments: &[OsString]) -> ExitCode {
    let result =
        plan_arguments(arguments).and_then(|(recipe_arg, bindings_arg, offline, locked)| {
            if locked {
                return Err("`--locked` is valid only for `ashe bridge generate`".into());
            }
            create_plan(
                &PathBuf::from(recipe_arg),
                &PathBuf::from(bindings_arg),
                offline,
                false,
            )
        });
    print_plan_result(result)
}

pub(super) fn run_generate(arguments: &[OsString]) -> ExitCode {
    match plan_arguments(arguments).and_then(|(recipe_arg, bindings_arg, offline, locked)| {
        let recipe_path = PathBuf::from(recipe_arg);
        let bindings_path = PathBuf::from(bindings_arg);
        let (package_root, recipe) = crate::rust_api_discovery::read_recipe(&recipe_path)?;
        if locked {
            require_discovery_lock(&package_root, &recipe)?;
        }
        let plan = create_plan(&recipe_path, &bindings_path, offline, true)?;
        generation::generate(&package_root, &recipe, &plan, offline, locked)?;
        consumer::activate_generation(&package_root, &recipe, &plan, &bindings_path)?;
        Ok(json!({
            "status": "built",
            "generation_fingerprint": plan["generation_fingerprint"],
            "generation_root": plan["outputs"]["generation_root"],
            "artifact": generation::artifact_path(&package_root, &recipe, &plan)?,
        }))
    }) {
        Ok(output) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&output).expect("JSON value serializes")
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ashe bridge generate: {error}");
            ExitCode::FAILURE
        }
    }
}

pub(super) use consumer::{ActiveRustApiModule, discover_active_generation};

fn require_discovery_lock(package_root: &Path, recipe: &RustApiRecipe) -> Result<(), String> {
    let relative_lock_path = recipe.plan().cargo_lock;
    if let Some(parent) = relative_lock_path.parent() {
        validate_existing_path_chain(package_root, parent)?;
    }
    let lock_path = package_root.join(relative_lock_path);
    match fs::symlink_metadata(&lock_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err(format!(
            "`--locked` requires the discovery Cargo.lock to be a regular file: {}",
            lock_path.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(
            "`--locked` requires an existing discovery Cargo.lock; run `ashe bridge discover` or `ashe bridge generate` without `--locked` first".into(),
        ),
        Err(error) => Err(format!(
            "cannot inspect discovery Cargo.lock {}: {error}",
            lock_path.display()
        )),
    }
}

fn print_plan_result(result: Result<Value, String>) -> ExitCode {
    match result {
        Ok(plan) => match serde_json::to_string_pretty(&plan) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ashe bridge plan: cannot serialize binding plan: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("ashe bridge plan: {error}");
            ExitCode::FAILURE
        }
    }
}

fn plan_arguments(
    arguments: &[OsString],
) -> Result<(&std::ffi::OsStr, &std::ffi::OsStr, bool, bool), String> {
    let recipe = arguments.first().ok_or("missing AsheBridge.toml path")?;
    let mut bindings = None;
    let mut offline = false;
    let mut locked = false;
    let mut index = 1;
    while index < arguments.len() {
        match arguments[index].to_str() {
            Some("--bindings") => {
                if bindings.is_some() {
                    return Err("option `--bindings` was supplied more than once".into());
                }
                index += 1;
                bindings = Some(
                    arguments
                        .get(index)
                        .ok_or("option `--bindings` requires a path")?
                        .as_os_str(),
                );
            }
            Some("--offline") => {
                if offline {
                    return Err("option `--offline` was supplied more than once".into());
                }
                offline = true;
            }
            Some("--locked") => {
                if locked {
                    return Err("option `--locked` was supplied more than once".into());
                }
                locked = true;
            }
            Some(option) => return Err(format!("unknown option `{option}`")),
            None => return Err("options must be valid UTF-8".into()),
        }
        index += 1;
    }
    let bindings = bindings.ok_or("missing `--bindings AsheRustBindings.toml`")?;
    Ok((recipe.as_os_str(), bindings, offline, locked))
}

fn create_plan(
    recipe_path: &Path,
    bindings_path: &Path,
    offline: bool,
    allow_generation_directory: bool,
) -> Result<Value, String> {
    let (package_root, recipe) = crate::rust_api_discovery::read_recipe(recipe_path)?;
    let bindings_path_string = normalized_bindings_path(bindings_path)?;
    let bindings_recipe = read_bindings_recipe(&package_root, bindings_path)?;
    validate_bindings(&bindings_recipe, &recipe)?;
    validate_source_module_slot(&package_root, &recipe.module)?;

    let recipe_plan = recipe.plan();
    let planned_root = recipe_plan.root.join("wrappers");
    validate_existing_path_chain(&package_root, &planned_root)?;

    // Keep the v2 discovery command's existing files and JSON output unchanged.
    // The plan derives additional resolved-input fingerprints from the evidence.
    let evidence = crate::rust_api_discovery::discover_evidence(&package_root, &recipe, offline)?;
    let inventory: Value = serde_json::from_str(&evidence.inventory)
        .map_err(|error| format!("normalized rustdoc inventory is invalid JSON: {error}"))?;
    let functions = planned_functions(&bindings_recipe, &recipe, &inventory, &recipe.module)?;
    let errors = shared_errors(&functions);
    let graph = normalized_dependency_graph(
        &package_root,
        &evidence.metadata,
        &evidence.selected_package,
        &evidence.cargo_lock,
    )?;
    let rustc_version = pinned_rustc_version(&recipe)?;
    let cargo_config_fingerprint = cargo_config_fingerprint(&package_root)?;
    let cargo_build_rustflags = cargo_build_rustflags(&package_root, &recipe)?;
    let resolved_fingerprint =
        resolved_input_fingerprint(&recipe, &evidence, &graph, &rustc_version)?;
    let generator_fingerprint = generator_fingerprint();
    let overlay_canonical = canonical_overlay(&bindings_recipe)?;
    let overlay_value: Value = serde_json::from_slice(&overlay_canonical)
        .map_err(|error| format!("canonical bindings recipe is invalid JSON: {error}"))?;
    let overlay_identity = serde_json::to_vec(&json!({
        "path": bindings_path_string,
        "recipe": overlay_value,
    }))
    .map_err(|error| format!("cannot canonicalize overlay identity: {error}"))?;
    let package_name = crate::module_loader::package_name(&package_root)?;
    let linker = linker_identity(&package_root, &recipe)?;
    let cargo_build_configuration = serde_json::to_vec(&json!({
        "config": cargo_config_fingerprint,
        "rustflags": cargo_build_rustflags,
    }))
    .map_err(|error| format!("cannot canonicalize Cargo build configuration: {error}"))?;
    let generation_fingerprint = generation_fingerprint(GenerationFingerprintInputs {
        resolved: &resolved_fingerprint,
        overlay: &overlay_identity,
        functions: &functions,
        package_name: &package_name,
        generator: &generator_fingerprint,
        target: &recipe.target,
        linker: &linker,
        cargo_build_configuration: &cargo_build_configuration,
    })?;
    let generation_root = recipe_plan
        .root
        .join("wrappers")
        .join(&generation_fingerprint);
    validate_existing_path_chain(&package_root, &generation_root)?;
    if allow_generation_directory {
        validate_optional_generation_directory(&package_root.join(&generation_root))?;
    } else {
        reject_existing_generation(&package_root.join(&generation_root))?;
    }

    Ok(json!({
        "format": "ashe-rust-binding-plan",
        "version": PLAN_VERSION,
        "recipe_id_v2": recipe_plan.identity,
        "bindings_path": bindings_path_string,
        "resolved_input_fingerprint": resolved_fingerprint,
        "generation_fingerprint": generation_fingerprint,
        "generator_fingerprint": generator_fingerprint,
        "linker": linker,
        "module": recipe.module,
        "target": recipe.target,
        "dependency": inventory["crate"],
        "bindings": functions.iter().map(planned_function_value).collect::<Vec<_>>(),
        "throws_enums": errors.iter().map(|error| json!({
            "name": error.name,
            "qualified_name": error.qualified_name,
            "cases": error.cases,
        })).collect::<Vec<_>>(),
        "outputs": {
            "generation_root": generation_root.to_string_lossy(),
            "sidecar_manifest": generation_root.join("Cargo.toml").to_string_lossy(),
            "sidecar_source": generation_root.join("src/lib.rs").to_string_lossy(),
            "ashe_module": generation_root.join("Sources").join(format!("{}.ashe", recipe.module)).to_string_lossy(),
            "asheffi": generation_root.join("Sources").join(format!("{}.asheffi", recipe.module)).to_string_lossy(),
        },
        "conflicts": [],
        "sidecar_dependency_graph": graph,
    }))
}

fn validate_optional_generation_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => Err(format!(
            "generated output path {} must be a regular directory",
            path.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot inspect generated output path: {error}")),
    }
}

fn read_bindings_recipe(package_root: &Path, path: &Path) -> Result<BindingsRecipe, String> {
    normalized_bindings_path(path)?;
    let absolute = package_root.join(path);
    reject_symlink_chain(package_root, path)?;
    let metadata = fs::symlink_metadata(&absolute)
        .map_err(|error| format!("cannot inspect AsheRustBindings.toml: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("AsheRustBindings.toml must be a regular file, not a symlink".into());
    }
    let source = fs::read_to_string(&absolute)
        .map_err(|error| format!("cannot read AsheRustBindings.toml: {error}"))?;
    BindingsRecipe::parse(&source)
}

pub(super) fn normalized_bindings_path(path: &Path) -> Result<String, String> {
    let value = path.to_str().ok_or("bindings path must be valid UTF-8")?;
    if value.is_empty()
        || value.starts_with('/')
        || value.contains('\\')
        || value.contains('\0')
        || value
            .split('/')
            .any(|component| component.is_empty() || component == "." || component == "..")
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("bindings path must be a normalized relative path".into());
    }
    if value.rsplit('/').next() != Some("AsheRustBindings.toml") {
        return Err("bindings path must end in `AsheRustBindings.toml`".into());
    }
    Ok(value.to_owned())
}

fn validate_bindings(recipe: &BindingsRecipe, discovery: &RustApiRecipe) -> Result<(), String> {
    for function in &recipe.functions {
        let matches = discovery
            .bindings
            .iter()
            .filter(|binding| binding.ashe_name == function.ashe_name)
            .collect::<Vec<_>>();
        let [binding] = matches.as_slice() else {
            return Err(format!(
                "AsheRustBindings function `{}` does not reference exactly one binding in AsheBridge.toml v2",
                function.ashe_name
            ));
        };
        if binding.rust_item.is_empty() {
            return Err(format!("binding `{}` has no Rust item", function.ashe_name));
        }
    }
    Ok(())
}

fn planned_functions(
    overlay: &BindingsRecipe,
    recipe: &RustApiRecipe,
    inventory: &Value,
    module: &str,
) -> Result<Vec<PlannedFunction>, String> {
    let inventory_bindings = inventory
        .get("bindings")
        .and_then(Value::as_array)
        .ok_or("normalized inventory has no bindings array")?;
    let mut planned = Vec::with_capacity(overlay.functions.len());
    for entry in &overlay.functions {
        let v2_binding = recipe
            .bindings
            .iter()
            .find(|binding| binding.ashe_name == entry.ashe_name)
            .ok_or_else(|| format!("binding `{}` is absent from v2 recipe", entry.ashe_name))?;
        let rows = inventory_bindings
            .iter()
            .filter(|row| {
                row.get("ashe_name").and_then(Value::as_str) == Some(&v2_binding.ashe_name)
                    && row.get("rust_item").and_then(Value::as_str) == Some(&v2_binding.rust_item)
            })
            .collect::<Vec<_>>();
        let [row] = rows.as_slice() else {
            return Err(format!(
                "discovery inventory does not contain exactly one result for `{}` ({})",
                v2_binding.ashe_name, v2_binding.rust_item
            ));
        };
        let classification = row
            .get("classification")
            .and_then(Value::as_str)
            .ok_or("discovery result has no classification")?;
        let signature = row
            .get("signature")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{} has no normalized signature", v2_binding.rust_item))?;
        let (adapter, status_to_error) = match classification {
            "automatic" => {
                if v2_binding.string_abi.is_some() {
                    return Err(format!(
                        "{} has scalar classification but declares string_abi",
                        v2_binding.rust_item
                    ));
                }
                (
                    "RustScalarStatus".to_owned(),
                    vec![
                        status_mapping(Some(1), "invalidArgument"),
                        status_mapping(Some(256), "panicked"),
                        status_mapping(None, "adapterFailure"),
                    ],
                )
            }
            "metadata_required" => {
                if v2_binding.string_abi.as_deref() != Some("ashe.string.v1") {
                    let diagnostic = row
                        .get("diagnostic")
                        .and_then(Value::as_str)
                        .unwrap_or("String ABI metadata is required");
                    return Err(format!("{}: {diagnostic}", v2_binding.rust_item));
                }
                (
                    "ashe.string.v1".to_owned(),
                    vec![
                        status_mapping(Some(1), "invalidArgument"),
                        status_mapping(Some(2), "invalidUtf8"),
                        status_mapping(Some(3), "lengthOutOfRange"),
                        status_mapping(Some(256), "panicked"),
                        status_mapping(None, "adapterFailure"),
                    ],
                )
            }
            "rejected" => {
                let diagnostic = row
                    .get("diagnostic")
                    .and_then(Value::as_str)
                    .unwrap_or("unsupported Rust API signature");
                return Err(format!("{}: {diagnostic}", v2_binding.rust_item));
            }
            other => {
                return Err(format!(
                    "{} has unknown discovery classification `{other}`",
                    v2_binding.rust_item
                ));
            }
        };
        planned.push(PlannedFunction {
            rust_item: v2_binding.rust_item.clone(),
            ashe_name: v2_binding.ashe_name.clone(),
            signature: signature.to_owned(),
            classification: classification.to_owned(),
            adapter,
            throws: entry.throws.clone(),
            throws_type: format!("{module}::{}", entry.throws),
            status_to_error,
        });
    }
    Ok(planned)
}

fn shared_errors(functions: &[PlannedFunction]) -> Vec<PlannedError> {
    let mut grouped: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    for function in functions {
        grouped
            .entry(function.throws_type.clone())
            .or_insert_with(|| (function.throws.clone(), BTreeSet::new()))
            .1
            .extend(
                function
                    .status_to_error
                    .iter()
                    .map(|mapping| mapping.error_case.clone()),
            );
    }
    grouped
        .into_iter()
        .map(|(qualified_name, (name, cases))| PlannedError {
            qualified_name,
            name,
            cases: cases.into_iter().collect(),
        })
        .collect()
}

fn planned_function_value(function: &PlannedFunction) -> Value {
    json!({
        "rust_item": function.rust_item,
        "ashe_name": function.ashe_name,
        "signature": function.signature,
        "classification": function.classification,
        "adapter": function.adapter,
        "throws": {
            "name": function.throws,
            "qualified_name": function.throws_type,
        },
        "status_to_error": function.status_to_error.iter().map(|mapping| json!({
            "status": mapping.status.map_or_else(|| json!("unknown_nonzero"), |status| json!(status)),
            "case": mapping.error_case,
        })).collect::<Vec<_>>(),
    })
}

fn status_mapping(status: Option<i32>, error_case: &str) -> StatusMapping {
    StatusMapping {
        status,
        error_case: error_case.to_owned(),
    }
}

fn validate_source_module_slot(package_root: &Path, module: &str) -> Result<(), String> {
    let sources = package_root.join("Sources");
    match fs::symlink_metadata(&sources) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("Sources/ must be a regular directory".into());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot inspect Sources/: {error}")),
        _ => {}
    }
    for extension in ["ashe", "asheffi"] {
        let candidate = sources.join(format!("{module}.{extension}"));
        match fs::symlink_metadata(candidate) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(format!(
                    "module `{module}` conflicts with a non-regular Sources entry"
                ));
            }
            Ok(_) => return Err(format!("module `{module}` already exists in Sources/")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("cannot inspect module `{module}` path: {error}"));
            }
        }
    }
    Ok(())
}

fn validate_existing_path_chain(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("planned generated path is not normalized".into());
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "planned generated path contains a symlink: {}",
                    current.display()
                ));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(format!(
                    "planned generated path component is not a directory: {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(format!("cannot inspect planned generated path: {error}")),
        }
    }
    Ok(())
}

fn reject_existing_generation(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err("planned generation path already exists; refusing to overwrite it".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot inspect planned generation path: {error}")),
    }
}

fn reject_symlink_chain(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("path is not normalized".into());
        };
        current.push(component);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("cannot inspect {}: {error}", current.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("path contains a symlink: {}", current.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::fingerprint::hash_fields;
    use super::*;

    const OVERLAY: &str = r#"
format = "ashe-rust-bindings"
version = 1
discovery_recipe = "AsheBridge.toml"

[[functions]]
ashe_name = "add"
throws = "BridgeError"
"#;

    #[test]
    fn parses_versioned_overlay_and_rejects_unknown_or_unsafe_paths() {
        let parsed = BindingsRecipe::parse(OVERLAY).expect("valid overlay");
        assert_eq!(parsed.discovery_recipe, Path::new("AsheBridge.toml"));
        assert_eq!(parsed.functions[0].ashe_name, "add");
        assert!(
            BindingsRecipe::parse(&OVERLAY.replace("version = 1", "version = 2"))
                .unwrap_err()
                .contains("expected 1")
        );
        assert!(
            BindingsRecipe::parse(&format!("{OVERLAY}\nunknown = true\n"))
                .unwrap_err()
                .contains("unknown recipe key")
        );
        assert!(
            BindingsRecipe::parse(&OVERLAY.replace("AsheBridge.toml", "../AsheBridge.toml"))
                .unwrap_err()
                .contains("normalized package-root path")
        );
        assert!(
            BindingsRecipe::parse(&format!(
                "{OVERLAY}\n[[functions]]\nashe_name = \"add\"\nthrows = \"OtherError\"\n"
            ))
            .unwrap_err()
            .contains("unique Ashe binding names")
        );
    }

    #[test]
    fn shared_throws_enum_is_grouped_once_with_a_stable_case_union() {
        let functions = vec![
            PlannedFunction {
                rust_item: "fixture::scalar".into(),
                ashe_name: "scalar".into(),
                signature: "fn(i64) -> i64".into(),
                classification: "automatic".into(),
                adapter: "RustScalarStatus".into(),
                throws: "BridgeError".into(),
                throws_type: "JSON::BridgeError".into(),
                status_to_error: vec![
                    status_mapping(Some(1), "invalidArgument"),
                    status_mapping(Some(256), "panicked"),
                    status_mapping(None, "adapterFailure"),
                ],
            },
            PlannedFunction {
                rust_item: "fixture::text".into(),
                ashe_name: "text".into(),
                signature: "fn(&str) -> String".into(),
                classification: "metadata_required".into(),
                adapter: "ashe.string.v1".into(),
                throws: "BridgeError".into(),
                throws_type: "JSON::BridgeError".into(),
                status_to_error: vec![
                    status_mapping(Some(1), "invalidArgument"),
                    status_mapping(Some(2), "invalidUtf8"),
                    status_mapping(Some(3), "lengthOutOfRange"),
                    status_mapping(Some(256), "panicked"),
                    status_mapping(None, "adapterFailure"),
                ],
            },
        ];
        let grouped = shared_errors(&functions);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].qualified_name, "JSON::BridgeError");
        assert_eq!(
            grouped[0].cases,
            [
                "adapterFailure",
                "invalidArgument",
                "invalidUtf8",
                "lengthOutOfRange",
                "panicked"
            ]
        );
    }

    #[test]
    fn fingerprints_are_domain_separated_and_input_sensitive() {
        assert_ne!(
            hash_fields("recipe-id", [("input", b"same".as_slice())]),
            hash_fields("resolved-inputs", [("input", b"same".as_slice())])
        );
        assert_ne!(
            hash_fields("resolved-inputs", [("lock", b"one".as_slice())]),
            hash_fields("resolved-inputs", [("lock", b"two".as_slice())])
        );
    }
}
