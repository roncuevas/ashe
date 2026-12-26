//! Generated modules are refused for every package in the graph, not only the
//! root, even when the generator is not keyed on `AsheBridge.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use ashe_loader::LoadError;
use ashe_modules::{ModuleId, ModuleSource};
use ashe_query::{QueryError, package_symbols};

fn write_graph(label: &str) -> (PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("query-graph-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let dependency = root.join("dep");
    fs::create_dir_all(root.join("Sources")).expect("root sources");
    fs::create_dir_all(dependency.join("Sources")).expect("dependency sources");
    fs::write(
        root.join("Package.ashe"),
        "package \"Root\" {\n    version \"0.1.0\"\n    dependencies { package \"Dep\" path \"./dep\" }\n}\n",
    )
    .expect("root manifest");
    fs::write(root.join("Sources/main.ashe"), "fn main() {}\n").expect("root source");
    fs::write(
        dependency.join("Package.ashe"),
        "package \"Dep\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("dependency manifest");
    fs::write(
        dependency.join("Sources/Lib.ashe"),
        "public fn lib() -> Int { return 1 }\n",
    )
    .expect("dependency source");
    (root, dependency)
}

/// A generated module for `package`, as a generator would supply it.
fn generated_module(package: &str) -> ModuleSource {
    let source = "fn generated() -> Int { return 1 }\n".to_owned();
    ModuleSource {
        id: ModuleId {
            package: package.to_owned(),
            logical_path: vec!["Generated".to_owned()],
        },
        display_path: "Generated/Generated.ashe".to_owned(),
        program: ashe_parser::parse(&source).expect("generated source parses"),
        source,
    }
}

fn refused_path(error: QueryError) -> (PathBuf, &'static str) {
    match error {
        QueryError::Load(LoadError::External { path, code, .. }) => (path, code),
        _ => panic!("expected an external refusal"),
    }
}

#[test]
fn generator_output_for_a_dependency_is_refused_naming_that_root() {
    let (root, dependency) = write_graph("dependency");
    let generator = |candidate: &Path, package: &str| -> Result<Vec<ModuleSource>, LoadError> {
        Ok(if candidate == dependency.as_path() {
            vec![generated_module(package)]
        } else {
            Vec::new()
        })
    };
    let (path, code) = refused_path(package_symbols(&root, &generator).expect_err("refused"));
    assert_eq!(code, "bridge.discovery_unavailable");
    assert_eq!(path, dependency);
}

#[test]
fn generator_output_for_the_root_is_refused() {
    let (root, _dependency) = write_graph("root");
    let expected_root = root.clone();
    let generator =
        move |candidate: &Path, package: &str| -> Result<Vec<ModuleSource>, LoadError> {
            Ok(if candidate == expected_root.as_path() {
                vec![generated_module(package)]
            } else {
                Vec::new()
            })
        };
    let (path, code) = refused_path(package_symbols(&root, &generator).expect_err("refused"));
    assert_eq!(code, "bridge.discovery_unavailable");
    assert_eq!(path, root);
}

#[test]
fn a_graph_without_generated_modules_is_listed() {
    let (root, _dependency) = write_graph("clean");
    let generator = |_: &Path, _: &str| -> Result<Vec<ModuleSource>, LoadError> { Ok(Vec::new()) };
    let Ok(records) = package_symbols(&root, &generator) else {
        panic!("graph without generated modules must be listed")
    };
    assert!(records.iter().any(|record| record.id.name == "main"));
}
