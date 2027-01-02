//! A `Unit` expression where a value is needed is rejected by `ashe check`. Before,
//! these reached code generation or clang (#241, EXPR-01a).

mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

const BINDING: &str = "semantic.unit_value_binding";
const USE: &str = "semantic.unit_value_use";
const BLOCK: &str = "semantic.cannot_infer_block_type";

/// Functions shared by every program; `main` starts on line 4.
const PRELUDE: &str =
    "enum Failure { case bad }\nfn u() {}\nfn id<T>(_ value: T) -> T { return value }\n";

const REJECTED: &[(&str, &str)] = &[
    ("const r = unsafe { return }", BLOCK),
    (
        "do { const r = unsafe { throw Failure.bad() } } catch error {}",
        BLOCK,
    ),
    ("while true { const r = unsafe { break } }", BLOCK),
    ("for i in 0..<2 { const r = unsafe { continue } }", BLOCK),
    ("const r = unsafe { unsafe { return } }", BLOCK),
    ("print(unsafe { return })", BLOCK),
    ("const r = [unsafe { return }]", BLOCK),
    ("const r = unsafe { const a = 1 }", BINDING),
    ("var r = unsafe { u() }", BINDING),
    ("const r = u()", BINDING),
    // An annotation already reports the mismatch, and only that.
    ("const r: Int = u()", "semantic.type_mismatch"),
    ("const r = print(1)", BINDING),
    ("const r = unsafe { if true { u() } }", BINDING),
    ("do { const r = try failing() } catch error {}", BINDING),
    ("taskgroup { const r = await quiet() }", BINDING),
    ("print(u())", USE),
    // One primary error; the `Unit` operands add nothing to it.
    ("missing(u())", "semantic.unknown_function"),
    ("print(u(), u())", "semantic.argument_count"),
    (
        "const r = unsafe { missing() }",
        "semantic.unknown_function",
    ),
    ("print(unsafe { missing() })", "semantic.unknown_function"),
    ("print(unsafe { const a = 1 })", USE),
    ("const r = [u()]", USE),
    ("print(\"value \\(u())\")", USE),
    ("id(u())", USE),
];

const EXTRA: &str = "fn failing() throws Failure {}\nasync fn quiet() {}\n";

/// `Unit` stays valid wherever no value is needed.
const ACCEPTED: &str = r#"fn u() { print(1) }
async fn quiet() { print(2) }
fn early() -> Int {
    unsafe { if true { return 3 } }
    return 0
}
fn main() {
    u()
    unsafe { u() }
    unsafe { unsafe { u() } }
    const _ = u()
    const _ = unsafe { const a = 1 }
    for i in 0..<2 {
        unsafe { continue }
    }
    const partial = unsafe {
        if false { return }
        5
    }
    print(partial)
    print(early())
    taskgroup {
        await quiet()
        async const child = quiet()
        await child
    }
    for i in 0..<2 {
        unsafe {
            continue
            print(9)
        }
    }
    while true {
        const dead = unsafe {
            break
            5
        }
        print(dead + 9)
    }
    while true {
        print(1 + unsafe {
            break
            5
        })
    }
    print(left())
    unsafe { return }
}
fn left() -> Int {
    while true {
        if unsafe {
            return 4
            true
        } {
            return 9
        }
    }
    return 0
}
"#;

fn ashe(command: &str, path: &PathBuf, flags: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg(command)
        .arg(path)
        .args(flags)
        .output()
        .expect("run ashe")
}

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ashe-unit-{}-{name}.ashe", std::process::id()));
    std::fs::write(&path, source).expect("write source");
    path
}

/// A value block that returns is not accepted as leaving the function yet, so
/// `missing_return` stays, unless another report already covers the block.
const RETURNING: &[(&str, &str)] = &[
    (
        "const r: Int = unsafe { return 7 }\nr",
        "semantic.type_mismatch",
    ),
    ("const r = unsafe { return 7 }\nr", BLOCK),
    (
        "if true { const r = unsafe { return 1 } } else { return 2 }",
        BLOCK,
    ),
    ("unsafe { return 7 }", "semantic.missing_return"),
];

#[test]
fn a_returning_value_block_is_reported_once() {
    for (index, (body, code)) in RETURNING.iter().enumerate() {
        let source = format!("fn f() -> Int {{\n{body}\n}}\nfn main() {{ print(f()) }}\n");
        let path = write(&format!("returning-{index}"), &source);
        let output = ashe("check", &path, &["--diagnostics", "json"]);
        let report = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{body}: accepted");
        assert_eq!(report.matches("\"code\":").count(), 1, "{body}: {report}");
        assert!(report.contains(code), "{body}: {report}");
        std::fs::remove_file(path).ok();
    }
}

/// An error elsewhere must not hide an independent one.
const INDEPENDENT: &[(&str, &str, &str)] = &[
    ("print(\"\\(nope) \\(u())\")", "semantic.unknown_name", USE),
    ("const r = [nope, u()]", "semantic.unknown_name", USE),
];

#[test]
fn an_unrelated_error_hides_nothing() {
    for (index, (body, first, second)) in INDEPENDENT.iter().enumerate() {
        let source = format!("{PRELUDE}fn main() {{\n{body}\n}}\n{EXTRA}");
        let path = write(&format!("independent-{index}"), &source);
        let output = ashe("check", &path, &["--diagnostics", "json"]);
        let report = String::from_utf8_lossy(&output.stderr);
        assert!(report.contains(first), "{body}: {report}");
        assert!(report.contains(second), "{body}: {report}");
        std::fs::remove_file(path).ok();
    }
    // `missing_return` stays when the other error is not the returning block's.
    let source = "fn f() -> Int {\nunsafe { return 7 }\nprint(nope)\n}\nfn main() { print(f()) }\n";
    let path = write("independent-return", source);
    let output = ashe("check", &path, &["--diagnostics", "json"]);
    let report = String::from_utf8_lossy(&output.stderr);
    assert!(report.contains("semantic.unknown_name"), "{report}");
    assert!(report.contains("semantic.missing_return"), "{report}");
    std::fs::remove_file(path).ok();
}

#[test]
fn check_rejects_a_value_that_does_not_exist() {
    for (index, (body, code)) in REJECTED.iter().enumerate() {
        let source = format!("{PRELUDE}fn main() {{\n{body}\n}}\n{EXTRA}");
        let path = write(&format!("rejected-{index}"), &source);
        let output = ashe("check", &path, &["--diagnostics", "json"]);
        let report = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{body}: accepted");
        assert_eq!(
            report.matches("\"code\":").count(),
            1,
            "{body}: expected one diagnostic: {report}"
        );
        assert!(report.contains(code), "{body}: {report}");
        assert!(report.contains("\"line\":5"), "{body}: {report}");
        std::fs::remove_file(path).expect("remove source");
    }
}

#[test]
fn a_block_that_returns_has_no_value_in_a_value_function() {
    let source = "fn early() -> Int {\n    const r = unsafe { return 7 }\n    return 0\n}\nfn main() {\n    print(early())\n}\n";
    let path = write("returns", source);
    let output = ashe("check", &path, &["--diagnostics", "json"]);
    let report = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert_eq!(report.matches("\"code\":").count(), 1, "{report}");
    assert!(report.contains(BLOCK), "{report}");
    std::fs::remove_file(path).expect("remove source");
}

#[test]
fn unit_without_a_consumer_still_runs() {
    let path = write("accepted", ACCEPTED);
    for flags in [&[][..], &["--release"]] {
        let output = ashe("run", &path, flags);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1\n1\n1\n1\n5\n3\n2\n2\n4\n"
        );
    }
    std::fs::remove_file(path).expect("remove source");
}

/// Unreachable values of managed types must not disturb the cleanup of the
/// paths that do run.
#[test]
fn unreachable_values_keep_cleanup_balanced() {
    let source = r#"
fn words() -> Array<String> {
    var result: Array<String> = []
    for i in 0..<3 {
        const kept = ["a\(i)"]
        const dead = unsafe {
            const inner = ["b\(i)"]
            if i < 5 {
                result.append(kept[0])
                continue
            }
            inner
        }
        const unreachable = unsafe {
            continue
            dead
        }
    }
    return result
}
async fn waits() -> Int {
    const held = [4]
    var count = 0
    while true {
        const value = unsafe {
            count = held[0]
            break
            held
        }
    }
    return count
}
fn main() {
    const all = words()
    print(all.count)
    taskgroup {
        async const result = waits()
        print(await result)
    }
}
"#;
    let ast = ashe_parser::parse(source).expect("source parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    common::assert_sanitized_execution(&ir, "3\n4\n");
}
