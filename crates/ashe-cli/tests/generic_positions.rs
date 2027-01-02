//! CORE-3c-3.4 through the CLI. A generic struct instance in a blocked position (an expression
//! statement or an async signature) reports `semantic.generic_position_unsupported` once, beside
//! the declaration boundary. Nothing is executed, and the non-generic control checks cleanly.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const BOUNDARY: &str = "semantic.generic_declaration_unsupported";
const POSITION: &str = "semantic.generic_position_unsupported";

fn ashe(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(arguments)
        .output()
        .expect("run ashe")
}

fn write(directory: &Path, source: &str) -> std::path::PathBuf {
    fs::create_dir_all(directory).expect("create test directory");
    let path = directory.join("main.ashe");
    fs::write(&path, source).expect("write source");
    path
}

fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn root(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "ashe-generic-positions-{name}-{}",
        std::process::id()
    ))
}

#[test]
fn a_blocked_expression_statement_reports_once_beside_the_boundary() {
    let root = root("statement");
    let source = write(
        &root,
        "struct Box<T> { value: T }\nfn main() {\n    Box(value: 1)\n}\n",
    );
    let executable = root.join("main.bin");

    let check = ashe(&["check", source.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success());
    let text = combined(&check);
    assert_eq!(text.matches(POSITION).count(), 1, "{text}");
    assert_eq!(text.matches(BOUNDARY).count(), 1, "{text}");

    let build = ashe(&[
        "build",
        source.to_str().unwrap(),
        "-o",
        executable.to_str().unwrap(),
        "--diagnostics",
        "json",
    ]);
    assert!(!build.status.success(), "build must refuse the program");
    assert!(!executable.exists(), "no executable may be produced");

    let run = ashe(&["run", source.to_str().unwrap()]);
    assert!(!run.status.success(), "run must refuse the program");
    assert!(run.stdout.is_empty(), "run must not execute the program");
    fs::remove_dir_all(&root).ok();
}

#[test]
fn a_blocked_async_signature_reports_once_beside_the_boundary() {
    let root = root("async");
    let source = write(
        &root,
        "struct Box<T> { value: T }\nasync fn show(b: own Box<Int>) {\n}\nfn main() {\n}\n",
    );
    let check = ashe(&["check", source.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success());
    let text = combined(&check);
    assert_eq!(text.matches(POSITION).count(), 1, "{text}");
    assert_eq!(text.matches(BOUNDARY).count(), 1, "{text}");
    fs::remove_dir_all(&root).ok();
}

#[test]
fn the_non_generic_control_checks_without_any_position_report() {
    let root = root("control");
    let source = write(
        &root,
        "struct Plain { value: Int }\nasync fn show(p: own Plain) {\n}\nfn main() {\n    Plain(value: 1)\n}\n",
    );
    let check = ashe(&["check", source.to_str().unwrap()]);
    assert!(
        check.status.success(),
        "the non-generic control must check: {}",
        combined(&check)
    );
    fs::remove_dir_all(&root).ok();
}
