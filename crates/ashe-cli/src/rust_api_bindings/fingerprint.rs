//! Resolved Rust dependency graph and generation input fingerprints for G1.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toml::{Table, Value as TomlValue};

use super::{PlannedFunction, planned_function_value};
use crate::rust_api_recipe::RustApiRecipe;

const GENERATOR_SCHEMA: &str = "ashe-c2-g1";
const GENERATOR_VERSION: &str = env!("CARGO_PKG_VERSION");
const GENERATOR_BINDINGS_SOURCE: &str = include_str!("../rust_api_bindings.rs");
const GENERATOR_RECIPE_SOURCE: &str = include_str!("recipe.rs");
const GENERATOR_FINGERPRINT_SOURCE: &str = include_str!("fingerprint.rs");
const GENERATOR_DISCOVERY_SOURCE: &str = include_str!("../rust_api_discovery.rs");
const GENERATOR_NORMALIZER_SOURCE: &str = include_str!("../rust_api_normalizer.rs");

pub(super) fn resolved_input_fingerprint(
    recipe: &RustApiRecipe,
    evidence: &crate::rust_api_discovery::DiscoveryEvidence,
    graph: &Value,
    rustc_version: &str,
) -> Result<String, String> {
    let inventory: Value = serde_json::from_str(&evidence.inventory)
        .map_err(|error| format!("normalized inventory is invalid JSON: {error}"))?;
    let canonical_inventory = serde_json::to_vec(&inventory)
        .map_err(|error| format!("cannot canonicalize normalized inventory: {error}"))?;
    let graph_bytes = serde_json::to_vec(graph)
        .map_err(|error| format!("cannot canonicalize dependency graph: {error}"))?;
    let lock_hash = hex(&Sha256::digest(&evidence.cargo_lock));
    let recipe_id = recipe.plan().identity;
    Ok(hash_fields(
        "ashe-rust-resolved-inputs-v1",
        [
            ("recipe-id-v2", recipe_id.as_bytes()),
            ("cargo-lock-sha256", lock_hash.as_bytes()),
            ("dependency-graph", graph_bytes.as_slice()),
            ("inventory", canonical_inventory.as_slice()),
            ("target", recipe.target.as_bytes()),
            ("toolchain", recipe.toolchain.as_bytes()),
            ("cargo-version", recipe.cargo_version.as_bytes()),
            ("rustdoc-version", recipe.rustdoc_version.as_bytes()),
            ("rustc-version", rustc_version.as_bytes()),
            (
                "rustdoc-format",
                recipe.rustdoc_format_version.to_string().as_bytes(),
            ),
        ],
    ))
}

pub(super) fn generation_fingerprint(
    resolved: &str,
    overlay: &[u8],
    functions: &[PlannedFunction],
    generator: &str,
    target: &str,
    linker: &str,
    cargo_config: &str,
) -> Result<String, String> {
    let functions = serde_json::to_vec(
        &functions
            .iter()
            .map(planned_function_value)
            .collect::<Vec<_>>(),
    )
    .map_err(|error| format!("cannot canonicalize planned functions: {error}"))?;
    // G1 plans the default sidecar profile. G2 can add explicit profile
    // selection and include it in the same fingerprint contract.
    let profile = "dev";
    let env_inputs = relevant_build_environment()?;
    Ok(hash_fields(
        "ashe-rust-generation-v1",
        [
            ("resolved-inputs", resolved.as_bytes()),
            ("overlay", overlay),
            ("functions", functions.as_slice()),
            ("generator", generator.as_bytes()),
            ("profile", profile.as_bytes()),
            ("target", target.as_bytes()),
            ("linker", linker.as_bytes()),
            ("cargo-config", cargo_config.as_bytes()),
            ("build-environment", env_inputs.as_bytes()),
        ],
    ))
}

pub(super) fn generator_fingerprint() -> String {
    hash_fields(
        "ashe-rust-g1-generator-v1",
        [
            ("schema", GENERATOR_SCHEMA.as_bytes()),
            ("version", GENERATOR_VERSION.as_bytes()),
            ("bindings-source", GENERATOR_BINDINGS_SOURCE.as_bytes()),
            (
                "fingerprint-source",
                GENERATOR_FINGERPRINT_SOURCE.as_bytes(),
            ),
            ("recipe-source", GENERATOR_RECIPE_SOURCE.as_bytes()),
            ("discovery-source", GENERATOR_DISCOVERY_SOURCE.as_bytes()),
            ("normalizer-source", GENERATOR_NORMALIZER_SOURCE.as_bytes()),
        ],
    )
}

fn relevant_build_environment() -> Result<String, String> {
    let mut selected = BTreeMap::new();
    for (name, value) in std::env::vars_os() {
        let Some(name_text) = name.to_str() else {
            continue;
        };
        if !is_build_environment_input(name_text) {
            continue;
        }
        let value = value
            .into_string()
            .map_err(|_| format!("build environment variable `{name_text}` is not UTF-8"))?;
        selected.insert(name_text.to_owned(), value);
    }
    Ok(selected
        .into_iter()
        .map(|(name, value)| {
            format!("{}={}", name.len(), name) + &format!("{}:{}", value.len(), value)
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn is_build_environment_input(name: &str) -> bool {
    matches!(
        name,
        "CARGO_BUILD_TARGET"
            | "CARGO_ENCODED_RUSTFLAGS"
            | "RUSTFLAGS"
            | "RUSTC"
            | "RUSTC_WRAPPER"
            | "RUSTC_WORKSPACE_WRAPPER"
            | "RUSTDOC"
            | "CC"
            | "CXX"
            | "AR"
            | "CFLAGS"
            | "CXXFLAGS"
            | "LDFLAGS"
            | "RUSTC_BOOTSTRAP"
    ) || name.starts_with("CARGO_TARGET_")
        || name.starts_with("CARGO_PROFILE_")
        || name.starts_with("CC_")
        || name.starts_with("CXX_")
        || name.starts_with("AR_")
}

pub(super) fn linker_identity(target: &str) -> Result<String, String> {
    let target_key = target
        .chars()
        .map(|character| match character {
            '-' | '.' => '_',
            other => other.to_ascii_uppercase(),
        })
        .collect::<String>();
    let variable = format!("CARGO_TARGET_{target_key}_LINKER");
    let configured = std::env::var_os(&variable);
    let linker = configured
        .as_deref()
        .unwrap_or_else(|| std::ffi::OsStr::new("cc"));
    let output = Command::new(linker)
        .arg("--version")
        .output()
        .map_err(|error| {
            format!(
                "cannot identify target linker `{}`: {error}",
                linker.to_string_lossy()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "target linker `{}` --version failed: {}",
            linker.to_string_lossy(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let version = String::from_utf8(output.stdout)
        .map_err(|_| "target linker version output is not UTF-8".to_owned())?;
    Ok(format!("{}\n{}", linker.to_string_lossy(), version.trim()))
}

pub(super) fn cargo_config_fingerprint(package_root: &Path) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(b"ashe-cargo-config-inputs-v1");
    let mut seen = BTreeSet::new();
    let mut ancestor = Some(package_root);
    let mut depth = 0usize;
    while let Some(directory) = ancestor {
        for filename in ["config", "config.toml"] {
            let path = directory.join(".cargo").join(filename);
            hash_optional_config(
                &mut hasher,
                &mut seen,
                &path,
                &format!("project-parent-{depth}/{filename}"),
            )?;
        }
        ancestor = directory.parent();
        depth += 1;
    }

    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")));
    if let Some(cargo_home) = cargo_home {
        for filename in ["config", "config.toml"] {
            let path = cargo_home.join(filename);
            hash_optional_config(
                &mut hasher,
                &mut seen,
                &path,
                &format!("cargo-home/{filename}"),
            )?;
        }
    }
    Ok(hex(&hasher.finalize()))
}

fn hash_optional_config(
    hasher: &mut Sha256,
    seen: &mut BTreeSet<PathBuf>,
    path: &Path,
    identity: &str,
) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "cannot inspect Cargo config {}: {error}",
                path.display()
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "Cargo config {} must be a regular non-symlink file",
            path.display()
        ));
    }
    let canonical = fs::canonicalize(path)
        .map_err(|error| format!("cannot resolve Cargo config {}: {error}", path.display()))?;
    if !seen.insert(canonical) {
        return Ok(());
    }
    let contents = fs::read(path)
        .map_err(|error| format!("cannot read Cargo config {}: {error}", path.display()))?;
    hash_field(hasher, b"config-identity", identity.as_bytes());
    hash_field(hasher, b"config-contents", &contents);
    Ok(())
}

pub(super) fn pinned_rustc_version(recipe: &RustApiRecipe) -> Result<String, String> {
    let output = Command::new("rustup")
        .args(["run", &recipe.toolchain, "rustc", "--version", "--verbose"])
        .output()
        .map_err(|error| format!("cannot run pinned rustc: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "pinned rustc toolchain `{}` is unavailable: {}",
            recipe.toolchain,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map(|output| output.trim().to_owned())
        .map_err(|_| "pinned rustc returned non-UTF-8 version output".into())
}

pub(super) fn normalized_dependency_graph(
    package_root: &Path,
    metadata: &Value,
    selected_package: &Value,
    lock_bytes: &[u8],
) -> Result<Value, String> {
    let lock = std::str::from_utf8(lock_bytes).map_err(|_| "Cargo.lock is not UTF-8")?;
    let lock_table = lock
        .parse::<Table>()
        .map_err(|error| format!("Cargo.lock is invalid TOML: {error}"))?;
    let lock_packages = lock_table
        .get("package")
        .and_then(TomlValue::as_array)
        .ok_or("Cargo.lock has no package list")?;
    let mut checksum_by_package = BTreeMap::new();
    for package in lock_packages {
        let Some(package) = package.as_table() else {
            return Err("Cargo.lock contains an invalid package entry".into());
        };
        let Some(name) = package.get("name").and_then(TomlValue::as_str) else {
            return Err("Cargo.lock package has no name".into());
        };
        let Some(version) = package.get("version").and_then(TomlValue::as_str) else {
            return Err("Cargo.lock package has no version".into());
        };
        let source = package
            .get("source")
            .and_then(TomlValue::as_str)
            .unwrap_or("");
        let checksum = package
            .get("checksum")
            .and_then(TomlValue::as_str)
            .unwrap_or("");
        checksum_by_package.insert(
            (name.to_owned(), version.to_owned(), source.to_owned()),
            checksum.to_owned(),
        );
    }

    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or("Cargo metadata has no package list")?;
    let nodes = metadata
        .get("resolve")
        .and_then(|resolve| resolve.get("nodes"))
        .and_then(Value::as_array)
        .ok_or("Cargo metadata has no resolved dependency graph")?;
    let selected_id = selected_package
        .get("id")
        .and_then(Value::as_str)
        .ok_or("selected Cargo package has no ID")?;
    let node_by_id = nodes
        .iter()
        .filter_map(|node| Some((node.get("id")?.as_str()?, node)))
        .collect::<BTreeMap<_, _>>();
    let package_by_id = packages
        .iter()
        .filter_map(|package| Some((package.get("id")?.as_str()?, package)))
        .collect::<BTreeMap<_, _>>();
    let mut reachable = BTreeSet::new();
    let mut pending = VecDeque::from([selected_id]);
    while let Some(id) = pending.pop_front() {
        if !reachable.insert(id) {
            continue;
        }
        let node = node_by_id
            .get(id)
            .ok_or("resolved dependency graph references a missing node")?;
        let deps = node
            .get("deps")
            .and_then(Value::as_array)
            .ok_or("resolved dependency node has no deps list")?;
        for dependency in deps {
            let package_id = dependency
                .get("pkg")
                .and_then(Value::as_str)
                .ok_or("resolved dependency edge has no package ID")?;
            pending.push_back(package_id);
        }
    }

    let mut normalized_ids = BTreeMap::new();
    let mut package_details = BTreeMap::new();
    for id in &reachable {
        let package = package_by_id
            .get(id)
            .ok_or("resolved graph node has no package metadata")?;
        let name = value_string(package, "name")?;
        let version = value_string(package, "version")?;
        let source = package.get("source").and_then(Value::as_str);
        let (source_key, local_path, local_hash, checksum) = if source.is_none() {
            let manifest = PathBuf::from(value_string(package, "manifest_path")?);
            reject_symlink_absolute_path(&manifest)?;
            let manifest = fs::canonicalize(&manifest)
                .map_err(|error| format!("cannot resolve local dependency manifest: {error}"))?;
            let dependency_root = manifest
                .parent()
                .ok_or("local dependency manifest has no parent")?;
            let relative = dependency_root
                .strip_prefix(package_root)
                .map_err(|_| "local path dependency is outside the Ashe project root")?;
            let relative = normalized_utf8_path(relative)?;
            let tree_hash = hash_local_tree(package_root, dependency_root)?;
            ("path".to_owned(), relative, Some(tree_hash), None)
        } else {
            let source = source.unwrap_or_default().to_owned();
            let checksum = checksum_by_package
                .get(&(name.to_owned(), version.to_owned(), source.to_owned()))
                .ok_or_else(|| {
                    format!("Cargo.lock has no package entry for {name} {version} ({source})")
                })?;
            if source.starts_with("registry+") && checksum.is_empty() {
                return Err(format!(
                    "registry package {name} {version} has no Cargo.lock checksum"
                ));
            }
            (source, String::new(), None, Some(checksum.clone()))
        };
        let package_key = json!({
            "name": name,
            "version": version,
            "source": source_key,
            "path": local_path,
            "local_content_sha256": local_hash,
            "checksum": checksum,
        });
        let package_key = serde_json::to_string(&package_key)
            .map_err(|error| format!("cannot serialize normalized package identity: {error}"))?;
        normalized_ids.insert((*id).to_owned(), package_key.clone());
        let node = node_by_id
            .get(id)
            .ok_or("resolved graph node has no features")?;
        let mut features = node
            .get("features")
            .and_then(Value::as_array)
            .ok_or("resolved graph node has no feature list")?
            .iter()
            .map(|feature| {
                feature
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "Cargo returned a non-string feature".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        features.sort();
        package_details.insert((*id).to_owned(), (package_key, features));
    }

    let mut normalized_packages = Vec::new();
    for id in &reachable {
        let node = node_by_id
            .get(id)
            .ok_or("resolved graph node has no features")?;
        let (identity, features) = package_details
            .get(*id)
            .ok_or("resolved graph node has no normalized identity")?;
        let mut edges = BTreeMap::new();
        for dependency in node
            .get("deps")
            .and_then(Value::as_array)
            .ok_or("resolved graph node has no deps list")?
        {
            let package_id = dependency
                .get("pkg")
                .and_then(Value::as_str)
                .ok_or("resolved dependency edge has no package ID")?;
            if !reachable.contains(package_id) {
                return Err("dependency closure is incomplete".into());
            }
            let dep_name = value_string(dependency, "name")?;
            let target_key = normalized_ids
                .get(package_id)
                .ok_or("resolved dependency has no normalized package identity")?;
            let mut kinds = dependency
                .get("dep_kinds")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut kind_keys = kinds
                .drain(..)
                .map(|kind| {
                    serde_json::to_string(&kind)
                        .map(|key| (key, kind))
                        .map_err(|error| format!("cannot canonicalize dependency kind: {error}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            kind_keys.sort_by(|left, right| left.0.cmp(&right.0));
            let kinds = kind_keys
                .into_iter()
                .map(|(_, value)| value)
                .collect::<Vec<_>>();
            let edge = json!({
                "name": dep_name,
                "package": target_key,
                "kinds": kinds,
            });
            let edge_key = serde_json::to_string(&edge)
                .map_err(|error| format!("cannot canonicalize dependency edge: {error}"))?;
            edges.insert(edge_key, edge);
        }
        normalized_packages.push(json!({
            "identity": identity,
            "features": features,
            "dependencies": edges.into_values().collect::<Vec<_>>(),
        }));
    }
    normalized_packages.sort_by_key(|package| {
        package
            .get("identity")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    });
    Ok(json!({ "packages": normalized_packages }))
}

fn hash_local_tree(project_root: &Path, dependency_root: &Path) -> Result<String, String> {
    let mut entries = Vec::new();
    collect_tree_entries(project_root, dependency_root, dependency_root, &mut entries)?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256::new();
    hasher.update(b"ashe-local-dependency-tree-v1");
    for (relative, path, is_directory) in entries {
        hash_field(&mut hasher, b"path", relative.as_bytes());
        if is_directory {
            hash_field(&mut hasher, b"kind", b"directory");
        } else {
            hash_field(&mut hasher, b"kind", b"file");
            let bytes = fs::read(&path)
                .map_err(|error| format!("cannot hash local dependency file: {error}"))?;
            hash_field(&mut hasher, b"contents", &bytes);
        }
    }
    Ok(hex(&hasher.finalize()))
}

fn collect_tree_entries(
    project_root: &Path,
    dependency_root: &Path,
    current: &Path,
    output: &mut Vec<(String, PathBuf, bool)>,
) -> Result<(), String> {
    let mut children = fs::read_dir(current)
        .map_err(|error| format!("cannot scan local dependency: {error}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("cannot scan local dependency entry: {error}"))?;
    children.sort_by_key(|entry| entry.file_name());
    for entry in children {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect local dependency entry: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err("local path dependency contains a symlink".into());
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "local dependency contains a non-UTF-8 path".to_owned())?;
        if metadata.is_dir() && matches!(name.as_str(), ".git" | "target") {
            continue;
        }
        let relative_to_dependency = path
            .strip_prefix(dependency_root)
            .map_err(|_| "local dependency scan escaped its root")?;
        let relative_to_project = path
            .strip_prefix(project_root)
            .map_err(|_| "local dependency path escaped project root")?;
        let project_relative = normalized_utf8_path(relative_to_project)?;
        if project_relative == "Generated/AsheRust"
            || project_relative.starts_with("Generated/AsheRust/")
        {
            continue;
        }
        let relative = normalized_utf8_path(relative_to_dependency)?;
        if metadata.is_dir() {
            output.push((relative, path.clone(), true));
            collect_tree_entries(project_root, dependency_root, &path, output)?;
        } else if metadata.is_file() {
            output.push((relative, path, false));
        } else {
            return Err("local dependency contains a non-regular file".into());
        }
    }
    Ok(())
}

fn reject_symlink_absolute_path(path: &Path) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if let Ok(metadata) = fs::symlink_metadata(&current)
            && metadata.file_type().is_symlink()
        {
            return Err("local path dependency traverses a symlink".into());
        }
    }
    Ok(())
}

fn normalized_utf8_path(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(component) => parts.push(
                component
                    .to_str()
                    .ok_or("path contains a non-UTF-8 component")?,
            ),
            _ => return Err("path is not normalized".into()),
        }
    }
    Ok(parts.join("/"))
}

fn value_string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Cargo metadata field `{key}` is missing or invalid"))
}

pub(super) fn hash_fields<'a>(
    domain: &str,
    fields: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> String {
    let mut hasher = Sha256::new();
    hash_field(&mut hasher, b"domain", domain.as_bytes());
    for (name, value) in fields {
        hash_field(&mut hasher, b"name", name.as_bytes());
        hash_field(&mut hasher, b"value", value);
    }
    hex(&hasher.finalize())
}

fn hash_field(hasher: &mut Sha256, kind: &[u8], value: &[u8]) {
    hasher.update((kind.len() as u64).to_be_bytes());
    hasher.update(kind);
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
