//! Cargo and rustdoc JSON discovery for the bounded v0.8-C2 first slice.

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode, Output};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::rust_api_recipe::{Dependency, RustApiRecipe};

const CARGO_DEPENDENCY_ALIAS: &str = "ashe_api_dependency";

pub(super) struct DiscoveryEvidence {
    pub(super) inventory: String,
    pub(super) metadata: Value,
    pub(super) selected_package: Value,
    pub(super) cargo_lock: Vec<u8>,
}

pub(super) fn run(arguments: &[OsString]) -> ExitCode {
    let (recipe_argument, offline) = match parse_arguments(arguments) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("ashe bridge discover: {error}");
            eprintln!("usage: ashe bridge discover <AsheBridge.toml> [--offline]");
            return ExitCode::from(2);
        }
    };
    let recipe_path = PathBuf::from(recipe_argument);
    let (package_root, recipe) = match read_recipe(&recipe_path) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("ashe bridge discover: {error}");
            return ExitCode::FAILURE;
        }
    };
    match discover(&package_root, &recipe, offline) {
        Ok(inventory) => {
            println!("{inventory}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ashe bridge discover: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_arguments(arguments: &[OsString]) -> Result<(&std::ffi::OsStr, bool), String> {
    let recipe = arguments.first().ok_or("missing recipe path")?;
    let mut offline = false;
    for argument in &arguments[1..] {
        if argument != "--offline" {
            return Err(format!("unknown option `{}`", argument.to_string_lossy()));
        }
        if offline {
            return Err("option `--offline` was supplied more than once".into());
        }
        offline = true;
    }
    Ok((recipe.as_os_str(), offline))
}

pub(super) fn read_recipe(recipe_path: &Path) -> Result<(PathBuf, RustApiRecipe), String> {
    if recipe_path.file_name().and_then(|name| name.to_str()) != Some("AsheBridge.toml") {
        return Err("recipe path must end in `AsheBridge.toml`".into());
    }
    let metadata = fs::symlink_metadata(recipe_path)
        .map_err(|error| format!("cannot inspect {}: {error}", recipe_path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("AsheBridge.toml must be a regular file, not a symlink".into());
    }
    let recipe_path = fs::canonicalize(recipe_path)
        .map_err(|error| format!("cannot resolve recipe path: {error}"))?;
    let package_root = recipe_path
        .parent()
        .ok_or_else(|| "AsheBridge.toml must be in an Ashe package root".to_owned())?;
    let package_manifest = package_root.join("Package.ashe");
    let metadata = fs::symlink_metadata(&package_manifest).map_err(|_| {
        "AsheBridge.toml must be in an Ashe package root containing Package.ashe".to_owned()
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("Package.ashe must be a regular file".into());
    }
    let source = fs::read_to_string(&recipe_path)
        .map_err(|error| format!("cannot read {}: {error}", recipe_path.display()))?;
    let recipe = RustApiRecipe::parse(&source)?;
    Ok((package_root.to_path_buf(), recipe))
}

fn discover(package_root: &Path, recipe: &RustApiRecipe, offline: bool) -> Result<String, String> {
    Ok(discover_evidence(package_root, recipe, offline)?.inventory)
}

pub(super) fn discover_evidence(
    package_root: &Path,
    recipe: &RustApiRecipe,
    offline: bool,
) -> Result<DiscoveryEvidence, String> {
    let plan = recipe.plan();
    ensure_directory_chain(package_root, &plan.root)?;
    validate_dependency_path(package_root, &recipe.dependency)?;

    verify_tool_version(recipe, "cargo", &recipe.cargo_version)?;
    verify_tool_version(recipe, "rustdoc", &recipe.rustdoc_version)?;

    let manifest = render_manifest(package_root, recipe, &plan)?;
    let manifest_path = package_root.join(&plan.cargo_manifest);
    ensure_directory_chain(package_root, &plan.cargo_target)?;
    validate_cargo_target(package_root, &plan)?;
    write_or_verify(&manifest_path, manifest.as_bytes())?;
    ensure_directory_chain(package_root, &plan.root.join("src"))?;
    write_or_verify(
        &package_root.join(&plan.root).join("src/lib.rs"),
        b"//! Empty Cargo host used only to resolve and document the selected dependency.\n",
    )?;
    let lock_path = package_root.join(&plan.cargo_lock);
    match fs::symlink_metadata(&lock_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("generated Cargo.lock must be a regular file".into());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut command = cargo_command(recipe, "generate-lockfile");
            command.arg("--manifest-path").arg(&manifest_path);
            command.current_dir(package_root);
            if offline {
                command.arg("--offline");
            }
            run_command(command, "Cargo lockfile resolution")?;
        }
        Err(error) => return Err(format!("cannot inspect generated Cargo.lock: {error}")),
    }

    let metadata_json = cargo_metadata(package_root, recipe, &manifest_path, offline)?;
    let package = selected_package(&metadata_json, recipe)?.clone();
    let rustdoc_json = rustdoc_json(
        package_root,
        recipe,
        &plan,
        &manifest_path,
        &package,
        offline,
    )?;
    let lock = fs::read(package_root.join(&plan.cargo_lock))
        .map_err(|error| format!("cannot read resolved Cargo.lock: {error}"))?;
    let inventory = crate::rust_api_normalizer::normalize_inventory(
        recipe,
        &package,
        &metadata_json,
        &rustdoc_json,
        &sha256(&lock),
    )?;
    Ok(DiscoveryEvidence {
        inventory,
        metadata: metadata_json,
        selected_package: package,
        cargo_lock: lock,
    })
}

fn validate_cargo_target(
    package_root: &Path,
    plan: &crate::rust_api_recipe::DiscoveryPlan,
) -> Result<(), String> {
    let target = package_root.join(&plan.cargo_target);
    let metadata = fs::symlink_metadata(&target)
        .map_err(|error| format!("cannot inspect Cargo target directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Cargo target path must be a regular directory".into());
    }
    crate::bridge_generator::reject_symlinks_recursively(&target)
}

fn verify_tool_version(recipe: &RustApiRecipe, tool: &str, expected: &str) -> Result<(), String> {
    let output = rustup_command(recipe, tool)
        .arg("--version")
        .output()
        .map_err(|error| {
            format!(
                "cannot run pinned {tool} toolchain `{}`: {error}",
                recipe.toolchain
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "pinned {tool} toolchain `{}` is unavailable: {}",
            recipe.toolchain,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let actual = String::from_utf8(output.stdout)
        .map_err(|_| format!("{tool} --version returned non-UTF-8 output"))?
        .trim()
        .to_owned();
    if actual != expected {
        return Err(format!(
            "pinned {tool} version mismatch: expected `{expected}`, found `{actual}`"
        ));
    }
    Ok(())
}

fn cargo_metadata(
    package_root: &Path,
    recipe: &RustApiRecipe,
    manifest_path: &Path,
    offline: bool,
) -> Result<Value, String> {
    let mut command = cargo_command(recipe, "metadata");
    command
        .args(["--format-version", "1", "--locked", "--filter-platform"])
        .arg(&recipe.target)
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--no-default-features");
    add_cargo_features(&mut command, &recipe.dependency);
    if offline {
        command.arg("--offline");
    }
    command.current_dir(package_root).arg("--quiet");
    let output = run_command(command, "cargo metadata --locked")?;
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Cargo metadata returned invalid JSON: {error}"))
}

pub(super) fn selected_package<'a>(
    metadata: &'a Value,
    recipe: &RustApiRecipe,
) -> Result<&'a Value, String> {
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or("Cargo metadata has no package list")?;
    let matches = packages
        .iter()
        .filter(|package| {
            package.get("name").and_then(Value::as_str) == Some(&recipe.dependency.name)
                && package.get("version").and_then(Value::as_str)
                    == Some(recipe.dependency.version.trim_start_matches('='))
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(format!(
            "Cargo metadata resolved {} packages matching {} {}; expected exactly one",
            matches.len(),
            recipe.dependency.name,
            recipe.dependency.version
        ));
    }
    let targets = matches[0]
        .get("targets")
        .and_then(Value::as_array)
        .ok_or("resolved dependency has no Cargo targets")?;
    if !targets.iter().any(is_library_target) {
        return Err("resolved Rust dependency does not expose a normal library target".into());
    }
    Ok(matches[0])
}

fn rustdoc_json(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &crate::rust_api_recipe::DiscoveryPlan,
    manifest_path: &Path,
    package: &Value,
    offline: bool,
) -> Result<Value, String> {
    validate_cargo_target(package_root, plan)?;
    let mut command = cargo_command(recipe, "rustdoc");
    if offline {
        command.arg("--offline");
    }
    command
        .arg("--quiet")
        .arg("--locked")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--package")
        .arg(format!(
            "{}@{}",
            recipe.dependency.name,
            recipe.dependency.version.trim_start_matches('=')
        ))
        .arg("--lib")
        .arg("--target")
        .arg(&recipe.target)
        .arg("--target-dir")
        .arg(package_root.join(&plan.cargo_target))
        // Dependency features and default-feature policy are fixed in the
        // generated manifest. Cargo forbids `--features` on a package that is
        // selected only as another workspace package's dependency.
        ;
    command
        .args(["--", "-Z", "unstable-options", "--output-format", "json"])
        .current_dir(package_root);
    run_command(command, "pinned rustdoc JSON generation")?;

    let library_name = package
        .get("targets")
        .and_then(Value::as_array)
        .and_then(|targets| targets.iter().find(|target| is_library_target(target)))
        .and_then(|target| target.get("name"))
        .and_then(Value::as_str)
        .ok_or("resolved dependency library target has no name")?;
    let artifact = package_root
        .join(&plan.cargo_target)
        .join(&recipe.target)
        .join("doc")
        .join(format!("{library_name}.json"));
    let bytes = fs::read(&artifact).map_err(|error| {
        format!(
            "pinned rustdoc did not produce the expected JSON artifact {}: {error}",
            artifact.display()
        )
    })?;
    let document: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("rustdoc JSON is malformed: {error}"))?;
    crate::rust_api_normalizer::validate_rustdoc_format(&document, recipe.rustdoc_format_version)?;
    Ok(document)
}

fn render_manifest(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &crate::rust_api_recipe::DiscoveryPlan,
) -> Result<String, String> {
    let dependency = &recipe.dependency;
    let mut dependency_config = vec![
        format!("package = {}", toml_quote(&dependency.name)),
        format!("version = {}", toml_quote(&dependency.version)),
    ];
    if let Some(path) = &dependency.path {
        let source = package_root.join(path);
        let relative = source
            .strip_prefix(package_root)
            .map_err(|_| "dependency.path resolves outside the Ashe package root".to_owned())?;
        let levels = plan
            .root
            .components()
            .filter(|component| matches!(component, Component::Normal(_)))
            .count();
        let cargo_path = std::iter::repeat_n("..", levels)
            .collect::<PathBuf>()
            .join(relative);
        dependency_config.push(format!(
            "path = {}",
            toml_quote(&cargo_path.to_string_lossy())
        ));
    }
    dependency_config.push(format!(
        "default-features = {}",
        dependency.default_features
    ));
    let feature_list = dependency
        .features
        .iter()
        .map(|feature| toml_quote(feature))
        .collect::<Vec<_>>()
        .join(", ");
    dependency_config.push(format!("features = [{feature_list}]"));
    Ok(format!(
        "[package]\nname = \"ashe_discovery_{}\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\npath = \"src/lib.rs\"\n\n[dependencies]\n{CARGO_DEPENDENCY_ALIAS} = {{ {} }}\n\n[workspace]\n",
        &plan.identity[..24],
        dependency_config.join(", ")
    ))
}

fn toml_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn validate_dependency_path(package_root: &Path, dependency: &Dependency) -> Result<(), String> {
    let Some(relative) = &dependency.path else {
        return Ok(());
    };
    let mut current = package_root.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(name) => current.push(name),
            Component::ParentDir => {
                current.pop();
            }
            _ => return Err("dependency.path contains an invalid component".into()),
        }
        if let Ok(metadata) = fs::symlink_metadata(&current)
            && metadata.file_type().is_symlink()
        {
            return Err("dependency.path must not traverse symlinks".into());
        }
    }
    let manifest = current.join("Cargo.toml");
    let metadata = fs::symlink_metadata(&manifest).map_err(|error| {
        format!(
            "cannot inspect dependency manifest {}: {error}",
            manifest.display()
        )
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("dependency.path must identify a directory with a regular Cargo.toml".into());
    }
    let manifest_text = fs::read_to_string(manifest)
        .map_err(|error| format!("cannot read local dependency manifest: {error}"))?;
    let parsed = manifest_text
        .parse::<toml::Table>()
        .map_err(|error| format!("local dependency Cargo.toml is invalid: {error}"))?;
    let package = parsed
        .get("package")
        .and_then(toml::Value::as_table)
        .ok_or("local dependency manifest has no [package] table")?;
    if package.get("name").and_then(toml::Value::as_str) != Some(dependency.name.as_str())
        || package.get("version").and_then(toml::Value::as_str)
            != Some(dependency.version.trim_start_matches('='))
    {
        return Err("local dependency manifest name/version do not match the recipe".into());
    }
    Ok(())
}

fn ensure_directory_chain(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("generated discovery path is not normalized".into());
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "generated path {} is a symlink or not a regular directory",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!(
                        "cannot create generated path {}: {error}",
                        current.display()
                    )
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "cannot inspect generated path {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(())
}

fn write_or_verify(path: &Path, expected: &[u8]) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(format!(
                    "refusing non-regular generated manifest {}",
                    path.display()
                ));
            }
            if fs::read(path).map_err(|error| format!("cannot read generated manifest: {error}"))?
                != expected
            {
                return Err(
                    "generated discovery Cargo.toml was modified; refusing to overwrite it".into(),
                );
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|error| format!("cannot create generated Cargo.toml: {error}"))?;
            file.write_all(expected)
                .map_err(|error| format!("cannot write generated Cargo.toml: {error}"))?;
        }
        Err(error) => return Err(format!("cannot inspect generated Cargo.toml: {error}")),
    }
    Ok(())
}

fn rustup_command(recipe: &RustApiRecipe, tool: &str) -> Command {
    let mut command = Command::new("rustup");
    command.args(["run", &recipe.toolchain, tool]);
    command
}

fn cargo_command(recipe: &RustApiRecipe, subcommand: &str) -> Command {
    let mut command = rustup_command(recipe, "cargo");
    command.arg(subcommand);
    command
}

fn add_cargo_features(command: &mut Command, dependency: &Dependency) {
    if !dependency.features.is_empty() {
        let features = dependency
            .features
            .iter()
            .map(|feature| format!("{CARGO_DEPENDENCY_ALIAS}/{feature}"))
            .collect::<Vec<_>>()
            .join(",");
        command.arg("--features").arg(features);
    }
}

fn run_command(mut command: Command, description: &str) -> Result<Output, String> {
    let output = command
        .output()
        .map_err(|error| format!("cannot run {description}: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{description} failed: {}",
            stable_process_message(&stderr)
        ));
    }
    Ok(output)
}

fn stable_process_message(stderr: &str) -> String {
    stderr.trim().lines().collect::<Vec<_>>().join("\n")
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn is_library_target(target: &Value) -> bool {
    let kinds = target
        .get("kind")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    let crate_types = target
        .get("crate_types")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    kinds
        .intersection(&crate_types)
        .any(|kind| matches!(*kind, "lib" | "rlib" | "dylib"))
}
