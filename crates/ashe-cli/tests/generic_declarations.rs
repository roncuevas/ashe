//! CORE-3b boundary: generic structs and enums parse and resolve, but check,
//! build and run stop with one controlled diagnostic and produce no output.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const CODE: &str = "semantic.generic_declaration_unsupported";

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

#[test]
fn generic_declarations_fail_check_build_and_run_consistently() {
    let root =
        std::env::temp_dir().join(format!("ashe-generic-declarations-{}", std::process::id()));
    let source = write(
        &root.join("generic"),
        "struct Box<T> { value: T }\nfn main() {\n    print(1)\n}\n",
    );
    let executable = root.join("generic").join("main.bin");

    let check = ashe(&["check", source.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success(), "check must reject generic structs");
    assert!(combined(&check).contains(CODE), "{}", combined(&check));

    let build = ashe(&[
        "build",
        source.to_str().unwrap(),
        "-o",
        executable.to_str().unwrap(),
        "--diagnostics",
        "json",
    ]);
    assert!(!build.status.success(), "build must reject generic structs");
    assert!(combined(&build).contains(CODE), "{}", combined(&build));
    assert!(!executable.exists(), "no executable may be produced");

    let run = ashe(&["run", source.to_str().unwrap()]);
    assert!(!run.status.success(), "run must reject generic structs");
    assert!(
        combined(&run).contains("generic struct `Box` is not supported yet"),
        "{}",
        combined(&run)
    );
    assert!(run.stdout.is_empty(), "run must not execute the program");

    fs::remove_dir_all(&root).ok();
}

#[test]
fn generic_enums_are_rejected_with_the_same_boundary_code() {
    let root = std::env::temp_dir().join(format!("ashe-generic-enum-{}", std::process::id()));
    let source = write(
        &root,
        "enum Maybe<T> { case some(T) case none }\nfn main() {\n    print(1)\n}\n",
    );
    let check = ashe(&["check", source.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success());
    assert!(combined(&check).contains(CODE), "{}", combined(&check));
    fs::remove_dir_all(&root).ok();
}

#[test]
fn non_generic_declarations_still_build_and_run() {
    let root = std::env::temp_dir().join(format!("ashe-non-generic-{}", std::process::id()));
    let source = write(
        &root,
        "struct Point { x: Int }\nfn main() {\n    const point = Point(x: 7)\n    print(point.x)\n}\n",
    );
    let executable = root.join("main.bin");
    let build = ashe(&[
        "build",
        source.to_str().unwrap(),
        "-o",
        executable.to_str().unwrap(),
    ]);
    assert!(build.status.success(), "{}", combined(&build));
    let run = Command::new(&executable).output().expect("run executable");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "7\n");
    fs::remove_dir_all(&root).ok();
}

#[test]
fn package_mode_semantic_queries_fail_with_the_same_boundary_code() {
    let root = std::env::temp_dir().join(format!("ashe-generic-package-{}", std::process::id()));
    fs::create_dir_all(&root).expect("create package directory");
    let init = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("init")
        .current_dir(&root)
        .output()
        .expect("run ashe init");
    assert!(init.status.success(), "{}", combined(&init));
    fs::write(
        root.join("Sources").join("main.ashe"),
        "struct Box<T> { value: T }\nfn main() {\n    print(1)\n}\n",
    )
    .expect("write package source");
    let root_text = root.to_str().unwrap().to_owned();

    let check = ashe(&["check", &root_text, "--diagnostics", "json"]);
    assert!(!check.status.success());
    assert!(combined(&check).contains(CODE), "{}", combined(&check));

    let symbols = ashe(&["symbols", "--format", "json", &root_text]);
    assert!(
        !symbols.status.success(),
        "symbols must not succeed silently"
    );
    assert!(combined(&symbols).contains(CODE), "{}", combined(&symbols));

    let references = ashe(&[
        "references",
        "--format",
        "json",
        &root_text,
        "--file",
        "Sources/main.ashe",
        "--offset",
        "0",
    ]);
    assert!(!references.status.success());
    assert!(
        combined(&references).contains(CODE),
        "{}",
        combined(&references)
    );

    let types = ashe(&[
        "types",
        "--format",
        "json",
        &root_text,
        "--file",
        "Sources/main.ashe",
        "--offset",
        "0",
    ]);
    assert!(!types.status.success());
    assert!(combined(&types).contains(CODE), "{}", combined(&types));
    fs::remove_dir_all(&root).ok();
}

#[test]
fn instantiation_budget_and_generic_arity_report_their_codes() {
    let root = std::env::temp_dir().join(format!("ashe-generic-budget-{}", std::process::id()));
    let grow = write(
        &root.join("grow"),
        "struct Wrap<T> { value: T }\nstruct Grow<T> { next: Grow<Wrap<T>> }\nfn main() {\n    print(1)\n}\n",
    );
    let check = ashe(&["check", grow.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(
        !check.status.success(),
        "unbounded nesting must be rejected"
    );
    assert!(
        combined(&check).contains("semantic.instantiation_limit_exceeded"),
        "{}",
        combined(&check)
    );

    let arity = write(
        &root.join("arity"),
        "struct Pair<A, B> { first: A, second: B }\nstruct Wrap<T> { pair: Pair<T> }\nfn main() {\n    print(1)\n}\n",
    );
    let check = ashe(&["check", arity.to_str().unwrap(), "--diagnostics", "json"]);
    assert!(!check.status.success(), "a wrong arity must be rejected");
    assert!(
        combined(&check).contains("semantic.argument_count"),
        "{}",
        combined(&check)
    );
    let _ = fs::remove_dir_all(&root);
}
