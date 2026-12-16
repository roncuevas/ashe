use super::common::*;
use std::process::Command;

#[test]
fn reports_the_cli_version_with_long_and_short_flags() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg(flag)
            .output()
            .expect("run ashe version command");

        assert!(output.status.success(), "{flag} should succeed");
        assert_eq!(
            String::from_utf8(output.stdout).expect("version output is UTF-8"),
            format!("ashe {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(output.stderr.is_empty());
    }
}
#[test]
fn checks_a_valid_program() {
    let source = SourceFile::new(
        r#"fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1
    print("Hello, \(language)!")
    print(version)
    const maybeName: String? = language
    const displayName = maybeName ?? "Guest"
    if const name = maybeName {
        print(name)
    } else {
        print(displayName)
    }
    const absent: String? = nil
    print(absent ?? displayName)
}"#,
    );
    let output = run_check(source.path());

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}
#[test]
fn check_validates_llvm_ir_without_needing_a_native_toolchain() {
    let source = SourceFile::new(
        r#"fn main() {
    const answer = 40 + 2
    print(answer)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .env("PATH", "")
        .output()
        .expect("run ashe check without a native toolchain on PATH");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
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
