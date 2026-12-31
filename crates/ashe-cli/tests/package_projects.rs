mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ashe-package-cli-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create package root");
        Self(path)
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("fixture has parent"))
            .expect("create fixture parent");
        fs::write(path, contents).expect("write fixture");
    }

    fn command(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("run Ashe CLI in package root")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn runs_the_readme_local_dependency_example() {
    let project = Project::new();
    let readme = common::markdown_file("README.md");
    let mut written = 0;
    let mut lines = readme.lines();
    while let Some(line) = lines.next() {
        let Some(relative) = line.strip_prefix("```ashe package ") else {
            continue;
        };
        let mut contents = String::new();
        let mut closed = false;
        for line in lines.by_ref() {
            if line == "```" {
                closed = true;
                break;
            }
            contents.push_str(line);
            contents.push('\n');
        }
        assert!(closed, "unterminated README package source: {relative}");
        contents.pop();
        let relative = relative
            .strip_prefix("App/")
            .expect("README package path is under App/");
        project.write(relative, &contents);
        written += 1;
    }
    assert_eq!(written, 4, "README package example inventory changed");

    let output = project.command(&["run"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"42\n");
    assert!(output.stderr.is_empty());
    assert!(project.0.join("Package.lock").is_file());
}

#[test]
fn package_run_resolves_transitive_imports_and_writes_reproducible_lock() {
    let project = Project::new();
    project.write(
        "Package.ashe",
        "package \"Demo\" { version \"0.1.0\" dependencies { package \"Shared\" path \"deps/shared\" } }",
    );
    project.write(
        "deps/shared/Package.ashe",
        "package \"Shared\" { version \"1.2.0\" dependencies { package \"Math\" path \"../math\" } }",
    );
    project.write(
        "deps/math/Package.ashe",
        "package \"Math\" { version \"1.0.0\" }",
    );
    project.write(
        "deps/math/Sources/Core.ashe",
        "public fn twice(value: Int) -> Int { return value * 2 }",
    );
    project.write(
        "deps/shared/Sources/Scale.ashe",
        "import Math.Core\npublic fn scale(value: Int) -> Int { return twice(value) }",
    );
    project.write("deps/shared/Sources/main.ashe", "fn main() {}");
    project.write(
        "Sources/main.ashe",
        "import Shared.Scale\nfn main() { print(scale(21)) }",
    );

    let first = project.command(&["run"]);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(first.stdout, b"42\n");
    assert!(first.stderr.is_empty());
    let original_lock = fs::read(project.0.join("Package.lock")).expect("lockfile created");
    let expected_lock = concat!(
        "ashe-lock 1\n",
        "package \"Demo\" version \"0.1.0\"\n",
        "package \"Math\" version \"1.0.0\"\n",
        "package \"Shared\" version \"1.2.0\"\n",
        "dependency \"Demo\" -> \"Shared\" path \"deps/shared\"\n",
        "dependency \"Shared\" -> \"Math\" path \"../math\"\n",
    );
    assert_eq!(original_lock, expected_lock.as_bytes());

    let locked_run = project.command(&["run", "--locked"]);
    assert!(
        locked_run.status.success(),
        "{}",
        String::from_utf8_lossy(&locked_run.stderr)
    );
    assert_eq!(locked_run.stdout, b"42\n");
    assert_eq!(
        fs::read(project.0.join("Package.lock")).unwrap(),
        original_lock
    );

    let built = project.command(&["build", "--locked"]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    assert!(project.0.join(".ashe/build/ashe").is_file());
}

#[test]
fn locked_package_build_reports_stale_lock_without_rewriting_it() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write("Sources/main.ashe", "fn main() { print(7) }");
    let initial = project.command(&["run"]);
    assert!(
        initial.status.success(),
        "{}",
        String::from_utf8_lossy(&initial.stderr)
    );
    let lock_path = project.0.join("Package.lock");
    let original = fs::read(&lock_path).unwrap();
    project.write("Package.ashe", "package \"Demo\" { version \"2\" }");

    let stale = project.command(&["run", "--locked", "--diagnostics", "json"]);
    assert_eq!(stale.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&stale.stderr);
    assert!(diagnostic.contains("package.error"), "{diagnostic}");
    assert!(diagnostic.contains("lockfile is stale"), "{diagnostic}");
    assert_eq!(fs::read(lock_path).unwrap(), original);
}

#[test]
fn package_manifest_errors_have_source_locations_and_single_file_compatibility_remains() {
    let project = Project::new();
    project.write(
        "Package.ashe",
        "package \"Demo\" {\n version \"1\"\n dependencies { package \"Bad\" path \"/tmp/no\" }\n}",
    );
    project.write("Sources/main.ashe", "fn main() {}");
    let invalid = project.command(&["check", "--diagnostics", "json"]);
    assert_eq!(invalid.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&invalid.stderr);
    assert!(diagnostic.contains("package.error"), "{diagnostic}");
    assert!(diagnostic.contains("\"line\":3"), "{diagnostic}");

    let source = common::SourceFile::new("fn main() { print(42) }");
    let standalone = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run standalone file after package mode");
    assert!(standalone.status.success());
    assert_eq!(standalone.stdout, b"42\n");
}

#[test]
fn bundled_standard_modules_compile_as_regular_imported_ashe_sources() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write(
        "Sources/main.ashe",
        r#"import Std.Collections
import Std.Math
import Std.Text

fn main() {
    print(minInt(4, 9))
    print(maxInt(4, 9))
    print(absInt(-7))
    print(scalarCount("Aé🙂"))
    print(contains("Aé🙂", '🙂'))
    const values = [12, 18]
    print(isEmpty(values))
    if const value = first(values) {
        print(value)
    } else {
        print(0)
    }
    const words = ["first", "second"]
    print(first(words) ?? "empty")
}"#,
    );
    let output = project.command(&["run"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"4\n9\n7\n3\ntrue\nfalse\n12\nfirst\n");
}

#[test]
fn standard_module_imports_reject_unknown_paths_with_a_deterministic_diagnostic() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write("Sources/main.ashe", "import Std.NoSuchModule\nfn main() {}");
    let result = project.command(&["check", "--diagnostics", "json"]);
    assert_eq!(result.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(diagnostic.contains("module.unknown_import"), "{diagnostic}");
    assert!(diagnostic.contains("Std.NoSuchModule"), "{diagnostic}");
}
