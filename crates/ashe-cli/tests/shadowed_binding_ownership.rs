//! A shadowing binding and the one it hides keep separate ownership state (#208).

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;
use std::collections::BTreeSet;

const HELPERS: &str = r#"
fn pick(_ x: Int) -> Int? { return x }
fn fail() throws Failure -> Int { throw Failure.failed() }
fn take<T>(_ value: own T) -> Int { return 1 }
"#;

fn rejected(functions: &str) -> Vec<String> {
    let source = format!("{PRELUDE}\n{HELPERS}\n{functions}\n{MAIN}");
    let ast = ashe_parser::parse(&source).expect("source parses");
    ashe_semantics::analyze(&source, &ast)
        .expect_err("source is rejected")
        .iter()
        .map(|error| error.message())
        .collect()
}

fn assert_rejected(functions: &str, needle: &str) {
    let errors = rejected(functions);
    assert!(
        errors.iter().any(|error| error.contains(needle)),
        "{functions}\n{errors:?}"
    );
}

/// Scopes that bind `s` again and leave it alone, each with a way out.
const SHADOWS: &[&str] = &[
    "if const s = pick(1) {} else { return 0 }",
    "if const s = pick(1) { if const s = pick(2) {} else { return 0 } } else { return 0 }",
    "for s in 0..<1 {}",
    "for s in [1] {}",
    "do { const n = try fail() } catch s {}",
    "do { if const s = pick(1) { break }\n return 0 } while true",
    "var i = 0\n do { i = i + 1\n if const s = pick(1) { continue }\n return 0 } while i < 1",
];

#[test]
fn a_shadow_does_not_give_a_moved_binding_back() {
    for value in ["\"o\\(1)\"", "[\"o\\(1)\"]", "Box(values: [9])"] {
        for shadow in SHADOWS {
            assert_rejected(
                &format!(
                    "fn run() -> Int {{\n const s = {value}\n print(take(s))\n {shadow}\n return take(s)\n}}"
                ),
                "cannot use `s` after its value was moved",
            );
        }
        // The only way to the last use is an error raised inside the shadow.
        for body in [
            "do { if const s = pick(1) { const n = try fail() } } catch e { return take(s) }\n return 0",
            "do { do { const n = try fail() } catch s { const m = try fail() } } catch e { return take(s) }\n return 0",
            "do { for s in 0..<1 { const n = try fail() } } catch e { return take(s) }\n return 0",
        ] {
            assert_rejected(
                &format!("fn run() -> Int {{\n const s = {value}\n print(take(s))\n {body}\n}}"),
                "cannot use `s` after its value was moved",
            );
        }
    }
}

#[test]
fn a_shadow_does_not_give_a_moved_future_back() {
    for shadow in SHADOWS {
        let shadow = shadow.replace(" s ", " f ").replace("catch s", "catch f");
        assert_rejected(
            &format!(
                "async fn run() -> Int {{\n const f = ready()\n const g = f\n {shadow}\n return await g + await f\n}}"
            ),
            "after its future handle was moved",
        );
    }
}

#[test]
fn moving_a_shadow_leaves_the_outer_binding_usable() {
    let live = "const s = \"o\\(1)\"\n const inner: String? = \"i\\(1)\"";
    for (body, trace) in [
        (
            "if const s = inner { print(take(s)) }\n return take(s)",
            &["drop '1'", "drop '1'", "1", "drop 'o1'", "drop 'i1'", "1"][..],
        ),
        (
            "var i = 0\n while i < 1 { i = i + 1\n if const s = inner { print(take(s))\n break } }\n return take(s)",
            &["drop '1'", "drop '1'", "1", "drop 'o1'", "drop 'i1'", "1"],
        ),
        (
            "do { if const s = inner { print(take(s))\n const n = try fail() } } catch e { return take(s) + 1 }\n return 0",
            &["drop '1'", "drop '1'", "1", "drop 'o1'", "drop 'i1'", "2"],
        ),
        (
            "if const s = inner { if const s = pick(1) { print(take(s)) }\n print(take(s)) }\n return take(s)",
            &[
                "drop '1'",
                "drop '1'",
                "1",
                "1",
                "drop 'o1'",
                "drop 'i1'",
                "1",
            ],
        ),
    ] {
        returns(
            &format!("{HELPERS}\nfn run() -> Int {{\n {live}\n {body}\n}}"),
            trace,
        );
    }
    // The caught value is its own binding as well.
    returns(
        &format!(
            "{HELPERS}\nfn run() -> Int {{\n const s = \"o\\(1)\"\n do {{ const n = try fail() }} catch s {{ print(take(s)) }}\n return take(s)\n}}"
        ),
        &["drop '1'", "1", "drop 'o1'", "1"],
    );
}

#[test]
fn moves_of_the_outer_binding_still_propagate() {
    let owned = "const s = \"o\\(1)\"";
    for (body, needle) in [
        (
            "if const x = pick(1) { print(take(s)) }\n return take(s)",
            "may have been moved",
        ),
        (
            "if const s = pick(1) {} else { print(take(s)) }\n return take(s)",
            "may have been moved",
        ),
        (
            "do { const n = try fail() } catch e { print(take(s)) }\n return take(s)",
            "may have been moved",
        ),
        (
            "for x in 0..<1 { print(take(s))\n break }\n return take(s)",
            "may have been moved",
        ),
        // Every way past this `do` has moved `s`, through the catch or not.
        (
            "do { print(take(s))\n const n = try fail() } catch s {}\n return take(s)",
            "cannot use `s` after its value was moved",
        ),
    ] {
        assert_rejected(
            &format!("fn run() -> Int {{\n {owned}\n {body}\n}}"),
            needle,
        );
    }
}

#[test]
fn early_exits_release_each_binding_once() {
    let owned = "const s = \"o\\(1)\"\n const inner: String? = \"i\\(1)\"";
    for (body, trace) in [
        (
            "if const s = inner { return 5 }\n return 0",
            &["drop '1'", "drop '1'", "drop 'i1'", "drop 'o1'", "5"][..],
        ),
        (
            "for s in [\"a\\(1)\"] { return 5 }\n return 0",
            &[
                "drop '1'",
                "drop '1'",
                "drop '1'",
                "drop array",
                "drop 'a1'",
                "drop 'i1'",
                "drop 'o1'",
                "5",
            ],
        ),
        (
            "do { const n = try fail() } catch s { return 4 }\n return 0",
            &["drop '1'", "drop '1'", "drop 'i1'", "drop 'o1'", "4"],
        ),
    ] {
        returns(
            &format!("{HELPERS}\nfn run() -> Int {{\n {owned}\n {body}\n}}"),
            trace,
        );
    }
}

#[test]
fn copyable_shadows_keep_their_own_values() {
    returns(
        &format!(
            "{HELPERS}\nfn run() -> Int {{\n const x = 5\n if const x = pick(1) {{ print(x) }}\n for x in 2..<3 {{ print(x) }}\n return x\n}}"
        ),
        &["1", "2", "5"],
    );
}

const SUSPENDED: &str = r#"
async fn work() {
    const s = "o\(1)"
    const inner: String? = "i\(1)"
    if const s = inner {
        print(await ready())
        print(s)
    }
    print(s)
}
"#;

#[test]
fn a_shadow_across_a_suspension_is_released_once() {
    completes(
        SUSPENDED,
        &[
            "drop '1'",
            "drop '1'",
            "7",
            "i1",
            "o1",
            "drop 'i1'",
            "drop 'o1'",
        ],
    );
    stops(
        SUSPENDED,
        0,
        &["drop '1'", "drop '1'"],
        &["drop 'i1'", "drop 'o1'"],
    );
}

#[test]
fn a_future_captured_by_a_task_is_not_given_back_to_a_catch() {
    assert_rejected(
        "async fn run() -> Int {\n const f = ready()\n do { taskgroup { task { const a = await f\n const n = try await failing() } } } catch e { print(await f) }\n return 0\n}",
        "cannot use `f` after its value was moved",
    );
}

#[test]
fn a_task_that_cannot_fail_adds_no_way_into_the_catch() {
    // The move comes after the task, and nothing can reach the catch after it.
    for task in [
        "task { print(s)\n const n = await ready() }",
        "task { print(s)\n do { const n = try await failing() } catch e {} }",
    ] {
        runs(
            &format!(
                "async fn run() -> Int {{\n const s = \"o\\(1)\"\n do {{ taskgroup {{ {task}\n print(take(s)) }} }} catch e {{ print(s) }}\n return 0\n}}\n{HELPERS}"
            ),
            &["drop '1'", "o1", "drop 'o1'", "1", "0"],
        );
    }
}

#[test]
fn a_task_error_does_not_hide_the_surrounding_bindings_from_a_catch() {
    runs(
        "async fn run() -> Int {\n const s = \"o\\(1)\"\n do { taskgroup { task { const n = try await failing() } } } catch e { print(s) }\n return 0\n}",
        &["drop '1'", "o1", "drop 'o1'", "0"],
    );
    // A move before the join still reaches the catch.
    assert_rejected(
        "async fn run() -> Int {\n const s = \"o\\(1)\"\n do { taskgroup { task { const n = try await failing() }\n print(take(s)) } } catch e { print(take(s)) }\n return 0\n}",
        "may have been moved",
    );
}

/// Renaming a shadowing binding must not change what the analysis says. This
/// pairs every shadowing construct with every way out of it, the outer
/// binding's state before it, and moves of the outer binding after it.
#[test]
fn renaming_a_shadow_never_changes_the_diagnostics() {
    let values = ["\"o\\(1)\"", "ready()"];
    let before = [
        "",
        "print(take(s))",
        "if const z = pick(1) { print(take(s)) }",
    ];
    let scopes = [
        "if const NAME = pick(1) {",
        "for NAME in 0..<1 {",
        "for NAME in [1] {",
        "do { const p = try fail() } catch NAME {",
    ];
    let inside = [
        "",
        "print(take(NAME))",
        "break",
        "continue",
        "return 0",
        "const q = try fail()",
        "throw Failure.failed()",
        "print(await ready())",
        "taskgroup { task { const q = try await failing() } }",
        "if const NAME = pick(2) { break }",
        "print(take(NAME))\n break",
        "print(take(NAME))\n const q = try fail()",
    ];
    let after = ["", "print(take(s))"];
    let mut programs = 0;
    let mut rejected_programs = 0;
    for value in values {
        for before in before {
            for scope in scopes {
                for inside in inside {
                    for in_loop in after {
                        for in_catch in after {
                            let body = format!(
                                "async fn run() -> Int {{\n const s = {value}\n {before}\n var i = 0\n do {{\n while i < 2 {{ i = i + 1\n {scope}\n {inside}\n }}\n {in_loop}\n }}\n }} catch e {{ {in_catch} }}\n return take(s)\n}}"
                            );
                            let shadowing = diagnostics(&body.replace("NAME", "s"));
                            let renamed = diagnostics(&body.replace("NAME", "t"));
                            assert_eq!(shadowing, renamed, "{body}");
                            programs += 1;
                            rejected_programs += usize::from(!shadowing.is_empty());
                        }
                    }
                }
            }
        }
    }
    assert_eq!(programs, 1152);
    // Both outcomes are well represented.
    assert!(rejected_programs >= 100, "{rejected_programs}");
    assert!(programs - rejected_programs >= 100, "{rejected_programs}");
}

/// Each error's line and message. Both spellings of a use after a move count as
/// one: a join of two "maybe moved" states reports "moved", so the wording
/// depends on how many joins a state went through.
fn diagnostics(functions: &str) -> BTreeSet<(usize, String)> {
    let source = format!("{PRELUDE}\n{HELPERS}\n{functions}\n{MAIN}");
    let ast = ashe_parser::parse(&source).expect("source parses");
    match ashe_semantics::analyze(&source, &ast) {
        Ok(_) => BTreeSet::new(),
        Err(errors) => errors
            .iter()
            .map(|error| {
                let message = error
                    .message()
                    .replace("`t`", "`s`")
                    .replace("because it may have been moved on another path", "moved")
                    .replace("after its value was moved", "moved");
                (error.line, message)
            })
            .collect(),
    }
}
