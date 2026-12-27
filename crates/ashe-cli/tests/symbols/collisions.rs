//! Collision matrix (AI-2 contract, section 4) on the package path, plus the
//! Unicode rules (section 11).
//!
//! The contract's matrix (section 4) was measured on standalone files. On the
//! package path the resolver reports every duplicate declaration as
//! `module.duplicate_declaration` (merged from PR #79, which made the package
//! path reject the same pairs as a file). The expectations below are the
//! package codes that `ashe check <package>` prints; `symbols` mirrors them.
//! Standalone-file codes are pinned in `file_rules_keep_their_codes`.

use super::support::*;

const FOREIGN: &str = "foreign \"C\" from \"fixture\" {\n    fn f() -> Int\n}\n";

/// Accepted pairs must list both symbols with distinct identities.
fn accepted(label: &str, source: &str, expected: &[&str]) {
    let root = write_package(label, &[("Main.ashe", source)]);
    let value = stdout_json(&symbols(&root));
    let mut actual = ids(&value);
    let mut wanted: Vec<String> = expected.iter().map(|id| (*id).to_owned()).collect();
    actual.sort();
    wanted.sort();
    assert_eq!(actual, wanted, "{label}");
    let mut unique = actual.clone();
    unique.dedup();
    assert_eq!(
        unique.len(),
        actual.len(),
        "{label}: identities must be distinct"
    );
}

/// Rejected pairs must print exactly the given codes and no symbol list.
fn rejected(label: &str, source: &str, codes: &[&str]) {
    let root = write_package(label, &[("Main.ashe", source)]);
    let mut actual = failure_codes(&symbols(&root));
    let mut wanted: Vec<String> = codes.iter().map(|code| (*code).to_owned()).collect();
    actual.sort();
    wanted.sort();
    assert_eq!(actual, wanted, "{label}");
}

#[test]
fn cross_namespace_pairs_are_accepted_with_distinct_identities() {
    accepted(
        "struct-fn",
        "public struct Point { x: Int }\nfn Point() -> Int { return 1 }\n",
        &["Fixture.Main#struct:Point", "Fixture.Main#function:Point"],
    );
    accepted(
        "enum-fn",
        "enum Shape { case circle }\nfn Shape() -> Int { return 1 }\n",
        &["Fixture.Main#enum:Shape", "Fixture.Main#function:Shape"],
    );
    accepted(
        "alias-fn",
        "typealias Name = Int\nfn Name() -> Int { return 1 }\n",
        &["Fixture.Main#typealias:Name", "Fixture.Main#function:Name"],
    );
    accepted(
        "foreign-struct",
        &format!("{FOREIGN}struct f {{ x: Int }}\n"),
        &["Fixture.Main#foreign_function:f", "Fixture.Main#struct:f"],
    );
    accepted(
        "protocol-struct",
        "protocol P {}\nstruct P { x: Int }\n",
        &["Fixture.Main#protocol:P", "Fixture.Main#struct:P"],
    );
    accepted(
        "protocol-enum",
        "protocol P {}\nenum P { case a }\n",
        &["Fixture.Main#protocol:P", "Fixture.Main#enum:P"],
    );
    accepted(
        "protocol-fn",
        "protocol P {}\nfn P() -> Int { return 1 }\n",
        &["Fixture.Main#protocol:P", "Fixture.Main#function:P"],
    );
}

#[test]
fn value_namespace_conflicts_are_rejected() {
    rejected(
        "fn-fn",
        "fn f() -> Int { return 1 }\nfn f() -> Int { return 2 }\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "foreign-foreign",
        "foreign \"C\" from \"fixture\" {\n    fn f() -> Int\n    fn f() -> Int\n}\n",
        &[
            "semantic.duplicate_foreign_symbol",
            "semantic.duplicate_function",
        ],
    );
    rejected(
        "foreign-foreign-two-blocks",
        &format!("{FOREIGN}{FOREIGN}"),
        &[
            "semantic.duplicate_foreign_symbol",
            "semantic.duplicate_function",
        ],
    );
}

#[test]
fn type_namespace_conflicts_are_rejected() {
    rejected(
        "struct-struct",
        "struct S { x: Int }\nstruct S { y: Int }\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "enum-enum",
        "enum E { case a }\nenum E { case b }\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "enum-struct",
        "enum E { case a }\nstruct E { x: Int }\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "struct-alias",
        "struct T { x: Int }\ntypealias T = Int\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "alias-alias",
        "typealias A = Int\ntypealias A = Int\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "enum-alias",
        "enum T { case a }\ntypealias T = Int\n",
        &["module.duplicate_declaration"],
    );
    rejected(
        "builtin-struct-int",
        "struct Int { x: Int }\n",
        &["semantic.duplicate_struct"],
    );
}

#[test]
fn protocol_conflicts_are_rejected() {
    rejected(
        "protocol-protocol",
        "protocol P {}\nprotocol P {}\n",
        &["module.duplicate_declaration"],
    );
}

#[test]
fn function_and_foreign_function_with_one_name_are_rejected() {
    rejected(
        "fn-foreign",
        &format!("{FOREIGN}fn f() -> Int {{ return 1 }}\n"),
        &["module.duplicate_declaration"],
    );
}

#[test]
fn protocol_and_alias_with_one_name_are_rejected() {
    rejected(
        "protocol-alias",
        "protocol P {}\ntypealias P = Int\n",
        &["module.duplicate_declaration"],
    );
}

/// Standalone files keep their single-file codes: the package fix must not
/// change the file path. Checked through `ashe check <file>`.
#[test]
fn file_rules_keep_their_codes() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "file-fn-foreign",
            &format!("{FOREIGN}fn f() -> Int {{ return 1 }}\nfn main() {{}}\n"),
            "semantic.duplicate_function",
        ),
        (
            "file-protocol-alias",
            "protocol P {}\ntypealias P = Int\nfn main() {}\n",
            "semantic.duplicate_type_alias",
        ),
    ];
    for (label, source, code) in cases {
        let output = check_standalone(label, source);
        assert_eq!(failure_codes(&output), [*code], "{label}");
    }
}

#[test]
fn ranges_count_bytes_and_columns_count_scalars() {
    // The string literal holds two two-byte scalars before `fn f`.
    let source = "fn g() -> String { return \"éé\" } fn f() -> Int { return 1 }\n";
    let root = write_package("unicode", &[("Main.ashe", source)]);
    let value = stdout_json(&symbols(&root));
    let symbol = value["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .find(|symbol| symbol["name"] == "f")
        .expect("f listed");
    let start = source.find("fn f").expect("declaration present");
    assert_eq!(symbol["range"]["start"], start, "range counts UTF-8 bytes");
    assert_eq!(symbol["location"]["line"], 1);
    assert_eq!(
        symbol["location"]["column"],
        source[..start].chars().count() + 1,
        "column counts scalar values"
    );
}
