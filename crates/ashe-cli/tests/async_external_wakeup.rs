mod common;

use common::assert_ffi_sanitized_execution;
use common::assert_ffi_sanitized_execution_with_real_bridge;
use std::process::Command;

const C_FIXTURE: &str = include_str!("fixtures/async_external_wakeup.c");

const SAFE_WAKE_FIXTURE: &str = include_str!("fixtures/safe_external_wakeup.c");

const TOKIO_TIMER_FIXTURE: &str = include_str!("fixtures/tokio_timer.c");

#[test]
fn tokio_current_thread_timer_wakes_ashe_without_polling_and_cancels() {
    let concurrent = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_concurrent_ok() -> Int
    fn fixture_tokio_poll_count() -> Int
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
}
"#;
    let llvm_ir = compile_ashe(concurrent);
    assert!(llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr"));
    common::assert_generated_llvm_has_sanitizer_hooks(&llvm_ir);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, TOKIO_TIMER_FIXTURE, "14\n1\n4\n0\n");
}

#[test]
fn tokio_current_thread_timer_cancellation_acknowledges_before_shutdown() {
    let cancellation = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_cancel_count() -> Int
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
}
"#;
    let llvm_ir = compile_ashe(cancellation);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm_ir,
        TOKIO_TIMER_FIXTURE,
        "cancelled\n1\n0\n",
    );
}

#[test]
fn completed_tokio_timer_is_not_replaced_by_later_group_cancellation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_tokio_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_cancel_count() -> Int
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
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm_ir,
        TOKIO_TIMER_FIXTURE,
        "7\nfailed\n0\n0\n",
    );
}

#[test]
fn external_wakeup_resumes_nested_awaits_on_owner_thread() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
}

async fn ready() -> Int { return 1 }
async fn waiting(mode: copy Int) -> Int {
    const token = unsafe { fixture_begin(mode) }
    return await ready()
}
async fn outer() {
    const first = await waiting(1)
    const after_park = await waiting(1)
    const before_park = await waiting(2)
    const during_park = await waiting(4)
    print(first + after_park + before_park + during_park)
}
async fn cpu_only() { print("cpu") }
fn main() {
    taskgroup {
        async const cpu = cpu_only()
        async const child = outer()
    }
    print(unsafe { fixture_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("IO1 consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("IO1 consumer type-checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("IO1 consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("IO1 consumer emits native coroutines and taskgroup");
    assert!(llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr"));
    assert!(llvm_ir.contains("ashe_io_queue_next"));
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "cpu\n4\n1\n");
}

#[test]
fn real_rust_wake_sink_drives_ashe_without_queue_pointers() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_join() -> Int
    fn fixture_safe_stale_before_shutdown() -> Int
    fn fixture_safe_after_shutdown() -> Int
}
async fn ready() -> Int { return 7 }
async fn external(mode: copy Int) -> Int {
    const started = unsafe { fixture_safe_begin(mode) }
    return await ready()
}
async fn nested(mode: copy Int) -> Int {
    taskgroup {
        async const child = external(mode)
        return await child
    }
    return 0
}
fn main() {
    taskgroup {
        print(await external(0))
        print(unsafe { fixture_safe_stale_before_shutdown() })
        print(await external(3))
        print(await nested(1))
        print(await nested(2))
    }
    print(unsafe { fixture_safe_join() })
    print(unsafe { fixture_safe_after_shutdown() })
}
"#;
    let ast = ashe_parser::parse(source).expect("safe wake consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("safe wake consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("safe wake consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("safe wake consumer emits");
    assert!(llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr"));
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm_ir,
        SAFE_WAKE_FIXTURE,
        "7\n1\n7\n7\n7\n1\n1\n",
    );
}

#[test]
fn real_rust_wake_sink_acknowledges_cancel_before_group_cleanup() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_join() -> Int
}
enum Failure { case failed }
async fn ready() -> Int { return 7 }
async fn external(mode: copy Int) -> Int {
    const started = unsafe { fixture_safe_begin(mode) }
    return await ready()
}
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            async const pending = external(4)
            async const broken = fail()
        }
    } catch error {
        print("cancelled")
    }
    print(unsafe { fixture_safe_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("safe cancel consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("safe cancel consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("safe cancel consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("safe cancel consumer emits");
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, SAFE_WAKE_FIXTURE, "cancelled\n1\n");
}

#[test]
fn readiness_during_pending_provider_poll_is_polled_again_by_owner() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_join() -> Int
    fn fixture_arm_timeout() -> Int
}

async fn ready() -> Int { return 11 }
async fn external() -> Int {
    const started = unsafe { fixture_safe_begin(5) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        print(await external())
    }
    print(unsafe { fixture_safe_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("poll race consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("poll race consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("poll race consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("poll race consumer emits");
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, SAFE_WAKE_FIXTURE, "11\n1\n");
}

#[test]
fn repeated_readiness_yields_to_sibling_before_repolling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_allow_completion() -> Int
    fn fixture_safe_join() -> Int
    fn fixture_arm_timeout() -> Int
}

async fn ready() -> Int { return 11 }
async fn external() -> Int {
    const started = unsafe { fixture_safe_begin(7) }
    return await ready()
}
async fn release_provider() -> Int {
    const released = unsafe { fixture_safe_allow_completion() }
    return released
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const pending = external()
        async const sibling = release_provider()
        print(await pending)
    }
    print(unsafe { fixture_safe_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("repeated readiness consumer parses");
    let analysis =
        ashe_semantics::analyze(source, &ast).expect("repeated readiness consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("repeated readiness consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("repeated readiness consumer emits");
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, SAFE_WAKE_FIXTURE, "11\n1\n");
}

#[test]
fn safe_completion_is_drained_between_cooperative_sibling_turns() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_completion_observed() -> Int
    fn fixture_safe_join() -> Int
    fn fixture_arm_timeout() -> Int
}

async fn complete() -> Int { return 11 }
async fn external() -> Int {
    const started = unsafe { fixture_safe_begin(8) }
    return await complete()
}
async fn step() -> Int { return 1 }
async fn tick() -> Int {
    taskgroup {
        async const scheduled = step()
    }
    return 1
}
async fn cooperative_sibling() -> Int {
    while unsafe { fixture_safe_completion_observed() } == 0 {
        const turn = await tick()
    }
    return 0
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const pending = external()
        async const observer = cooperative_sibling()
        print(await pending)
    }
    print(unsafe { fixture_safe_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("cooperative sibling consumer parses");
    let analysis =
        ashe_semantics::analyze(source, &ast).expect("cooperative sibling consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("cooperative sibling consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("cooperative sibling consumer emits");
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, SAFE_WAKE_FIXTURE, "11\n1\n");
}

#[test]
fn legacy_retirement_interrupts_sink_wait_with_safe_operation_pending() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_legacy_begin() -> Int
    fn fixture_safe_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 5 }
async fn safe_wait() -> Int {
    const started = unsafe { fixture_safe_begin(6) }
    return await ready()
}
async fn legacy_wait() -> Int {
    const started = unsafe { fixture_legacy_begin() }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const safe = safe_wait()
        async const legacy = legacy_wait()
        print(await legacy)
        print(await safe)
    }
    print(unsafe { fixture_safe_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("mixed IO1/IO2 consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("mixed IO1/IO2 consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("mixed IO1/IO2 consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("mixed IO1/IO2 consumer emits");
    assert_ffi_sanitized_execution_with_real_bridge(&llvm_ir, SAFE_WAKE_FIXTURE, "5\n5\n1\n");
}

#[test]
fn external_wakeup_preserves_typed_error_propagation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
}
async fn ready() -> Int { return 1 }
enum Failure { case failed }
async fn fail_after_wake() throws Failure -> Int {
    const token = unsafe { fixture_begin(1) }
    const value = await ready()
    throw Failure.failed()
}
fn main() {
    do {
        taskgroup { async const child = fail_after_wake() }
    } catch error {
        print("caught")
    }
    print(unsafe { fixture_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("typed wake consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("typed wake consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("typed wake consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("typed wake consumer emits");
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "caught\n1\n");
}

#[test]
fn cancellation_waits_for_external_acknowledgement_before_cleanup() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
}

async fn ready() -> Int { return 1 }
async fn waiting(value: own String) {
    const token = unsafe { fixture_begin(3) }
    const result = await ready()
    print(value)
    print(result)
}
async fn complete_before_error() {
    const token = unsafe { fixture_begin(2) }
    const result = await ready()
    print("completed but not awaited")
}
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            async const pending = waiting("must be cleaned")
            async const completed = complete_before_error()
            async const failed = fail()
        }
    } catch error {
        print("caught")
    }
    print(unsafe { fixture_cancelled() })
}
"#;
    let ast = ashe_parser::parse(source).expect("cancel consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("cancel consumer type-checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("cancel consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("cancel consumer emits cleanup paths");
    assert!(llvm_ir.contains("call void @ashe_io_request_cancel_current()"));
    assert!(llvm_ir.contains("call i32 @ashe_io_queue_wait_current()"));
    assert_ffi_sanitized_execution(
        &llvm_ir,
        C_FIXTURE,
        "completed but not awaited\ncaught\n1\n",
    );
}

#[test]
fn awaiting_completed_child_does_not_park_on_cancelled_sibling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 7 }
async fn waiting() {
    const token = unsafe { fixture_begin(3) }
    const value = await ready()
}
async fn early_exit() -> Int {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const first = ready()
        async const pending = waiting()
        return await first
    }
    return 0
}
fn main() {
    taskgroup {
        async const exited = early_exit()
        print(await exited)
    }
    print(unsafe { fixture_cancelled() })
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "7\n1\n");
}

#[test]
fn resuming_an_earlier_child_restores_its_registration_slot() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 7 }
async fn twice() -> Int {
    const first_token = unsafe { fixture_begin(1) }
    const first = await ready()
    const second_token = unsafe { fixture_begin(2) }
    const second = await ready()
    return first + second
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const first = twice()
        async const later = ready()
        const joined = unsafe { fixture_join() }
        print(joined)
        print(await first)
        print(await later)
    }
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "1\n14\n7\n");
}

#[test]
fn explicit_main_await_waits_for_external_notification() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_root_wait_calls() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 9 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(5) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const child = waiting()
        print(await child)
    }
    print(unsafe { fixture_join() })
    print(unsafe { fixture_root_wait_calls() })
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "9\n1\n1\n");
}

#[test]
fn concurrent_duplicate_wakeups_finish_before_operation_retirement() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_live_queues() -> Int
}
async fn pending() -> Int {
    const token = unsafe { fixture_begin(9) }
    return await ready()
}
async fn ready() -> Int { return 42 }
fn main() {
    taskgroup {
        async const child = pending()
        print(await child)
    }
    print(unsafe { fixture_join() })
    print(unsafe { fixture_live_queues() })
}"#;
    let ast = ashe_parser::parse(source).expect("duplicate-wakeup consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("duplicate-wakeup consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("duplicate-wakeup consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("duplicate-wakeup consumer emits");
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "42\n1\n0\n");
    assert_ffi_thread_sanitized_execution(&llvm_ir, C_FIXTURE, "42\n1\n0\n");
}

#[test]
fn taskgroup_await_without_async_children_gets_an_owner_slot() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 12 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(9) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { print(await waiting()) }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "12\n1\n");
}

#[test]
fn cold_future_await_uses_owner_slot_after_completed_sibling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
}
async fn ready() -> Int { return 18 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(2) }
    return await ready()
}
fn main() {
    taskgroup {
        async const completed = ready()
        print(await waiting())
    }
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "18\n");
}

#[test]
fn cancel_nested_waiter_cancels_inner_external_operation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
    fn fixture_arm_timeout() -> Int
    fn fixture_live_queues() -> Int
}

async fn ready() -> Int { return 1 }
async fn waiting() {
    const token = unsafe { fixture_begin(3) }
    const value = await ready()
}
async fn nested() {
    taskgroup { async const child = waiting() }
}
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    do {
        taskgroup {
            async const pending = nested()
            async const failed = fail()
        }
    } catch error { print("caught") }
    print(unsafe { fixture_cancelled() })
    print(unsafe { fixture_live_queues() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "caught\n1\n0\n");
}

#[test]
fn completion_after_cancel_request_releases_the_operation_once() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
    fn fixture_live_queues() -> Int
}
async fn waiting() {
    const token = unsafe { fixture_begin(8) }
    const value = await ready()
}
async fn ready() -> Int { return 1 }
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            async const pending = waiting()
            async const failed = fail()
        }
    } catch error { print("caught") }
    print(unsafe { fixture_cancelled() })
    print(unsafe { fixture_live_queues() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "caught\n1\n0\n");
}

#[test]
fn nested_taskgroup_wakeup_resumes_outer_owner() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 15 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
async fn nested() {
    taskgroup {
        async const child = waiting()
        print(await child)
    }
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { async const outer = nested() }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "15\n1\n");
}

#[test]
fn nested_wakeup_requeues_outer_child_with_completed_sibling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 15 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
async fn nested() {
    taskgroup {
        async const child = waiting()
        print(await child)
    }
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const outer = nested()
        async const completed = ready()
    }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "15\n1\n");
}

#[test]
fn nested_taskgroup_tracks_multiple_pending_operations() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready(value: copy Int) -> Int { return value }
async fn waiting(value: copy Int) -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready(value)
}
async fn nested() {
    taskgroup {
        async const first = waiting(21)
        async const second = waiting(22)
        print(await first)
        print(await second)
    }
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { async const outer = nested() }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "21\n22\n1\n");
}

#[test]
fn propagated_await_error_cleans_its_taskgroup_queue() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
    fn fixture_live_queues() -> Int
}
enum Failure { case failed }
async fn fail_after_wake() throws Failure -> Int {
    const token = unsafe { fixture_begin(1) }
    throw Failure.failed()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    do {
        taskgroup {
            async const child = fail_after_wake()
            const value = try await child
            print(value)
        }
    } catch error { print("caught") }
    print(unsafe { fixture_join() })
    print(unsafe { fixture_live_queues() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "caught\n1\n0\n");
}

#[test]
fn sibling_wakeup_does_not_complete_owner_operation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_owner_wait_preserved() -> Int
}
async fn ready() -> Int { return 7 }
async fn sibling() {
    const token = unsafe { fixture_begin(7) }
    const value = await ready()
}
async fn owner_operation() -> Int {
    const token = unsafe { fixture_begin(6) }
    return await ready()
}
fn main() {
    taskgroup {
        async const child = sibling()
        print(await owner_operation())
    }
    print(unsafe { fixture_owner_wait_preserved() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "7\n1\n");
}

#[test]
fn root_await_preserves_nested_dispatcher_ready_work() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
async fn ready() -> Int { return 23 }
async fn nested() -> Int {
    taskgroup { async const child = waiting() }
    return 23
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { print(await nested()) }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "23\n1\n");
}

#[test]
fn nested_group_await_completion_is_thread_sanitizer_clean() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
    fn fixture_cross_group_wakeup() -> Int
}
async fn ready() -> Int { return 29 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const child = waiting()
        taskgroup { print(await child) }
    }
    print(unsafe { fixture_cross_group_wakeup() })
    print(unsafe { fixture_join() })
}
"#;
    let llvm_ir = compile_ashe(source);
    common::assert_generated_llvm_has_sanitizer_hooks(&llvm_ir);
    common::assert_sanitizers_detect_intentional_faults();
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "29\n1\n1\n");
    assert_ffi_thread_sanitized_execution(&llvm_ir, C_FIXTURE, "29\n1\n1\n");
}

fn assert_ffi_thread_sanitized_execution(llvm_ir: &str, c_source: &str, expected_stdout: &str) {
    let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-tsan-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    let _llvm_file = common::BuiltFile(llvm_path.clone());
    let _c_file = common::BuiltFile(c_path.clone());
    let _executable_file = common::BuiltFile(executable_path.clone());
    let use_docker = std::env::var_os("ASHE_TSAN_DOCKER").is_some();
    let attributed_ir = common::add_sanitizer_attribute(llvm_ir, "sanitize_thread");
    let tsan_ir = if use_docker {
        attributed_ir.replace("@__stdoutp", "@stdout")
    } else {
        attributed_ir
    };
    std::fs::write(&llvm_path, tsan_ir).expect("write ThreadSanitizer LLVM IR");
    std::fs::write(
        &c_path,
        format!(
            "{}\n{}\n{c_source}",
            include_str!("../src/commands/io_runtime.c"),
            common::IO_BRIDGE_TEST_STUB
        ),
    )
    .expect("write ThreadSanitizer C fixture");

    let compile = if use_docker {
        let mount = format!("{}:/work", std::env::temp_dir().display());
        Command::new("docker")
            .args([
                "run",
                "--rm",
                "-v",
                &mount,
                "ashe-v05-fedora45-v05",
                "clang",
            ])
            .args(["-g", "-DASHE_IO_TESTING", "-O1", "-fsanitize=thread"])
            .args([
                "-fno-omit-frame-pointer",
                "-Wno-override-module",
                "-x",
                "ir",
            ])
            .arg(format!(
                "/work/{}",
                llvm_path.file_name().unwrap().to_string_lossy()
            ))
            .args(["-x", "c"])
            .arg(format!(
                "/work/{}",
                c_path.file_name().unwrap().to_string_lossy()
            ))
            .args(["-pthread", "-o"])
            .arg(format!(
                "/work/{}",
                executable_path.file_name().unwrap().to_string_lossy()
            ))
            .output()
            .expect("run container Clang with ThreadSanitizer")
    } else {
        Command::new("clang")
            .arg("-g")
            .arg("-DASHE_IO_TESTING")
            .arg("-O1")
            .arg("-fsanitize=thread")
            .arg("-fno-omit-frame-pointer")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-x")
            .arg("c")
            .arg(&c_path)
            .arg("-pthread")
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("run Clang with ThreadSanitizer")
    };
    assert!(
        compile.status.success(),
        "ThreadSanitizer build failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    for iteration in 0..1 {
        let output = if use_docker {
            let mount = format!("{}:/work", std::env::temp_dir().display());
            Command::new("docker")
                .args(["run", "--rm", "-v", &mount, "ashe-v05-fedora45-v05", "env"])
                .arg("TSAN_OPTIONS=halt_on_error=1:second_deadlock_stack=1")
                .arg(format!(
                    "/work/{}",
                    executable_path.file_name().unwrap().to_string_lossy()
                ))
                .output()
                .expect("run container ThreadSanitizer-instrumented Ashe consumer")
        } else {
            Command::new(&executable_path)
                .env("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1")
                .output()
                .expect("run ThreadSanitizer-instrumented Ashe consumer")
        };
        assert!(
            output.status.success(),
            "ThreadSanitizer run {iteration} failed:\nstderr: {}\nstdout: {}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected_stdout);
        assert!(output.stderr.is_empty());
    }
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("IO1 regression consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("IO1 regression consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("IO1 regression consumer lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("IO1 regression consumer emits")
}
