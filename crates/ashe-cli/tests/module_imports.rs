mod common;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ashe-modules-{}-{id}", std::process::id()));
        fs::create_dir_all(path.join("Sources")).expect("create project sources");
        Self(path)
    }

    fn write(&self, relative_path: &str, contents: &str) {
        let path = self.0.join(relative_path);
        fs::create_dir_all(path.parent().expect("fixture has parent"))
            .expect("create fixture directory");
        fs::write(path, contents).expect("write module fixture");
    }

    fn main_source(&self) -> PathBuf {
        self.0.join("Sources/main.ashe")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn imports_public_functions_generic_functions_and_types_into_native_builds() {
    let project = Project::new();
    project.write(
        "Sources/Geometry/Point.ashe",
        r#"public struct Point { x: Int }
public fn double(value: Int) -> Int { return value * 2 }
public fn identity<T>(value: T) -> T { return value }"#,
    );
    project.write(
        "Sources/main.ashe",
        r#"import Geometry.Point
fn main() {
    const point = Point(x: double(identity(21)))
    print(point.x)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(project.main_source())
        .output()
        .expect("run a program that imports modules");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"42\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_private_and_ambiguous_imports_with_source_locations() {
    let private_project = Project::new();
    private_project.write("Sources/Math.ashe", "private fn hidden() {}\n");
    private_project.write("Sources/main.ashe", "import Math\nfn main() { hidden() }\n");
    let private = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(private_project.main_source())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("check an inaccessible imported symbol");
    assert_eq!(private.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&private.stderr);
    assert!(
        diagnostic.contains("module.inaccessible_symbol"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("private function `hidden`"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("Sources/main.ashe"), "{diagnostic}");
    assert!(diagnostic.contains("\"line\":2"), "{diagnostic}");

    let ambiguous_project = Project::new();
    ambiguous_project.write("Sources/First.ashe", "public fn same() {}\n");
    ambiguous_project.write("Sources/Second.ashe", "public fn same() {}\n");
    ambiguous_project.write(
        "Sources/main.ashe",
        "import First\nimport Second\nfn main() {}\n",
    );
    let ambiguous = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(ambiguous_project.main_source())
        .output()
        .expect("check ambiguous imports");
    assert_eq!(ambiguous.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&ambiguous.stderr).contains("ambiguous"));

    let private_type_project = Project::new();
    private_type_project.write("Sources/Geometry.ashe", "private struct Point { x: Int }\n");
    private_type_project.write(
        "Sources/main.ashe",
        "import Geometry\nfn main() { const point = Point(x: 1) }\n",
    );
    let private_type = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(private_type_project.main_source())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("check a private imported struct");
    assert_eq!(private_type.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&private_type.stderr);
    assert!(
        diagnostic.contains("module.inaccessible_symbol"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("private type `Point`"), "{diagnostic}");
}

#[test]
fn single_file_programs_keep_the_existing_entry_path() {
    let source = common::SourceFile::new("fn main() { print(42) }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run a legacy single-file program");
    assert!(output.status.success());
    assert_eq!(output.stdout, b"42\n");
    assert!(output.stderr.is_empty());
}
