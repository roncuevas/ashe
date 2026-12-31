//! The injected generator supplies the root package's modules, as in `check`;
//! it is not asked about dependencies.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use ashe_loader::LoadError;
use ashe_modules::{ModuleId, ModuleSource};
use ashe_query::package_symbols;

fn write_graph(label: &str) -> PathBuf {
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
    root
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
        names: None,
    }
}

#[test]
fn generator_modules_are_listed_for_the_root_only() {
    let root = write_graph("generated");
    let asked = RefCell::new(Vec::new());
    let generator = |candidate: &Path, package: &str| -> Result<Vec<ModuleSource>, LoadError> {
        asked
            .borrow_mut()
            .push((candidate.to_path_buf(), package.to_owned()));
        Ok(vec![generated_module(package)])
    };
    let Ok(records) = package_symbols(&root, &generator) else {
        panic!("generated modules must be listed")
    };
    let ids: Vec<String> = records
        .iter()
        .map(|record| format!("{}.{}", record.id.module_text(), record.id.name))
        .collect();
    assert_eq!(ids, ["Generated.generated", "main.main"]);
    assert_eq!(asked.into_inner(), [(root, "Root".to_owned())]);
}

#[test]
fn a_generator_error_produces_no_listing() {
    let root = write_graph("failing");
    let generator = |path: &Path, _: &str| -> Result<Vec<ModuleSource>, LoadError> {
        Err(LoadError::External {
            path: path.to_path_buf(),
            code: "bridge.generated_module_invalid",
            message: "stale".to_owned(),
        })
    };
    assert!(package_symbols(&root, &generator).is_err());
}
