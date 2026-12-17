mod common;

use ashe_codegen_llvm::emit_with_allocation_tracking;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;
use common::{assert_sanitized_execution, insert_test_suspension, resume_and_print_integer_result};

#[test]
fn owned_local_survives_await_and_drops_after_normal_completion() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}
async fn compute() -> Int {
    const message = "kept \(40)"
    await pause()
    print(message)
    return 42
}
fn main() {
    const future = compute()
    print("sync body ran")
}
"#;
    let ast = parse(source).expect("async source parses");
    let analysis = analyze(source, &ast).expect("async source type-checks");
    let ir = lower(&ast, &analysis).expect("async source lowers");
    let llvm_ir =
        emit_with_allocation_tracking(&ir).expect("async local can remain live across await");
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");
    let resumed_parent = resume_and_print_integer_result(&suspended_child, "compute", 2);

    assert_sanitized_execution(&resumed_parent, "checkpoint\nkept 40\n42\nsync body ran\n");
}

#[test]
fn owned_local_live_across_await_drops_when_parent_is_cancelled() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}
async fn work() {
    const message = "must be released \(40)"
    await pause()
    print(message)
}
fn main() {
    taskgroup {
        async const pending = work()
        return
    }
}
"#;
    let ast = parse(source).expect("async source parses");
    let analysis = analyze(source, &ast).expect("async source type-checks");
    let ir = lower(&ast, &analysis).expect("async source lowers");
    let llvm_ir =
        emit_with_allocation_tracking(&ir).expect("taskgroup cancellation can clean async locals");
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(&suspended_child, "checkpoint\n");
}
