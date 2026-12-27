//! Fixtures and helpers for the generated-module tests. Each recipe version is
//! generated once per test binary and copied per case.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

use super::support::*;

const RECIPE_V1: &str = include_str!("../fixtures/bridge_v1.toml");
const TOOLCHAIN: &str = "nightly-2026-12-16";

pub const V1_MAIN: &str = "import JSON\nfn main() {}\n";
pub const V2_MAIN: &str = "import GeneratedRust\nfn main() {}\n";

static NEXT_COPY: AtomicUsize = AtomicUsize::new(0);

pub fn scratch(label: &str) -> PathBuf {
    let id = NEXT_COPY.fetch_add(1, Ordering::Relaxed);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("generated-{label}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    path
}

fn copy(from: &Path, to: &Path, skip_target: bool) {
    fs::create_dir_all(to).expect("create copy directory");
    for entry in fs::read_dir(from).expect("read source directory") {
        let entry = entry.expect("directory entry");
        let destination = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            if !(skip_target && entry.file_name() == "target") {
                copy(&entry.path(), &destination, skip_target);
            }
        } else {
            fs::copy(entry.path(), destination).expect("copy file");
        }
    }
}

pub fn ashe(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run ashe")
}

pub fn assert_ran(output: &Output) {
    assert!(output.status.success(), "{}", stderr(output));
}

fn base(label: &str, main: &str, recipe: &str) -> PathBuf {
    let root = scratch(label);
    fs::create_dir_all(root.join("Sources")).expect("create sources");
    fs::write(
        root.join("Package.ashe"),
        "package \"Demo\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write manifest");
    fs::write(root.join("Sources/main.ashe"), main).expect("write source");
    fs::write(root.join("AsheBridge.toml"), recipe).expect("write recipe");
    root
}

/// A fresh copy of a built v1 package. Discovery never reads the compiled
/// sidecar, so Cargo's `target/` is left out.
pub fn v1() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    let built = BUILT.get_or_init(|| {
        let root = base("v1-base", V1_MAIN, RECIPE_V1);
        assert_ran(&ashe(&root, &["bridge", "build", "AsheBridge.toml"]));
        root
    });
    let root = scratch("v1");
    copy(built, &root, true);
    root
}

fn host() -> String {
    let output = Command::new("rustc")
        .args([format!("+{TOOLCHAIN}").as_str(), "-vV"])
        .output()
        .expect("run pinned rustc");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .expect("rustc reports its host")
        .to_owned()
}

pub fn generate_v2(root: &Path) {
    assert_ran(&ashe(
        root,
        &[
            "bridge",
            "generate",
            "AsheBridge.toml",
            "--bindings",
            "AsheRustBindings.toml",
            "--offline",
        ],
    ));
}

/// A fresh copy of a generated v2 package binding one fixture function.
pub fn v2() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    let built = BUILT.get_or_init(|| {
        let recipe = format!(
            "format = \"ashe-bridge\"\nversion = 2\nmodule = \"GeneratedRust\"\ntoolchain = \"{TOOLCHAIN}\"\ncargo_version = \"cargo 1.102.0-nightly (7eba9fe95 2026-12-11)\"\nrustdoc_version = \"rustdoc 1.102.0-nightly (2c3183f9c 2026-12-15)\"\nrustdoc_format_version = 61\ntarget = \"{}\"\n\n[dependency]\ncrate = \"ashe_c2_generation_fixture\"\nversion = \"=0.1.0\"\npath = \"vendor/api\"\ndefault_features = false\nfeatures = []\n\n[discovery]\nkind = \"rustdoc.functions.v1\"\n\n[[bindings]]\nrust_item = \"ashe_c2_generation_fixture::add\"\nashe_name = \"add\"\n",
            host()
        );
        let root = base("v2-base", V2_MAIN, &recipe);
        fs::write(
            root.join("AsheRustBindings.toml"),
            "format = \"ashe-rust-bindings\"\nversion = 1\ndiscovery_recipe = \"AsheBridge.toml\"\n\n[[functions]]\nashe_name = \"add\"\nthrows = \"RustBridgeError\"\n",
        )
        .expect("write overlay");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust_api_generation");
        copy(&fixture, &root.join("vendor/api"), true);
        generate_v2(&root);
        root
    });
    let root = scratch("v2");
    copy(built, &root, false);
    root
}

/// The generation directory holding the generated `Sources/` of a package.
pub fn generation(root: &Path) -> PathBuf {
    fn find(directory: &Path) -> Option<PathBuf> {
        if directory.join(".ashe-generated").is_file() {
            return Some(directory.to_path_buf());
        }
        fs::read_dir(directory)
            .ok()?
            .filter_map(|entry| find(&entry.ok()?.path()))
            .next()
    }
    find(&root.join("Generated")).expect("generation directory")
}

/// Sorted codes `check` reports; empty when it succeeds.
pub fn check_codes(root: &Path) -> Vec<String> {
    let output = ashe(root, &["check", ".", "--diagnostics", "json"]);
    if output.status.success() {
        return Vec::new();
    }
    let envelope: Value = serde_json::from_slice(&output.stderr).expect("check envelope");
    let mut codes: Vec<String> = envelope["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().expect("code").to_owned())
        .collect();
    codes.sort();
    codes
}

/// Asserts that `check` and `symbols` both report exactly `expected`.
pub fn assert_outcome(label: &str, root: &Path, expected: &[&str]) {
    assert_eq!(check_codes(root), expected, "check: {label}");
    let output = symbols(root);
    if expected.is_empty() {
        assert!(output.status.success(), "{label}: {}", stderr(&output));
    } else {
        let mut codes = failure_codes(&output);
        codes.sort();
        assert_eq!(codes, expected, "symbols: {label}");
    }
}
