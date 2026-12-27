//! Deterministic G2 wrapper materialization and locked sidecar compilation.

mod files;
mod plan;
mod render;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

use self::files::{
    ensure_directory_chain, generated_hashes, plan_path, plan_string, portable_path, render_marker,
    require_regular_file, sha256, validate_generation_path, validate_path_chain,
    verify_generated_directory, write_new_file,
};
use crate::rust_api_recipe::RustApiRecipe;

const DEPENDENCY_ALIAS: &str = "ashe_api_dependency";

#[derive(Clone, Debug)]
pub(super) struct Function {
    pub(super) rust_item: String,
    pub(super) ashe_name: String,
    pub(super) signature: String,
    pub(super) classification: String,
    pub(super) adapter: String,
    pub(super) throws_name: String,
    pub(super) throws_type: String,
    pub(super) status_to_error: Vec<(Option<i32>, String)>,
}

#[derive(Clone, Debug)]
pub(super) struct ErrorEnum {
    pub(super) name: String,
    pub(super) qualified_name: String,
    pub(super) cases: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scalar {
    I64,
    F64,
    Unit,
}

#[derive(Clone, Debug)]
pub(super) struct Signature {
    pub(super) parameters: Vec<Scalar>,
    pub(super) result: Scalar,
}

struct GenerationRequest<'a> {
    package_root: &'a Path,
    final_root: &'a Path,
    generation_relative: &'a Path,
    recipe: &'a RustApiRecipe,
    plan: &'a Value,
    files: &'a BTreeMap<PathBuf, Vec<u8>>,
    library_name: &'a str,
    offline: bool,
}

pub(super) fn generate(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &Value,
    offline: bool,
    locked: bool,
) -> Result<(), String> {
    let selected_bindings_path = plan_string(plan, "bindings_path")?;
    if super::normalized_bindings_path(Path::new(selected_bindings_path))? != selected_bindings_path
    {
        return Err("G1 plan bindings path is not normalized".into());
    }
    let fingerprint = plan_string(plan, "generation_fingerprint")?;
    let _resolved_fingerprint = plan_string(plan, "resolved_input_fingerprint")?;
    let generation_root = plan_path(plan, "generation_root")?;
    validate_generation_path(
        &recipe.plan().root,
        &recipe.module,
        fingerprint,
        &generation_root,
    )?;
    let root = package_root.join(&generation_root);
    validate_path_chain(package_root, &generation_root)?;

    let functions = plan::plan_functions(plan)?;
    let errors = plan::plan_errors(plan)?;
    let module = plan_string(plan, "module")?;
    let crate_root = plan
        .get("dependency")
        .and_then(|dependency| dependency.get("library"))
        .and_then(Value::as_str)
        .ok_or("G1 plan has no discovered dependency library name")?;
    plan::validate_plan_functions(module, crate_root, &functions, &errors)?;
    let library_name = format!("ashe_rust_adapter_{}", &fingerprint[..24]);
    let dependency_path = recipe
        .dependency
        .path
        .as_deref()
        .map(|path| relative_dependency_path(&generation_root, path))
        .transpose()?;
    let files = render::render_files(
        package_root,
        recipe,
        plan,
        &functions,
        &errors,
        &library_name,
        dependency_path.as_deref(),
    )?;

    match fs::symlink_metadata(&root) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("generation output path must be a regular directory".into());
        }
        Ok(_) => {
            verify_generated_directory(&root, &files, fingerprint, recipe, &library_name)?;
            verify_sidecar_lock(package_root, &root, recipe, plan, offline)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if locked {
                return Err(
                    "`--locked` requires an existing generated sidecar Cargo.lock; run generate once without `--locked` first".into(),
                );
            }
            materialize_and_build(GenerationRequest {
                package_root,
                final_root: &root,
                generation_relative: &generation_root,
                recipe,
                plan,
                files: &files,
                library_name: &library_name,
                offline,
            })?;
        }
        Err(error) => return Err(format!("cannot inspect generated output path: {error}")),
    }
    Ok(())
}

pub(super) fn artifact_path(
    package_root: &Path,
    recipe: &RustApiRecipe,
    plan: &Value,
) -> Result<PathBuf, String> {
    let root = package_root.join(plan_path(plan, "generation_root")?);
    let fingerprint = plan_string(plan, "generation_fingerprint")?;
    let library_name = format!("ashe_rust_adapter_{}", &fingerprint[..24]);
    let profile = "debug";
    let extension = if recipe.target.contains("apple-darwin") {
        "dylib"
    } else if recipe.target.contains("linux") {
        "so"
    } else {
        return Err(format!(
            "G2 sidecar artifacts are supported only for macOS and Linux targets; got `{}`",
            recipe.target
        ));
    };
    Ok(root
        .join("target")
        .join(&recipe.target)
        .join(profile)
        .join(format!("lib{library_name}.{extension}")))
}

pub(super) fn verify_active_generation_outputs(
    root: &Path,
    recipe: &RustApiRecipe,
    fingerprint: &str,
    library_name: &str,
) -> Result<files::VerifiedGeneration, String> {
    files::verify_active_generation_outputs(root, recipe, fingerprint, library_name)
}

pub(super) fn validate_active_path_chain(root: &Path, relative: &Path) -> Result<(), String> {
    validate_path_chain(root, relative)
}

fn materialize_and_build(request: GenerationRequest<'_>) -> Result<(), String> {
    let GenerationRequest {
        package_root,
        final_root,
        generation_relative,
        recipe,
        plan,
        files,
        library_name,
        offline,
    } = request;
    final_root
        .parent()
        .ok_or("generation output directory has no parent")?;
    let parent_relative = generation_relative
        .parent()
        .ok_or("generation output path has no parent")?;
    ensure_directory_chain(package_root, parent_relative)?;
    let stage_name = format!(
        ".ashe-stage-{}-{}",
        plan_string(plan, "generation_fingerprint")?,
        std::process::id()
    );
    let stage_relative = parent_relative.join(&stage_name);
    let stage = package_root.join(&stage_relative);
    match fs::create_dir(&stage) {
        Ok(()) => {}
        Err(error) => {
            return Err(format!(
                "cannot create private generation staging directory: {error}"
            ));
        }
    }
    let result = (|| {
        for (relative, bytes) in files {
            let path = stage.join(relative);
            if let Some(parent) = relative.parent() {
                ensure_directory_chain(&stage, parent)?;
            }
            write_new_file(&path, bytes)?;
        }
        ensure_directory_chain(&stage, Path::new("src"))?;
        ensure_directory_chain(&stage, Path::new("Sources"))?;
        let manifest = stage.join("Cargo.toml");
        generate_lockfile(package_root, &manifest, recipe, offline)?;
        let lock_path = stage.join("Cargo.lock");
        require_regular_file(&lock_path, "Cargo.lock")?;
        let (metadata, selected) = sidecar_metadata(package_root, &stage, recipe, offline)?;
        let lock = fs::read(&lock_path)
            .map_err(|error| format!("cannot read sidecar Cargo.lock: {error}"))?;
        verify_graph(package_root, plan, &metadata, &selected, &lock)?;
        let generation_record = render_generation_record(plan, &lock)?;
        write_new_file(&stage.join("generation.json"), &generation_record)?;
        compile_sidecar(package_root, &stage, recipe, library_name, offline)?;
        let marker_files = generated_hashes(&stage, files, recipe, library_name)?;
        let marker = render_marker(plan_string(plan, "generation_fingerprint")?, &marker_files);
        write_new_file(&stage.join(".ashe-generated"), marker.as_bytes())?;
        verify_generated_directory(
            &stage,
            files,
            plan_string(plan, "generation_fingerprint")?,
            recipe,
            library_name,
        )?;

        match fs::symlink_metadata(final_root) {
            Ok(_) => {
                return Err(
                    "generation path appeared during generation; refusing to replace it".into(),
                );
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("cannot inspect final generation path: {error}")),
        }
        // Reserve the final path atomically, then move only the known generated
        // entries into that directory. This never replaces an existing path.
        fs::create_dir(final_root)
            .map_err(|error| format!("cannot reserve generation directory: {error}"))?;
        let entries = [
            "Cargo.lock",
            "Cargo.toml",
            "Sources",
            "generation.json",
            "src",
            "target",
            ".ashe-generated",
        ];
        for name in entries {
            fs::rename(stage.join(name), final_root.join(name)).map_err(|error| {
                format!("cannot install generated entry `{name}` without replacement: {error}")
            })?;
        }
        fs::remove_dir(&stage)
            .map_err(|error| format!("cannot remove empty staging directory: {error}"))?;
        validate_path_chain(package_root, generation_relative)?;
        Ok(())
    })();
    if result.is_err() {
        // The staging name was created with create_dir and is private to this
        // invocation. It is safe to remove only that exact staging directory.
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

fn relative_dependency_path(generation_root: &Path, dependency: &Path) -> Result<String, String> {
    if dependency.is_absolute()
        || dependency
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("Cargo path dependency is not normalized".into());
    }
    let depth = generation_root
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .count();
    let path = std::iter::repeat_n("..", depth)
        .collect::<PathBuf>()
        .join(dependency);
    Ok(portable_path(&path))
}

fn render_generation_record(plan: &Value, lock: &[u8]) -> Result<Vec<u8>, String> {
    let record = json!({
        "format": "ashe-rust-generated-binding",
        "version": 2,
        "bindings_path": plan["bindings_path"],
        "generation_fingerprint": plan["generation_fingerprint"],
        "resolved_input_fingerprint": plan["resolved_input_fingerprint"],
        "recipe_id_v2": plan["recipe_id_v2"],
        "target": plan["target"],
        "sidecar_lock_sha256": sha256(lock),
        "sidecar_dependency_graph": plan["sidecar_dependency_graph"],
    });
    serde_json::to_vec_pretty(&record)
        .map_err(|error| format!("cannot serialize generation record: {error}"))
}

fn verify_sidecar_lock(
    package_root: &Path,
    root: &Path,
    recipe: &RustApiRecipe,
    plan: &Value,
    offline: bool,
) -> Result<(), String> {
    let lock = fs::read(root.join("Cargo.lock"))
        .map_err(|error| format!("cannot read generated Cargo.lock: {error}"))?;
    let (metadata, selected) = sidecar_metadata(package_root, root, recipe, offline)?;
    verify_graph(package_root, plan, &metadata, &selected, &lock)
}

fn verify_graph(
    package_root: &Path,
    plan: &Value,
    metadata: &Value,
    selected: &Value,
    lock: &[u8],
) -> Result<(), String> {
    let graph =
        super::fingerprint::normalized_dependency_graph(package_root, metadata, selected, lock)?;
    if graph != plan["sidecar_dependency_graph"] {
        return Err("generated sidecar Cargo graph does not match the v2 discovery graph".into());
    }
    Ok(())
}

fn generate_lockfile(
    package_root: &Path,
    manifest: &Path,
    recipe: &RustApiRecipe,
    offline: bool,
) -> Result<(), String> {
    let mut command = cargo_command(package_root, recipe, "generate-lockfile");
    command.arg("--manifest-path").arg(manifest);
    if offline {
        command.arg("--offline");
    }
    run(command, "generated sidecar lockfile resolution")?;
    Ok(())
}

fn sidecar_metadata(
    package_root: &Path,
    root: &Path,
    recipe: &RustApiRecipe,
    offline: bool,
) -> Result<(Value, Value), String> {
    let mut command = cargo_command(package_root, recipe, "metadata");
    command
        .args(["--format-version", "1", "--locked", "--filter-platform"])
        .arg(&recipe.target)
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"));
    if offline {
        command.arg("--offline");
    }
    let output = run(command, "generated sidecar cargo metadata")?;
    let metadata: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("sidecar cargo metadata returned invalid JSON: {error}"))?;
    let selected = crate::rust_api_discovery::selected_package(&metadata, recipe)?.clone();
    Ok((metadata, selected))
}

fn compile_sidecar(
    package_root: &Path,
    root: &Path,
    recipe: &RustApiRecipe,
    library_name: &str,
    offline: bool,
) -> Result<(), String> {
    ensure_directory_chain(root, Path::new("target"))?;
    let target_dir = root.join("target");
    crate::bridge_generator::reject_symlinks_recursively(&target_dir)?;
    let apple_target = recipe.target.contains("apple-darwin");
    let mut command = cargo_command(
        package_root,
        recipe,
        if apple_target { "rustc" } else { "build" },
    );
    command
        .args(["--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .arg("--locked")
        .arg("--target")
        .arg(&recipe.target)
        .arg("--target-dir")
        .arg(&target_dir);
    if offline {
        command.arg("--offline");
    }
    if apple_target {
        command.arg("--lib").arg("--").arg("-C").arg(format!(
            "link-arg=-Wl,-install_name,@rpath/lib{library_name}.dylib"
        ));
    }
    run(command, "generated sidecar Cargo build")?;
    let artifact = artifact_path_for(root, recipe, library_name)?;
    require_regular_file(&artifact, "compiled sidecar library")?;
    Ok(())
}

fn artifact_path_for(
    root: &Path,
    recipe: &RustApiRecipe,
    library_name: &str,
) -> Result<PathBuf, String> {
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
    Ok(root
        .join("target")
        .join(&recipe.target)
        .join("debug")
        .join(format!("lib{library_name}.{extension}")))
}

fn cargo_command(root: &Path, recipe: &RustApiRecipe, subcommand: &str) -> Command {
    let mut command = Command::new("rustup");
    command.args(["run", recipe.toolchain.as_str(), "cargo", subcommand]);
    // Cargo config is discovered from the working directory. Keep it aligned
    // with the package root used to resolve and fingerprint Cargo settings.
    command.current_dir(root);
    command
}

fn run(mut command: Command, description: &str) -> Result<Output, String> {
    let output = command
        .output()
        .map_err(|error| format!("cannot run {description}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{description} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output)
}
