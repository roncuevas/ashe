use super::common::*;
use std::process::Command;

#[test]
fn destructures_nested_tuples_once_with_binding_mutability() {
    let source = SourceFile::new(
        r#"fn makeValue() -> (Int, (String, Int)) {
    print("evaluated")
    return (7, ("seven", 9))
}

fn main() {
    const (number, (word, code)): (Int, (String, Int)) = makeValue()
    print(number)
    print(word)
    print(code)
    var (left, right) = (1, 2)
    left = 3
    right = 4
    print((left, right))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested tuple destructuring");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "evaluated\n7\nseven\n9\n(3, 4)\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn preserves_nul_bytes_in_string_equality_printing_and_interpolation() {
    let nul = '\0';
    let source = SourceFile::new(&format!(
        "fn echo(value: String) -> String {{ return value }}\nfn main() {{\n    const left = \"a{nul}b\"\n    const same = \"a{nul}b\"\n    const different = \"a{nul}c\"\n    const short = \"a{nul}\"\n    const zero: Char = \'{nul}\'\n    const returned = echo(left)\n    const maybe: String? = left\n    const values = [left]\n    print(left == same)\n    print(left == different)\n    print(left == short)\n    print(left)\n    print(returned)\n    print(\"value: \\(left)\")\n    print(\"char: \\(zero)\")\n    print(maybe)\n    print(values)\n    print((left, 1))\n}}\n"
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run NUL-containing strings");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"true\nfalse\nfalse\na\0b\na\0b\nvalue: a\0b\nchar: \0\na\0b\n[a\0b]\n(a\0b, 1)\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn runs_payload_free_enum_switches_with_exhaustive_native_dispatch() {
    let source = SourceFile::new(
        r#"enum Direction { case north case south }
fn opposite(direction: Direction) -> Direction {
    switch direction {
        case .north { return Direction.south }
        case .south { return Direction.north }
    }
}

fn main() {
    const direction = Direction.north
    print(opposite(direction) == Direction.south)
    print(direction)
    print("direction=\(direction)")
    switch direction {
        case .north { print("north") }
        case .south { print("south") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true\nnorth\ndirection=north\nnorth\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn stores_returns_and_formats_interpolated_strings() {
    let source = SourceFile::new(
        r#"fn makeGreeting(name: String, count: Int, enabled: Bool) -> String {
    return "100%: \(name), \(count), \(enabled), \('ñ')"
}

fn main() {
    const greeting = makeGreeting("Ashe", 3, false)
    print(greeting)
    const missing: String? = nil
    const present: String? = "mundo"
    const missingText = "optional \(missing)"
    print(missingText)
    print("optional \(present)")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run interpolated-string value program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "100%: Ashe, 3, false, ñ\noptional nil\noptional mundo\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn interpolates_arrays_as_readable_lists() {
    let source = SourceFile::new(
        r#"fn describe(values: Array<Int>) -> String {
    return "values: \(values)"
}

fn main() {
    const values = [4, 8, 15]
    print("local \(values)")
    print(describe(values))
    const empty: Array<Int> = []
    print("empty \(empty)")
    const words = ["100%", "Ashe"]
    print("words \(words)")
    const groups = [[1, 2], [3]]
    print("groups \(groups)")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array interpolation program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "local [4, 8, 15]\nvalues: [4, 8, 15]\nempty []\nwords [100%, Ashe]\ngroups [[1, 2], [3]]\n"
    );
    assert!(output.stderr.is_empty());
}
#[test]
fn compares_owned_dynamic_strings() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    print(makeText(7) == makeText(7))
    print(makeText(7) != makeText(8))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string comparison program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\ntrue\n");
    assert!(output.stderr.is_empty());
}
#[test]
fn interpolates_caught_error_without_freeing_static_error_text() {
    let source = SourceFile::new(
        r#"fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn main() {
    do { const value = try fail() }
    catch error {
        const message = "caught: \(error)"
        print(message)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run error interpolation program");

    assert!(
        output.status.success(),
        "status: {:?}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "caught: conversion error\n"
    );
    assert!(output.stderr.is_empty());
}
