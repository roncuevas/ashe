//! Writing to an array of futures: it owns each element once (#179).

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;

/// Untraced: growth frees buffers without their frames, which the release trace
/// cannot tell apart. ASan and the allocation registry still see a frame freed
/// twice or never.
fn clean(body: &str, stdout: &str) {
    let source = format!(
        "{PRELUDE}\n{}\nfn main() {{ taskgroup {{ async const r = run()\n print(await r) }} }}\n",
        plain(body)
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    common::assert_sanitized_execution(&ir, stdout);
}

fn plain(body: &str) -> String {
    format!(
        "fn broken() throws Failure -> Int {{ throw Failure.failed() }}\nasync fn run() -> Int {{\n {body}\n}}"
    )
}

/// Each `drop N` is the array owned by one element's frame.
#[test]
fn a_replaced_element_is_destroyed_once_and_the_others_survive() {
    runs(
        &plain(
            "var a = [sink([70]), sink([72])]\n a[0] = sink([71])\n print(await a[0])\n print(await a[1])\n return a.count",
        ),
        &[
            "drop 70",
            "drop 71",
            "71",
            "drop 72",
            "72",
            "drop array",
            "2",
        ],
    );
}

#[test]
fn a_handle_moves_into_an_element() {
    runs(
        &plain("var a = [sink([70])]\n const f = sink([71])\n a[0] = f\n return await a[0]"),
        &["drop 70", "drop 71", "drop array", "71"],
    );
    clean(
        "var a = [sink([70])]\n const f = sink([71])\n a.append(f)\n return await a[1]",
        "71\n",
    );
}

#[test]
fn a_completed_element_can_be_replaced() {
    runs(
        &plain(
            "var a = [numbers()]\n const v = await a[0]\n print(v[0])\n a[0] = numbers()\n return a.count",
        ),
        &["70", "drop 70", "drop array", "1"],
    );
}

#[test]
fn a_failed_element_can_be_replaced() {
    clean(
        "var a = [failing()]\n do { const v = try await a[0] } catch error { print(1) }\n a[0] = failing()\n return a.count",
        "1\n1\n",
    );
}

#[test]
fn a_failing_new_element_leaves_the_array_as_it_was() {
    for write in [
        "a[0] = sink([try broken()])",
        "a[try broken()] = sink([71])",
        "a.append(sink([try broken()]))",
    ] {
        runs(
            &plain(&format!(
                "var a = [sink([70])]\n do {{ {write} }} catch error {{ print(1) }}\n return await a[0]"
            )),
            &["1", "drop 70", "drop array", "70"],
        );
    }
}

#[test]
fn growth_and_repeated_writes_destroy_each_frame_once() {
    clean(
        "var a = [sink([0])]\n for i in 1..<6 { a.append(sink([i])) }\n for i in 0..<3 { a[i] = sink([i + 10]) }\n print(await a[1])\n print(await a[5])\n return a.count",
        "11\n5\n6\n",
    );
}

#[test]
fn aggregate_elements_are_replaced_whole() {
    runs(
        &plain("var a = [(sink([70]), 1)]\n a[0] = (sink([71]), 2)\n return a.count"),
        &["drop 70", "drop array", "drop 71", "1"],
    );
    clean(
        "var a = [[sink([70])]]\n a[0] = [sink([71]), sink([72])]\n a.append([sink([73])])\n return a.count",
        "2\n",
    );
}

#[test]
fn copied_arrays_stay_independent() {
    clean(
        "var a = [[1]]\n const b = a\n a[0] = [2]\n const c = a\n a.append([3])\n print(b[0][0])\n print(c.count)\n return a.count",
        "1\n1\n2\n",
    );
}

#[test]
fn an_out_of_range_write_traps() {
    let failure =
        std::panic::catch_unwind(|| clean("var a = [zero()]\n a[1] = zero()\n return 0", "0\n"))
            .expect_err("the write traps");
    let message = failure
        .downcast_ref::<String>()
        .expect("the harness reports a message");
    // `llvm.trap` is SIGILL on x86_64 and SIGTRAP on ARM64.
    assert!(
        message.contains("SIGILL") || message.contains("SIGTRAP"),
        "{message}"
    );
}

/// `T` is unknown while a generic body is checked: moving a whole array is
/// fine, and storing a future into one is stopped by the backend.
#[test]
fn a_generic_function_cannot_duplicate_an_element() {
    let program = |body: &str| {
        let source = format!(
            "{PRELUDE}\nfn size<T>(_ a: own Array<T>) -> Int {{ return a.count }}\nfn store<T>(_ a: borrow mutable Array<T>, _ v: own T) {{ a.append(v) }}\n{}\nfn main() {{}}\n",
            plain(body)
        );
        let ast = ashe_parser::parse(&source).expect("source parses");
        let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
        ashe_codegen_llvm::emit(&ashe_ir::lower(&ast, &analysis).expect("source lowers"))
    };
    program("var a = [zero()]\n return size(a)").expect("a whole array moves");
    let errors = program("var a = [zero()]\n store(a, zero())\n return 0")
        .expect_err("a second owner is refused");
    assert!(
        format!("{errors:?}").contains("cannot be retained"),
        "{errors:?}"
    );
}

#[test]
fn an_element_cannot_leave_its_array_or_be_duplicated() {
    for body in [
        "var a = [zero()]\n a[0] = a[0]\n return 0",
        "var a = [zero()]\n a.append(a[0])\n return 0",
        "var a = [zero()]\n const b = [a[0]]\n return 0",
        "var a = [(zero(), 1)]\n const (f, n) = a[0]\n return n",
        "var a = [zero()]\n for f in a { }\n return 0",
    ] {
        let errors = rejected(body);
        assert!(errors[0].contains("indexed element"), "{body}: {errors:?}");
    }
}

#[test]
fn a_handle_given_to_an_array_cannot_be_used_again() {
    for body in [
        "var a = [zero()]\n const f = zero()\n a.append(f)\n return await f",
        "var a = [zero()]\n const f = zero()\n a[0] = f\n return await f",
    ] {
        let errors = rejected(body);
        assert!(errors[0].contains("future handle was moved"), "{errors:?}");
    }
    for write in ["a.append(c)", "a[0] = c"] {
        let errors = rejected(&format!(
            "var a = [zero()]\n taskgroup {{ async const c = zero()\n {write} }}\n return 0"
        ));
        assert!(errors[0].contains("owns a task"), "{errors:?}");
    }
}

fn rejected(body: &str) -> Vec<String> {
    let source = format!("{PRELUDE}\n{}\nfn main() {{}}\n", plain(body));
    let ast = ashe_parser::parse(&source).expect("source parses");
    ashe_semantics::analyze(&source, &ast)
        .expect_err("source is rejected")
        .iter()
        .map(|error| error.message())
        .collect()
}
