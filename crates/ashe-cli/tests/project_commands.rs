mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ashe-project-commands-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create test project");
        Self(path)
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).expect("create fixture directory");
        fs::write(path, contents).expect("write fixture");
    }

    fn command(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("run Ashe CLI")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn init_creates_a_buildable_package_and_test_fixture() {
    let project = Project::new();
    let initialized = project.command(&["init"]);
    assert!(
        initialized.status.success(),
        "{}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    assert!(project.0.join("Package.ashe").is_file());
    assert!(project.0.join("Sources/main.ashe").is_file());
    assert_eq!(
        fs::read(project.0.join("Tests/Smoke.expected")).unwrap(),
        b"smoke\n"
    );
    let checked = project.command(&["check"]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let tested = project.command(&["test"]);
    assert!(
        tested.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&tested.stdout),
        String::from_utf8_lossy(&tested.stderr)
    );
    assert!(String::from_utf8_lossy(&tested.stdout).contains("All 1 Ashe tests passed"));
}

#[test]
fn init_refuses_existing_files_without_modifying_them_or_leaving_partial_files() {
    let project = Project::new();
    project.write("Package.ashe", "owner content\n");
    let result = project.command(&["init"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("refusing to overwrite"));
    assert_eq!(
        fs::read(project.0.join("Package.ashe")).unwrap(),
        b"owner content\n"
    );
    assert!(!project.0.join("Sources").exists());
    assert!(!project.0.join("Tests").exists());
}

#[test]
fn test_sorts_cases_checks_output_and_exit_status_and_continues_after_failures() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write("Tests/z-last.ashe", "fn main() { print(\"last\") }");
    project.write("Tests/z-last.expected", "last\n");
    project.write("Tests/a-first.ashe", "fn main() { print(\"first\") }");
    project.write("Tests/a-first.expected", "first\n");
    project.write("Tests/nested/bad.ashe", "fn main() { print(\"wrong\") }");
    project.write("Tests/nested/bad.expected", "expected\n");

    let result = project.command(&["test"]);
    assert_eq!(result.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stdout.find("PASS Tests/a-first.ashe") < stdout.find("PASS Tests/z-last.ashe"));
    assert!(stdout.contains("PASS Tests/z-last.ashe"), "{stdout}");
    assert!(stderr.contains("FAIL Tests/nested/bad.ashe"), "{stderr}");
}

#[test]
fn test_accepts_an_expected_runtime_trap_exit_code() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write(
        "Tests/overflow.ashe",
        "fn add(left: Int, right: Int) -> Int { return left + right }\nfn main() { print(add(9223372036854775807, 1)) }",
    );
    project.write("Tests/overflow.expected", "");
    project.write("Tests/overflow.stderr", "");
    // LLVM's trap instruction may use different signals across targets.
    project.write("Tests/overflow.exit", "signal\n");
    let result = project.command(&["test"]);
    assert!(
        result.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn test_signal_exit_expectation_rejects_normal_exit() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write("Tests/normal.ashe", "fn main() {}");
    project.write("Tests/normal.expected", "");
    project.write("Tests/normal.exit", "signal\n");
    let result = project.command(&["test"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("expected process termination by signal")
    );
}

#[test]
fn test_rejects_invalid_sidecars_as_harness_errors() {
    let project = Project::new();
    project.write("Package.ashe", "package \"Demo\" { version \"1\" }");
    project.write("Tests/case.ashe", "fn main() {}");
    project.write("Tests/case.expected", "");
    project.write("Tests/case.exit", "256\n");
    let result = project.command(&["test"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("sidecars"));
}
