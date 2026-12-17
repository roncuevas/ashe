mod common;

use ashe_codegen_llvm::{CodegenErrorKind, emit};
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;
use common::*;

#[test]
fn unjoined_failing_async_children_remain_rejected() {
    let source = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } fn main() { taskgroup { async const pending = load() } }";
    let ast = parse(source).expect("async throwing source parses");
    let analysis = analyze(source, &ast).expect("async throwing source type-checks");
    let ir = lower(&ast, &analysis).expect("async throwing source lowers");

    let errors = emit(&ir).expect_err("group join error propagation is not implemented yet");
    assert!(matches!(
        errors[0].kind,
        CodegenErrorKind::UnsupportedAsyncErrors
    ));
}

#[test]
fn caught_async_child_error_does_not_cancel_sibling() {
    let source = r#"
enum Failure { case failed }
async fn fail(value: own String) throws Failure -> Int {
    print(value)
    throw Failure.failed()
}
async fn pause() {
    print("checkpoint")
}
async fn siblingWork() {
    await pause()
    print("sibling completed")
}
fn main() {
    taskgroup {
        async const failing = fail("owned by failing child")
        async const sibling = siblingWork()
        do {
            const value = try await failing
            print(value)
        } catch error {
            print("caught child")
        }
        print("group continues")
    }
}
"#;
    let ast = parse(source).expect("fallible async child source parses");
    let analysis = analyze(source, &ast).expect("fallible async child source type-checks");
    let ir = lower(&ast, &analysis).expect("fallible async child source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("a locally handled async child failure is supported");
    let suspended_sibling = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(
        &suspended_sibling,
        "owned by failing child\ncaught child\ngroup continues\ncheckpoint\nsibling completed\n",
    );
}

#[test]
fn conditionally_awaited_async_child_error_remains_rejected() {
    let source = r#"
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    taskgroup {
        async const pending = fail()
        if true {
            do {
                const value = try await pending
                print(value)
            } catch error {}
        }
    }
}
"#;
    let ast = parse(source).expect("conditionally awaited child source parses");
    let analysis = analyze(source, &ast).expect("conditionally awaited child type-checks");
    let ir = lower(&ast, &analysis).expect("conditionally awaited child lowers");

    let errors = emit(&ir).expect_err("a child may reach implicit join without being awaited");
    assert!(matches!(
        errors[0].kind,
        CodegenErrorKind::UnsupportedAsyncErrors
    ));
}
