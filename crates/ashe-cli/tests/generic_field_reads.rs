//! CORE-3c-3.3 through the CLI. A scalar field read of a generic instance is type-checked,
//! but the generic declaration boundary still stops check, build and run. A blocked field
//! read adds one `semantic.generic_field_unsupported` and nothing else.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const BOUNDARY: &str = "semantic.generic_declaration_unsupported";
const FIELD: &str = "semantic.generic_field_unsupported";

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
        "ashe-generic-field-reads-{name}-{}",
        std::process::id()
    ))
}

#[test]
fn scalar_field_reads_keep_the_boundary_for_check_build_and_run() {
    let root = root("scalar");
    let source = write(
        &root,
        "struct Box<T> { value: T }\nfn main() {\n    const b = Box(value: 42)\n    const v: Int = b.value\n    print(v)\n}\n",
    );
    let executable = root.join("main.bin");

    let check = ashe(&["check", source.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success(), "check must keep the boundary");
    let text = combined(&check);
    assert!(text.contains(BOUNDARY), "{text}");
    assert!(
        !text.contains(FIELD),
        "an enabled scalar read must not report a blocked read: {text}"
    );

    let build = ashe(&[
        "build",
        source.to_str().unwrap(),
        "-o",
        executable.to_str().unwrap(),
        "--diagnostics",
        "json",
    ]);
    assert!(!build.status.success(), "build must keep the boundary");
    assert!(combined(&build).contains(BOUNDARY), "{}", combined(&build));
    assert!(!executable.exists(), "no executable may be produced");

    let run = ashe(&["run", source.to_str().unwrap()]);
    assert!(!run.status.success(), "run must keep the boundary");
    assert!(run.stdout.is_empty(), "run must not execute the program");
    fs::remove_dir_all(&root).ok();
}

#[test]
fn a_blocked_field_read_reports_one_field_diagnostic_beside_the_boundary() {
    let root = root("managed");
    let source = write(
        &root,
        "struct Box<T> { value: T }\nfn main() {\n    const b = Box(value: \"Ashe\")\n    const v = b.value\n}\n",
    );

    let check = ashe(&["check", source.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success());
    let text = combined(&check);
    assert_eq!(text.matches(FIELD).count(), 1, "{text}");
    assert_eq!(text.matches(BOUNDARY).count(), 1, "{text}");
    fs::remove_dir_all(&root).ok();
}

#[test]
fn a_concrete_struct_with_the_same_read_is_checked_without_the_boundary() {
    let root = root("concrete");
    let source = write(
        &root,
        "struct Plain { value: Int }\nfn main() {\n    const b = Plain(value: 42)\n    const v: Int = b.value\n    print(v)\n}\n",
    );
    let check = ashe(&["check", source.to_str().unwrap()]);
    assert!(
        check.status.success(),
        "the non-generic control must check: {}",
        combined(&check)
    );
    fs::remove_dir_all(&root).ok();
}
