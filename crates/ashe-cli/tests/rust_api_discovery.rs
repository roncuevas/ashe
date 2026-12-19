use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "ashe-rust-api-discovery-{}-{id}",
                std::process::id()
            ));
        fs::create_dir_all(&root).expect("create discovery package");
        fs::write(
            root.join("Package.ashe"),
            "package \"DiscoveryFixture\" { version \"0.1.0\" }",
        )
        .expect("write Ashe package manifest");
        fs::create_dir_all(root.join("Sources")).expect("create Ashe source directory");
        fs::write(root.join("Sources/main.ashe"), "fn main() {}\n").expect("write Ashe source");
        Self(root)
    }

    fn recipe(&self, features: &[&str], bindings: &[(&str, &str, bool)]) -> String {
        let cargo_version = tool_version("cargo");
        let rustdoc_version = tool_version("rustdoc");
        let target = rustc_host();
        let features = features
            .iter()
            .map(|feature| format!("\"{feature}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let mut recipe = format!(
            "format = \"ashe-bridge\"\nversion = 2\nmodule = \"RustFixture\"\ntoolchain = \"nightly\"\ncargo_version = {cargo_version:?}\nrustdoc_version = {rustdoc_version:?}\nrustdoc_format_version = 61\ntarget = {target:?}\n\n[dependency]\ncrate = \"ashe_c2_api_fixture\"\nversion = \"=0.1.0\"\npath = \"../../tests/fixtures/rust_api_discovery\"\ndefault_features = false\nfeatures = [{features}]\n\n[discovery]\nkind = \"rustdoc.functions.v1\"\n"
        );
        for (rust_item, ashe_name, explicit_string) in bindings {
            recipe.push_str(&format!(
                "\n[[bindings]]\nrust_item = \"ashe_c2_api_fixture::{rust_item}\"\nashe_name = \"{ashe_name}\"\n"
            ));
            if *explicit_string {
                recipe.push_str("string_abi = \"ashe.string.v1\"\n");
            }
        }
        recipe
    }

    fn discover(&self, recipe: &str, offline: bool) -> Output {
        fs::write(self.0.join("AsheBridge.toml"), recipe).expect("write discovery recipe");
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command
            .args(["bridge", "discover", "AsheBridge.toml"])
            .env("CARGO_BUILD_TARGET", "wasm32-unknown-unknown")
            .current_dir(&self.0);
        if offline {
            command.arg("--offline");
        }
        command.output().expect("run Rust API discovery")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tool_version(tool: &str) -> String {
    let output = Command::new("rustup")
        .args(["run", "nightly", tool, "--version"])
        .output()
        .expect("run pinned tool version query");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("tool version is UTF-8")
        .trim()
        .to_owned()
}

fn rustc_host() -> String {
    let output = Command::new("rustup")
        .args(["run", "nightly", "rustc", "-vV"])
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

fn json(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "discovery failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("normalized inventory JSON")
}

fn binding<'a>(inventory: &'a serde_json::Value, item: &str) -> &'a serde_json::Value {
    inventory["bindings"]
        .as_array()
        .expect("bindings array")
        .iter()
        .find(|binding| binding["rust_item"] == format!("ashe_c2_api_fixture::{item}"))
        .expect("selected item appears in inventory")
}

#[test]
fn discovers_scalar_unit_and_explicit_string_candidates_deterministically() {
    let project = Project::new();
    let recipe = project.recipe(
        &["extra_api"],
        &[
            ("add", "add", false),
            ("scale", "scale", false),
            ("record", "record", false),
            ("normalize", "normalize", true),
            ("static_text", "staticText", true),
            ("nested_result", "nestedResult", false),
            ("generic", "generic", false),
            ("unsafe_value", "unsafeValue", false),
            ("async_value", "asyncValue", false),
            ("fixture_macro", "fixtureMacro", false),
            ("feature_only", "featureOnly", false),
            ("wasm_only", "wasmOnly", false),
        ],
    );
    let first = project.discover(&recipe, true);
    let first_inventory = json(&first);
    let second = project.discover(&recipe, true);
    let _ = json(&second);
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(
        binding(&first_inventory, "add")["classification"],
        "automatic"
    );
    assert_eq!(
        binding(&first_inventory, "add")["signature"],
        "fn(i64, i64) -> i64"
    );
    assert_eq!(
        binding(&first_inventory, "scale")["classification"],
        "automatic"
    );
    assert_eq!(
        binding(&first_inventory, "record")["signature"],
        "fn() -> ()"
    );
    assert_eq!(
        binding(&first_inventory, "record")["classification"],
        "automatic"
    );
    assert_eq!(
        binding(&first_inventory, "normalize")["classification"],
        "metadata_required",
        "{first_inventory}"
    );
    assert_eq!(
        binding(&first_inventory, "normalize")["signature"],
        "fn(&str) -> String"
    );
    assert_eq!(
        binding(&first_inventory, "static_text")["signature"],
        "fn(&'static str) -> &'static str"
    );
    assert_eq!(
        binding(&first_inventory, "static_text")["classification"],
        "rejected",
        "explicit static lifetimes must not collapse into the supported borrowed String shape"
    );
    assert_eq!(
        binding(&first_inventory, "nested_result")["signature"],
        "fn() -> core::result::Result<i64, ()>"
    );
    assert_eq!(
        binding(&first_inventory, "nested_result")["classification"],
        "rejected"
    );
    for item in [
        "generic",
        "unsafe_value",
        "async_value",
        "fixture_macro",
        "wasm_only",
    ] {
        assert_eq!(
            binding(&first_inventory, item)["classification"],
            "rejected",
            "{item}"
        );
    }
    assert!(
        binding(&first_inventory, "fixture_macro")["reason"]
            .as_str()
            .expect("macro diagnostic")
            .contains("not a free function")
    );
    assert_eq!(
        binding(&first_inventory, "feature_only")["classification"],
        "automatic"
    );
    assert!(
        first_inventory["crate"]["resolved_features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|feature| feature == "extra_api"))
    );
    assert!(project.0.join("Generated/AsheRust/RustFixture").is_dir());
    assert!(
        !project
            .0
            .join("Generated/AsheRust/RustFixture")
            .join("Sources/RustFixture.ashe")
            .exists()
    );
}

#[test]
fn cfg_and_features_are_applied_by_cargo_and_missing_items_fail_closed() {
    let project = Project::new();
    let disabled = project.recipe(&[], &[("feature_only", "featureOnly", false)]);
    let inventory = json(&project.discover(&disabled, true));
    assert_eq!(
        binding(&inventory, "feature_only")["classification"],
        "rejected"
    );
    assert!(
        binding(&inventory, "feature_only")["reason"]
            .as_str()
            .expect("diagnostic")
            .contains("cfg, and features")
    );

    let string_without_metadata = project.recipe(&[], &[("normalize", "normalize", false)]);
    let inventory = json(&project.discover(&string_without_metadata, true));
    assert_eq!(
        binding(&inventory, "normalize")["classification"],
        "metadata_required"
    );
    assert!(
        binding(&inventory, "normalize")["reason"]
            .as_str()
            .expect("String diagnostic")
            .contains("string_abi")
    );

    let host = rustc_host();
    let selected = if host.contains("aarch64") {
        "aarch64_only"
    } else if host.contains("x86_64") {
        "x86_64_only"
    } else {
        return;
    };
    let inactive = if selected == "aarch64_only" {
        "x86_64_only"
    } else {
        "aarch64_only"
    };
    let recipe = project.recipe(
        &[],
        &[
            (selected, "targetSelected", false),
            (inactive, "targetInactive", false),
        ],
    );
    let inventory = json(&project.discover(&recipe, true));
    assert_eq!(binding(&inventory, selected)["classification"], "automatic");
    assert_eq!(binding(&inventory, inactive)["classification"], "rejected");
}

#[cfg(unix)]
#[test]
fn discovery_rejects_cargo_target_symlinks_before_writing_outside_generation() {
    use std::os::unix::fs::symlink;

    for nested in [false, true] {
        let project = Project::new();
        let recipe = project.recipe(&[], &[("add", "add", false)]);
        let inventory = json(&project.discover(&recipe, true));
        let generated = project
            .0
            .join("Generated/AsheRust/RustFixture")
            .join(inventory["identity"].as_str().expect("recipe identity"));
        let target = generated.join("target");
        let outside = project.0.join(if nested {
            "outside-nested-target"
        } else {
            "outside-target"
        });
        fs::create_dir(&outside).expect("create external target destination");
        fs::remove_dir_all(&target).expect("remove generated Cargo target");
        if nested {
            fs::create_dir(&target).expect("recreate generated Cargo target");
            symlink(&outside, target.join(rustc_host())).expect("symlink nested target path");
        } else {
            symlink(&outside, &target).expect("symlink Cargo target root");
        }

        let output = project.discover(&recipe, true);
        assert!(
            !output.status.success(),
            "symlinked target unexpectedly passed"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("symlink"),
            "unexpected diagnostic: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_dir(&outside)
                .expect("read external destination")
                .count(),
            0,
            "Cargo wrote outside the generated directory"
        );
    }
}

#[test]
fn v2_discovery_recipe_does_not_make_ashe_check_run_cargo_or_generate_modules() {
    let project = Project::new();
    let recipe = project.recipe(&[], &[("add", "add", false)]);
    let inventory = json(&project.discover(&recipe, true));
    let generation = project
        .0
        .join("Generated/AsheRust/RustFixture")
        .join(inventory["identity"].as_str().expect("identity"));
    let lock_before = fs::read(generation.join("Cargo.lock")).expect("Cargo lock exists");
    let package = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .current_dir(&project.0)
        .output()
        .expect("run CLI");
    assert!(
        package.status.success(),
        "{}",
        String::from_utf8_lossy(&package.stderr)
    );
    assert_eq!(
        lock_before,
        fs::read(generation.join("Cargo.lock")).unwrap()
    );
}
