//! Generated modules in `ashe symbols` (AI-2 phase 0b): listing, parity with
//! `ashe check` through semantic analysis, root forms, and read-only behavior.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::generated::*;
use super::support::*;

const INVALID: &[&str] = &["bridge.generated_module_invalid"];
const UNKNOWN_IMPORT: &[&str] = &["module.unknown_import"];

fn listed(root: &Path, module: &str) -> Vec<Value> {
    stdout_json(&symbols(root))["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .filter(|symbol| symbol["module"] == module)
        .cloned()
        .collect()
}

#[test]
fn v1_declarations_match_the_committed_document() {
    let expected: Value =
        serde_json::from_str(include_str!("../fixtures/symbols_bridge_v1.json")).expect("fixture");
    assert_eq!(Value::Array(listed(&v1(), "JSON")), expected);
}

#[test]
fn v2_declarations_are_listed_with_package_relative_files() {
    let root = v2();
    let records = listed(&root, "GeneratedRust");
    let summary: Vec<Value> = records
        .iter()
        .map(|symbol| {
            json!([
                symbol["id"],
                symbol["signature"],
                symbol["abi"],
                symbol["library"]
            ])
        })
        .collect();
    assert_eq!(
        Value::Array(summary),
        json!([
            ["Demo.GeneratedRust#enum:RustBridgeError", null, null, null],
            [
                "Demo.GeneratedRust#function:add",
                "fn add(_ arg0: borrow Int, _ arg1: borrow Int) throws RustBridgeError -> Int",
                null,
                null
            ]
        ])
    );
    let file = generation(&root).join("Sources/GeneratedRust.ashe");
    let relative = file.strip_prefix(&root).expect("inside package");
    for symbol in &records {
        assert_eq!(symbol["file"], relative.to_str().expect("UTF-8"));
    }
}

#[test]
fn output_does_not_depend_on_how_the_root_is_written() {
    for root in [v1(), v2()] {
        let canonical = root.canonicalize().expect("canonical root");
        let name = canonical.file_name().expect("name");
        let link = scratch("root-link");
        std::os::unix::fs::symlink(&canonical, &link).expect("link root");
        let run = |directory: &Path, argument: &Path| {
            let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
                .args(["symbols", "--format", "json"])
                .arg(argument)
                .current_dir(directory)
                .output()
                .expect("run symbols");
            assert_ran(&output);
            String::from_utf8(output.stdout).expect("UTF-8")
        };
        let parent = canonical.parent().expect("parent");
        let expected = run(parent, &canonical);
        assert!(!expected.contains(parent.to_str().expect("UTF-8")));
        for (directory, argument) in [
            (parent, Path::new(name)),
            (canonical.as_path(), Path::new(".")),
            (parent, link.as_path()),
        ] {
            assert_eq!(run(directory, argument), expected, "{argument:?}");
        }
    }
}

fn append(path: &Path, text: &str) {
    let mut contents = fs::read(path).expect("read file");
    contents.extend_from_slice(text.as_bytes());
    fs::write(path, contents).expect("write file");
}

/// Moves `path` to `destination` and leaves a symlink behind.
fn relink(path: &Path, destination: PathBuf) {
    fs::rename(path, &destination).expect("move path");
    std::os::unix::fs::symlink(destination, path).expect("link path");
}

/// Replaces a v1 generated source and records its new hash in the marker.
fn rewrite_v1_source(root: &Path, contents: &[u8]) {
    let generated = generation(root);
    let source = generated.join("Sources/JSON.ashe");
    let marker = generated.join(".ashe-generated");
    let hash = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let old = hash(&fs::read(&source).expect("read source"));
    let text = fs::read_to_string(&marker).expect("read marker");
    assert!(text.contains(&old));
    fs::write(&marker, text.replace(&old, &hash(contents))).expect("write marker");
    fs::write(source, contents).expect("write source");
}

type Change = fn(&Path);

#[test]
fn v1_outcomes_match_check() {
    let cases: &[(&str, Change, &[&str])] = &[
        ("valid", |_| {}, &[]),
        (
            "missing generation",
            |r| fs::remove_dir_all(r.join("Generated")).unwrap(),
            INVALID,
        ),
        (
            "missing file",
            |r| fs::remove_file(generation(r).join("src/lib.rs")).unwrap(),
            INVALID,
        ),
        (
            "modified source",
            |r| append(&generation(r).join("Sources/JSON.ashe"), "\n"),
            INVALID,
        ),
        (
            "modified metadata",
            |r| append(&generation(r).join("Sources/JSON.asheffi"), "x\n"),
            INVALID,
        ),
        (
            "invalid marker",
            |r| fs::write(generation(r).join(".ashe-generated"), "x").unwrap(),
            INVALID,
        ),
        (
            "invalid recipe",
            |r| fs::write(r.join("AsheBridge.toml"), "version = 1\n").unwrap(),
            INVALID,
        ),
        (
            "stale recipe",
            |r| {
                let recipe = r.join("AsheBridge.toml");
                let text = fs::read_to_string(&recipe)
                    .unwrap()
                    .replace("\"normalize\"", "\"compact\"");
                fs::write(recipe, text).unwrap();
            },
            INVALID,
        ),
        (
            "external source link",
            |r| relink(&generation(r).join("Sources/JSON.ashe"), scratch("moved")),
            INVALID,
        ),
        (
            "internal source link",
            |r| relink(&generation(r).join("Sources/JSON.ashe"), r.join("moved")),
            INVALID,
        ),
        (
            "external metadata link",
            |r| {
                relink(
                    &generation(r).join("Sources/JSON.asheffi"),
                    scratch("moved"),
                )
            },
            INVALID,
        ),
        (
            "external Sources link",
            |r| relink(&generation(r).join("Sources"), scratch("moved")),
            INVALID,
        ),
        (
            "internal Sources link",
            |r| relink(&generation(r).join("Sources"), r.join("moved")),
            INVALID,
        ),
        (
            "external src link",
            |r| relink(&generation(r).join("src"), scratch("moved")),
            INVALID,
        ),
        (
            "external Generated link",
            |r| relink(&r.join("Generated"), scratch("moved")),
            INVALID,
        ),
        (
            "linked recipe",
            |r| relink(&r.join("AsheBridge.toml"), scratch("moved")),
            INVALID,
        ),
        (
            "removed recipe",
            |r| fs::remove_file(r.join("AsheBridge.toml")).unwrap(),
            UNKNOWN_IMPORT,
        ),
        (
            "syntax error",
            |r| rewrite_v1_source(r, b"fn {"),
            &["parser.unexpected_token"],
        ),
        (
            "semantic error",
            |r| rewrite_v1_source(r, b"public fn f() -> Int { return missing }\n"),
            &["semantic.unknown_name"],
        ),
    ];
    for (label, change, expected) in cases {
        let root = v1();
        change(&root);
        assert_outcome(label, &root, expected);
    }
}

#[test]
fn v2_outcomes_match_check() {
    let cases: &[(&str, Change, &[&str])] = &[
        ("valid", |_| {}, &[]),
        (
            "missing generation",
            |r| fs::remove_dir_all(r.join("Generated")).unwrap(),
            UNKNOWN_IMPORT,
        ),
        (
            "missing file",
            |r| fs::remove_file(generation(r).join("src/lib.rs")).unwrap(),
            INVALID,
        ),
        (
            "modified source",
            |r| append(&generation(r).join("Sources/GeneratedRust.ashe"), "\n"),
            INVALID,
        ),
        (
            "modified metadata",
            |r| append(&generation(r).join("Sources/GeneratedRust.asheffi"), "\n"),
            INVALID,
        ),
        (
            "modified record",
            |r| append(&generation(r).join("generation.json"), "\n"),
            INVALID,
        ),
        (
            "invalid recipe",
            |r| fs::write(r.join("AsheBridge.toml"), "version = 2\n").unwrap(),
            INVALID,
        ),
        (
            "stale recipe bytes",
            |r| append(&r.join("AsheBridge.toml"), "# x\n"),
            INVALID,
        ),
        (
            "stale overlay",
            |r| append(&r.join("AsheRustBindings.toml"), "# x\n"),
            INVALID,
        ),
        (
            "stale manifest",
            |r| append(&r.join("Package.ashe"), "\n"),
            INVALID,
        ),
        (
            "local dependency drift",
            |r| append(&r.join("vendor/api/src/lib.rs"), "\n// x\n"),
            INVALID,
        ),
        // The target is part of the recipe identity, so another target has no generation.
        (
            "other target",
            |r| {
                let recipe = r.join("AsheBridge.toml");
                let text = fs::read_to_string(&recipe).unwrap();
                let line = text
                    .lines()
                    .find(|line| line.starts_with("target = "))
                    .unwrap()
                    .to_owned();
                fs::write(
                    recipe,
                    text.replace(&line, "target = \"riscv64gc-unknown-linux-gnu\""),
                )
                .unwrap();
            },
            UNKNOWN_IMPORT,
        ),
        (
            "external source link",
            |r| {
                relink(
                    &generation(r).join("Sources/GeneratedRust.ashe"),
                    scratch("moved"),
                )
            },
            INVALID,
        ),
        (
            "external Sources link",
            |r| relink(&generation(r).join("Sources"), scratch("moved")),
            INVALID,
        ),
        (
            "internal Sources link",
            |r| relink(&generation(r).join("Sources"), r.join("moved")),
            INVALID,
        ),
    ];
    for (label, change, expected) in cases {
        let root = v2();
        change(&root);
        assert_outcome(label, &root, expected);
    }
}

/// Every file and symlink under `root`, to prove nothing changes.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).expect("read directory") {
            let entry = entry.expect("entry");
            if entry.file_type().expect("type").is_dir() {
                entries.insert(entry.path(), Vec::new());
                pending.push(entry.path());
            } else {
                entries.insert(entry.path(), fs::read(entry.path()).expect("read"));
            }
        }
    }
    entries
}

/// With no tools on `PATH` and no Cargo or rustup home, discovery still
/// succeeds, ignores the build target, and leaves the package untouched.
#[test]
fn listing_needs_no_tools_and_writes_nothing() {
    for root in [v1(), v2()] {
        let before = snapshot(&root);
        let expected = symbols(&root);
        let isolated = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["symbols", "--format", "json", "."])
            .current_dir(&root)
            .env_clear()
            .env("PATH", "/nonexistent")
            .env("CARGO_HOME", "/nonexistent")
            .env("RUSTUP_HOME", "/nonexistent")
            .env("CARGO_BUILD_TARGET", "riscv64gc-unknown-linux-gnu")
            .output()
            .expect("run isolated symbols");
        assert_ran(&isolated);
        assert_eq!(isolated.stdout, expected.stdout);
        assert_eq!(snapshot(&root), before);
    }
}

/// Changing a generator input moves the generated file but keeps every id.
#[test]
fn ids_survive_regeneration() {
    let v1 = (v1(), "JSON");
    let recipe = v1.0.join("AsheBridge.toml");
    let changed = fs::read_to_string(&recipe)
        .unwrap()
        .replace("16777216", "1048576");
    let v2 = (v2(), "GeneratedRust");
    let before = [listed(&v1.0, v1.1), listed(&v2.0, v2.1)];
    fs::write(recipe, changed).unwrap();
    assert_ran(&ashe(&v1.0, &["bridge", "build", "AsheBridge.toml"]));
    append(&v2.0.join("vendor/api/src/lib.rs"), "\n// changed\n");
    generate_v2(&v2.0);
    for (before, (root, module)) in before.iter().zip([&v1, &v2]) {
        let after = listed(root, module);
        assert_eq!(before.len(), after.len());
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(old["id"], new["id"]);
            assert_ne!(old["file"], new["file"]);
        }
    }
}

fn write_dependency(root: &Path, name: &str, dependencies: &str) {
    fs::create_dir_all(root.join("Sources")).unwrap();
    fs::write(
        root.join("Package.ashe"),
        format!("package \"{name}\" {{\n    version \"0.1.0\"\n{dependencies}}}\n"),
    )
    .unwrap();
}

/// The compiler loads generated modules for the root package only, so a recipe
/// in a direct or transitive dependency changes neither command.
#[test]
fn dependency_bridges_are_ignored_as_check_ignores_them() {
    let workspace = scratch("dependencies");
    let (app, direct, transitive) = (
        workspace.join("app"),
        workspace.join("direct"),
        workspace.join("transitive"),
    );
    write_dependency(
        &app,
        "App",
        "    dependencies { package \"Direct\" path \"../direct\" }\n",
    );
    write_dependency(
        &direct,
        "Direct",
        "    dependencies { package \"Far\" path \"../transitive\" }\n",
    );
    write_dependency(&transitive, "Far", "");
    fs::write(app.join("Sources/main.ashe"), "fn main() {}\n").unwrap();
    for dependency in [&direct, &transitive] {
        fs::write(
            dependency.join("Sources/Lib.ashe"),
            "public fn lib() -> Int { return 1 }\n",
        )
        .unwrap();
        fs::write(dependency.join("AsheBridge.toml"), "version = 1\n").unwrap();
    }
    assert_outcome("unused dependency recipes", &app, &[]);
    assert_eq!(
        ids(&stdout_json(&symbols(&app))),
        ["App.main#function:main"]
    );
    fs::write(
        app.join("Sources/main.ashe"),
        "import Direct.JSON\nfn main() {}\n",
    )
    .unwrap();
    assert_outcome("dependency's generated module", &app, UNKNOWN_IMPORT);
}
