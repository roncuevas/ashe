//! Read-only selection and validation of the active G2 generation for G3.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::fingerprint;
use super::generation;
use super::recipe::BindingsRecipe;
use super::{RustApiRecipe, read_bindings_recipe, validate_bindings};

static NEXT_ACTIVE_TEMP: AtomicUsize = AtomicUsize::new(0);

const ACTIVE_FILE: &str = "active.json";
const ACTIVE_FORMAT: &str = "ashe-rust-active-generation";

#[derive(Clone, Debug)]
pub struct ActiveRustApiModule {
    pub module: String,
    pub source: PathBuf,
    /// Contents of `source` and of its `.asheffi` file, as hashed.
    pub source_bytes: Vec<u8>,
    pub metadata_bytes: Vec<u8>,
    pub root: PathBuf,
    pub target: String,
    pub library: String,
}

pub(super) fn activate_generation(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &Value,
    bindings_path: &Path,
) -> Result<(), String> {
    let recipe_path = package_root.join("AsheBridge.toml");
    let bindings_path_string = super::normalized_bindings_path(bindings_path)?;
    if plan_string(plan, "bindings_path")? != bindings_path_string {
        return Err("selected bindings path differs from the generation plan".into());
    }
    let bindings = read_bindings_recipe(package_root, bindings_path)?;
    validate_bindings(&bindings, recipe)?;

    let recipe_bytes = read_regular_file(&recipe_path, "AsheBridge.toml")?;
    let bindings_bytes = read_regular_file(
        &package_root.join(bindings_path),
        "selected AsheRustBindings.toml",
    )?;
    let manifest_bytes = read_regular_file(&package_root.join("Package.ashe"), "Package.ashe")?;
    let discovery_lock = package_root.join(&recipe.plan().cargo_lock);
    let lock_bytes = read_regular_file(&discovery_lock, "discovery Cargo.lock")?;
    let recipe_id = plan_string(plan, "recipe_id_v2")?;
    let fingerprint = plan_string(plan, "generation_fingerprint")?;
    let resolved = plan_string(plan, "resolved_input_fingerprint")?;
    let target = plan_string(plan, "target")?;
    let graph = plan
        .get("sidecar_dependency_graph")
        .ok_or("G1 plan has no normalized Cargo dependency graph")?;
    fingerprint::validate_local_dependency_graph(package_root, graph)?;

    let generation_relative = recipe.plan().root.join("wrappers").join(fingerprint);
    let generation_root = package_root.join(&generation_relative);
    let library = format!("ashe_rust_adapter_{}", &fingerprint[..24]);
    generation::verify_active_generation_outputs(&generation_root, recipe, fingerprint, &library)?;

    let active_relative = recipe.plan().root.join("wrappers").join(ACTIVE_FILE);
    let active_path = package_root.join(&active_relative);
    validate_parent_chain(package_root, &active_relative)?;
    let active = json!({
        "format": ACTIVE_FORMAT,
        "version": 2,
        "recipe_id_v2": recipe_id,
        "bindings_path": bindings_path_string,
        "generation_fingerprint": fingerprint,
        "resolved_input_fingerprint": resolved,
        "target": target,
        "recipe_sha256": sha256(&recipe_bytes),
        "bindings_sha256": sha256(&bindings_bytes),
        "package_manifest_sha256": sha256(&manifest_bytes),
        "discovery_lock_sha256": sha256(&lock_bytes),
    });
    let bytes = serde_json::to_vec_pretty(&active)
        .map_err(|error| format!("cannot serialize active generation record: {error}"))?;
    write_active_record(&active_path, &bytes)
}

/// Reads the single active generation named by the current v2 recipe. It never
/// scans historical fingerprints, runs Cargo, or writes project files.
pub fn discover_active_generation(
    package_root: &Path,
) -> Result<Option<ActiveRustApiModule>, String> {
    let package_root = fs::canonicalize(package_root)
        .map_err(|error| format!("cannot resolve Ashe package root: {error}"))?;
    let recipe_path = package_root.join("AsheBridge.toml");
    match fs::symlink_metadata(&recipe_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot inspect AsheBridge.toml: {error}")),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("AsheBridge.toml must be a regular file".into());
        }
        Ok(_) => {}
    }
    let recipe_bytes =
        fs::read(&recipe_path).map_err(|error| format!("cannot read AsheBridge.toml: {error}"))?;
    let recipe_text =
        std::str::from_utf8(&recipe_bytes).map_err(|_| "AsheBridge.toml must be UTF-8")?;
    let recipe_table = recipe_text
        .parse::<toml::Table>()
        .map_err(|error| format!("invalid AsheBridge.toml: {error}"))?;
    if recipe_table
        .get("version")
        .and_then(toml::Value::as_integer)
        != Some(2)
    {
        return Ok(None);
    }
    let (resolved_root, recipe) = crate::rust_api_discovery::read_recipe(&recipe_path)?;
    if resolved_root != package_root {
        return Err("resolved Ashe package root changed during G2 discovery".into());
    }
    let plan = recipe.plan();
    let active_relative = plan.root.join("wrappers").join(ACTIVE_FILE);
    validate_parent_chain(&package_root, &active_relative)?;
    let active_path = package_root.join(&active_relative);
    match fs::symlink_metadata(&active_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("active G2 generation record must be a regular file".into());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "cannot inspect active G2 generation record: {error}"
            ));
        }
    }
    let active_bytes = fs::read(&active_path)
        .map_err(|error| format!("cannot read active G2 generation record: {error}"))?;
    let active = parse_active_record(&active_bytes)?;

    let bindings_path = PathBuf::from(required_string(&active, "bindings_path")?);
    let bindings_path_string = super::normalized_bindings_path(&bindings_path)?;
    if required_string(&active, "bindings_path")? != bindings_path_string {
        return Err("active G2 bindings path is not normalized".into());
    }
    let bindings_recipe = read_bindings_recipe(&package_root, &bindings_path)?;
    validate_bindings(&bindings_recipe, &recipe)?;
    validate_active_inputs(
        &package_root,
        &recipe,
        &recipe_bytes,
        &bindings_path,
        &active,
    )?;

    let fingerprint = required_string(&active, "generation_fingerprint")?;
    let generation_root = package_root
        .join(&plan.root)
        .join("wrappers")
        .join(fingerprint);
    validate_relative_fingerprint(fingerprint)?;
    validate_generated_root(&package_root, &generation_root)?;

    let record_path = generation_root.join("generation.json");
    let record_bytes = read_regular_file(&record_path, "G2 generation record")?;
    let generation_record: Value = serde_json::from_slice(&record_bytes)
        .map_err(|error| format!("invalid G2 generation record: {error}"))?;
    if required_string(&generation_record, "format")? != "ashe-rust-generated-binding"
        || required_integer(&generation_record, "version")? != 2
        || required_string(&generation_record, "bindings_path")? != bindings_path_string
        || required_string(&generation_record, "generation_fingerprint")? != fingerprint
        || required_string(&generation_record, "recipe_id_v2")? != plan.identity
        || required_string(&generation_record, "resolved_input_fingerprint")?
            != required_string(&active, "resolved_input_fingerprint")?
        || required_string(&generation_record, "target")? != recipe.target
    {
        return Err("active generation record does not match the current G2 recipe".into());
    }
    let graph = generation_record
        .get("sidecar_dependency_graph")
        .ok_or("G2 generation record has no resolved dependency graph")?;
    fingerprint::validate_local_dependency_graph(&package_root, graph)?;

    let library = format!("ashe_rust_adapter_{}", &fingerprint[..24]);
    let verified = generation::verify_active_generation_outputs(
        &generation_root,
        &recipe,
        fingerprint,
        &library,
    )?;
    if verified.record != record_bytes {
        return Err("G2 generation record changed during verification".into());
    }
    validate_generated_metadata(
        &package_root,
        &recipe,
        &bindings_recipe,
        &verified.metadata,
        &active,
        &library,
    )?;

    Ok(Some(ActiveRustApiModule {
        module: recipe.module.clone(),
        source: generation_root
            .join("Sources")
            .join(format!("{}.ashe", recipe.module)),
        source_bytes: verified.source,
        metadata_bytes: verified.metadata,
        root: generation_root,
        target: recipe.target,
        library,
    }))
}

fn validate_active_inputs(
    package_root: &Path,
    recipe: &RustApiRecipe,
    recipe_bytes: &[u8],
    bindings_path: &Path,
    active: &Value,
) -> Result<(), String> {
    let bindings_path_string = super::normalized_bindings_path(bindings_path)?;
    let bindings_bytes = read_regular_file(
        &package_root.join(bindings_path),
        "selected AsheRustBindings.toml",
    )?;
    let manifest_bytes = read_regular_file(&package_root.join("Package.ashe"), "Package.ashe")?;
    let lock_bytes = read_regular_file(
        &package_root.join(&recipe.plan().cargo_lock),
        "discovery Cargo.lock",
    )?;
    let recipe_id = recipe.plan().identity;
    let recipe_hash = sha256(recipe_bytes);
    let bindings_hash = sha256(&bindings_bytes);
    let manifest_hash = sha256(&manifest_bytes);
    let lock_hash = sha256(&lock_bytes);
    let expected = [
        ("recipe_id_v2", recipe_id.as_str()),
        ("bindings_path", bindings_path_string.as_str()),
        ("target", recipe.target.as_str()),
        ("recipe_sha256", recipe_hash.as_str()),
        ("bindings_sha256", bindings_hash.as_str()),
        ("package_manifest_sha256", manifest_hash.as_str()),
        ("discovery_lock_sha256", lock_hash.as_str()),
    ];
    for (key, value) in expected {
        if required_string(active, key)? != value {
            return Err(format!(
                "active G2 generation is stale because `{key}` changed; regenerate the Rust bindings"
            ));
        }
    }
    Ok(())
}

fn validate_generated_metadata(
    package_root: &Path,
    recipe: &RustApiRecipe,
    bindings: &BindingsRecipe,
    metadata_bytes: &[u8],
    active: &Value,
    expected_library: &str,
) -> Result<(), String> {
    let metadata = parse_toml(metadata_bytes, "G2 adapter metadata")?;
    let module = required_toml_string(&metadata, "module")?;
    let library = required_toml_string(&metadata, "library")?;
    let fingerprint = required_toml_string(&metadata, "generation_fingerprint")?;
    let resolved = required_toml_string(&metadata, "resolved_input_fingerprint")?;
    let target = required_toml_string(&metadata, "target")?;
    if required_toml_string(&metadata, "format")? != "ashe-rust-adapter"
        || required_toml_integer(&metadata, "version")? != 1
        || module != recipe.module
        || library != expected_library
        || fingerprint != required_string(active, "generation_fingerprint")?
        || resolved != required_string(active, "resolved_input_fingerprint")?
        || target != recipe.target
    {
        return Err("G2 adapter metadata does not match the active generation".into());
    }
    let functions = metadata
        .get("functions")
        .and_then(toml::Value::as_array)
        .ok_or("G2 adapter metadata has no functions array")?;
    if functions.len() != bindings.functions.len() {
        return Err("G2 adapter metadata function set differs from AsheRustBindings.toml".into());
    }
    let package = crate::module_loader::package_name(package_root)?;
    let mut seen = std::collections::BTreeSet::new();
    for function in functions {
        let function = function
            .as_table()
            .ok_or("G2 adapter metadata function must be a table")?;
        let name = required_toml_string(function, "ashe_name")?;
        if !seen.insert(name.to_owned()) {
            return Err(format!(
                "G2 adapter metadata repeats Ashe function `{name}`"
            ));
        }
        let binding = recipe
            .bindings
            .iter()
            .find(|binding| binding.ashe_name == name)
            .ok_or_else(|| {
                format!("G2 adapter metadata references unknown Ashe function `{name}`")
            })?;
        let error = bindings
            .functions
            .iter()
            .find(|entry| entry.ashe_name == name)
            .ok_or_else(|| format!("G2 adapter metadata has no overlay entry for `{name}`"))?;
        let qualified_function = format!("__ashe.{package}.{}.fn.{name}", recipe.module);
        let qualified_error = format!("__ashe.{package}.{}.enum.{}", recipe.module, error.throws);
        if required_toml_string(function, "rust_item")? != binding.rust_item
            || required_toml_string(function, "qualified_ashe_name")? != qualified_function
            || required_toml_string(function, "throws_type")? != qualified_error
        {
            return Err(format!(
                "G2 metadata identity for `{name}` does not match the exact active recipe and error type"
            ));
        }
        let expected_abi = if binding.string_abi.is_some() {
            "ashe.string.v1"
        } else {
            "RustScalarStatus"
        };
        if required_toml_string(function, "abi")? != expected_abi {
            return Err(format!(
                "G2 metadata ABI for `{name}` does not match its recipe"
            ));
        }
        let symbol = required_toml_string(function, "symbol")?;
        if !ashe_semantics::is_valid_portable_c_identifier(symbol) {
            return Err(format!("G2 metadata symbol for `{name}` is invalid"));
        }
    }
    if seen.len() != bindings.functions.len() {
        return Err("G2 adapter metadata omits an active binding".into());
    }
    Ok(())
}

fn validate_generated_root(package_root: &Path, root: &Path) -> Result<(), String> {
    let relative = root
        .strip_prefix(package_root)
        .map_err(|_| "generated G2 path escaped the Ashe package")?;
    generation::validate_active_path_chain(package_root, relative)?;
    let metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("cannot inspect active G2 generation: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("active G2 generation must be a regular directory".into());
    }
    Ok(())
}

fn write_active_record(path: &Path, bytes: &[u8]) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("active G2 generation record must be a regular file".into());
        }
        Ok(_) => {
            let existing = fs::read(path)
                .map_err(|error| format!("cannot read prior active G2 record: {error}"))?;
            parse_active_record(&existing).map_err(|_| {
                "refusing to replace an unrecognized active G2 generation record".to_owned()
            })?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot inspect active G2 record: {error}")),
    }
    let counter = NEXT_ACTIVE_TEMP.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_extension(format!("active-{}-{counter}.tmp", std::process::id()));
    write_active_record_at_temp(path, bytes, &temporary)
}

fn write_active_record_at_temp(path: &Path, bytes: &[u8], temporary: &Path) -> Result<(), String> {
    let mut created = false;
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temporary)
            .map_err(|error| format!("cannot create active generation staging file: {error}"))?;
        created = true;
        file.write_all(bytes)
            .map_err(|error| format!("cannot write active generation staging file: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("cannot sync active generation staging file: {error}"))?;
        fs::rename(temporary, path)
            .map_err(|error| format!("cannot activate generated Rust bindings: {error}"))?;
        Ok(())
    })();
    if result.is_err() && created {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn parse_active_record(bytes: &[u8]) -> Result<Value, String> {
    let record: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid active G2 generation record: {error}"))?;
    let object = record
        .as_object()
        .ok_or("active G2 generation record must be an object")?;
    let expected = [
        "format",
        "version",
        "recipe_id_v2",
        "bindings_path",
        "generation_fingerprint",
        "resolved_input_fingerprint",
        "target",
        "recipe_sha256",
        "bindings_sha256",
        "package_manifest_sha256",
        "discovery_lock_sha256",
    ];
    if object.len() != expected.len() || object.keys().any(|key| !expected.contains(&key.as_str()))
    {
        return Err("active G2 generation record contains unknown or missing fields".into());
    }
    let bindings_path =
        super::normalized_bindings_path(Path::new(required_string(&record, "bindings_path")?))?;
    if required_string(&record, "format")? != ACTIVE_FORMAT
        || required_integer(&record, "version")? != 2
        || required_string(&record, "bindings_path")? != bindings_path
    {
        return Err("unsupported active G2 generation record version".into());
    }
    for field in [
        "recipe_id_v2",
        "generation_fingerprint",
        "resolved_input_fingerprint",
        "target",
        "recipe_sha256",
        "bindings_sha256",
        "package_manifest_sha256",
        "discovery_lock_sha256",
    ] {
        let value = required_string(&record, field)?;
        if field.ends_with("sha256") || field.contains("fingerprint") || field == "recipe_id_v2" {
            validate_digest(value, field)?;
        }
    }
    Ok(record)
}

fn validate_parent_chain(root: &Path, relative_file: &Path) -> Result<(), String> {
    let parent = relative_file
        .parent()
        .ok_or("active generation record has no parent")?;
    generation::validate_active_path_chain(root, parent)
}

fn read_regular_file(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("cannot inspect {name}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{name} must be a regular file"));
    }
    fs::read(path).map_err(|error| format!("cannot read {name}: {error}"))
}

fn parse_toml(bytes: &[u8], name: &str) -> Result<toml::Table, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| format!("{name} must be UTF-8"))?;
    text.parse::<toml::Table>()
        .map_err(|error| format!("invalid {name}: {error}"))
}

fn required_string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("active G2 record field `{key}` must be a string"))
}

fn required_integer(value: &Value, key: &str) -> Result<i64, String> {
    value
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("active G2 record field `{key}` must be an integer"))
}

fn required_toml_string<'a>(value: &'a toml::Table, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(toml::Value::as_str)
        .ok_or_else(|| format!("G2 metadata field `{key}` must be a string"))
}

fn required_toml_integer(value: &toml::Table, key: &str) -> Result<i64, String> {
    value
        .get(key)
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| format!("G2 metadata field `{key}` must be an integer"))
}

fn validate_relative_fingerprint(value: &str) -> Result<(), String> {
    validate_digest(value, "generation fingerprint")
}

fn validate_digest(value: &str, field: &str) -> Result<(), String> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("active G2 record has an invalid `{field}`"));
    }
    Ok(())
}

fn sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let mut output = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn plan_string<'a>(plan: &'a Value, key: &str) -> Result<&'a str, String> {
    plan.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("G1 plan field `{key}` must be a string"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_temp_creation_never_removes_a_preexisting_file() {
        let unique = NEXT_ACTIVE_TEMP.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "ashe-active-temp-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&directory).expect("create temporary test directory");
        let active_path = directory.join("active.json");
        let temporary_path = directory.join("active-collision.tmp");
        let preexisting = b"owned by another process";
        fs::write(&temporary_path, preexisting).expect("create preexisting temp collision");

        let result =
            write_active_record_at_temp(&active_path, b"new active record", &temporary_path);
        assert!(
            result.is_err(),
            "create_new must reject the existing temp file"
        );
        assert_eq!(
            fs::read(&temporary_path).expect("preexisting file must remain"),
            preexisting
        );
        assert!(
            !active_path.exists(),
            "failed activation must not create active.json"
        );
        fs::remove_dir_all(directory).expect("remove test directory");
    }
}
