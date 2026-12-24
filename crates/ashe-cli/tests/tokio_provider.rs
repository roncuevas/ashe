mod common;

#[path = "../src/io_bridge.rs"]
mod bridge_under_test;

use common::assert_ffi_sanitized_execution_with_real_bridge;
use common::build_diagnostic_real_bridge_consumer;

const TOKIO_TIMER_FIXTURE: &str = include_str!("fixtures/tokio_timer.c");
const TOKIO_MULTI_SINK_FIXTURE: &str = include_str!("fixtures/tokio_multi_sink.c");

#[test]
fn independent_sinks_run_together_and_repeated_shutdown_releases_drivers() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_multi_sink_stress() -> Int
}
fn main() {
    print(unsafe { fixture_tokio_multi_sink_stress() })
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, TOKIO_MULTI_SINK_FIXTURE, "1\n");
}

#[test]
fn nested_resume_diagnostics_preserve_each_invocation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_multi_sink_stress() -> Int
}
fn main() {
    print(unsafe { fixture_tokio_multi_sink_stress() })
}
"#;
    let llvm_ir = compile_ashe(source);
    let consumer = build_diagnostic_real_bridge_consumer(&llvm_ir, TOKIO_MULTI_SINK_FIXTURE, "-O2");
    let (_, output) = consumer.run();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
}

#[test]
fn tokio_current_thread_timer_wakes_ashe_without_polling_and_cancels() {
    let concurrent = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_concurrent_ok() -> Int
    fn fixture_tokio_poll_count() -> Int
    fn fixture_tokio_released_handle_count() -> Int
    fn fixture_tokio_wrong_thread_count() -> Int
}
async fn ready() -> Int { return 7 }
async fn timer(delay_ms: copy Int) -> Int {
    const started = unsafe { fixture_tokio_timer_begin(delay_ms) }
    return await ready()
}
fn main() {
    taskgroup {
        async const first = timer(300)
        async const second = timer(300)
        print(await first + await second)
    }
    print(unsafe { fixture_tokio_concurrent_ok() })
    print(unsafe { fixture_tokio_poll_count() })
    print(unsafe { fixture_tokio_wrong_thread_count() })
    print(unsafe { fixture_tokio_released_handle_count() })
}
"#;
    let llvm_ir = compile_ashe(concurrent);
    assert!(llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr"));
    common::assert_generated_llvm_has_sanitizer_hooks(&llvm_ir);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm_ir,
        TOKIO_TIMER_FIXTURE,
        "14\n1\n4\n0\n2\n",
    );
}

#[test]
fn tokio_current_thread_timer_cancellation_acknowledges_before_shutdown() {
    let cancellation = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_cancel_count() -> Int
    fn fixture_tokio_released_handle_count() -> Int
    fn fixture_tokio_wrong_thread_count() -> Int
}
enum Failure { case failed }
async fn ready() -> Int { return 7 }
async fn timer(delay_ms: copy Int) -> Int {
    const started = unsafe { fixture_tokio_timer_begin(delay_ms) }
    return await ready()
}
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            async const pending = timer(5000)
            async const broken = fail()
        }
    } catch error {
        print("cancelled")
    }
    print(unsafe { fixture_tokio_cancel_count() })
    print(unsafe { fixture_tokio_wrong_thread_count() })
    print(unsafe { fixture_tokio_released_handle_count() })
}
"#;
    let llvm_ir = compile_ashe(cancellation);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm_ir,
        TOKIO_TIMER_FIXTURE,
        "cancelled\n1\n0\n1\n",
    );
}

#[test]
fn completed_tokio_timer_is_not_replaced_by_later_group_cancellation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_cancel_count() -> Int
    fn fixture_tokio_released_handle_count() -> Int
    fn fixture_tokio_wrong_thread_count() -> Int
}
enum Failure { case failed }
async fn ready() -> Int { return 7 }
async fn timer() -> Int {
    const started = unsafe { fixture_tokio_timer_begin(0) }
    return await ready()
}
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            print(await timer())
            const result = try await fail()
            print(result)
        }
    } catch error {
        print("failed")
    }
    print(unsafe { fixture_tokio_cancel_count() })
    print(unsafe { fixture_tokio_wrong_thread_count() })
    print(unsafe { fixture_tokio_released_handle_count() })
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm_ir,
        TOKIO_TIMER_FIXTURE,
        "7\nfailed\n0\n0\n1\n",
    );
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("Tokio consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("Tokio consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("Tokio consumer lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("Tokio consumer emits")
}
