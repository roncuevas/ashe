mod common;

use ashe_codegen_llvm::emit_with_allocation_tracking;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;
use common::{assert_sanitized_execution, insert_test_suspension};

#[test]
fn immutable_nested_cow_capture_keeps_its_snapshot_across_await() {
    let source = r#"
async fn pause() {}
fn main() {
    var inner = ["before"]
    const nested = [inner]
    const snapshot = nested
    taskgroup {
        task {
            await pause()
            print(snapshot[0][0])
        }
        inner[0] = "after"
    }
}
"#;
    let ast = parse(source).expect("nested CoW capture source parses");
    let analysis = analyze(source, &ast).expect("immutable snapshot capture is Copyable");
    let ir = lower(&ast, &analysis).expect("nested capture lowers into task parameters");
    let llvm_ir = emit_with_allocation_tracking(&ir)
        .expect("nested CoW capture uses existing array and task ownership lowering");
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(&suspended_child, "before\n");
}
