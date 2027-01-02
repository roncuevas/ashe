//! Transferring an element that holds a future out of a temporary array or
//! tuple (#207). The element changes owner, the other elements are destroyed at
//! the transfer and the aggregate's storage is released without it.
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
async fn give<T>(_ value: own T) -> T { return value }
async fn pick<T>(_ value: own T) -> T { return (await give(value), 1).0 }
fn take<T>(_ value: own T) -> Int {
    print("take")
    return 6
}
fn keeps<T>(_ value: own T, _ n: copy Int) -> Int {
    print("keeps")
    return n
}
fn noisy(_ n: copy Int) -> Int {
    print("make \(n)")
    return n
}
fn index(_ n: copy Int) -> Int {
    print("index \(n)")
    return n
}
"#;

fn plain(body: &str) -> String {
    format!("{HELPERS}\nasync fn run() -> Int {{\n {body}\n}}")
}

fn transfers(body: &str, trace: &[&str]) {
    runs(&plain(body), trace);
}

fn work(body: &str) -> String {
    format!("{HELPERS}\nasync fn work() -> Int {{\n {body}\n }}")
}

#[test]
fn a_binding_takes_the_element_and_the_rest_die_at_once() {
    for keyword in ["const", "var"] {
        transfers(
            &format!(
                "{keyword} f = [sink([1]), sink([2]), sink([3])][1]\n print(\"bound\")\n return await f"
            ),
            &["drop 1", "drop 3", "drop array", "bound", "drop 2", "2"],
        );
        transfers(
            &format!(
                "{keyword} f = (sink([1]), sink([2]), sink([3])).1\n print(\"bound\")\n return await f"
            ),
            &["drop 1", "drop 3", "bound", "drop 2", "2"],
        );
    }
    // Siblings with other owned storage are destroyed as well.
    transfers(
        "const f = (numbers(), sink([2]), [70]).1\n return await f",
        &["drop 70", "drop 2", "2"],
    );
}

/// The backend's own helper cannot collide with a function of the program.
#[test]
fn a_function_may_be_named_like_the_release_helper() {
    runs(
        "fn array_take() -> Int { return 3 }\nasync fn run() -> Int {\n const f = [sink([1])][0]\n return await f + array_take()\n}",
        &["drop array", "drop 1", "4"],
    );
}

#[test]
fn nested_aggregates_release_every_level() {
    // Level by level, as for projections of Copyable temporaries.
    for (body, trace) in [
        (
            "const f = [[sink([1]), sink([2])], [sink([3])]][0][1]\n return await f",
            &[
                "drop array",
                "drop 3",
                "drop array",
                "drop 1",
                "drop array",
                "drop 2",
                "2",
            ][..],
        ),
        (
            "const f = ((sink([1]), sink([2])), sink([3])).0.1\n return await f",
            &["drop 3", "drop 1", "drop 2", "2"],
        ),
        (
            "const f = ([sink([1]), sink([2])], sink([3])).0[1]\n return await f",
            &["drop 3", "drop 1", "drop array", "drop 2", "2"],
        ),
        (
            "const f = [(sink([1]), sink([2])), (sink([3]), sink([4]))][1].0\n return await f",
            &["drop 1", "drop 2", "drop array", "drop 4", "drop 3", "3"],
        ),
        // A whole nested aggregate is an element like any other.
        (
            "const a = [[sink([1])], [sink([2])]][1]\n return await a[0]",
            &[
                "drop array",
                "drop 1",
                "drop array",
                "drop 2",
                "drop array",
                "2",
            ],
        ),
    ] {
        transfers(body, trace);
    }
}

#[test]
fn every_source_of_a_temporary_gives_up_its_element() {
    for body in [
        "const f = unsafe { [sink([1]), sink([2])] }[0]\n return await f",
        "const f = unsafe { const a = [sink([1]), sink([2])]\n a }[0]\n return await f",
        "const a = [sink([1]), sink([2])]\n const f = unsafe { a }[0]\n return await f",
        "const f = unsafe { [sink([1]), sink([2])][0] }\n return await f",
        "return await unsafe { [sink([1]), sink([2])][0] }",
    ] {
        transfers(body, &["drop 2", "drop array", "drop 1", "1"]);
    }
    // A result built by a call.
    transfers(
        "const f = (await give([sink([1]), sink([2])]))[0]\n return await f",
        &["drop 2", "drop array", "drop 1", "1"],
    );
}

#[test]
fn returns_arguments_and_containers_receive_the_element() {
    transfers(
        "const f = await pick(sink([1]))\n return await f",
        &["drop 1", "1"],
    );
    transfers(
        "return take([sink([1]), sink([2])][0])",
        &["drop 2", "drop array", "take", "drop 1", "6"],
    );
    transfers(
        "return take((sink([1]), sink([2])).1)",
        &["drop 1", "take", "drop 2", "6"],
    );
    transfers(
        "const b = [[sink([1]), sink([2])][0]]\n return b.count",
        &["drop 2", "drop array", "drop array", "drop 1", "1"],
    );
    transfers(
        "var f = sink([9])\n f = (sink([1]), 0).0\n return await f",
        &["drop 9", "drop 1", "1"],
    );
    transfers(
        "var a = [sink([9])]\n a[0] = [sink([1])][0]\n return await a[0]",
        &["drop array", "drop 9", "drop 1", "drop array", "1"],
    );
}

#[test]
fn an_await_that_consumes_the_handle_takes_it_out_first() {
    transfers(
        "const g = await [give(sink([1])), give(sink([2]))][0]\n return await g",
        &["drop 2", "drop array", "drop 1", "1"],
    );
    transfers(
        "const g = await (give(sink([1])), give(sink([2]))).1\n return await g",
        &["drop 1", "drop 2", "2"],
    );
}

#[test]
fn the_aggregate_and_each_index_are_evaluated_once_in_order() {
    transfers(
        "const f = [sink([noisy(1)]), sink([noisy(2)])][index(1)]\n return await f",
        &[
            "make 1",
            "make 2",
            "index 1",
            "drop 1",
            "drop array",
            "drop 2",
            "2",
        ],
    );
    transfers(
        "const f = [[sink([1])], [sink([2])]][index(0)][index(0)]\n return await f",
        &[
            "index 0",
            "drop array",
            "drop 2",
            "drop array",
            "index 0",
            "drop array",
            "drop 1",
            "1",
        ],
    );
}

#[test]
fn a_failure_before_or_after_the_transfer_destroys_each_value_once() {
    for (body, trace) in [
        (
            "do {\n const f = [sink([1])][try await bad()]\n } catch error {}\n return 5",
            &["drop array", "drop 1", "5"][..],
        ),
        (
            "do {\n const f = [[sink([1])], [sink([2])]][0][try await bad()]\n } catch error {}\n return 5",
            &[
                "drop array",
                "drop 2",
                "drop array",
                "drop array",
                "drop 1",
                "5",
            ],
        ),
        // The element is already out when a later argument fails.
        (
            "do {\n const v = keeps([sink([1]), sink([2])][0], try await bad())\n } catch error {}\n return 5",
            &["drop 2", "drop array", "drop 1", "5"],
        ),
        (
            "const f = [sink([1])][unsafe {\n if true { return 5 }\n 0\n }]\n return 0",
            &["drop array", "drop 1", "5"],
        ),
    ] {
        transfers(body, trace);
    }
}

#[test]
fn stopping_a_frame_around_a_transfer_destroys_each_value_once() {
    // While the index is evaluated, the aggregate is still whole.
    let indexing = work("const f = [sink([1])][await zero()]\n return await f");
    stops(&indexing, 0, &[], &["drop array", "drop 1"]);
    completes(&indexing, &["drop array", "drop 1"]);
    // While a later argument is evaluated, only the element is left.
    stops(
        &work("return keeps([sink([1]), sink([2])][0], await zero())"),
        0,
        &["drop 2", "drop array"],
        &["drop 1"],
    );
    // While the taken handle is awaited, and while the consuming await runs.
    stops(
        &work("const f = [sink([1]), sink([2])][0]\n return await f"),
        0,
        &["drop 2", "drop array"],
        &["drop 1"],
    );
    stops(
        &work("const g = await [give(sink([1])), give(sink([2]))][0]\n return await g"),
        0,
        &["drop 2", "drop array"],
        &["drop 1"],
    );
}

fn source(body: &str) -> String {
    format!("{PRELUDE}\n{}\nfn main() {{}}\n", plain(body))
}

fn backend_errors(body: &str) -> String {
    let source = source(body);
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    format!(
        "{:?}",
        ashe_codegen_llvm::emit(&program).expect_err("the backend refuses the source")
    )
}

/// Discarding an element is not part of this change.
#[test]
fn an_element_discarded_as_a_statement_is_still_refused() {
    for body in [
        "[ready()][0]\n return 0",
        "(ready(), 1).0\n return 0",
        "unsafe { [ready()][0] }\n return 0",
        "if true {\n (ready(), 1).0\n }\n return 0",
        "const _ = [ready()][0]\n return 0",
    ] {
        let errors = backend_errors(body);
        assert!(
            errors.contains("element of a temporary") || errors.contains("cannot be retained"),
            "{body}: {errors}"
        );
    }
}

/// A generic function cannot reuse a value it put into a temporary.
#[test]
fn an_unconstrained_generic_value_is_not_moved_implicitly() {
    let source = format!(
        "{PRELUDE}\nfn keep<T>(_ v: own T) -> Int {{ const a = [v][0]\n const b = v\n return 1 }}\n{}\nfn main() {{}}\n",
        plain("return keep(ready())")
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let errors = ashe_codegen_llvm::emit(&program).expect_err("reuse is refused");
    assert!(
        format!("{errors:?}").contains("cannot be retained"),
        "{errors:?}"
    );
}

#[test]
fn an_element_of_a_binding_cannot_be_taken() {
    for body in [
        "const a = [ready()]\n const g = a[0]\n return await g",
        "const t = (ready(), 1)\n const g = t.0\n return await g",
        "const a = [[ready()]]\n const g = a[0][0]\n return await g",
        "const a = [ready()]\n return take(a[0])",
        "const a = [ready()]\n const g = unsafe { a[0] }\n return await g",
    ] {
        let source = source(body);
        let ast = ashe_parser::parse(&source).expect("source parses");
        let errors = ashe_semantics::analyze(&source, &ast).expect_err("source is rejected");
        assert!(
            errors[0].message().contains("element"),
            "{body}: {}",
            errors[0].message()
        );
    }
    // Moving the binding into the temporary spends it.
    let source = source("const a = [ready()]\n const f = unsafe { a }[0]\n return a.count");
    let ast = ashe_parser::parse(&source).expect("source parses");
    let errors = ashe_semantics::analyze(&source, &ast).expect_err("source is rejected");
    assert!(
        errors[0].message().contains("moved"),
        "{}",
        errors[0].message()
    );
}

#[test]
fn an_index_out_of_range_traps_before_the_transfer() {
    let path = std::env::temp_dir().join(format!("ashe-taken-{}.ashe", std::process::id()));
    std::fs::write(
        &path,
        "async fn ready() -> Int { return 7 }\nasync fn run() -> Int {\n const f = [ready()][3]\n return await f\n}\nfn main() {\n taskgroup {\n async const r = run()\n print(await r)\n }\n}\n",
    )
    .expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run ashe");
    let _ = std::fs::remove_file(&path);
    // A trap, not a compile error: nothing is printed by either stage.
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains("error"),
        "{output:?}"
    );
}
