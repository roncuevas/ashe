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
                "ashe-rust-api-bindings-{}-{id}",
                std::process::id()
            ));
        fs::create_dir_all(root.join("Sources")).expect("create project sources");
        fs::write(
            root.join("Package.ashe"),
            "package \"BindingPlanFixture\" { version \"0.1.0\" }\n",
        )
        .expect("write Ashe package manifest");
        fs::write(root.join("Sources/main.ashe"), "fn main() {}\n")
            .expect("write Ashe entry point");
        copy_fixture(&fixture_root(), &root.join("vendor/api"));
        let fixture_manifest = root.join("vendor/api/Cargo.toml");
        let mut manifest = fs::read_to_string(&fixture_manifest).expect("read copied fixture");
        manifest.push_str("\n[dependencies]\nashe_c2_api_helper = { path = \"../helper\" }\n");
        fs::write(&fixture_manifest, manifest).expect("add local transitive dependency");
        fs::create_dir_all(root.join("vendor/helper/src")).expect("create helper crate");
        fs::write(
            root.join("vendor/helper/Cargo.toml"),
            "[package]\nname = \"ashe_c2_api_helper\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
        )
        .expect("write helper manifest");
        fs::write(
            root.join("vendor/helper/src/lib.rs"),
            "pub fn marker() {}\n",
        )
        .expect("write helper source");
        let fixture_source = root.join("vendor/api/src/lib.rs");
        let mut source = fs::read_to_string(&fixture_source).expect("read copied fixture source");
        source = source.replace(
            "pub fn add(left: i64, right: i64) -> i64 {",
            "pub fn add(left: i64, right: i64) -> i64 {\n    ashe_c2_api_helper::marker();",
        );
        fs::write(fixture_source, source).expect("reference local helper crate");
        Self(root)
    }

    fn recipe(&self) -> String {
        let target = rustc_host();
        format!(
            "format = \"ashe-bridge\"\nversion = 2\nmodule = \"RustFixture\"\ntoolchain = {TOOLCHAIN:?}\ncargo_version = {CARGO_VERSION:?}\nrustdoc_version = {RUSTDOC_VERSION:?}\nrustdoc_format_version = 61\ntarget = {target:?}\n\n[dependency]\ncrate = \"ashe_c2_api_fixture\"\nversion = \"=0.1.0\"\npath = \"vendor/api\"\ndefault_features = false\nfeatures = [\"extra_api\"]\n\n[discovery]\nkind = \"rustdoc.functions.v1\"\n\n[[bindings]]\nrust_item = \"ashe_c2_api_fixture::add\"\nashe_name = \"add\"\n\n[[bindings]]\nrust_item = \"ashe_c2_api_fixture::normalize\"\nashe_name = \"normalize\"\nstring_abi = \"ashe.string.v1\"\n"
        )
    }

    fn write_recipes(&self, discovery: &str, overlay: &str) {
        fs::write(self.0.join("AsheBridge.toml"), discovery).expect("write discovery recipe");
        fs::write(self.0.join("AsheRustBindings.toml"), overlay).expect("write binding overlay");
    }

    fn discover(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["bridge", "discover", "AsheBridge.toml", "--offline"])
            .current_dir(&self.0)
            .output()
            .expect("run existing v2 discovery")
    }

    fn plan(&self) -> Output {
        self.plan_with_env(&[])
    }

    fn plan_with_env(&self, environment: &[(&str, &str)]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args([
                "bridge",
                "plan",
                "AsheBridge.toml",
                "--bindings",
                "AsheRustBindings.toml",
                "--offline",
            ])
            .current_dir(&self.0)
            .envs(environment.iter().copied())
            .output()
            .expect("run binding plan")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust_api_discovery")
}

fn copy_fixture(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create in-project Rust dependency");
    for entry in fs::read_dir(source).expect("read fixture root") {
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

fn overlay(throws_for_add: &str, throws_for_normalize: &str) -> String {
    format!(
        "format = \"ashe-rust-bindings\"\nversion = 1\ndiscovery_recipe = \"AsheBridge.toml\"\n\n[[functions]]\nashe_name = \"add\"\nthrows = \"{throws_for_add}\"\n\n[[functions]]\nashe_name = \"normalize\"\nthrows = \"{throws_for_normalize}\"\n"
    )
}

fn json(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "plan failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("binding plan JSON")
}

#[test]
fn plan_is_deterministic_groups_shared_errors_and_invalidates_local_inputs() {
    let project = Project::new();
    let recipe = project.recipe();
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));

    let discovery_before = project.discover();
    assert!(
        discovery_before.status.success(),
        "{}",
        String::from_utf8_lossy(&discovery_before.stderr)
    );
    let inventory_before: serde_json::Value =
        serde_json::from_slice(&discovery_before.stdout).expect("existing v2 inventory JSON");
    let first = json(&project.plan());
    let second_output = project.plan();
    let second = json(&second_output);
    assert_eq!(first, second);
    assert_eq!(first["recipe_id_v2"], inventory_before["identity"]);
    assert!(
        !serde_json::to_string(&first)
            .expect("serialize plan")
            .contains(project.0.to_string_lossy().as_ref())
    );

    project.write_recipes(&recipe, &overlay("DifferentRustError", "RustBridgeError"));
    let overlay_changed = json(&project.plan());
    assert_eq!(
        overlay_changed["resolved_input_fingerprint"],
        first["resolved_input_fingerprint"]
    );
    assert_ne!(
        overlay_changed["generation_fingerprint"],
        first["generation_fingerprint"]
    );
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));

    fs::create_dir_all(project.0.join(".cargo")).expect("create project Cargo config");
    fs::write(
        project.0.join(".cargo/config.toml"),
        "[net]\noffline = true\n",
    )
    .expect("write local build configuration");
    let config_changed = json(&project.plan());
    assert_eq!(
        config_changed["resolved_input_fingerprint"],
        first["resolved_input_fingerprint"]
    );
    assert_ne!(
        config_changed["generation_fingerprint"],
        first["generation_fingerprint"]
    );
    fs::remove_dir_all(project.0.join(".cargo")).expect("remove test Cargo config");

    let enums = first["throws_enums"].as_array().expect("throws enums");
    assert_eq!(enums.len(), 1, "shared throws enum is planned once");
    assert_eq!(enums[0]["qualified_name"], "RustFixture::RustBridgeError");
    assert_eq!(
        enums[0]["cases"],
        serde_json::json!([
            "adapterFailure",
            "invalidArgument",
            "invalidUtf8",
            "lengthOutOfRange",
            "panicked"
        ])
    );
    let bindings = first["bindings"].as_array().expect("planned bindings");
    assert_eq!(
        bindings[0]["throws"]["qualified_name"],
        "RustFixture::RustBridgeError"
    );
    assert_eq!(
        bindings[1]["throws"]["qualified_name"],
        "RustFixture::RustBridgeError"
    );
    assert_eq!(
        bindings[0]["status_to_error"],
        serde_json::json!([
            {"status": 1, "case": "invalidArgument"},
            {"status": 256, "case": "panicked"},
            {"status": "unknown_nonzero", "case": "adapterFailure"}
        ])
    );
    assert_eq!(
        bindings[1]["status_to_error"],
        serde_json::json!([
            {"status": 1, "case": "invalidArgument"},
            {"status": 2, "case": "invalidUtf8"},
            {"status": 3, "case": "lengthOutOfRange"},
            {"status": 256, "case": "panicked"},
            {"status": "unknown_nonzero", "case": "adapterFailure"}
        ])
    );
    let packages = first["sidecar_dependency_graph"]["packages"]
        .as_array()
        .expect("normalized dependency graph");
    assert_eq!(
        packages.len(),
        2,
        "the local transitive crate is fingerprinted"
    );
    assert!(packages.iter().all(|package| {
        package["identity"]
            .as_str()
            .is_some_and(|identity| !identity.is_empty())
    }));
    let fixture_node = packages
        .iter()
        .find(|package| {
            package["identity"]
                .as_str()
                .unwrap_or_default()
                .contains("ashe_c2_api_fixture")
        })
        .expect("selected fixture package node");
    assert_eq!(fixture_node["dependencies"].as_array().unwrap().len(), 1);
    assert!(
        fixture_node["dependencies"][0]["package"]
            .as_str()
            .is_some_and(|identity| identity.contains("ashe_c2_api_helper"))
    );

    let generation_root = project.0.join(
        first["outputs"]["generation_root"]
            .as_str()
            .expect("planned relative output"),
    );
    assert!(!generation_root.exists(), "G1 must not generate wrappers");
    assert!(!generation_root.join("src/lib.rs").exists());
    assert!(!generation_root.join("Sources/RustFixture.ashe").exists());
    assert!(!generation_root.join("Sources/RustFixture.asheffi").exists());

    let old_resolved = first["resolved_input_fingerprint"].clone();
    let old_generation = first["generation_fingerprint"].clone();
    let lock_path = project
        .0
        .join("Generated/AsheRust/RustFixture")
        .join(first["recipe_id_v2"].as_str().expect("v2 recipe id"))
        .join("Cargo.lock");
    let mut lock = fs::read(&lock_path).expect("read discovered Cargo.lock");
    lock.push(b'\n');
    fs::write(&lock_path, lock).expect("change lockfile bytes without changing its TOML data");
    let lock_changed = json(&project.plan());
    assert_eq!(lock_changed["recipe_id_v2"], first["recipe_id_v2"]);
    assert_ne!(lock_changed["resolved_input_fingerprint"], old_resolved);
    assert_ne!(lock_changed["generation_fingerprint"], old_generation);

    let source_path = project.0.join("vendor/api/src/lib.rs");
    let mut source = fs::read_to_string(&source_path).expect("read local dependency source");
    source.push_str("\n// changed local input\n");
    fs::write(&source_path, source).expect("change local dependency source");

    let discovery_after = project.discover();
    assert!(
        discovery_after.status.success(),
        "{}",
        String::from_utf8_lossy(&discovery_after.stderr)
    );
    let inventory_after: serde_json::Value =
        serde_json::from_slice(&discovery_after.stdout).expect("updated v2 inventory JSON");
    let changed = json(&project.plan());
    assert_eq!(changed["recipe_id_v2"], inventory_after["identity"]);
    assert_eq!(changed["recipe_id_v2"], first["recipe_id_v2"]);
    assert_ne!(
        changed["resolved_input_fingerprint"],
        lock_changed["resolved_input_fingerprint"]
    );
    assert_ne!(
        changed["generation_fingerprint"],
        lock_changed["generation_fingerprint"]
    );
}

#[test]
fn plan_rejects_unknown_overlay_fields_stale_bindings_and_module_conflicts() {
    let project = Project::new();
    let recipe = project.recipe();
    let invalid_overlay = overlay("RustBridgeError", "RustBridgeError") + "unknown = true\n";
    project.write_recipes(&recipe, &invalid_overlay);
    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown recipe key"));

    project.write_recipes(
        &recipe,
        &overlay("RustBridgeError", "RustBridgeError")
            .replace("ashe_name = \"normalize\"", "ashe_name = \"stale\""),
    );
    let output = project.plan();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("does not reference exactly one binding")
    );

    fs::write(project.0.join("Sources/RustFixture.ashe"), "fn main() {}\n")
        .expect("create conflicting module");
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));
    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("already exists in Sources"));
}

#[cfg(unix)]
#[test]
fn plan_rejects_overlay_and_generated_output_symlinks() {
    use std::os::unix::fs::symlink;

    let project = Project::new();
    let recipe = project.recipe();
    let overlay_text = overlay("RustBridgeError", "RustBridgeError");
    let outside = project.0.join("outside.toml");
    fs::write(&outside, &overlay_text).expect("write external overlay");
    symlink(&outside, project.0.join("AsheRustBindings.toml"))
        .expect("link overlay through symlink");
    fs::write(project.0.join("AsheBridge.toml"), &recipe).expect("write v2 recipe");
    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("symlink"));

    fs::remove_file(project.0.join("AsheRustBindings.toml")).expect("remove overlay symlink");
    fs::write(project.0.join("AsheRustBindings.toml"), overlay_text)
        .expect("write regular overlay");
    let discovery = project.discover();
    assert!(
        discovery.status.success(),
        "{}",
        String::from_utf8_lossy(&discovery.stderr)
    );
    let inventory: serde_json::Value =
        serde_json::from_slice(&discovery.stdout).expect("discovery inventory");
    let v2_root = project
        .0
        .join("Generated/AsheRust/RustFixture")
        .join(inventory["identity"].as_str().expect("recipe identity"));
    let outside_dir = project.0.join("untrusted-output");
    fs::create_dir(&outside_dir).expect("create symlink target directory");
    symlink(outside_dir, v2_root.join("wrappers")).expect("link output directory");
    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("symlink"));
}

#[test]
fn plan_refuses_an_existing_generation_without_touching_its_files() {
    let project = Project::new();
    let recipe = project.recipe();
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));
    let plan = json(&project.plan());
    let generation = project.0.join(
        plan["outputs"]["generation_root"]
            .as_str()
            .expect("planned generation path"),
    );
    fs::create_dir_all(&generation).expect("create existing generation directory");
    let sentinel = generation.join("user-data");
    fs::write(&sentinel, b"preserve").expect("write preservation sentinel");

    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("refusing to overwrite"));
    assert_eq!(fs::read(sentinel).expect("read sentinel"), b"preserve");
}

#[test]
fn cargo_rustflags_aliases_change_only_the_generation_fingerprint() {
    let project = Project::new();
    let recipe = project.recipe();
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));
    let baseline = json(&project.plan());
    assert_eq!(baseline["linker"]["source"], "rustc-target-default");
    assert!(baseline["linker"]["resolved_executable"].is_string());
    let target_key = rustc_host()
        .chars()
        .map(|character| match character {
            '-' | '.' => '_',
            other => other.to_ascii_uppercase(),
        })
        .collect::<String>();
    let target_rustflags = format!("CARGO_TARGET_{target_key}_RUSTFLAGS");

    for (name, value) in [
        ("CARGO_BUILD_RUSTFLAGS", "-C opt-level=2"),
        ("CARGO_ENCODED_RUSTFLAGS", "-C\u{1f}debuginfo=0"),
        (target_rustflags.as_str(), "-C debuginfo=1"),
    ] {
        let changed = json(&project.plan_with_env(&[(name, value)]));
        assert_eq!(
            changed["resolved_input_fingerprint"],
            baseline["resolved_input_fingerprint"]
        );
        assert_ne!(
            changed["generation_fingerprint"],
            baseline["generation_fingerprint"]
        );
    }
}

#[test]
fn linker_identity_uses_cargo_exact_target_config_and_environment_override() {
    let project = Project::new();
    let recipe = project.recipe();
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));
    let target = rustc_host();
    let config_path = project.0.join(".cargo/config.toml");
    fs::create_dir_all(config_path.parent().expect("config parent"))
        .expect("create project Cargo config");
    fs::write(
        &config_path,
        format!("[target.{target:?}]\nlinker = \"cc\"\n"),
    )
    .expect("write exact target linker config");
    let configured = json(&project.plan());
    assert_eq!(configured["linker"]["configured_linker"], "cc");
    assert_eq!(
        configured["linker"]["source"],
        "cargo-config-or-environment"
    );
    assert!(
        configured["linker"]["version"]
            .as_str()
            .is_some_and(|version| !version.is_empty())
    );

    fs::write(
        &config_path,
        format!("[target.{target:?}]\nlinker = \"clang\"\n"),
    )
    .expect("change exact target linker");
    let changed = json(&project.plan());
    assert_eq!(changed["linker"]["configured_linker"], "clang");
    assert_eq!(
        changed["resolved_input_fingerprint"],
        configured["resolved_input_fingerprint"]
    );
    assert_ne!(
        changed["generation_fingerprint"],
        configured["generation_fingerprint"]
    );

    let target_key = target
        .chars()
        .map(|character| match character {
            '-' | '.' => '_',
            other => other.to_ascii_uppercase(),
        })
        .collect::<String>();
    let linker_override = format!("CARGO_TARGET_{target_key}_LINKER");

    fs::write(
        &config_path,
        format!("[target.{target:?}]\nlinker = \"ashe-linker-missing\"\n"),
    )
    .expect("write an unresolvable configured linker");
    let unresolved = project.plan();
    assert!(!unresolved.status.success());
    assert!(String::from_utf8_lossy(&unresolved.stderr).contains("not found on PATH"));

    let overridden = json(&project.plan_with_env(&[(linker_override.as_str(), "cc")]));
    assert_eq!(overridden["linker"]["configured_linker"], "cc");
    assert_eq!(
        overridden["resolved_input_fingerprint"],
        configured["resolved_input_fingerprint"]
    );
    assert_ne!(
        overridden["generation_fingerprint"],
        configured["generation_fingerprint"]
    );

    let unresolved_override =
        project.plan_with_env(&[(linker_override.as_str(), "ashe-linker-missing")]);
    assert!(!unresolved_override.status.success());
    assert!(String::from_utf8_lossy(&unresolved_override.stderr).contains("not found on PATH"));
}

#[test]
fn cfg_specific_linker_without_an_exact_override_fails_closed() {
    let project = Project::new();
    let recipe = project.recipe();
    project.write_recipes(&recipe, &overlay("RustBridgeError", "RustBridgeError"));
    fs::create_dir_all(project.0.join(".cargo")).expect("create project Cargo config");
    fs::write(
        project.0.join(".cargo/config.toml"),
        "[target.\"cfg(unix)\"]\nlinker = \"cc\"\n",
    )
    .expect("write cfg linker config");
    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cfg-specific target linker"));
}
