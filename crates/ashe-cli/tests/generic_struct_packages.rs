//! CORE-3c-3.2 across modules and packages: constructors of generic structs resolve through
//! imports, respect visibility, keep same-spelled declarations apart, and follow the alias rules.
//! Until CORE-3c-3.5 every generic declaration still reports the temporary boundary, so an
//! accepted construction or scalar field read is observed as "only the boundary", as in the
//! single-file tests.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use common::Ordering;

const BOUNDARY: &str = "semantic.generic_declaration_unsupported";
const FIELD: &str = "semantic.generic_field_unsupported";

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = common::NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-generic-struct-packages-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create package root");
        Self(path)
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("fixture has parent"))
            .expect("create fixture parent");
        fs::write(path, contents).expect("write fixture");
    }

    /// A root package `Demo` with the given dependency packages, each `(name, path)`.
    fn manifest(&self, dependencies: &[(&str, &str)]) {
        let mut manifest = String::from("package \"Demo\" { version \"1\"");
        if !dependencies.is_empty() {
            manifest.push_str(" dependencies {");
            for (name, path) in dependencies {
                manifest.push_str(&format!(" package \"{name}\" path \"{path}\""));
            }
            manifest.push_str(" }");
        }
        manifest.push_str(" }");
        self.write("Package.ashe", &manifest);
    }

    /// A dependency package whose manifest name matches the declared dependency name.
    fn dependency(&self, name: &str, path: &str, source: &str) {
        self.write(
            &format!("{path}/Package.ashe"),
            &format!("package \"{name}\" {{ version \"1\" }}"),
        );
        self.write(&format!("{path}/Sources/Boxes.ashe"), source);
    }

    fn check(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["check", "--diagnostics", "json"])
            .current_dir(&self.0)
            .output()
            .expect("run ashe check in package root")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The diagnostic codes of a `check` run, sorted and without duplicates.
fn codes(output: &Output) -> Vec<String> {
    let text = String::from_utf8_lossy(&output.stderr);
    let mut found: Vec<String> = text
        .split("\"code\":\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_owned))
        .collect();
    found.sort();
    found.dedup();
    found
}

fn only_boundary(output: &Output) -> bool {
    codes(output) == [BOUNDARY]
}

const BOX_PUBLIC: &str = "public struct Box<T> { value: T }\n";

#[test]
fn a_constructor_resolves_through_an_import_from_another_module() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Boxes.ashe", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Boxes\nfn main() {\n    const b = Box(value: 1)\n}\n",
    );
    let output = project.check();
    assert!(only_boundary(&output), "{:?}", codes(&output));
}

#[test]
fn a_constructor_resolves_through_a_dependency_package() {
    let project = Project::new();
    project.manifest(&[("Lib", "deps/lib")]);
    project.dependency("Lib", "deps/lib", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Lib.Boxes\nfn main() {\n    const b = Box(value: 1)\n}\n",
    );
    let output = project.check();
    assert!(only_boundary(&output), "{:?}", codes(&output));
}

#[test]
fn a_scalar_field_read_of_an_imported_instance_is_only_the_boundary() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Boxes.ashe", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Boxes\nfn main() {\n    const b = Box(value: 1)\n    const v: Int = b.value\n}\n",
    );
    let output = project.check();
    assert!(only_boundary(&output), "{:?}", codes(&output));
}

#[test]
fn a_scalar_field_read_through_a_dependency_package_is_only_the_boundary() {
    let project = Project::new();
    project.manifest(&[("Lib", "deps/lib")]);
    project.dependency("Lib", "deps/lib", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Lib.Boxes\nfn main() {\n    const b = Box(value: 1)\n    const v: Int = b.value\n}\n",
    );
    let output = project.check();
    assert!(only_boundary(&output), "{:?}", codes(&output));
}

#[test]
fn a_managed_field_read_of_an_imported_instance_adds_one_field_diagnostic() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Boxes.ashe", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Boxes\nfn main() {\n    const b = Box(value: \"Ashe\")\n    const v = b.value\n}\n",
    );
    let output = project.check();
    assert_eq!(codes(&output), [BOUNDARY, FIELD], "{:?}", codes(&output));
}

#[test]
fn a_private_generic_struct_is_not_constructible_from_another_module() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Boxes.ashe", "private struct Box<T> { value: T }\n");
    project.write(
        "Sources/main.ashe",
        "import Boxes\nfn main() {\n    const b = Box(value: 1)\n}\n",
    );
    let output = project.check();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        codes(&output).contains(&"module.inaccessible_symbol".to_owned()),
        "{:?}",
        codes(&output)
    );
}

// Two packages declare `Box<T>`. A value of one package's `Box<Int>` is not a value of the other's,
// and the instance of each is registered under its own canonical declaration.
#[test]
fn same_spelled_generic_structs_of_two_packages_are_distinct_types() {
    let project = Project::new();
    project.manifest(&[("Left", "deps/left"), ("Right", "deps/right")]);
    project.dependency("Left", "deps/left", BOX_PUBLIC);
    project.dependency("Right", "deps/right", BOX_PUBLIC);
    project.write(
        "deps/left/Sources/Makers.ashe",
        "import Boxes\npublic fn make(value: Int) -> Box<Int> { return Box(value: value) }\n",
    );
    project.write(
        "deps/right/Sources/Makers.ashe",
        "import Boxes\npublic fn make(value: Int) -> Box<Int> { return Box(value: value) }\n",
    );

    // The parameter type is written in a signature: body annotations of imported names are a
    // known resolver gap (see the ignored test below), so the identity check uses signatures.
    project.write(
        "Sources/main.ashe",
        "import Left.Boxes\nimport Left.Makers\nfn expect(value: Box<Int>) {}\nfn main() {\n    expect(make(1))\n}\n",
    );
    let same = project.check();
    assert!(only_boundary(&same), "{:?}", codes(&same));

    project.write(
        "Sources/main.ashe",
        "import Left.Boxes\nimport Right.Makers\nfn expect(value: Box<Int>) {}\nfn main() {\n    expect(make(1))\n}\n",
    );
    let other = project.check();
    assert!(
        codes(&other).contains(&"semantic.type_mismatch".to_owned()),
        "{:?}",
        codes(&other)
    );
}

// Two imports of same-named generic structs make the name ambiguous, as for concrete structs.
#[test]
fn same_named_generic_imports_from_two_packages_are_ambiguous() {
    let project = Project::new();
    project.manifest(&[("Left", "deps/left"), ("Right", "deps/right")]);
    project.dependency("Left", "deps/left", BOX_PUBLIC);
    project.dependency("Right", "deps/right", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Left.Boxes\nimport Right.Boxes\nfn main() {\n    const b = Box(value: 1)\n}\n",
    );
    let output = project.check();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        codes(&output)
            .iter()
            .any(|code| code.starts_with("module.")),
        "{:?}",
        codes(&output)
    );
}

// Moving a declaration to another module, with its import, keeps the constructor's diagnostics.
#[test]
fn moving_a_declaration_to_another_module_keeps_its_constructor_diagnostics() {
    let single = Project::new();
    single.manifest(&[]);
    single.write(
        "Sources/main.ashe",
        "struct Box<T> { value: T }\nfn main() {\n    const b = Box(value: nil)\n}\n",
    );
    let split = Project::new();
    split.manifest(&[]);
    split.write("Sources/Boxes.ashe", BOX_PUBLIC);
    split.write(
        "Sources/main.ashe",
        "import Boxes\nfn main() {\n    const b = Box(value: nil)\n}\n",
    );
    let single_codes = codes(&single.check());
    let split_codes = codes(&split.check());
    assert_eq!(single_codes, split_codes);
    assert!(
        split_codes.contains(&"semantic.cannot_infer_nil".to_owned()),
        "{split_codes:?}"
    );
}

// A transparent alias is accepted in a signature and as the expected type of a return.
#[test]
fn a_transparent_alias_is_valid_in_signatures_and_expected_returns() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Boxes.ashe", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Boxes\ntypealias IntBox = Box<Int>\nfn make(value: Int) -> IntBox { return Box(value: value) }\nfn read(box: IntBox) -> Int { return 0 }\nfn main() {}\n",
    );
    let output = project.check();
    assert!(only_boundary(&output), "{:?}", codes(&output));
}

// Constructing through an alias has no constructor: the rejection is located at the alias name.
#[test]
fn construction_through_an_alias_is_rejected_at_the_alias() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Boxes.ashe", BOX_PUBLIC);
    project.write(
        "Sources/main.ashe",
        "import Boxes\ntypealias IntBox = Box<Int>\nfn main() {\n    const b = IntBox(value: 1)\n}\n",
    );
    let output = project.check();
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("\"code\":\"semantic.unknown_function\""),
        "{text}"
    );
    assert!(text.contains("unknown function `IntBox`"), "{text}");
}

// Known gap, tracked separately from CORE-3c-3.2: the module resolver rewrites the initializer of a
// binding but not its type annotation, so an imported name in a body annotation is unknown.
// The reproducer is a concrete struct, so the gap is not specific to generics.
#[test]
#[ignore = "known resolver gap: body type annotations do not see imported names"]
fn imported_type_annotations_in_bodies_are_resolved() {
    let project = Project::new();
    project.manifest(&[]);
    project.write("Sources/Points.ashe", "public struct Point { x: Int }\n");
    project.write(
        "Sources/main.ashe",
        "import Points\nfn main() {\n    const p: Point = Point(x: 1)\n}\n",
    );
    let output = project.check();
    assert!(output.status.success(), "{:?}", codes(&output));
}
