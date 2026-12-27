//! Executable and library packages, and parity with `ashe check` on the
//! semantic gate (AI-2 contract, section 2): `symbols` fails where analysis
//! fails, except that a library package does not need `fn main()`. `check` also
//! runs IR lowering, which `symbols` does not; that difference is not tested
//! here because no lowering-only case has been found.

use std::fs;
use std::process::{Command, Output};

use serde_json::Value;

use super::support::*;

fn check(root: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["check"])
        .arg(root)
        .args(["--diagnostics", "json"])
        .output()
        .expect("run ashe check")
}

/// Sorted codes that `check` reports, minus the library-only missing `main` rule.
fn check_codes(root: &std::path::Path) -> Vec<String> {
    let output = check(root);
    if output.status.success() {
        return Vec::new();
    }
    let envelope: Value = serde_json::from_slice(&output.stderr).expect("check envelope");
    let mut codes: Vec<String> = envelope["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().expect("code").to_owned())
        .filter(|code| code != "semantic.missing_entry_point")
        .collect();
    codes.sort();
    codes
}

/// Asserts that `symbols` and `check` agree on the outcome.
fn assert_parity(root: &std::path::Path) {
    let symbols_output = symbols(root);
    let expected = check_codes(root);
    if expected.is_empty() {
        stdout_json(&symbols_output);
    } else {
        let mut actual = failure_codes(&symbols_output);
        actual.sort();
        assert_eq!(actual, expected);
    }
}

#[test]
fn executable_package_lists_main_and_matches_check() {
    let root = write_package("executable", &[("main.ashe", "fn main() {}\n")]);
    let value = stdout_json(&symbols(&root));
    assert_eq!(ids(&value), ["Fixture.main#function:main"]);
    assert_eq!(value["symbols"][0]["visibility"], "private");
    assert_eq!(value["symbols"][0]["signature"], "fn main()");
    assert!(check(&root).status.success());
}

#[test]
fn library_package_without_main_lists_its_symbols() {
    let root = write_package(
        "library",
        &[("Lib.ashe", "public fn answer() -> Int { return 42 }\n")],
    );
    let value = stdout_json(&symbols(&root));
    assert_eq!(ids(&value), ["Fixture.Lib#function:answer"]);
    // `check` refuses the same package only for the missing entry point.
    assert!(check_codes(&root).is_empty());
}

#[test]
fn invalid_main_signature_fails_like_check() {
    let root = write_package("bad-main", &[("main.ashe", "fn main(x: Int) {}\n")]);
    assert!(!check_codes(&root).is_empty(), "check must reject it");
    assert_parity(&root);
}

#[test]
fn dropping_missing_main_keeps_every_other_error() {
    // `check` reports both errors; the query drops only the missing-`main` one.
    let root = write_package(
        "masked-errors",
        &[(
            "Lib.ashe",
            "public fn answer() -> Int { return missing }\nfn second() -> Int { return also_missing }\n",
        )],
    );
    let check_envelope: Value =
        serde_json::from_slice(&check(&root).stderr).expect("check envelope");
    let check_codes: Vec<&str> = check_envelope["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().expect("code"))
        .collect();
    assert!(
        check_codes.contains(&"semantic.missing_entry_point"),
        "{check_codes:?}"
    );
    assert_eq!(
        check_codes
            .iter()
            .filter(|code| **code == "semantic.unknown_name")
            .count(),
        2,
        "{check_codes:?}"
    );
    let mut actual = failure_codes(&symbols(&root));
    actual.sort();
    assert_eq!(actual, ["semantic.unknown_name", "semantic.unknown_name"]);
}

#[test]
fn semantic_error_in_a_library_fails_like_check() {
    let root = write_package(
        "library-error",
        &[("Lib.ashe", "public fn answer() -> Int { return missing }\n")],
    );
    assert_eq!(failure_codes(&symbols(&root)), ["semantic.unknown_name"]);
    assert_parity(&root);
}

#[test]
fn library_without_main_still_runs_generic_expansion() {
    // `check` stops at the missing entry point here, so there is no parity to compare.
    let root = write_package(
        "library-recursive-generic",
        &[(
            "Lib.ashe",
            "fn grow<T>(value: T) { advance(value) }\n\
             fn advance<U>(value: U) { grow((value, 0)) }\n\
             fn start() { grow(1) }\n",
        )],
    );
    assert_eq!(
        failure_codes(&symbols(&root)),
        ["semantic.recursive_generic_instantiation"]
    );
}

#[test]
fn parity_holds_for_the_corpus_packages() {
    assert_parity(&corpus("modules_basic"));
    assert_parity(&corpus("modules_private_access"));
}

#[test]
fn bridge_in_a_dependency_fails_closed_naming_the_package() {
    let root = write_package("bridge-dependency", &[("main.ashe", "fn main() {}\n")]);
    fs::write(
        root.join("Package.ashe"),
        "package \"Fixture\" {\n    version \"0.1.0\"\n    dependencies { package \"Dep\" path \"./dep\" }\n}\n",
    )
    .expect("write manifest");
    let dependency = root.join("dep");
    fs::create_dir_all(dependency.join("Sources")).expect("create dependency");
    fs::write(
        dependency.join("Package.ashe"),
        "package \"Dep\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write dependency manifest");
    fs::write(
        dependency.join("Sources/Lib.ashe"),
        "public fn lib() -> Int { return 1 }\n",
    )
    .expect("write dependency source");
    fs::write(dependency.join("AsheBridge.toml"), "version = 1\n").expect("write recipe");

    let output = symbols(&root);
    assert_eq!(failure_codes(&output), ["bridge.discovery_unavailable"]);
    assert!(stderr(&output).contains("`Dep`"), "{}", stderr(&output));
}
