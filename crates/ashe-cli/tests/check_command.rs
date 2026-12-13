use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FILE_ID: AtomicUsize = AtomicUsize::new(0);

struct SourceFile(PathBuf);

impl SourceFile {
    fn new(source: &str) -> Self {
        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-cli-check-{}-{file_id}.ashe",
            std::process::id()
        ));
        fs::write(&path, source).expect("write temporary source");
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn run_check(path: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(path)
        .output()
        .expect("run ashe check")
}

#[test]
fn checks_a_valid_program() {
    let source = SourceFile::new(
        r#"fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1
    print("Hello, \(language)!")
    print(version)
}"#,
    );
    let output = run_check(source.path());

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}

#[test]
fn checks_optional_values_and_control_flow() {
    let source = SourceFile::new(
        r#"fn main() {
    const nickname: String? = nil
    const displayName = nickname ?? "Guest"
    if let name = nickname {
        print(name)
    } else {
        print(displayName)
    }
    while false {
        print(displayName)
    }
}"#,
    );
    let output = run_check(source.path());

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_lexical_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  §\n}");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:3:", source.path().display())));
    assert!(stderr.contains("lexical error"));
}

#[test]
fn reports_syntax_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  const value = }\n");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("expected an expression"));
}

#[test]
fn reports_semantic_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  print(missing)\n}");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("UnknownName"));
}

#[test]
fn missing_files_fail_with_a_path_and_read_error() {
    let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "ashe-cli-missing-{}-{file_id}.ashe",
        std::process::id()
    ));
    let output = run_check(&path);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&path.display().to_string()));
    assert!(stderr.contains("error reading source"));
}

#[test]
fn invalid_usage_returns_the_usage_exit_code() {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .output()
        .expect("run ashe without arguments");

    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: ashe check"));
}

#[test]
fn unsupported_commands_and_extra_arguments_return_usage() {
    let unsupported = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .output()
        .expect("run unsupported command");
    assert_eq!(unsupported.status.code(), Some(2));

    let source = SourceFile::new("fn main() {}");
    let extra_argument = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("unexpected")
        .output()
        .expect("run check with extra argument");
    assert_eq!(extra_argument.status.code(), Some(2));
}

#[test]
fn help_returns_success() {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("--help")
        .output()
        .expect("run ashe help");

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: ashe check"));
}
