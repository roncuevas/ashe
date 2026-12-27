use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);
const TOOLCHAIN: &str = "nightly-2026-12-16";
const CARGO_VERSION: &str = "cargo 1.102.0-nightly (7eba9fe95 2026-12-11)";
const RUSTDOC_VERSION: &str = "rustdoc 1.102.0-nightly (2c3183f9c 2026-12-15)";

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "ashe-rust-api-generation-{}-{id}",
                std::process::id()
            ));
        fs::create_dir_all(root.join("Sources")).expect("create project sources");
        fs::write(
            root.join("Package.ashe"),
            "package \"GeneratedBindingsFixture\" { version \"0.1.0\" }\n",
        )
        .expect("write Ashe package manifest");
        fs::write(root.join("Sources/main.ashe"), "fn main() {}\n")
            .expect("write Ashe entry point");
        copy_fixture(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust_api_generation"),
            &root.join("vendor/api"),
        );
        Self(root)
    }

    fn recipe(&self, include_rejected_generic: bool) -> String {
        let target = rustc_host();
        let mut recipe = format!(
            "format = \"ashe-bridge\"\nversion = 2\nmodule = \"GeneratedRust\"\ntoolchain = {TOOLCHAIN:?}\ncargo_version = {CARGO_VERSION:?}\nrustdoc_version = {RUSTDOC_VERSION:?}\nrustdoc_format_version = 61\ntarget = {target:?}\n\n[dependency]\ncrate = \"ashe_c2_generation_fixture\"\nversion = \"=0.1.0\"\npath = \"vendor/api\"\ndefault_features = false\nfeatures = []\n\n[discovery]\nkind = \"rustdoc.functions.v1\"\n"
        );
        for name in [
            "add",
            "scale",
            "record",
            "zero",
            "panic_value",
            "panic_value_drop",
        ] {
            recipe.push_str(&format!(
                "\n[[bindings]]\nrust_item = \"ashe_c2_generation_fixture::{name}\"\nashe_name = \"{name}\"\n"
            ));
        }
        for name in ["normalize", "panic_text", "panic_text_drop"] {
            recipe.push_str(&format!(
                "\n[[bindings]]\nrust_item = \"ashe_c2_generation_fixture::{name}\"\nashe_name = \"{name}\"\nstring_abi = \"ashe.string.v1\"\n"
            ));
        }
        if include_rejected_generic {
            recipe.push_str(
                "\n[[bindings]]\nrust_item = \"ashe_c2_generation_fixture::generic\"\nashe_name = \"generic\"\n",
            );
        }
        recipe
    }

    fn overlay(&self) -> String {
        let mut overlay = String::from(
            "format = \"ashe-rust-bindings\"\nversion = 1\ndiscovery_recipe = \"AsheBridge.toml\"\n",
        );
        for name in [
            "add",
            "scale",
            "record",
            "zero",
            "panic_value",
            "panic_value_drop",
            "normalize",
            "panic_text",
            "panic_text_drop",
        ] {
            overlay.push_str(&format!(
                "\n[[functions]]\nashe_name = \"{name}\"\nthrows = \"RustBridgeError\"\n"
            ));
        }
        overlay
    }

    fn write_recipes(&self, recipe: &str, overlay: &str) {
        fs::write(self.0.join("AsheBridge.toml"), recipe).expect("write discovery recipe");
        fs::write(self.0.join("AsheRustBindings.toml"), overlay).expect("write binding overlay");
    }

    fn plan(&self) -> Output {
        self.plan_with_bindings("AsheRustBindings.toml")
    }

    fn plan_with_bindings(&self, bindings_path: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args([
                "bridge",
                "plan",
                "AsheBridge.toml",
                "--bindings",
                bindings_path,
                "--offline",
            ])
            .current_dir(&self.0)
            .output()
            .expect("run binding plan")
    }

    fn generate(&self, locked: bool) -> Output {
        self.generate_with_bindings("AsheRustBindings.toml", locked)
    }

    fn generate_with_bindings(&self, bindings_path: &str, locked: bool) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.args([
            "bridge",
            "generate",
            "AsheBridge.toml",
            "--bindings",
            bindings_path,
            "--offline",
        ]);
        if locked {
            command.arg("--locked");
        }
        command
            .current_dir(&self.0)
            .output()
            .expect("run generated wrapper command")
    }

    fn ashe(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(arguments)
            .current_dir(&self.0)
            .output()
            .expect("run Ashe CLI consumer command")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_fixture(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create copied fixture directory");
    for entry in fs::read_dir(source).expect("read fixture directory") {
        let entry = entry.expect("read fixture entry");
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if source_path.is_dir() {
            copy_fixture(&source_path, &destination_path);
        } else {
            fs::copy(source_path, destination_path).expect("copy fixture file");
        }
    }
}

fn rustc_host() -> String {
    let output = Command::new("rustup")
        .args(["run", TOOLCHAIN, "rustc", "-vV"])
        .output()
        .expect("run pinned rustc version query");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("rustc output is UTF-8")
        .lines()
        .find_map(|line| line.strip_prefix("host: ").map(str::to_owned))
        .expect("rustc reports its host triple")
}

fn success_json(output: &Output, action: &str) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{action} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("command emits JSON")
}

fn generated_tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut entries = Vec::new();
    collect_files(root, root, &mut entries);
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}

fn assert_non_unwind_safe_operation_is_rejected(sidecar_source: &str, root: &Path) {
    let helper_end = sidecar_source
        .find("const _: &str =")
        .expect("generated sidecar has helper before identity constants");
    let mut source = sidecar_source[..helper_end].to_owned();
    source.push_str(
        "\nfn non_unwind_safe(cell: &std::cell::Cell<i32>) {\n    let _ = catch_adapter(|| cell.set(1));\n}\n",
    );
    let source_path = root.join("unwind_safe_negative.rs");
    let metadata_path = root.join("unwind_safe_negative.rmeta");
    fs::write(&source_path, source).expect("write UnwindSafe compile-fail regression");

    let output = Command::new("rustup")
        .args([
            "run",
            TOOLCHAIN,
            "rustc",
            "--edition=2024",
            "--crate-type=lib",
            "--emit=metadata",
            source_path.to_str().expect("test source path is UTF-8"),
            "-o",
            metadata_path.to_str().expect("metadata path is UTF-8"),
        ])
        .output()
        .expect("compile negative UnwindSafe regression");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "generated helper accepted a non-UnwindSafe closure"
    );
    assert!(
        stderr.contains("UnwindSafe"),
        "negative compile did not fail on the intended bound: {stderr}"
    );
}

fn collect_files(root: &Path, path: &Path, output: &mut Vec<(PathBuf, Vec<u8>)>) {
    for entry in fs::read_dir(path).expect("read generated tree") {
        let entry = entry.expect("read generated entry");
        if path == root && entry.file_name().to_str() == Some("target") {
            continue;
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).expect("inspect generated entry");
        assert!(
            !metadata.file_type().is_symlink(),
            "unexpected symlink: {}",
            path.display()
        );
        if metadata.is_dir() {
            collect_files(root, &path, output);
        } else if metadata.is_file() {
            output.push((
                path.strip_prefix(root).unwrap().to_path_buf(),
                fs::read(path).expect("read generated file"),
            ));
        }
    }
}

#[test]
fn generation_is_deterministic_locked_and_builds_real_scalar_and_string_abi() {
    let project = Project::new();
    let recipe = project.recipe(false);
    let overlay = project.overlay();
    project.write_recipes(&recipe, &overlay);

    let plan = success_json(&project.plan(), "bridge plan");
    let locked_first = project.generate(true);
    assert!(!locked_first.status.success());
    assert!(
        String::from_utf8_lossy(&locked_first.stderr)
            .contains("requires an existing generated sidecar Cargo.lock")
    );
    let generated = success_json(&project.generate(false), "initial bridge generate");
    assert_eq!(
        generated["generation_fingerprint"],
        plan["generation_fingerprint"]
    );
    let generation_root = project.0.join(
        plan["outputs"]["generation_root"]
            .as_str()
            .expect("planned output path"),
    );
    let recipe_root = generation_root
        .parent()
        .and_then(Path::parent)
        .expect("generation root is under <recipe-root>/wrappers/<fingerprint>");
    let intermediate_parent = recipe_root
        .parent()
        .and_then(Path::parent)
        .expect("recipe root is below the package's .ashe directory");
    let intermediate_config = intermediate_parent.join(".cargo/config.toml");
    fs::create_dir_all(intermediate_config.parent().unwrap())
        .expect("create intermediate Cargo config directory");
    fs::write(
        &intermediate_config,
        "[build]\nrustflags = [\"--ashe-invalid-intermediate-config-flag\"]\n",
    )
    .expect("write Cargo config between package root and sidecar");
    assert!(
        generation_root.starts_with(intermediate_parent),
        "the config is an ancestor of the generated sidecar, but below the package root"
    );
    let snapshot = generated_tree(&generation_root);
    let sidecar_source = fs::read_to_string(generation_root.join("src/lib.rs"))
        .expect("read generated Rust sidecar");
    assert!(sidecar_source.contains("ashe_api_dependency::add"));
    assert!(sidecar_source.contains("catch_adapter(||"));
    assert!(sidecar_source.contains("mem::forget(drop_panic)"));
    assert!(sidecar_source.contains("operation: impl FnOnce() -> T + UnwindSafe"));
    assert!(sidecar_source.contains("match catch_unwind(operation)"));
    assert!(!sidecar_source.contains("catch_unwind(AssertUnwindSafe(operation))"));
    assert!(sidecar_source.contains("catch_unwind(AssertUnwindSafe(|| drop(payload)))"));
    assert_non_unwind_safe_operation_is_rejected(&sidecar_source, &project.0);
    assert!(sidecar_source.contains("pub unsafe extern \"C\" fn ashe_rust_g2_"));
    assert!(
        fs::read_to_string(generation_root.join("Cargo.toml"))
            .expect("sidecar manifest")
            .contains("[workspace]")
    );
    let module = fs::read_to_string(generation_root.join("Sources/GeneratedRust.ashe"))
        .expect("generated typed module");
    assert!(module.contains("public enum RustBridgeError"));
    assert!(
        module
            .contains("public fn normalize(input: borrow String) throws RustBridgeError -> String")
    );
    let metadata: toml::Value = toml::from_str(
        &fs::read_to_string(generation_root.join("Sources/GeneratedRust.asheffi"))
            .expect("generated metadata"),
    )
    .expect("metadata is valid TOML");
    assert_eq!(metadata["format"].as_str(), Some("ashe-rust-adapter"));
    assert_eq!(metadata["functions"].as_array().unwrap().len(), 9);
    let normalize = metadata["functions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|function| function["ashe_name"].as_str() == Some("normalize"))
        .expect("String binding metadata");
    let statuses = normalize["status_to_error"].as_array().unwrap();
    assert_eq!(statuses.len(), 5);
    assert!(statuses.iter().any(|entry| {
        entry["status"].as_integer() == Some(2) && entry["case"].as_str() == Some("invalidUtf8")
    }));
    assert!(statuses.iter().any(|entry| {
        entry["status"].as_str() == Some("unknown_nonzero")
            && entry["case"].as_str() == Some("adapterFailure")
    }));
    assert_eq!(
        metadata["functions"][0]["qualified_ashe_name"].as_str(),
        Some("__ashe.GeneratedBindingsFixture.GeneratedRust.fn.add")
    );
    assert_eq!(
        metadata["functions"][0]["throws_type"].as_str(),
        Some("__ashe.GeneratedBindingsFixture.GeneratedRust.enum.RustBridgeError")
    );
    assert!(
        !String::from_utf8_lossy(&fs::read(generation_root.join("Cargo.toml")).unwrap())
            .contains(&project.0.to_string_lossy().to_string())
    );
    let check_source = project.0.join("GeneratedModuleSyntaxCheck.ashe");
    fs::write(&check_source, format!("{}\nfn main() {{}}\n", module))
        .expect("write standalone syntax check source");
    let check = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["check", check_source.to_str().expect("check path is UTF-8")])
        .current_dir(&project.0)
        .output()
        .expect("check generated Ashe module");
    assert!(
        check.status.success(),
        "generated module check failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let run = project.generate(true);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(generated_tree(&generation_root), snapshot);
    let locked_output = success_json(&run, "locked bridge regeneration");
    assert_eq!(
        locked_output["generation_fingerprint"],
        generated["generation_fingerprint"]
    );

    run_c_abi_harness(&project.0, &generation_root, &plan);

    let historical = generated_tree(&generation_root);
    let revised_overlay = overlay.replace("RustBridgeError", "AlternateRustError");
    project.write_recipes(&recipe, &revised_overlay);
    let revised_plan = success_json(&project.plan(), "revised overlay plan");
    assert_ne!(
        revised_plan["generation_fingerprint"],
        plan["generation_fingerprint"]
    );
    let revised = success_json(&project.generate(false), "revised overlay generation");
    assert_eq!(
        revised["generation_fingerprint"],
        revised_plan["generation_fingerprint"]
    );
    assert!(
        generation_root.is_dir(),
        "historical generation is preserved"
    );
    assert_eq!(generated_tree(&generation_root), historical);
}

#[test]
fn locked_generation_does_not_create_missing_discovery_lock_or_other_files() {
    let project = Project::new();
    project.write_recipes(&project.recipe(false), &project.overlay());
    let before = generated_tree(&project.0);

    let output = project.generate(true);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("requires an existing discovery Cargo.lock"),
        "unexpected diagnostic: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(generated_tree(&project.0), before);
    assert!(
        !project.0.join(".ashe").exists(),
        "locked rejection must happen before discovery creates its workspace"
    );
}

#[test]
fn real_ashe_consumer_imports_active_generated_rust_module_and_links_sidecar() {
    let project = Project::new();
    project.write_recipes(&project.recipe(false), &project.overlay());
    let plan = success_json(&project.plan(), "plan G3 consumer fixture");
    success_json(&project.generate(false), "generate G3 consumer fixture");
    let generation_root = project.0.join(
        plan["outputs"]["generation_root"]
            .as_str()
            .expect("planned generation root"),
    );
    let active_record = generation_root
        .parent()
        .expect("generation root has wrapper parent")
        .join("active.json");
    let active_before_check = fs::read(&active_record).expect("read active G2 pointer");
    let generated_source = generation_root.join("Sources/GeneratedRust.ashe");
    let source_before_check = fs::read(&generated_source).expect("read generated Ashe source");
    fs::write(
        project.0.join("Sources/main.ashe"),
        r#"import GeneratedRust
fn main() {
    do {
        print(try add(20, 22))
        print(try scale(1.5, 2.0))
        try record()
        print(try normalize("{\"key\":1}"))
    } catch error {
        print(error)
    }
}
"#,
    )
    .expect("write real Ashe consumer");

    let fake_path = project.0.join("no-cargo");
    fs::create_dir(&fake_path).expect("create isolated PATH");
    let cargo_called = project.0.join("cargo-was-called");
    let fake_cargo = fake_path.join("cargo");
    fs::write(
        &fake_cargo,
        format!(
            "#!/bin/sh\nprintf called > '{}'\nexit 97\n",
            cargo_called.display()
        ),
    )
    .expect("write Cargo sentinel");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&fake_cargo, fs::Permissions::from_mode(0o755))
            .expect("make Cargo sentinel executable");
    }
    let check = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["check", "."])
        .current_dir(&project.0)
        .env("PATH", &fake_path)
        .output()
        .expect("check generated Ashe consumer without Cargo on PATH");
    assert!(
        check.status.success(),
        "ashe check failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(!cargo_called.exists(), "ashe check must not execute Cargo");
    assert!(!project.0.join("Package.lock").exists());
    assert_eq!(fs::read(&active_record).unwrap(), active_before_check);
    assert_eq!(fs::read(&generated_source).unwrap(), source_before_check);

    let build = project.ashe(&["build", "."]);
    assert!(
        build.status.success(),
        "ashe build failed: stdout={} stderr={}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = project.ashe(&["run", "."]);
    assert!(
        run.status.success(),
        "ashe run failed: stdout={} stderr={}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "42\n3.0\n{\"key\":1}\n"
    );
    assert!(run.stderr.is_empty());

    fs::write(
        project.0.join("Sources/main.ashe"),
        r#"import GeneratedRust
fn main() {
    do { print(try panic_value()) }
    catch error { print(error) }
    do { print(try panic_text("input")) }
    catch error { print(error) }
}
"#,
    )
    .expect("write typed adapter-error consumer");
    let panics = project.ashe(&["run", "."]);
    assert!(
        panics.status.success(),
        "typed panic handling failed: stdout={} stderr={}",
        String::from_utf8_lossy(&panics.stdout),
        String::from_utf8_lossy(&panics.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&panics.stdout),
        "RustBridgeError.panicked\nRustBridgeError.panicked\n"
    );
    assert!(String::from_utf8_lossy(&panics.stderr).contains("fixture panic"));

    let conflicting_source = project.0.join("Sources/GeneratedRust.ashe");
    let conflicting_contents = "public fn userModule() -> Int { return 42 }\n";
    fs::write(&conflicting_source, conflicting_contents).expect("write conflicting user module");
    let conflict = project.ashe(&["check", "."]);
    assert!(!conflict.status.success());
    assert!(
        String::from_utf8_lossy(&conflict.stderr).contains("module"),
        "missing generated-module conflict diagnostic: {}",
        String::from_utf8_lossy(&conflict.stderr)
    );
    assert_eq!(
        fs::read_to_string(&conflicting_source).unwrap(),
        conflicting_contents
    );
    fs::remove_file(conflicting_source).expect("remove conflicting user module");

    let old_fingerprint = plan["generation_fingerprint"]
        .as_str()
        .expect("old generation fingerprint")
        .to_owned();
    let altered_overlay = project
        .overlay()
        .replace("RustBridgeError", "AlternateError");
    project.write_recipes(&project.recipe(false), &altered_overlay);
    let stale_check = project.ashe(&["check", "."]);
    assert!(!stale_check.status.success());
    assert!(String::from_utf8_lossy(&stale_check.stderr).contains("active G2 generation is stale"));
    assert!(
        generation_root.is_dir(),
        "historical generation is preserved"
    );

    let revised_plan = success_json(&project.plan(), "plan revised active generation");
    assert_ne!(
        revised_plan["generation_fingerprint"].as_str(),
        Some(old_fingerprint.as_str())
    );
    success_json(&project.generate(false), "activate revised generation");
    let revised_root = project.0.join(
        revised_plan["outputs"]["generation_root"]
            .as_str()
            .expect("revised generation root"),
    );
    assert_ne!(revised_root, generation_root);
    assert!(generation_root.is_dir());
    assert!(project.ashe(&["check", "."]).status.success());
    assert!(project.ashe(&["run", "."]).status.success());

    let changed_recipe = project
        .recipe(false)
        .replace("module = \"GeneratedRust\"", "module = \"RenamedRust\"");
    fs::write(project.0.join("AsheBridge.toml"), changed_recipe)
        .expect("change recipe identity without removing historical output");
    let changed_recipe_check = project.ashe(&["check", "."]);
    assert!(!changed_recipe_check.status.success());
    assert!(generation_root.is_dir());
    assert!(revised_root.is_dir());

    fs::remove_file(project.0.join("AsheBridge.toml")).expect("remove active recipe");
    let removed_recipe_check = project.ashe(&["check", "."]);
    assert!(!removed_recipe_check.status.success());
    assert!(generation_root.is_dir());
    assert!(revised_root.is_dir());
}

#[test]
fn nested_overlay_path_is_preserved_when_a_different_root_overlay_exists() {
    let project = Project::new();
    let recipe = project.recipe(false);
    let selected_overlay = project.overlay();
    let root_overlay = selected_overlay.replace("RustBridgeError", "RootOverlayError");
    fs::write(project.0.join("AsheBridge.toml"), &recipe).expect("write discovery recipe");
    fs::write(project.0.join("AsheRustBindings.toml"), &root_overlay)
        .expect("write distinct root overlay");
    fs::create_dir(project.0.join("config")).expect("create overlay subdirectory");
    let selected_path = "config/AsheRustBindings.toml";
    fs::write(project.0.join(selected_path), &selected_overlay).expect("write selected overlay");

    let nested_plan = success_json(
        &project.plan_with_bindings(selected_path),
        "plan using nested overlay",
    );
    let root_plan = success_json(
        &project.plan_with_bindings("AsheRustBindings.toml"),
        "plan using root overlay",
    );
    assert_eq!(nested_plan["bindings_path"], selected_path);
    assert_ne!(
        nested_plan["generation_fingerprint"], root_plan["generation_fingerprint"],
        "overlay path and content participate in generation identity"
    );

    success_json(
        &project.generate_with_bindings(selected_path, false),
        "generate using nested overlay",
    );
    let generation_root = project.0.join(
        nested_plan["outputs"]["generation_root"]
            .as_str()
            .expect("generation root"),
    );
    let active_path = generation_root
        .parent()
        .expect("wrapper directory")
        .join("active.json");
    let active: serde_json::Value =
        serde_json::from_slice(&fs::read(&active_path).expect("read active record"))
            .expect("parse active record");
    assert_eq!(active["bindings_path"], selected_path);
    let generated: serde_json::Value = serde_json::from_slice(
        &fs::read(generation_root.join("generation.json")).expect("read generation record"),
    )
    .expect("parse generation record");
    assert_eq!(generated["bindings_path"], selected_path);

    fs::write(
        project.0.join("Sources/main.ashe"),
        r#"import GeneratedRust
fn main() {
    do { print(try add(20, 22)) }
    catch error { print(error) }
}
"#,
    )
    .expect("write nested-overlay consumer");
    let run = project.ashe(&["run", "."]);
    assert!(
        run.status.success(),
        "consumer did not resolve selected nested overlay: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
    assert_eq!(
        fs::read(project.0.join("AsheRustBindings.toml")).unwrap(),
        root_overlay.as_bytes(),
        "the distinct root overlay must remain untouched"
    );

    fs::remove_file(project.0.join(selected_path)).expect("remove selected nested overlay");
    let stale = project.ashe(&["check", "."]);
    assert!(!stale.status.success());
    assert!(
        String::from_utf8_lossy(&stale.stderr).contains("config/AsheRustBindings.toml"),
        "must not fall back to the different root overlay: {}",
        String::from_utf8_lossy(&stale.stderr)
    );
}

#[cfg(unix)]
#[test]
fn nested_overlay_rejects_a_symlinked_parent_directory() {
    use std::os::unix::fs::symlink;

    let project = Project::new();
    fs::write(project.0.join("AsheBridge.toml"), project.recipe(false))
        .expect("write discovery recipe");
    let outside = project.0.join("outside");
    fs::create_dir(&outside).expect("create external overlay directory");
    fs::write(outside.join("AsheRustBindings.toml"), project.overlay())
        .expect("write external overlay");
    symlink(&outside, project.0.join("config")).expect("symlink overlay parent directory");

    let plan = project.plan_with_bindings("config/AsheRustBindings.toml");
    assert!(!plan.status.success());
    assert!(
        String::from_utf8_lossy(&plan.stderr).contains("symlink"),
        "unexpected symlink diagnostic: {}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let traversal = project.plan_with_bindings("../AsheRustBindings.toml");
    assert!(!traversal.status.success());
    assert!(String::from_utf8_lossy(&traversal.stderr).contains("normalized relative path"));
}

#[test]
fn generation_fails_closed_for_rejected_api_and_preserves_modified_outputs() {
    let project = Project::new();
    let recipe = project.recipe(true);
    let overlay = format!(
        "{}\n[[functions]]\nashe_name = \"generic\"\nthrows = \"RustBridgeError\"\n",
        project.overlay()
    );
    project.write_recipes(&recipe, &overlay);
    let rejected = project.plan();
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("ashe_c2_generation_fixture::generic")
    );

    let recipe = project.recipe(false);
    let missing_string_opt_in = recipe.replace("string_abi = \"ashe.string.v1\"\n", "");
    project.write_recipes(&missing_string_opt_in, &project.overlay());
    let rejected_string = project.plan();
    assert!(!rejected_string.status.success());
    assert!(
        String::from_utf8_lossy(&rejected_string.stderr)
            .contains("String ABI metadata is required")
    );

    project.write_recipes(&recipe, &project.overlay());
    let plan = success_json(&project.plan(), "valid plan");
    success_json(&project.generate(false), "valid generation");
    let generation_root = project.0.join(
        plan["outputs"]["generation_root"]
            .as_str()
            .expect("planned output path"),
    );
    let source_path = generation_root.join("src/lib.rs");
    let original_source = fs::read(&source_path).expect("read generated source before edit");
    fs::write(&source_path, b"user edit\n").expect("modify generated source sentinel");
    let rerun = project.generate(true);
    assert!(
        !rerun.status.success(),
        "unexpected success: stdout={} stderr={}",
        String::from_utf8_lossy(&rerun.stdout),
        String::from_utf8_lossy(&rerun.stderr)
    );
    assert!(
        String::from_utf8_lossy(&rerun.stderr).contains("was modified; refusing to overwrite it")
    );
    assert_eq!(
        fs::read(source_path).expect("preserved edited file"),
        b"user edit\n"
    );

    let source_path = generation_root.join("src/lib.rs");
    fs::write(&source_path, original_source).expect("restore source for artifact tamper check");
    let fingerprint = plan["generation_fingerprint"].as_str().unwrap();
    let library_name = format!("ashe_rust_adapter_{}", &fingerprint[..24]);
    let artifact = generation_root
        .join("target")
        .join(rustc_host())
        .join("debug")
        .join(format!(
            "lib{library_name}.{}",
            if cfg!(target_os = "macos") {
                "dylib"
            } else {
                "so"
            }
        ));
    let mut tampered_binary = fs::read(&artifact).expect("read generated sidecar artifact");
    tampered_binary.extend_from_slice(b"tamper");
    fs::write(&artifact, &tampered_binary).expect("modify generated sidecar artifact");
    let rerun = project.generate(true);
    assert!(!rerun.status.success());
    assert!(
        String::from_utf8_lossy(&rerun.stderr).contains("generated sidecar library was modified")
    );
    assert_eq!(fs::read(artifact).unwrap(), tampered_binary);
}

#[test]
fn package_rename_changes_generation_identity_and_preserves_history() {
    let project = Project::new();
    let recipe = project.recipe(false);
    let overlay = project.overlay();
    project.write_recipes(&recipe, &overlay);

    let original_plan = success_json(&project.plan(), "original package plan");
    success_json(&project.generate(false), "original package generation");
    let original_root = project.0.join(
        original_plan["outputs"]["generation_root"]
            .as_str()
            .expect("original output path"),
    );
    let historical_tree = generated_tree(&original_root);
    let original_manifest = fs::read_to_string(project.0.join("Package.ashe"))
        .expect("read original Ashe package manifest");
    assert!(original_manifest.contains("GeneratedBindingsFixture"));
    fs::write(
        project.0.join("Package.ashe"),
        original_manifest.replace("GeneratedBindingsFixture", "RenamedBindingsFixture"),
    )
    .expect("rename only Ashe package identity");

    let renamed_plan = success_json(&project.plan(), "renamed package plan");
    assert_eq!(renamed_plan["recipe_id_v2"], original_plan["recipe_id_v2"]);
    assert_eq!(
        renamed_plan["resolved_input_fingerprint"],
        original_plan["resolved_input_fingerprint"]
    );
    assert_ne!(
        renamed_plan["generation_fingerprint"],
        original_plan["generation_fingerprint"]
    );
    success_json(&project.generate(false), "renamed package generation");
    let renamed_root = project.0.join(
        renamed_plan["outputs"]["generation_root"]
            .as_str()
            .expect("renamed output path"),
    );
    assert_ne!(renamed_root, original_root);
    assert_eq!(generated_tree(&original_root), historical_tree);

    let original_metadata = fs::read_to_string(original_root.join("Sources/GeneratedRust.asheffi"))
        .expect("read historical metadata");
    let renamed_metadata = fs::read_to_string(renamed_root.join("Sources/GeneratedRust.asheffi"))
        .expect("read renamed metadata");
    assert!(original_metadata.contains("__ashe.GeneratedBindingsFixture."));
    assert!(renamed_metadata.contains("__ashe.RenamedBindingsFixture."));
}

#[cfg(unix)]
#[test]
fn generation_rejects_symlinked_existing_artifacts() {
    use std::os::unix::fs::symlink;

    let project = Project::new();
    let recipe = project.recipe(false);
    project.write_recipes(&recipe, &project.overlay());
    let plan = success_json(&project.plan(), "valid plan");
    success_json(&project.generate(false), "valid generation");
    let generation_root = project.0.join(
        plan["outputs"]["generation_root"]
            .as_str()
            .expect("planned output path"),
    );
    let source = generation_root.join("src/lib.rs");
    let outside = project.0.join("outside.rs");
    let original = fs::read(&source).expect("read generated sidecar before symlink test");
    fs::rename(&source, &outside).expect("move generated file to symlink target");
    symlink(&outside, &source).expect("replace generated file with symlink");
    let rerun = project.generate(true);
    assert!(!rerun.status.success());
    assert!(String::from_utf8_lossy(&rerun.stderr).contains("symlink"));
    assert_eq!(
        fs::read(outside).expect("preserved outside target"),
        original
    );
}

fn run_c_abi_harness(package_root: &Path, generation_root: &Path, plan: &serde_json::Value) {
    let fingerprint = plan["generation_fingerprint"]
        .as_str()
        .expect("generation fingerprint");
    let library_name = format!("ashe_rust_adapter_{}", &fingerprint[..24]);
    let library_path = generation_root
        .join("target")
        .join(rustc_host())
        .join("debug")
        .join(format!(
            "lib{library_name}.{}",
            if cfg!(target_os = "macos") {
                "dylib"
            } else {
                "so"
            }
        ));
    assert!(
        library_path.is_file(),
        "sidecar library missing at {}",
        library_path.display()
    );
    let symbol = |name: &str| format!("ashe_rust_g2_{}_{}", &fingerprint[..24], name);
    let mut harness = include_str!("fixtures/rust_api_generation/abi_harness.c").to_owned();
    for name in [
        "add",
        "scale",
        "record",
        "zero",
        "panic_value",
        "panic_value_drop",
        "normalize",
        "panic_text",
        "panic_text_drop",
    ] {
        harness = harness.replace(&format!("@@{name}@@"), &symbol(name));
    }
    let source = package_root.join("abi_harness.c");
    let executable = package_root.join("abi_harness");
    fs::write(&source, harness).expect("write C ABI harness");
    let library_directory = library_path.parent().expect("library directory");
    let output = Command::new("clang")
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .args(["-fsanitize=address,undefined", "-fno-omit-frame-pointer"])
        .arg("-L")
        .arg(library_directory)
        .arg(format!("-l{library_name}"))
        .arg(format!("-Wl,-rpath,{}", library_directory.display()))
        .output()
        .expect("compile C ABI harness with Clang");
    assert!(
        output.status.success(),
        "C ABI harness compilation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(&executable)
        .output()
        .expect("run C ABI harness against generated cdylib");
    assert!(
        output.status.success(),
        "C ABI harness failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("fixture panic"),
        "panic hook output was not observed as specified"
    );

    let panic_executable = package_root.join("abi_harness_panic_drop");
    let panic_build = Command::new("clang")
        .arg(&source)
        .arg("-o")
        .arg(&panic_executable)
        .arg("-fsanitize=undefined")
        .arg("-fno-omit-frame-pointer")
        .arg("-L")
        .arg(library_directory)
        .arg(format!("-l{library_name}"))
        .arg(format!("-Wl,-rpath,{}", library_directory.display()))
        .output()
        .expect("compile panic-payload regression harness");
    assert!(
        panic_build.status.success(),
        "panic-payload harness compilation failed: {}",
        String::from_utf8_lossy(&panic_build.stderr)
    );
    let panic_output = Command::new(&panic_executable)
        .arg("--panic-drop")
        .output()
        .expect("run panicking payload destructor regression");
    assert!(
        panic_output.status.success(),
        "panicking payload destructor crossed the C boundary: stdout={} stderr={}",
        String::from_utf8_lossy(&panic_output.stdout),
        String::from_utf8_lossy(&panic_output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&panic_output.stderr).contains("while dropping panic_any payload"),
        "panic_any payload destructor regression did not execute"
    );
}
