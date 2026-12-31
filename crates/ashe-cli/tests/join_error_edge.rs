//! A failure no `await` observed reaches the surrounding `catch` as the group
//! joins, with the ownership state the group ends in (#212).

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;

const HELPERS: &str = r#"
fn pick(_ x: Int) -> Int? { return x }
fn fail() throws Failure -> Int { throw Failure.failed() }
fn take<T>(_ value: own T) -> Int { return 1 }
fn pack() -> Array<Int> { return [70] }
async fn might(_ n: copy Int) throws Failure -> Int { if n == 0 { throw Failure.failed() }
 return n }
async fn wrap<T>(_ v: own T) throws Failure -> T { return v }
"#;

const OWNED: &str = "const s = \"o\\(1)\"";
const CATCH: &str = "catch e { print(take(s)) }";

/// A group with one child that fails and that nobody awaits.
const GROUP: &str = "do { taskgroup { async const c = failing() } }";

fn program(body: &str) -> String {
    format!("{HELPERS}\nasync fn run() -> Int {{\n {body}\n}}")
}

/// `group` is the body of a `taskgroup` inside `do`, whose `catch` uses `s`.
fn guarded(group: &str) -> String {
    format!("{OWNED}\n do {{ taskgroup {{ {group} }} }} {CATCH}\n return 0")
}

fn assert_moved(body: &str) {
    let source = format!("{PRELUDE}\n{}\n{MAIN}", program(body));
    let ast = ashe_parser::parse(&source).expect("source parses");
    let errors = ashe_semantics::analyze(&source, &ast)
        .err()
        .unwrap_or_else(|| panic!("accepted:\n{body}"));
    assert!(
        errors.iter().all(|error| error.message().contains("moved")),
        "{body}: {errors:?}"
    );
}

/// The release of the interpolated `1` and of `"o1"`, then what `take` returns.
const ONE_RELEASE: &[&str] = &["drop '1'", "drop 'o1'", "1", "0"];

#[test]
fn a_moved_value_cannot_be_used_by_the_catch_a_join_reaches() {
    for body in [
        format!("{OWNED}\n print(take(s))\n {GROUP} {CATCH}\n return 0"),
        format!("{OWNED}\n {GROUP} {CATCH}\n return take(s)"),
        guarded("async const c = failing()\n print(take(s))"),
        // The handle moving does not observe the error.
        guarded("async const c = failing()\n const d = c\n print(take(s))"),
        guarded("async const c = failing()\n const d = c\n var f = d\n print(take(s))"),
        // Each child owes its own observation.
        guarded(
            "async const c = might(1)\n async const d = might(0)\n const v = try await c\n print(take(s))",
        ),
        // Some path leaves the child unobserved.
        format!(
            "const n = 0\n {}",
            guarded(
                "async const c = might(n)\n if n > 0 { const v = try await c }\n print(take(s))"
            )
        ),
        guarded(
            "async const c = might(0)\n var i = 0\n while i < 0 { i = i + 1\n const v = try await c }\n print(take(s))",
        ),
        format!(
            "const n = 0\n {}",
            guarded(
                "async const c = might(n)\n const ok = n > 0 && (try await c) > 0\n print(take(s))"
            )
        ),
        guarded(
            "async const c = might(0)\n do { const a = try fail()\n const v = try await c } catch x {}\n print(take(s))",
        ),
        // A `task` and an `async const` child in one group.
        guarded(
            "async const c = might(1)\n task { const q = try await failing() }\n const v = try await c\n print(take(s))",
        ),
        guarded("async const c = failing()\n task { const q = await ready() }\n print(take(s))"),
        // Shadowing names change neither the obligation nor the binding.
        guarded(
            "async const c = failing()\n if const c = pick(1) {}\n for s in 0..<1 {}\n print(take(s))",
        ),
        // The `catch` further out is the one reached.
        format!(
            "{OWNED}\n do {{ do {{ taskgroup {{ async const c = failing()\n print(take(s)) }} }} catch x {{ print(take(s)) }} }} catch e {{}}\n return 0"
        ),
        format!(
            "{OWNED}\n do {{ var i = 0\n while i < 1 {{ i = i + 1\n taskgroup {{ async const c = failing() }} }}\n print(take(s))\n const n = try fail() }} {CATCH}\n return 0"
        ),
    ] {
        assert_moved(&body);
    }
}

/// The `catch` runs, and what it moves is moved rather than copied.
#[test]
fn a_move_inside_the_catch_is_recorded() {
    for (body, trace) in [
        (format!("{OWNED}\n {GROUP} {CATCH}\n return 0"), ONE_RELEASE),
        (
            format!("const a = [sink([70])]\n {GROUP} catch e {{ const n = take(a) }}\n return 5"),
            &["drop array", "drop 70", "5"],
        ),
        (
            format!(
                "const f = ready()\n {GROUP} catch e {{ const g = f\n return await g }}\n return await f"
            ),
            &["7"],
        ),
        (
            format!(
                "var s = \"o\\(1)\"\n print(take(s))\n do {{ taskgroup {{ async const c = failing()\n s = \"r\\(2)\" }} }} {CATCH}\n return 0"
            ),
            &[
                "drop '1'",
                "drop 'o1'",
                "1",
                "drop '2'",
                "drop 'r2'",
                "1",
                "0",
            ],
        ),
    ] {
        runs(&program(&body), trace);
    }
}

/// Every failure was observed, or none can happen: the join adds nothing.
#[test]
fn a_group_that_cannot_fail_at_its_join_adds_no_way_into_the_catch() {
    for group in [
        "async const c = ready()\n print(take(s))",
        "async const c = might(1)\n const v = try await c\n print(take(s))",
        // A repeatable result: the handle stays usable after observing.
        "async const c = might(1)\n const v = try await c\n const w = try await c\n print(take(s))",
        // A result that is not Copyable, which the `await` consumes.
        "async const c = wrap(ready())\n const v = try await c\n print(await v)\n print(take(s))",
        "async const c = might(1)\n const d = c\n var f = d\n const v = try await f\n print(take(s))",
        "async const c = might(1)\n if 1 > 0 { const v = try await c } else { const w = try await c }\n print(take(s))",
        "async const c = might(1)\n const v = unsafe { try await c }\n print(take(s))",
        "async const c = might(1)\n async const d = might(2)\n const v = try await d\n const w = try await c\n print(take(s))",
        // Observed by a `catch` inside the group.
        "async const c = failing()\n do { const v = try await c } catch x {}\n print(take(s))",
    ] {
        let trace: &[&str] = if group.contains("await v") {
            &["drop '1'", "7", "drop 'o1'", "1", "0"]
        } else {
            ONE_RELEASE
        };
        runs(&program(&guarded(group)), trace);
    }
    // The failing `await` itself is the way out, before the move.
    runs(
        &program(&guarded(
            "async const c = failing()\n const v = try await c\n print(take(s))",
        )),
        ONE_RELEASE,
    );
}

/// Leaving the group early cancels its children and drops their errors.
#[test]
fn a_group_left_early_delivers_no_child_error() {
    for child in [
        "async const c = failing()",
        "async const _ = failing()",
        "task { const q = try await failing() }",
    ] {
        runs(
            &program(&format!(
                "{OWNED}\n do {{ taskgroup {{ {child}\n print(take(s))\n return 2 }} }} {CATCH}\n return 3"
            )),
            &["drop '1'", "drop 'o1'", "1", "2"],
        );
        for exit in ["break", "continue"] {
            runs(
                &program(&format!(
                    "var i = 0\n do {{ while i < 1 {{ i = i + 1\n taskgroup {{ {child}\n {exit} }} }} }} catch e {{ return 2 }}\n return 3"
                )),
                &["3"],
            );
        }
    }
    // With `s` already moved, a join edge here would reject the `catch`. A `task`
    // is left out: its creation still reaches the `catch`, as on `main`.
    for child in ["async const c = failing()", "async const _ = failing()"] {
        for (exit, result) in [("break", "3"), ("continue", "3"), ("return 2", "2")] {
            runs(
                &program(&format!(
                    "{OWNED}\n print(take(s))\n var i = 0\n do {{ while i < 1 {{ i = i + 1\n taskgroup {{ {child}\n {exit} }} }} }} {CATCH}\n return 3"
                )),
                &["drop '1'", "drop 'o1'", "1", result],
            );
        }
    }
}

/// `async const _` has no handle, so nothing can observe its error before the
/// join.
#[test]
fn a_discarded_child_always_owes_its_observation() {
    for group in [
        "async const _ = failing()\n print(take(s))",
        "async const _ = failing()\n async const c = might(1)\n const v = try await c\n print(take(s))",
        "async const c = might(1)\n const v = try await c\n async const _ = failing()\n print(take(s))",
    ] {
        assert_moved(&guarded(group));
    }
    // One that cannot fail owes nothing.
    runs(
        &program(&guarded("async const _ = ready()\n print(take(s))")),
        ONE_RELEASE,
    );
    // Its `catch` runs, and the move there is recorded.
    runs(&program(&guarded("async const _ = failing()")), ONE_RELEASE);
}

#[test]
fn a_failing_join_releases_everything_once() {
    // A temporary held while the group's join is suspended.
    runs(
        &program(
            "do { return one(pack(), unsafe { taskgroup { async const c = failing() }\n 1 }) } catch e { print(5) }\n return 0",
        ),
        &["drop 70", "5", "0"],
    );
    // Locals of the group, finished and cancelled siblings, and an outer value.
    runs(
        &program(&format!(
            "{OWNED}\n do {{ taskgroup {{ const local = \"g\\(2)\"\n async const a = sink([70])\n async const c = failing()\n async const b = numbers() }} }} catch e {{ print(5) }}\n return 0"
        )),
        &[
            "drop '1'",
            "drop '2'",
            "drop 70",
            "drop 'g2'",
            "drop 70",
            "5",
            "drop 'o1'",
            "0",
        ],
    );
}

#[test]
fn stopping_a_frame_around_a_failing_group_releases_once() {
    let work = format!(
        "{HELPERS}\nasync fn work() -> Int {{\n {OWNED}\n do {{ taskgroup {{ async const a = sink([70])\n async const c = failing()\n const z = await ready() }} }} {CATCH}\n return 1\n}}"
    );
    completes(&work, &["drop '1'", "drop 70", "drop 'o1'", "1"]);
    stops(&work, 0, &["drop '1'", "drop 70"], &["drop 'o1'"]);
}

#[test]
fn a_group_in_a_synchronous_main_has_the_same_edge() {
    let source = |before: &str| {
        format!(
            "{PRELUDE}\n{HELPERS}\nfn main() {{\n {OWNED}\n {before}\n {GROUP} {CATCH}\n print(0)\n}}\n"
        )
    };
    let moved = source("print(take(s))");
    let ast = ashe_parser::parse(&moved).expect("source parses");
    ashe_semantics::analyze(&moved, &ast).expect_err("source is rejected");

    let valid = source("");
    let ast = ashe_parser::parse(&valid).expect("source parses");
    let analysis = ashe_semantics::analyze(&valid, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    common::assert_sanitized_execution(&ir, "1\n0\n");
}
