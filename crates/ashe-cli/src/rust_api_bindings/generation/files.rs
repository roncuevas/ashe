//! Safe generated-tree writes, verification, and deterministic artifact markers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::rust_api_recipe::RustApiRecipe;

pub(super) fn validate_generation_path(
    recipe_root: &Path,
    module: &str,
    fingerprint: &str,
    path: &Path,
) -> Result<(), String> {
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("G1 plan has an invalid generation fingerprint".into());
    }
    let expected = recipe_root.join("wrappers").join(fingerprint);
    if path != expected
        || module.is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("G1 plan has an unexpected or non-normalized generation path".into());
    }
    Ok(())
}

pub(super) fn validate_path_chain(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("generated path is not normalized".into());
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "generated path contains a symlink: {}",
                    current.display()
                ));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(format!(
                    "generated path component is not a directory: {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(format!("cannot inspect generated path: {error}")),
        }
    }
    Ok(())
}

pub(super) fn ensure_directory_chain(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("generated directory path is not normalized".into());
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "refusing symlink or non-directory path {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!(
                        "cannot create generated directory {}: {error}",
                        current.display()
                    )
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "cannot inspect generated directory {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            format!(
                "refusing to overwrite generated path {}: {error}",
                path.display()
            )
        })?;
    file.write_all(bytes)
        .map_err(|error| format!("cannot write generated file {}: {error}", path.display()))
}

pub(super) fn verify_generated_directory(
    root: &Path,
    expected: &BTreeMap<PathBuf, Vec<u8>>,
    fingerprint: &str,
    recipe: &RustApiRecipe,
    library_name: &str,
) -> Result<(), String> {
    let marker_path = root.join(".ashe-generated");
    require_regular_file(&marker_path, "generated ownership marker")?;
    let marker = fs::read_to_string(&marker_path)
        .map_err(|error| format!("cannot read generated marker: {error}"))?;
    let hashes = parse_marker(&marker, fingerprint)?;
    let expected_paths = expected
        .keys()
        .cloned()
        .chain([
            PathBuf::from("Cargo.lock"),
            PathBuf::from("generation.json"),
            artifact_relative_path(recipe, library_name)?,
        ])
        .collect::<BTreeSet<_>>();
    if hashes.keys().cloned().collect::<BTreeSet<_>>() != expected_paths {
        return Err("generated marker does not describe the exact G2 output set".into());
    }
    for (relative, wanted) in expected {
        require_generated_file(root, relative)?;
        let actual = fs::read(root.join(relative)).map_err(|error| {
            format!("cannot read generated file {}: {error}", relative.display())
        })?;
        if actual != *wanted || hashes.get(relative) != Some(&sha256(&actual)) {
            return Err(format!(
                "generated file {} was modified; refusing to overwrite it",
                relative.display()
            ));
        }
    }
    for relative in [Path::new("Cargo.lock"), Path::new("generation.json")] {
        require_generated_file(root, relative)?;
        let bytes = fs::read(root.join(relative))
            .map_err(|error| format!("cannot read generated {}: {error}", relative.display()))?;
        if hashes.get(relative) != Some(&sha256(&bytes)) {
            return Err(format!(
                "generated file {} was modified; refusing to overwrite it",
                relative.display()
            ));
        }
    }
    let artifact = artifact_relative_path(recipe, library_name)?;
    require_generated_file(root, &artifact)?;
    let artifact_bytes = fs::read(root.join(&artifact))
        .map_err(|error| format!("cannot read generated sidecar artifact: {error}"))?;
    if hashes.get(&artifact) != Some(&sha256(&artifact_bytes)) {
        return Err("generated sidecar library was modified; refusing to reuse it".into());
    }
    validate_exact_file_set(
        root,
        "src",
        expected
            .keys()
            .filter_map(|path| path.strip_prefix("src").ok().and_then(Path::file_name)),
    )?;
    validate_exact_file_set(
        root,
        "Sources",
        expected
            .keys()
            .filter_map(|path| path.strip_prefix("Sources").ok().and_then(Path::file_name)),
    )?;
    validate_root_entries(root)?;
    crate::bridge_generator::reject_symlinks_recursively(&root.join("target"))?;
    Ok(())
}

pub(super) fn verify_active_generation_outputs(
    root: &Path,
    recipe: &RustApiRecipe,
    fingerprint: &str,
    library_name: &str,
) -> Result<(), String> {
    let marker_path = root.join(".ashe-generated");
    require_regular_file(&marker_path, "generated ownership marker")?;
    let marker = fs::read_to_string(&marker_path)
        .map_err(|error| format!("cannot read generated marker: {error}"))?;
    let hashes = parse_marker(&marker, fingerprint)?;
    let expected = BTreeSet::from([
        PathBuf::from("Cargo.toml"),
        PathBuf::from("Cargo.lock"),
        PathBuf::from("generation.json"),
        PathBuf::from("src/lib.rs"),
        PathBuf::from("Sources").join(format!("{}.ashe", recipe.module)),
        PathBuf::from("Sources").join(format!("{}.asheffi", recipe.module)),
        artifact_relative_path(recipe, library_name)?,
    ]);
    if hashes.keys().cloned().collect::<BTreeSet<_>>() != expected {
        return Err("generated marker does not describe the exact G2 output set".into());
    }
    for (relative, expected_hash) in &hashes {
        require_generated_file(root, relative)?;
        let bytes = fs::read(root.join(relative)).map_err(|error| {
            format!("cannot read generated file {}: {error}", relative.display())
        })?;
        if sha256(&bytes) != *expected_hash {
            return Err(format!(
                "generated file {} was modified; refusing to use it",
                relative.display()
            ));
        }
    }
    validate_exact_file_set(root, "src", [std::ffi::OsStr::new("lib.rs")].into_iter())?;
    let generated_sources = [
        std::ffi::OsString::from(format!("{}.ashe", recipe.module)),
        std::ffi::OsString::from(format!("{}.asheffi", recipe.module)),
    ];
    validate_exact_file_set(
        root,
        "Sources",
        generated_sources.iter().map(|name| name.as_os_str()),
    )?;
    validate_root_entries(root)?;
    crate::bridge_generator::reject_symlinks_recursively(&root.join("target"))?;
    Ok(())
}

pub(super) fn generated_hashes(
    root: &Path,
    files: &BTreeMap<PathBuf, Vec<u8>>,
    recipe: &RustApiRecipe,
    library_name: &str,
) -> Result<BTreeMap<PathBuf, String>, String> {
    let mut output = BTreeMap::new();
    for relative in files.keys().cloned().chain([
        PathBuf::from("Cargo.lock"),
        PathBuf::from("generation.json"),
        artifact_relative_path(recipe, library_name)?,
    ]) {
        let bytes = fs::read(root.join(&relative)).map_err(|error| {
            format!("cannot hash generated file {}: {error}", relative.display())
        })?;
        output.insert(relative, sha256(&bytes));
    }
    Ok(output)
}

fn artifact_relative_path(recipe: &RustApiRecipe, library_name: &str) -> Result<PathBuf, String> {
    let extension = if recipe.target.contains("apple-darwin") {
        "dylib"
    } else if recipe.target.contains("linux") {
        "so"
    } else {
        return Err(format!(
            "unsupported generated sidecar target `{}`",
            recipe.target
        ));
    };
    Ok(Path::new("target")
        .join(&recipe.target)
        .join("debug")
        .join(format!("lib{library_name}.{extension}")))
}

fn require_generated_file(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    let components = relative.components().collect::<Vec<_>>();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(component) = component else {
            return Err("generated file path is not normalized".into());
        };
        current.push(component);
        let metadata = fs::symlink_metadata(&current).map_err(|error| {
            format!(
                "cannot inspect generated path {}: {error}",
                current.display()
            )
        })?;
        if metadata.file_type().is_symlink()
            || if index + 1 == components.len() {
                !metadata.is_file()
            } else {
                !metadata.is_dir()
            }
        {
            return Err(format!(
                "generated path {} must contain only regular directories and files; symlinks are forbidden",
                current.display()
            ));
        }
    }
    Ok(())
}

fn validate_exact_file_set<'a>(
    root: &Path,
    directory: &str,
    expected: impl Iterator<Item = &'a std::ffi::OsStr>,
) -> Result<(), String> {
    let expected = expected.map(PathBuf::from).collect::<BTreeSet<_>>();
    let path = root.join(directory);
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(&path)
        .map_err(|error| format!("cannot inspect generated {directory}/: {error}"))?
    {
        let entry =
            entry.map_err(|error| format!("cannot inspect generated {directory}/: {error}"))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("cannot inspect generated path: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!(
                "generated {directory}/ contains a symlink or non-file entry"
            ));
        }
        actual.insert(PathBuf::from(entry.file_name()));
    }
    if actual != expected {
        return Err(format!(
            "generated {directory}/ has unexpected or missing files"
        ));
    }
    Ok(())
}

pub(super) fn render_marker(fingerprint: &str, hashes: &BTreeMap<PathBuf, String>) -> String {
    let mut output = format!("ashe-generated 2\nidentity {fingerprint}\n");
    for (path, hash) in hashes {
        output.push_str(&format!("file {} {hash}\n", portable_path(path)));
    }
    output
}

pub(super) fn parse_marker(
    marker: &str,
    fingerprint: &str,
) -> Result<BTreeMap<PathBuf, String>, String> {
    let mut lines = marker.lines();
    if lines.next() != Some("ashe-generated 2") {
        return Err("unsupported G2 generated marker version".into());
    }
    if lines.next() != Some(format!("identity {fingerprint}").as_str()) {
        return Err("generated marker identity does not match the active generation".into());
    }
    let mut files = BTreeMap::new();
    for line in lines {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("file") {
            return Err("generated marker has an invalid entry".into());
        }
        let path = fields.next().ok_or("generated marker has a missing path")?;
        let hash = fields.next().ok_or("generated marker has a missing hash")?;
        let relative = PathBuf::from(path);
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
            || hash.len() != 64
            || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            || fields.next().is_some()
            || files.insert(relative, hash.to_owned()).is_some()
        {
            return Err("generated marker contains an invalid or duplicate file entry".into());
        }
    }
    Ok(files)
}

fn validate_root_entries(root: &Path) -> Result<(), String> {
    let allowed = BTreeSet::from([
        ".ashe-generated",
        "Cargo.lock",
        "Cargo.toml",
        "Sources",
        "generation.json",
        "src",
        "target",
    ]);
    for entry in fs::read_dir(root)
        .map_err(|error| format!("cannot inspect generated directory: {error}"))?
    {
        let entry =
            entry.map_err(|error| format!("cannot inspect generated directory entry: {error}"))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return Err("generated directory contains a non-UTF-8 path".into());
        };
        if !allowed.contains(name) {
            return Err(format!("unexpected file in generated directory `{name}`"));
        }
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("cannot inspect generated path: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("generated path `{name}` is a symlink"));
        }
    }
    Ok(())
}

pub(super) fn require_regular_file(path: &Path, description: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("cannot inspect {description}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{description} must be a regular file"));
    }
    Ok(())
}

pub(super) fn plan_string<'a>(plan: &'a Value, name: &str) -> Result<&'a str, String> {
    json_string(plan, name)
}
pub(super) fn json_string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("G1 plan field `{key}` must be a string"))
}
pub(super) fn plan_path(plan: &Value, name: &str) -> Result<PathBuf, String> {
    let value = plan
        .get("outputs")
        .and_then(|outputs| outputs.get(name))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("G1 plan output `{name}` must be a string"))?;
    Ok(PathBuf::from(value))
}
pub(super) fn portable_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
pub(super) fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
