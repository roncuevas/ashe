//! Contract tests for `ashe symbols` (AI-2 slice 1): worked example, determinism,
//! read-only behavior, negative cases, bridge refusal, and argument handling.

use std::fs;
use std::path::{Path, PathBuf};

use super::support::*;
use serde_json::{Value, json};

/// The hand-written section 9 expectation for `Sources/Geometry/Point.ashe`.
fn section_nine_symbols() -> Value {
    json!([
        {
            "id": "ModulesBasic.Geometry.Point#struct:Point",
            "package": "ModulesBasic", "module": "Geometry.Point",
            "namespace": "type", "kind": "struct", "name": "Point",
            "visibility": "public", "signature": null, "abi": null, "library": null,
            "file": "Sources/Geometry/Point.ashe",
            "range": { "start": 7, "end": 46 },
            "location": { "line": 1, "column": 8 }
        },
        {
            "id": "ModulesBasic.Geometry.Point#function:manhattan",
            "package": "ModulesBasic", "module": "Geometry.Point",
            "namespace": "value", "kind": "function", "name": "manhattan",
            "visibility": "public", "signature": "fn manhattan(_ point: borrow Point) -> Int",
            "abi": null, "library": null,
            "file": "Sources/Geometry/Point.ashe",
            "range": { "start": 55, "end": 128 },
            "location": { "line": 6, "column": 8 }
        },
        {
            "id": "ModulesBasic.Geometry.Point#function:origin",
            "package": "ModulesBasic", "module": "Geometry.Point",
            "namespace": "value", "kind": "function", "name": "origin",
            "visibility": "public", "signature": "fn origin() -> Point",
            "abi": null, "library": null,
            "file": "Sources/Geometry/Point.ashe",
            "range": { "start": 137, "end": 190 },
            "location": { "line": 10, "column": 8 }
        }
    ])
}

#[test]
fn modules_basic_point_matches_the_section_nine_example() {
    let output = symbols(&corpus("modules_basic"));
    let value = stdout_json(&output);
    assert_eq!(value["schemaVersion"], json!(1));
    assert_eq!(value["command"], json!("symbols"));
    assert_eq!(value["success"], json!(true));
    let point: Vec<Value> = value["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .filter(|symbol| symbol["file"] == "Sources/Geometry/Point.ashe")
        .cloned()
        .collect();
    assert_eq!(Value::Array(point), section_nine_symbols());
}

#[test]
fn whole_package_lists_every_module_in_sorted_order() {
    let value = stdout_json(&symbols(&corpus("modules_basic")));
    assert_eq!(
        ids(&value),
        [
            "ModulesBasic.Geometry.Point#struct:Point",
            "ModulesBasic.Geometry.Point#function:manhattan",
            "ModulesBasic.Geometry.Point#function:origin",
            "ModulesBasic.Text.Label#function:describe",
            "ModulesBasic.main#function:main",
        ]
    );
}

#[test]
fn output_is_identical_across_runs_and_tree_copies() {
    let first = symbols(&corpus("modules_basic")).stdout;
    for _ in 0..2 {
        assert_eq!(symbols(&corpus("modules_basic")).stdout, first);
    }
    let copy = copy_tree(&corpus("modules_basic"), "determinism-copy");
    assert_eq!(symbols(&copy).stdout, first, "absolute paths must not leak");
}

#[test]
fn query_leaves_the_package_tree_and_lockfile_unchanged() {
    let root = copy_tree(&corpus("modules_basic"), "read-only");
    let before = snapshot(&root);
    let output = symbols(&root);
    assert!(output.status.success());
    assert_eq!(snapshot(&root), before);
}

#[test]
fn query_never_creates_a_missing_lockfile() {
    let root = write_package("no-lock", &[("Main.ashe", "fn main() {}\n")]);
    assert!(!root.join("Package.lock").exists());
    let _ = stdout_json(&symbols(&root));
    assert!(!root.join("Package.lock").exists());
}

#[test]
fn private_cross_module_access_fails_closed() {
    let output = symbols(&corpus("modules_private_access"));
    assert_eq!(failure_codes(&output), ["module.inaccessible_symbol"]);
}

#[test]
fn unknown_name_fails_closed_without_a_symbol_list() {
    let root = write_package(
        "unknown-name",
        &[("Main.ashe", "fn f() -> Int {\n    return missing\n}\n")],
    );
    assert_eq!(failure_codes(&symbols(&root)), ["semantic.unknown_name"]);
}

#[test]
fn bridge_recipe_fails_closed_until_phase_zero_b() {
    let root = write_package("bridge", &[("Main.ashe", "fn f() -> Int { return 1 }\n")]);
    fs::write(root.join("AsheBridge.toml"), "version = 1\n").expect("write recipe");
    assert_eq!(
        failure_codes(&symbols(&root)),
        ["bridge.discovery_unavailable"]
    );
}

#[test]
fn only_the_two_flag_positions_are_accepted() {
    let root = corpus("modules_basic");
    let text = std::process::Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["symbols", "--format", "text"])
        .arg(&root)
        .output()
        .expect("run");
    assert_eq!(text.status.code(), Some(2));

    let not_a_package = write_package("not-package", &[]);
    fs::remove_file(not_a_package.join("Package.ashe")).expect("remove manifest");
    let output = symbols(&not_a_package);
    assert_eq!(output.status.code(), Some(2));
}

/// Copies a directory tree into a fresh temporary directory and returns its root.
fn copy_tree(source: &Path, label: &str) -> PathBuf {
    let destination = write_package(label, &[]);
    copy_into(source, &destination);
    destination
}

fn copy_into(source: &Path, destination: &Path) {
    for entry in fs::read_dir(source).expect("read source directory") {
        let entry = entry.expect("entry");
        let target = destination.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            fs::create_dir_all(&target).expect("create directory");
            copy_into(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

/// Every file under `root` with its bytes, for before/after comparison.
fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    files
}

fn collect(root: &Path, directory: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
    for entry in fs::read_dir(directory).expect("read directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            collect(root, &path, files);
        } else {
            let relative = path.strip_prefix(root).expect("under root").to_path_buf();
            files.push((relative, fs::read(&path).expect("read file")));
        }
    }
}
