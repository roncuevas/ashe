//! An `unsafe` block passes its value on: a value holding a future moves (#191).

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;

const HELPERS: &str = "async fn wrap<T>(_ v: own T) -> T { return v }\nfn take<T>(_ value: own T) -> Int { return 1 }";

fn plain(body: &str) -> String {
    format!("{HELPERS}\nasync fn run() -> Int {{\n {body}\n}}")
}

fn source(functions: &str) -> String {
    format!("{PRELUDE}\n{functions}\n{MAIN}")
}

fn rejected(functions: &str) -> Vec<String> {
    let source = source(functions);
    let ast = ashe_parser::parse(&source).expect("source parses");
    ashe_semantics::analyze(&source, &ast)
        .expect_err("source is rejected")
        .iter()
        .map(|error| error.message())
        .collect()
}

#[test]
fn a_block_moves_a_future_to_its_new_owner() {
    for body in [
        "const f = ready()\n const g = unsafe { f }\n return await g",
        "const f = ready()\n const g = unsafe { unsafe { f } }\n return await g",
        "const g = unsafe { const x = ready()\n x }\n return await g",
        "const g = unsafe { const x = ready()\n unsafe { x } }\n return await g",
        "const g = unsafe { ready() }\n return await g",
        "const f = ready()\n var g = ready()\n g = unsafe { f }\n return await g",
        "const t = (ready(), 1)\n const u = unsafe { t }\n const (g, n) = u\n return await g",
        "const f = ready()\n const (g, n) = unsafe { (f, 1) }\n return await g",
        "return await unsafe { const x = ready()\n x }",
    ] {
        runs(&plain(body), &["7"]);
    }
}

#[test]
fn a_block_moves_an_array_of_futures() {
    for (body, trace) in [
        (
            "const a = [ready()]\n const b = unsafe { a }\n return b.count * 7",
            &["drop array", "7"][..],
        ),
        (
            "const a = [sink([70])]\n var b = unsafe { a }\n b[0] = ready()\n return await b[0]",
            &["drop 70", "drop array", "7"],
        ),
        (
            "const a = [ready()]\n return take(unsafe { a }) * 7",
            &["drop array", "7"],
        ),
    ] {
        runs(&plain(body), trace);
    }
}

/// Traces would print the address of the buffer `append` outgrows, so these
/// check the output, the sanitizers and the live allocations only.
#[test]
fn a_block_value_can_grow_or_join_an_array() {
    for body in [
        "const a = [ready()]\n var b = unsafe { unsafe { a } }\n b.append(ready())\n return b.count",
        "var b = unsafe { const a = [ready()]\n a }\n b.append(ready())\n return b.count",
        "const f = ready()\n var a = [ready()]\n a.append(unsafe { f })\n return a.count",
    ] {
        let functions = plain(body);
        let source = format!(
            "{PRELUDE}\n{functions}\nfn main() {{\n taskgroup {{\n async const result = run()\n print(await result)\n }}\n}}\n"
        );
        let ast = ashe_parser::parse(&source).expect("source parses");
        let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
        let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
        let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
        common::assert_sanitized_execution(&ir, "2\n");
    }
}

/// A consuming `await` and a `return` take the block's value too.
#[test]
fn consuming_uses_take_the_blocks_value() {
    runs(
        &plain("const f = wrap(ready())\n const g = await unsafe { f }\n return await g"),
        &["7"],
    );
    runs(
        &format!(
            "{}\nfn pack() -> Array<Int> {{ return [70] }}\nasync fn picked() -> Int {{\n const g = await wrap(unsafe {{ const x = sink(pack())\n x }})\n return await g\n}}",
            plain("return await picked()")
        ),
        &["drop 70", "70"],
    );
}

#[test]
fn the_moved_from_binding_cannot_be_used() {
    for body in [
        "const f = ready()\n const g = unsafe { f }\n return await f",
        "const f = ready()\n const g = unsafe { unsafe { f } }\n return await f",
        "const f = ready()\n const g = unsafe { const h = f\n 1 }\n return await f",
        "const a = [ready()]\n const b = unsafe { a }\n return a.count",
        "const a = [ready()]\n const n = take(unsafe { a })\n return a.count",
        "const f = ready()\n var a = [ready()]\n a.append(unsafe { f })\n return await f",
        "const f = wrap(ready())\n const g = await unsafe { f }\n const h = await f\n return 0",
        "const f = ready()\n if 1 > 0 { const g = unsafe { f } }\n return await f",
        "const f = ready()\n var i = 0\n while i < 2 {\n i = i + 1\n const g = unsafe { f }\n }\n return 0",
    ] {
        let errors = rejected(&plain(body));
        assert_eq!(errors.len(), 1, "{body}: {errors:?}");
        assert!(errors[0].contains("moved"), "{body}: {errors:?}");
    }
}

/// The join reaches a child only through a binding of the group block.
#[test]
fn a_block_value_does_not_take_a_child_handle() {
    for body in [
        "const d = unsafe { c }",
        "const d = unsafe { unsafe { c } }",
        "const v = await unsafe { c }",
        "const a = [unsafe { c }]",
        "const n = take(unsafe { c })",
    ] {
        let errors = rejected(&format!(
            "{HELPERS}\nasync fn run() -> Int {{\n taskgroup {{\n async const c = wrap(ready())\n {body}\n }}\n return 0\n}}"
        ));
        assert!(
            errors
                .iter()
                .any(|error| error.starts_with("cannot move it out of its block:")),
            "{body}: {errors:?}"
        );
    }
}

/// Whether a use that only reads, such as awaiting a repeatable future, takes
/// the value is not decided: the backend still refuses a second owner.
#[test]
fn a_reading_use_of_a_block_is_still_refused() {
    let source = source(&plain("const f = ready()\n return await unsafe { f }"));
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let errors = ashe_codegen_llvm::emit(&program).expect_err("a retained future is refused");
    assert!(
        format!("{errors:?}").contains("cannot be retained"),
        "{errors:?}"
    );
}

#[test]
fn copyable_values_are_still_copied_out_of_a_block() {
    returns(
        "fn run() -> Int {\n const a = [70]\n var b = unsafe { a }\n b.append(1)\n return a.count * 10 + b.count\n}",
        &["drop 70", "drop 70", "12"],
    );
}

#[test]
fn errors_and_returns_release_a_moved_value_once() {
    for (body, trace) in [
        (
            "do {\n const f = sink([70])\n const g = unsafe { f }\n throw Failure.failed()\n } catch error {}\n return 5",
            &["drop 70", "5"][..],
        ),
        (
            "do {\n const a = [sink([70])]\n const b = unsafe { a }\n const n = try await failing()\n } catch error {}\n return 5",
            &["drop array", "drop 70", "5"],
        ),
        (
            "const f = sink([70])\n const g = unsafe { f }\n return 5",
            &["drop 70", "5"],
        ),
    ] {
        runs(&plain(body), trace);
    }
}

#[test]
fn stopping_a_frame_releases_a_moved_value_once() {
    let work = format!(
        "{HELPERS}\nasync fn work() -> Int {{\n const a = [sink([70])]\n const b = unsafe {{ a }}\n const s = await ready()\n return b.count\n}}"
    );
    completes(&work, &["drop array", "drop 70"]);
    stops(&work, 0, &[], &["drop array", "drop 70"]);
}

/// A synchronous function only has drop flags where lowering asks for them.
#[test]
fn a_synchronous_function_releases_a_moved_value_once() {
    for body in [
        "const a = [ready()]\n const b = unsafe { a }\n return b.count",
        "const a = [ready()]\n if 1 > 0 { const b = unsafe { a } }\n return 1",
        "var b = unsafe { const a = [ready()]\n a }\n return b.count",
    ] {
        returns(
            &format!("fn run() -> Int {{\n {body}\n}}"),
            &["drop array", "1"],
        );
    }
}

const SCOPES: &str = "fn pick(_ x: Int) -> Int? { return x }\nfn fail() throws Failure -> Int { throw Failure.failed() }";

fn scoped(body: &str) -> String {
    format!("{SCOPES}\n{}", plain(body))
}

/// Binding the moved name again, then leaving that scope, keeps it moved (#208).
#[test]
fn a_shadow_does_not_give_back_what_a_block_moved() {
    for shadow in [
        "if const f = pick(1) {} else { return 0 }",
        "for f in 0..<1 {}",
        "for f in [1] {}",
        "do { const n = try fail() } catch f {}",
        "const x = unsafe { if const f = pick(1) {} else { return 0 }\n 1 }",
        "do { if const f = pick(1) { break }\n return 0 } while true",
    ] {
        let errors = rejected(&scoped(&format!(
            "const f = ready()\n const g = unsafe {{ f }}\n {shadow}\n return await g + await f"
        )));
        assert_eq!(errors.len(), 1, "{shadow}: {errors:?}");
        assert!(errors[0].contains("moved"), "{shadow}: {errors:?}");
    }
}

/// A block inside a shadowing scope still moves the surrounding binding, on
/// every way out of the scope.
#[test]
fn a_move_by_a_block_leaves_a_shadowing_scope() {
    for body in [
        "if const x = pick(1) { const g = unsafe { f } }\n return await f",
        "for x in 0..<1 { const g = unsafe { f }\n break }\n return await f",
        "do { if const x = pick(1) { const g = unsafe { f }\n const n = try fail() } } catch e { return await f }\n return 0",
        "const g = unsafe { if const f = pick(1) {} else { return 0 }\n f }\n return await f",
    ] {
        let errors = rejected(&scoped(&format!("const f = ready()\n {body}")));
        assert_eq!(errors.len(), 1, "{body}: {errors:?}");
        assert!(errors[0].contains("moved"), "{body}: {errors:?}");
    }
}

#[test]
fn a_block_over_a_shadow_leaves_the_outer_future_alone() {
    for (body, result) in [
        (
            "if const f = pick(3) { const x = unsafe { f }\n return x + f }\n return await f",
            "6",
        ),
        (
            "if const f = pick(3) { const x = unsafe { f } }\n return await f",
            "7",
        ),
        (
            "var total = 0\n for f in 0..<2 { total = total + unsafe { f } }\n return total + await f",
            "8",
        ),
        (
            "const g = unsafe { f }\n if const f = pick(3) { return f + await g }\n return await g",
            "10",
        ),
    ] {
        runs(&scoped(&format!("const f = ready()\n {body}")), &[result]);
    }
}
