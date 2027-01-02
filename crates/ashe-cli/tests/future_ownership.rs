//! A `Future` handle has one owner: binding it to a new name moves it (#174).

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use common::{assert_ffi_sanitized_execution_with_real_bridge, assert_sanitized_execution};

use driver::*;

const SAFE_WAKE_FIXTURE: &str = include_str!("fixtures/safe_external_wakeup.c");

/// `run` wraps `body` in a taskgroup and returns 5.
fn grouped(body: &str) -> String {
    format!("async fn run() -> Int {{\n taskgroup {{\n {body}\n }}\n return 5\n}}")
}

fn plain(body: &str) -> String {
    format!("async fn run() -> Int {{\n {body}\n}}")
}

#[test]
fn moving_a_child_handle() {
    for body in [
        "async const c = zero()\n const d = c\n const v = await d",
        "async const c = zero()\n var d = c\n const v = await d",
        "async const c = zero()\n const d = c\n const e = d\n const v = await e",
        "async const c = zero()\n const d = c\n const a = await d\n const b = await d",
        "async const c = zero()\n const a = await c\n const d = c\n const b = await d",
        "async const c = zero()\n const d = c",
    ] {
        runs(&grouped(body), &["5"]);
    }
}

#[test]
fn a_moved_child_frees_its_result_once() {
    runs(
        &grouped("async const c = numbers()\n const d = c\n const v = await d\n print(v[0])"),
        &["70", "drop 70", "5"],
    );
    runs(
        &grouped("async const c = label()\n const d = c\n const v = await d\n print(v)"),
        &["L", "5"],
    );
}

#[test]
fn moving_an_ordinary_future() {
    for body in [
        "const f = ready()\n const h = f\n return await h",
        "var f = zero()\n f = ready()\n return await f",
        "var f = ready()\n f = f\n return await f",
        "var f = zero()\n const g = ready()\n f = g\n return await f",
        "const f = ready()\n const t = (f, 1)\n const u = t\n const (g, n) = u\n return await g",
    ] {
        runs(&plain(body), &["7"]);
    }
    for body in [
        "const f = ready()\n const a = [f]\n const b = a\n return b.count * 7",
        "const f = ready()\n const a = [f]\n return await a[0]",
    ] {
        runs(&plain(body), &["drop array", "7"]);
    }
    runs(
        &grouped("const f = zero()\n const h = f\n const v = await h"),
        &["5"],
    );
    runs(
        &plain("const f = zero()\n if 1 > 0 { const g = f }\n return 7"),
        &["7"],
    );
}

#[test]
fn moving_a_future_that_owns_a_value() {
    runs(
        &plain("const f = sink([70])\n const h = f\n return await h"),
        &["drop 70", "70"],
    );
    // Never awaited: the moved frame still releases its argument once.
    runs(
        &plain("const f = sink([70])\n const h = f\n return 5"),
        &["drop 70", "5"],
    );
}

#[test]
fn copyable_values_are_still_copied() {
    returns(
        "fn run() -> Int {\n const a = [70]\n const b = a\n const t = (a, b)\n return a[0] + b[0]\n}",
        &["drop 70", "140"],
    );
}

#[test]
fn a_child_can_be_awaited_after_leaving_the_group_by_return() {
    runs(
        "async fn run() -> Int {\n taskgroup {\n async const c = ready()\n const d = c\n return await d\n }\n return 0\n}",
        &["7"],
    );
}

#[test]
fn leaving_a_group_with_a_moved_child() {
    for body in [
        "while true {\n taskgroup {\n async const c = sink([70])\n const d = c\n break\n }\n }",
        "var i = 0\n while i < 1 {\n i = i + 1\n taskgroup {\n async const c = sink([70])\n const d = c\n continue\n }\n }",
        "do {\n taskgroup {\n async const c = sink([70])\n const d = c\n throw Failure.failed()\n }\n } catch error {}",
        "taskgroup {\n async const c = sink([70])\n const d = c\n async const e = failing()\n }",
    ] {
        let body = if body.contains("failing") {
            format!("do {{\n {body}\n }} catch error {{}}")
        } else {
            body.to_owned()
        };
        runs(&plain(&format!("{body}\n return 5")), &["drop 70", "5"]);
    }
}

/// The parent suspends at `await ready()` while the moved child holds its
/// result, so cancellation and destruction must release it through the new owner.
#[test]
fn stopping_a_frame_releases_a_moved_child_once() {
    let work = "async fn work() -> Int {\n taskgroup {\n async const c = numbers()\n const d = c\n const s = await ready()\n const v = await d\n print(v[0])\n }\n return 0\n}";
    completes(work, &["70", "drop 70"]);
    stops(work, 0, &[], &["drop 70"]);
}

/// `external(mode: 1)` stays suspended until another thread wakes it.
fn with_external_wake(body: &str, stdout: &str) {
    let source = format!(
        r#"
foreign "C" from "fixture" {{
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_join() -> Int
}}
enum Failure {{ case failed }}
async fn ready() -> Int {{ return 7 }}
async fn external(_ values: own Array<Int>) -> Int {{
    const started = unsafe {{ fixture_safe_begin(1) }}
    const seven = await ready()
    return values[0] + seven
}}
async fn fail() throws Failure -> Int {{ throw Failure.failed() }}
async fn elements() -> Int {{
    var a = [external([1])]
    a[0] = external([70])
    return await a[0]
}}
async fn slow<T>(_ v: own T) -> T {{
    const seven = await external([7])
    return v
}}
async fn awaits_a_temporary() -> Int {{
    const a = await slow([external([1])])
    return a.count
}}
async fn holds_and_awaits() -> Int {{
    taskgroup {{
        async const c = slow(external([1]))
        const inner = await c
    }}
    return 0
}}
async fn lent_element() -> Int {{
    return await [external([1]), external([2])][0]
}}
async fn lent_member() -> Int {{
    return await (external([1]), external([2])).1
}}
async fn lent_index() -> Int {{
    return await [external([1])][await external([7]) - 14]
}}
async fn forward<T>(_ v: own T) -> T {{ return v }}
async fn taken_element() -> Int {{
    const f = [external([1]), external([2])][0]
    return await f
}}
async fn taken_by_consuming_await() -> Int {{
    const f = await [forward(external([1])), forward(external([2]))][0]
    return await f
}}
async fn taken_after_index() -> Int {{
    const f = [external([1])][await external([7]) - 14]
    return await f
}}
async fn holder() -> Int {{
    const f = external([70])
    const h = f
    return await h
}}
async fn work() throws Failure -> Int {{
    taskgroup {{
{body}
    }}
    return 0
}}
fn main() {{
    do {{
        taskgroup {{
            async const result = work()
            print(try await result)
        }}
    }} catch error {{
        print("cancelled")
    }}
    print(unsafe {{ fixture_safe_join() }})
}}
"#
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    let ir = replace_once(
        &ir,
        "  ret i32 %exit.status\n}\n",
        "  call void @ashe_test_assert_no_live_allocations()\n  call void @ashe_cleanup_allocations()\n  ret i32 %exit.status\n}\n",
    );
    assert_ffi_sanitized_execution_with_real_bridge(
        &trace_releases(&ir),
        SAFE_WAKE_FIXTURE,
        stdout,
    );
}

#[test]
fn the_join_polls_a_moved_child_after_an_external_wake() {
    with_external_wake(
        "async const c = external([70])\n const d = c",
        "drop 70\n0\n1\n",
    );
    with_external_wake(
        "async const c = external([70])\n const d = c\n print(await d)",
        "drop 70\n77\n0\n1\n",
    );
}

#[test]
fn a_failing_sibling_cancels_a_suspended_moved_child() {
    with_external_wake(
        "async const c = external([70])\n const d = c\n async const broken = fail()",
        "drop 70\ncancelled\n1\n",
    );
}

#[test]
fn cancellation_releases_a_suspended_moved_future_once() {
    with_external_wake(
        "async const c = holder()\n async const broken = fail()",
        "drop 70\ncancelled\n1\n",
    );
}

#[test]
fn cancellation_releases_a_suspended_element_written_into_an_array() {
    with_external_wake(
        "async const c = elements()\n async const broken = fail()",
        "drop 1\ndrop 70\ndrop array\ncancelled\n1\n",
    );
}

/// The temporary is cancelled before it moves its result out, so it still owns
/// the array and the future inside it.
#[test]
fn a_cancelled_await_of_a_temporary_releases_its_argument() {
    with_external_wake(
        "async const c = awaits_a_temporary()\n async const broken = fail()",
        "drop 7\ndrop array\ndrop 1\ncancelled\n1\n",
    );
}

/// An element of a temporary, and the aggregate around it, across an external
/// wake (#207).
#[test]
fn an_external_wake_completes_an_await_on_a_temporary_element() {
    with_external_wake(
        "async const c = lent_element()\n print(await c)",
        "drop 1\ndrop array\ndrop 2\n8\n0\n1\n",
    );
    with_external_wake(
        "async const c = lent_member()\n print(await c)",
        "drop 2\ndrop 1\n9\n0\n1\n",
    );
    with_external_wake(
        "async const c = lent_index()\n print(await c)",
        "drop 7\ndrop 1\ndrop array\n8\n0\n1\n",
    );
}

#[test]
fn cancellation_releases_a_temporary_whose_element_is_awaited() {
    for (child, stdout) in [
        ("lent_element", "drop 1\ndrop array\ndrop 2\ncancelled\n1\n"),
        ("lent_member", "drop 2\ndrop 1\ncancelled\n1\n"),
        // Suspended in the index: nothing has been read from the array yet.
        ("lent_index", "drop 7\ndrop array\ndrop 1\ncancelled\n1\n"),
    ] {
        with_external_wake(
            &format!("async const c = {child}()\n async const broken = fail()"),
            stdout,
        );
    }
}

/// The same, with the element taken out of the temporary first: the others die
/// at the transfer, before any wake.
#[test]
fn an_external_wake_completes_an_await_on_a_taken_element() {
    for (child, stdout) in [
        ("taken_element", "drop 2\ndrop array\ndrop 1\n8\n0\n1\n"),
        (
            "taken_by_consuming_await",
            "drop 2\ndrop array\ndrop 1\n8\n0\n1\n",
        ),
        ("taken_after_index", "drop 7\ndrop array\ndrop 1\n8\n0\n1\n"),
    ] {
        with_external_wake(
            &format!("async const c = {child}()\n print(await c)"),
            stdout,
        );
    }
}

#[test]
fn cancellation_releases_a_taken_element_once() {
    for (child, stdout) in [
        (
            "taken_element",
            "drop 2\ndrop array\ndrop 1\ncancelled\n1\n",
        ),
        (
            "taken_by_consuming_await",
            "drop 2\ndrop array\ndrop 1\ncancelled\n1\n",
        ),
        // Suspended in the index: nothing has been taken yet.
        (
            "taken_after_index",
            "drop 7\ndrop array\ndrop 1\ncancelled\n1\n",
        ),
    ] {
        with_external_wake(
            &format!("async const c = {child}()\n async const broken = fail()"),
            stdout,
        );
    }
}

#[test]
fn returning_from_the_group_cancels_a_suspended_moved_child() {
    with_external_wake(
        "async const c = external([70])\n const d = c\n return 3",
        "drop 70\n3\n1\n",
    );
}

/// The semantic error codes for `functions`.
fn rejected(functions: &str) -> Vec<String> {
    let source = format!("{PRELUDE}\n{functions}\nfn main() {{}}\n");
    let ast = ashe_parser::parse(&source).expect("source parses");
    ashe_semantics::analyze(&source, &ast)
        .expect_err("source is rejected")
        .iter()
        .map(|error| error.message())
        .collect()
}

#[test]
fn the_previous_owner_cannot_be_used() {
    for body in [
        "async const c = zero()\n const d = c\n const v = await c",
        "const f = zero()\n const h = f\n const v = await f",
        "const f = zero()\n const t = (f, 1)\n const v = await f",
    ] {
        let errors = rejected(&grouped(body));
        assert_eq!(errors.len(), 1, "{body}: {errors:?}");
        assert!(
            errors[0].contains("future handle was moved on line"),
            "{body}: {errors:?}"
        );
    }
    let errors = rejected(&plain(
        "const f = zero()\n if 1 > 0 { const g = f }\n return await f",
    ));
    assert!(errors[0].contains("may have been moved"), "{errors:?}");
}

#[test]
fn a_child_handle_stays_in_its_group_block() {
    for (body, operation) in [
        (
            "async const c = zero()\n const x = unsafe { const d = c\n 1 }",
            "move it out of its block",
        ),
        (
            "async const c = zero()\n var d = c\n const e = d\n d = zero()",
            "overwrite it",
        ),
        (
            "async const c = zero()\n const t = (c, 1)",
            "store it in a tuple or array",
        ),
        (
            "async const c = zero()\n const a = [c]",
            "store it in a tuple or array",
        ),
        (
            "async const c = zero()\n var d = zero()\n d = c",
            "assign it to an existing binding",
        ),
        (
            "async const c = zero()\n var d = c\n d = zero()",
            "overwrite it",
        ),
        (
            "async const c = zero()\n if 1 > 0 { const d = c }",
            "move it out of its block",
        ),
        (
            "async const c = zero()\n const _ = c",
            "destructure or discard it",
        ),
        (
            "async const c = zero()\n task { const v = await c }",
            "capture it in a `task` block",
        ),
        (
            "async const c = zero()\n const d = c\n task { const v = await d }",
            "capture it in a `task` block",
        ),
        (
            "async const c = zero()\n const v = take(c)",
            "pass it to an `own` parameter",
        ),
    ] {
        let functions = format!(
            "fn take<T>(_ value: own T) -> Int {{ return 1 }}\n{}",
            grouped(body)
        );
        let errors = rejected(&functions);
        assert!(
            errors
                .iter()
                .any(|error| error.starts_with(&format!("cannot {operation}:"))),
            "{body}: {errors:?}"
        );
    }
    let errors = rejected(&grouped(
        "var outer = zero()\n taskgroup {}\n async const c = zero()\n outer = c",
    ));
    assert!(errors[0].starts_with("cannot assign it"), "{errors:?}");
}

#[test]
fn elements_cannot_be_copied_out_of_an_array() {
    for body in [
        "const a = [zero()]\n const g = a[0]\n return 0",
        "const a = [zero()]\n for f in a { const v = await f }\n return 0",
    ] {
        let errors = rejected(&plain(body));
        assert!(errors[0].contains("indexed element"), "{body}: {errors:?}");
    }
}

/// Generic bodies are checked without knowing `T`, so the backend refuses the
/// second owner that monomorphization would create.
#[test]
fn the_backend_refuses_to_retain_a_future() {
    let source = format!(
        "{PRELUDE}\nfn duplicate<T>(_ value: own T) -> Int {{\n const first = value\n const second = value\n return 1\n}}\n{}\nfn main() {{}}\n",
        plain("return duplicate(zero())")
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let errors = ashe_codegen_llvm::emit(&program).expect_err("a retained future is refused");
    assert!(
        format!("{errors:?}").contains("cannot be retained"),
        "{errors:?}"
    );
}

/// The regressions above would miss a double owner if the sanitizer could not
/// see it: destroying the moved frame twice must fail.
#[test]
#[should_panic]
fn a_second_destruction_of_a_moved_frame_is_detected() {
    let source = format!(
        "{PRELUDE}\n{}\nfn main() {{\n taskgroup {{\n async const r = run()\n print(await r)\n }}\n}}\n",
        plain("const f = ready()\n const h = f\n return await h")
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    let call = "  call void @ashe_runtime_future_destroy(ptr %frame)\n";
    assert!(ir.contains(call), "the drop glue destroys the frame");
    let ir = ir.replacen(call, &format!("{call}{call}"), 1);
    assert_sanitized_execution(&ir, "7\n");
}

/// The join finds a moved child's own error through its new owner.
#[test]
fn a_moved_child_reports_its_own_error_once() {
    for body in [
        "async const c = failing()\n const d = c",
        "async const c = failing()\n const d = c\n const v = try await d",
        "async const c = failing()\n const d = c\n do { const v = try await d } catch error {}\n throw Failure.failed()",
    ] {
        runs(
            &format!(
                "async fn work() throws Failure -> Int {{\n taskgroup {{\n {body}\n }}\n return 0\n}}\nasync fn run() -> Int {{\n const held = [70]\n do {{\n taskgroup {{\n async const w = work()\n const v = try await w\n }}\n }} catch error {{\n print(\"failed\")\n }}\n return held[0]\n}}"
            ),
            &["failed", "drop 70", "70"],
        );
    }
}

/// The stop before the move releases the child through `c`, the one after it
/// through `d`: moving does not rewrite the paths already emitted.
#[test]
fn a_move_between_two_suspensions_keeps_both_stops() {
    let work = "async fn work() -> Int {\n taskgroup {\n async const c = numbers()\n const s = await ready()\n const d = c\n const t = await ready()\n const v = await d\n print(v[0])\n }\n return 0\n}";
    completes(work, &["70", "drop 70"]);
    stops(work, 0, &[], &["drop 70"]);
    stops(work, 1, &[], &["drop 70"]);
}

#[test]
fn a_conditional_move_releases_on_both_paths() {
    for condition in ["1 > 0", "1 < 0"] {
        runs(
            &grouped(&format!(
                "const f = sink([70])\n if {condition} {{ const g = f }}"
            )),
            &["drop 70", "5"],
        );
    }
}

/// `wrap` returns its argument, so awaiting it consumes the child: its result
/// is a future, which has one owner (#181).
const WRAP: &str = "async fn wrap<T>(_ v: own T) -> T { return v }\nasync fn twrap<T>(_ v: own T) throws Failure -> T { return v }";

/// Runs `body` in a taskgroup of a throwing child and reports how it ended.
fn consuming(body: &str) -> String {
    format!(
        "{WRAP}\nasync fn work() throws Failure -> Int {{\n {body}\n return 5\n}}\nasync fn run() -> Int {{\n do {{\n taskgroup {{\n async const w = work()\n return try await w\n }}\n }} catch error {{\n print(\"failed\")\n }}\n return 0\n}}"
    )
}

#[test]
fn the_join_skips_a_child_that_await_consumed() {
    for body in [
        // The join itself, without and with fallible children.
        "const inner = await c",
        "const d = c\n const inner = await d",
        // A sibling that fails makes the join cancel what remains.
        "const inner = await c\n async const s = failing()",
        "const d = c\n const inner = await d\n async const s = failing()",
        "async const s = failing()\n const inner = await c",
    ] {
        let source = consuming(&format!(
            "taskgroup {{\n async const c = wrap(sink([70]))\n {body}\n }}"
        ));
        let trace: &[&str] = if body.contains("failing") {
            &["drop 70", "failed", "0"]
        } else {
            &["drop 70", "5"]
        };
        runs(&source, trace);
    }
}

#[test]
fn the_join_skips_a_consumed_child_that_can_fail() {
    for (body, trace) in [
        (
            "const inner = try await c\n print(await inner)",
            &["drop 70", "70", "5"][..],
        ),
        (
            "do { const inner = try await c\n print(try await failing()) } catch error {}",
            &["drop 70", "5"],
        ),
        (
            "const inner = try await c\n async const s = failing()",
            &["drop 70", "failed", "0"],
        ),
    ] {
        runs(
            &consuming(&format!(
                "taskgroup {{\n async const c = twrap(sink([70]))\n {body}\n }}"
            )),
            trace,
        );
    }
}

/// The child fails, so the `await` destroys its frame before the error reaches
/// the `catch`, inside the group or around it.
#[test]
fn the_join_skips_a_consumed_child_that_failed() {
    const BROKEN: &str =
        "async fn broken<T>(_ v: own T) throws Failure -> T { throw Failure.failed() }";
    for (body, trace) in [
        (
            "taskgroup {\n async const c = broken(sink([70]))\n do { const inner = try await c } catch error { print(\"caught\") }\n }",
            &["drop 70", "caught", "5"][..],
        ),
        (
            "taskgroup {\n async const c = broken(sink([70]))\n do { const inner = try await c } catch error {}\n async const s = failing()\n }",
            &["drop 70", "failed", "0"],
        ),
        (
            "taskgroup {\n async const c = broken(sink([70]))\n const inner = try await c\n }",
            &["drop 70", "failed", "0"],
        ),
    ] {
        runs(&format!("{BROKEN}\n{}", consuming(body)), trace);
    }
}

/// Only the path that awaited the child has nothing left to join, and each
/// iteration starts again with an owned child.
#[test]
fn a_child_consumed_on_one_path_is_still_joined_on_the_other() {
    for spawn in ["wrap(sink([70]))", "twrap(sink([70]))"] {
        let body = format!(
            "var i = 0\n while i < 3 {{\n taskgroup {{\n async const c = {spawn}\n if i == 1 {{ const inner = {} c }}\n }}\n i = i + 1\n }}",
            if spawn.starts_with('t') {
                "try await"
            } else {
                "await"
            }
        );
        runs(&consuming(&body), &["drop 70", "drop 70", "drop 70", "5"]);
    }
}

#[test]
fn leaving_a_group_after_consuming_a_child() {
    for body in [
        "while true {\n taskgroup {\n async const c = wrap(sink([70]))\n const inner = await c\n break\n }\n }",
        "var i = 0\n while i < 1 {\n i = i + 1\n taskgroup {\n async const c = wrap(sink([70]))\n const inner = await c\n continue\n }\n }",
        "taskgroup {\n async const c = wrap(sink([70]))\n const inner = await c\n return 5\n }",
        "do {\n taskgroup {\n async const c = wrap(sink([70]))\n const inner = await c\n throw Failure.failed()\n }\n } catch error {}",
        "do {\n taskgroup {\n async const c = wrap(sink([70]))\n const inner = await c\n print(try await failing())\n async const later = wrap(sink([70]))\n }\n } catch error {}",
    ] {
        runs(&consuming(body), &["drop 70", "5"]);
    }
}

/// The parent suspends after consuming one child, then before joining the
/// other, so cancellation and destruction see one empty and one owned binding.
#[test]
fn stopping_a_frame_after_consuming_a_child() {
    let work = format!(
        "{WRAP}\nasync fn work() -> Int {{\n taskgroup {{\n async const c = wrap(sink([70]))\n async const d = numbers()\n const inner = await c\n const s = await ready()\n }}\n return 0\n}}"
    );
    completes(&work, &["drop 70", "drop 70"]);
    stops(&work, 0, &[], &["drop 70", "drop 70"]);
}

#[test]
fn the_join_skips_a_consumed_child_after_an_external_wake() {
    const SLOW: &str = "async const c = slow(external([1]))\n const inner = await c";
    with_external_wake(SLOW, "drop 7\ndrop 1\n0\n1\n");
    with_external_wake(
        &format!("{SLOW}\n async const other = external([70])"),
        "drop 7\ndrop 1\ndrop 70\n0\n1\n",
    );
    with_external_wake(
        &format!("{SLOW}\n async const broken = fail()"),
        "drop 7\ndrop 1\ncancelled\n1\n",
    );
    // Stopped while the await is suspended, before it consumed anything.
    with_external_wake(
        "async const c = holds_and_awaits()\n async const broken = fail()",
        "drop 7\ndrop 1\ncancelled\n1\n",
    );
}
