//! Awaiting a temporary future moves a result with a single owner (#188).

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::PRELUDE;

/// ASan, UBSan and the allocation registry see a frame or buffer freed twice,
/// used after release or never freed.
fn emit(work: &str) -> String {
    let source = format!(
        "{PRELUDE}\nasync fn wrap<T>(_ v: own T) -> T {{ return v }}\nasync fn try_wrap<T>(_ v: own T) throws Failure -> T {{ return v }}\n{work}\nfn main() {{ do {{ taskgroup {{ async const r = run()\n print(try await r) }} }} catch error {{ print(\"failed\") }} }}\n"
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits")
}

/// No program run through here shares storage, so none may emit a retain.
fn clean(work: &str, stdout: &str) {
    let ir = emit(work);
    assert!(!ir.contains("call void @ashe_retain_"), "{ir}");
    assert!(!ir.contains("call void @ashe_array_retain"), "{ir}");
    common::assert_sanitized_execution(&ir, stdout);
}

fn run(body: &str) -> String {
    format!("async fn run() throws Failure -> Int {{\n {body}\n}}")
}

#[test]
fn a_future_result_is_moved_out() {
    clean(&run("const x = await wrap(zero())\n return await x"), "0\n");
    clean(&run("const x = await wrap(ready())\n return 5"), "5\n");
}

#[test]
fn aggregates_holding_futures_are_moved_out() {
    clean(
        &run("const t = await wrap((zero(), 1))\n return t.1"),
        "1\n",
    );
    clean(
        &run("const t = await wrap((sink([70]), 1))\n return t.1"),
        "1\n",
    );
    clean(
        &run(
            "var x = await wrap([sink([70])])\n x[0] = sink([71])\n x.append(sink([72]))\n print(await x[0])\n return await x[1]",
        ),
        "71\n72\n",
    );
    clean(
        &run(
            "var x = await wrap(await wrap([[sink([70])]]))\n x.append([sink([71])])\n return x.count",
        ),
        "2\n",
    );
}

#[test]
fn a_result_that_is_dropped_unused_is_released_once() {
    clean(&run("await wrap([sink([70])])\n return 5"), "5\n");
    clean(&run("const x = await wrap([sink([70])])\n return 5"), "5\n");
}

#[test]
fn throwing_temporaries_move_or_release_their_result() {
    clean(
        &run("var x = try await try_wrap([sink([70])])\n x.append(sink([71]))\n return await x[1]"),
        "71\n",
    );
    clean(
        &run(
            "const a = [sink([70])]\n const x = try await try_wrap((a, try await failing()))\n return 5",
        ),
        "failed\n",
    );
    clean(
        &run("const x = try await try_wrap((sink([70]), await wrap(zero())))\n return 5"),
        "5\n",
    );
}

#[test]
fn a_copyable_result_is_still_retained() {
    let ir = emit(&run(
        "var x = await wrap([1])\n const y = x\n x = await wrap([2])\n return y[0] + x[0]",
    ));
    assert!(ir.contains("call void @ashe_retain_"));
    common::assert_sanitized_execution(&ir, "3\n");
}
