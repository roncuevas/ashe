//! Using an element of a temporary array or tuple that holds a future, without
//! extracting it, and the `unsafe` block rule for such values (#207).
//!
//! `sink([n])` is a future that owns the array `[n]`: destroying it before it
//! runs, or running it to completion, prints `drop n` once. The sanitized runner
//! also checks that no allocation is left.

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use std::process::Command;

use driver::*;

const HELPERS: &str = r#"
async fn bad() throws Failure -> Int { throw Failure.failed() }
fn noisy(_ n: copy Int) -> Int {
    print("make \(n)")
    return n
}
fn index(_ n: copy Int) -> Int {
    print("index \(n)")
    return n
}
fn peek<T>(_ value: T) -> Int {
    print("peek")
    return 9
}
fn lent<T>(_ value: borrow T, _ other: borrow T) -> Int {
    print("lent")
    return 8
}
"#;

fn plain(body: &str) -> String {
    format!("{HELPERS}\nasync fn run() -> Int {{\n {body}\n}}")
}

fn awaits(body: &str, trace: &[&str]) {
    runs(&plain(body), trace);
}

#[test]
fn an_awaited_element_is_read_in_place_and_the_aggregate_dies_after_it() {
    awaits(
        "return await [sink([1]), sink([2])][0]",
        &["drop 1", "drop array", "drop 2", "1"],
    );
    awaits(
        "return await (sink([1]), sink([2])).1",
        &["drop 2", "drop 1", "2"],
    );
    awaits(
        "return await ((sink([1]), 0), sink([2])).0.0",
        &["drop 1", "drop 2", "1"],
    );
    awaits(
        "return await [(sink([1]), sink([2]))][0].0",
        &["drop 1", "drop array", "drop 2", "1"],
    );
    // A Copyable result is copied out before the aggregate is destroyed.
    awaits(
        "const v = await (numbers(), sink([2])).0\n print(v[0])\n return 3",
        &["drop 2", "70", "drop 70", "3"],
    );
}

#[test]
fn a_borrowed_argument_lasts_for_the_call() {
    awaits(
        "return peek([sink([1])][0])",
        &["peek", "drop array", "drop 1", "9"],
    );
    awaits("return peek((sink([1]), 0).0)", &["peek", "drop 1", "9"]);
    // Newest first, as for the temporaries of any call.
    awaits(
        "return lent([sink([1])][0], (sink([2]), 0).0)",
        &["lent", "drop 2", "drop array", "drop 1", "8"],
    );
}

#[test]
fn counts_and_other_members_are_read_before_the_aggregate_dies() {
    awaits(
        "return [[sink([1])]][0].count",
        &["drop array", "drop array", "drop 1", "1"],
    );
    awaits("return ((sink([1]), 5), 0).0.1", &["drop 1", "5"]);
    awaits(
        "const v = (([70], sink([1])), 0).0.0\n return v[0]",
        &["drop 1", "drop 70", "70"],
    );
}

#[test]
fn the_aggregate_and_the_index_are_each_evaluated_once_in_order() {
    awaits(
        "return await [sink([noisy(1)]), sink([noisy(2)])][index(1)]",
        &[
            "make 1",
            "make 2",
            "index 1",
            "drop 2",
            "drop array",
            "drop 1",
            "2",
        ],
    );
}

#[test]
fn a_failed_index_or_element_destroys_what_was_built() {
    for body in [
        "do {\n const v = await [sink([1])][try await bad()]\n } catch error {}\n return 5",
        "do {\n const v = peek([sink([1])][try await bad()])\n } catch error {}\n return 5",
        "do {\n const v = [[sink([1])]][try await bad()].count\n } catch error {}\n return 5",
    ] {
        let trace: &[&str] = if body.contains("count") {
            &["drop array", "drop array", "drop 1", "5"]
        } else {
            &["drop array", "drop 1", "5"]
        };
        awaits(body, trace);
    }
    awaits(
        "do {\n const v = try await [failing()][0]\n } catch error {}\n return 5",
        &["drop array", "5"],
    );
    awaits(
        "return await [sink([1])][unsafe {\n if true { return 5 }\n 0\n }]",
        &["drop array", "drop 1", "5"],
    );
}

#[test]
fn stopping_a_frame_suspended_on_an_element_destroys_the_aggregate_once() {
    // Suspended in the index, before the element is chosen.
    let indexing =
        format!("{HELPERS}\nasync fn work() -> Int {{ return await [sink([1])][await zero()] }}");
    stops(&indexing, 0, &[], &["drop array", "drop 1"]);
    completes(&indexing, &["drop 1", "drop array"]);
}

/// Each temporary stops like the same aggregate bound to a name: the awaited
/// frame is cancelled first, then the aggregate is destroyed once, in the order
/// it already had.
#[test]
fn stopping_a_frame_suspended_on_an_element_matches_the_bound_aggregate() {
    let array: (&[&str], &[&str]) = (
        &["drop 1", "drop array", "drop 2"],
        &["drop array", "drop 1", "drop 2"],
    );
    let tuple: (&[&str], &[&str]) = (&["drop 2", "drop 1"], &["drop 1", "drop 2"]);
    for (body, (cancelled, destroyed)) in [
        ("return await [sink([1]), sink([2])][0]", array),
        (
            "const a = [sink([1]), sink([2])]
 return await a[0]",
            array,
        ),
        ("return await (sink([1]), sink([2])).1", tuple),
        (
            "const t = (sink([1]), sink([2]))
 return await t.1",
            tuple,
        ),
    ] {
        let work = format!("{HELPERS}\nasync fn work() -> Int {{\n {body}\n }}");
        let mut trace = vec!["complete 0"];
        trace.extend(cancelled);
        trace.extend(["cancelled 1", "destroying"]);
        check(&work, End::Cancel { resumes: 0 }, &trace);
        let mut trace = vec!["complete 0", "destroying"];
        trace.extend(destroyed);
        check(&work, End::Destroy { resumes: 0 }, &trace);
    }
}

/// Suspended while the aggregate is still being built: the futures already
/// in it are destroyed once.
#[test]
fn stopping_a_frame_while_the_aggregate_is_built_destroys_the_built_elements() {
    for body in [
        "return await [sink([1]), sink([await zero()])][0]",
        "return await (sink([1]), await zero()).0",
    ] {
        let work = format!("{HELPERS}\nasync fn work() -> Int {{\n {body}\n }}");
        stops(&work, 0, &[], &["drop 1"]);
    }
}

#[test]
fn a_block_value_holding_a_future_moves_out_of_its_block() {
    for (body, trace) in [
        (
            "const f = sink([1])\n return await unsafe { f }",
            &["drop 1", "1"][..],
        ),
        (
            "const f = sink([1])\n return await unsafe { (f) }",
            &["drop 1", "1"],
        ),
        (
            "const f = sink([1])\n return await unsafe { unsafe { f } }",
            &["drop 1", "1"],
        ),
        (
            "const f = sink([1])\n return peek(unsafe { f })",
            &["peek", "drop 1", "9"],
        ),
        (
            "const a = [sink([1])]\n return unsafe { a }.count",
            &["drop array", "drop 1", "1"],
        ),
        (
            "const a = [sink([1])]\n return await unsafe { a }[0]",
            &["drop 1", "drop array", "1"],
        ),
        (
            "const t = (sink([1]), 4)\n return await unsafe { t }.0",
            &["drop 1", "1"],
        ),
        (
            "const t = (sink([1]), 4)\n return unsafe { t }.1",
            &["drop 1", "4"],
        ),
        (
            "const a = [sink([1])]\n const s = \"n \\(unsafe { a }.count)\"\n print(s)\n return 0",
            &["drop array", "drop 1", "drop '1'", "n 1", "drop 'n 1'", "0"],
        ),
    ] {
        awaits(body, trace);
    }
}

fn source(body: &str) -> String {
    format!("{PRELUDE}\n{}\nfn main() {{}}\n", plain(body))
}

fn rejected(body: &str) -> Vec<String> {
    let source = source(body);
    let ast = ashe_parser::parse(&source).expect("source parses");
    ashe_semantics::analyze(&source, &ast)
        .expect_err("source is rejected")
        .iter()
        .map(|error| error.message())
        .collect()
}

#[test]
fn a_moved_value_cannot_be_used_again() {
    for body in [
        "const f = ready()\n const v = await unsafe { f }\n return await f",
        "const a = [ready()]\n const n = unsafe { a }.count\n return a.count",
        "const f = ready()\n var i = 0\n while i < 2 {\n i = i + 1\n const v = await unsafe { f }\n }\n return 0",
    ] {
        let errors = rejected(body);
        assert!(
            errors.iter().any(|error| error.contains("moved")),
            "{body}: {errors:?}"
        );
    }
}

#[test]
fn an_element_of_a_binding_cannot_leave_its_block() {
    for body in [
        "const a = [ready()]\n return await unsafe { a[0] }",
        "const t = (ready(), 1)\n return await unsafe { t.0 }",
    ] {
        let errors = rejected(body);
        assert!(
            errors[0].contains("partial move") || errors[0].contains("element"),
            "{body}: {errors:?}"
        );
    }
}

/// Keeping the element needs it extracted from the temporary, which is not
/// implemented: the backend refuses to give the handle a second owner.
#[test]
fn extracting_an_element_of_a_temporary_is_still_refused() {
    for body in [
        "const g = [ready()][0]\n return await g",
        "const g = (ready(), 1).0\n return await g",
        "const g = unsafe { [ready()][0] }\n return await g",
        "return await unsafe { [ready()][0] }",
        // The await consumes the handle when the result holds a future.
        "const g = await [give(ready())][0]\n return await g",
        "const g = await (give(ready()), 1).0\n return await g",
        "return take([ready()][0])",
    ] {
        let source = format!(
            "{PRELUDE}\nasync fn give<T>(_ v: own T) -> T {{ return v }}\nfn take<T>(_ v: own T) -> Int {{ return 1 }}\n{}\nfn main() {{}}\n",
            plain(body)
        );
        let ast = ashe_parser::parse(&source).expect("source parses");
        let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
        let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
        let errors = ashe_codegen_llvm::emit(&program).expect_err("extraction is refused");
        assert!(
            format!("{errors:?}").contains("cannot be retained"),
            "{body}: {errors:?}"
        );
    }
}

fn trap(name: &str, body: &str) -> std::process::Output {
    let path = std::env::temp_dir().join(format!("ashe-lent-{name}-{}.ashe", std::process::id()));
    let source = format!(
        "async fn ready() -> Int {{ return 7 }}\nasync fn run() -> Int {{\n {body}\n }}\nfn main() {{\n taskgroup {{\n async const r = run()\n print(await r)\n }}\n}}\n"
    );
    std::fs::write(&path, source).expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run ashe");
    let _ = std::fs::remove_file(&path);
    output
}

#[test]
fn an_index_out_of_range_still_traps() {
    let bound = trap("bound", "const a = [ready()]\n return await a[3]");
    let temporary = trap("temporary", "return await [ready()][3]");
    assert!(!temporary.status.success());
    assert!(temporary.stdout.is_empty(), "{temporary:?}");
    assert_eq!(temporary.status, bound.status);
    assert_eq!(temporary.stderr, bound.stderr);
}
