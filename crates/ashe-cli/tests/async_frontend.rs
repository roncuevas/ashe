mod common;
use ashe_codegen_llvm::{CodegenErrorKind, emit};
use ashe_ir::{ExpressionKind, Statement, Type, lower};
use ashe_parser::parse;
use ashe_semantics::{SemanticErrorKind, analyze};
use common::*;

#[test]
fn async_await_source_lowers_to_native_coroutine_ir() {
    let source = "async fn fetch() -> Int { return 40 } async fn compute() -> Int { const future = fetch() return await future + 2 } fn main() {}";
    let ast = parse(source).expect("async source parses");
    let analysis = analyze(source, &ast).expect("async source type-checks");
    let ir = lower(&ast, &analysis).expect("async source lowers to typed IR");

    assert_eq!(
        ir.functions[1].return_type,
        Type::Future(Box::new(Type::Int), None)
    );
    let Statement::Binding { value, .. } = &ir.functions[1].body[0] else {
        panic!("expected local Future binding");
    };
    assert_eq!(value.type_, Type::Future(Box::new(Type::Int), None));
    let Statement::Return {
        value: Some(value), ..
    } = &ir.functions[1].body[1]
    else {
        panic!("expected async return expression");
    };
    let ExpressionKind::Binary { left, .. } = &value.kind else {
        panic!("expected result expression after await");
    };
    assert!(matches!(left.kind, ExpressionKind::Await(_)));

    let llvm_ir = emit(&ir).expect("non-throwing async function and await lower to LLVM");
    assert!(llvm_ir.contains("define ptr @ashe_fetch() presplitcoroutine"));
    assert!(llvm_ir.contains("define ptr @ashe_compute() presplitcoroutine"));
    assert!(llvm_ir.contains("call void @llvm.coro.resume"));
    assert!(llvm_ir.contains("call i8 @llvm.coro.suspend"));
}

#[test]
fn synchronous_programs_do_not_emit_async_runtime_support() {
    let source = "fn helper() -> Int { return 40 } fn main() { print(helper() + 2) }";
    let ast = parse(source).expect("synchronous source parses");
    let analysis = analyze(source, &ast).expect("synchronous source type-checks");
    let ir = lower(&ast, &analysis).expect("synchronous source lowers to typed IR");
    let llvm_ir = emit(&ir).expect("synchronous source emits LLVM IR");

    assert!(!llvm_ir.contains("@llvm.coro."));
    assert!(!llvm_ir.contains("presplitcoroutine"));
    assert!(!llvm_ir.contains("taskgroup.poll"));
    assert!(llvm_ir.contains("call void @ashe_main()"));
}

#[test]
fn borrowed_async_parameter_is_rejected_before_ir_or_codegen() {
    let source =
        "async fn inspect(value: borrow String) { await pause() } async fn pause() {} fn main() {}";
    let ast = parse(source).expect("borrowed async source parses");
    let errors = analyze(source, &ast).expect_err("async borrow lifetime is not proven");

    assert!(errors.iter().any(|error| matches!(
        error.kind,
        SemanticErrorKind::AsyncFunctionRequiresOwnedParameters
    )));
}

#[test]
fn async_errors_propagate_through_await_and_local_catch() {
    let source = r#"
enum Failure { case failed }
async fn fail() throws Failure -> Int {
    throw Failure.failed()
}
async fn relay() throws Failure -> Int {
    return try await fail()
}
async fn sibling(value: own String) {
    print(1)
    print(value)
}
fn main() {
    taskgroup {
        async const pending = sibling("sibling completed")
        do {
            const result = try await relay()
            print(result)
        } catch error {
            print("caught")
        }
        print("group continues")
    }
}
"#;
    let ast = parse(source).expect("async throwing source parses");
    let analysis = analyze(source, &ast).expect("async throwing source type-checks");
    let ir = lower(&ast, &analysis).expect("async throwing source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("handled async errors use the existing error descriptor ABI");
    let suspended_sibling = insert_test_suspension(&llvm_ir, "sibling");

    assert_sanitized_execution(
        &suspended_sibling,
        "1\ncaught\ngroup continues\nsibling completed\n",
    );
}

#[test]
fn repeatedly_awaiting_failed_copyable_future_replays_owned_error() {
    let source = r#"
enum Failure { case failed }
async fn fail() throws Failure -> Int {
    throw Failure.failed()
}
fn main() {
    taskgroup {
        const pending = fail()
        do {
            const first = try await pending
            print(first)
        } catch error {
            print("caught first")
        }
        do {
            const second = try await pending
            print(second)
        } catch error {
            print("caught second")
        }
        print("group continues")
    }
}
"#;
    let ast = parse(source).expect("repeated async failure source parses");
    let analysis = analyze(source, &ast).expect("repeated async failure source type-checks");
    let ir = lower(&ast, &analysis).expect("repeated async failure source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("replaying an error from a Copyable Future emits LLVM");

    assert_sanitized_execution(&llvm_ir, "caught first\ncaught second\ngroup continues\n");
}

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
fn async_own_arguments_transfer_into_a_droppable_future_handle() {
    let source = "async fn preserve(value: own String) -> String { return value } fn main() { var message = \"owned\" const pending = preserve(message) }";
    let ast = parse(source).expect("owned async source parses");
    let analysis = analyze(source, &ast).expect("owned async source type-checks");
    let ir = lower(&ast, &analysis).expect("owned async source lowers");
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("entry point is present");

    let Statement::Binding {
        name, type_, value, ..
    } = main
        .body
        .iter()
        .find(|statement| matches!(statement, Statement::Binding { name, .. } if name == "pending"))
        .expect("pending Future binding is present")
    else {
        unreachable!("the located statement is a binding");
    };
    assert_eq!(name, "pending");
    assert_eq!(*type_, Type::Future(Box::new(Type::String), None));
    assert!(ir.contains_owned_storage(type_));
    let ExpressionKind::Call {
        function,
        arguments,
    } = &value.kind
    else {
        panic!("expected async call constructing the Future");
    };
    assert_eq!(function, "preserve");
    assert!(matches!(arguments[0].kind, ExpressionKind::Move(_)));
    assert!(main.body.iter().any(|statement| matches!(
        statement,
        Statement::Drop { name, type_: Type::Future(..), .. } if name == "pending"
    )));
}

#[test]
fn taskgroup_starts_children_and_joins_them_before_exiting() {
    let source = r#"
async fn load() -> Int {
    print("child")
    return 42
}
fn main() {
    taskgroup {
        async const result = load()
        print("body")
    }
    print("done")
}
"#;
    let ast = parse(source).expect("taskgroup source parses");
    let analysis = analyze(source, &ast).expect("taskgroup source type-checks");
    let ir = lower(&ast, &analysis).expect("taskgroup source lowers");
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("main function is present");
    let Some(Statement::TaskGroup { body, .. }) = main
        .body
        .iter()
        .find(|statement| matches!(statement, Statement::TaskGroup { .. }))
    else {
        panic!("taskgroup must be preserved in typed IR");
    };
    assert!(matches!(
        body.first(),
        Some(Statement::Binding {
            name,
            async_child: true,
            type_: Type::Future(..),
            ..
        }) if name == "result"
    ));
    assert!(body.iter().any(|statement| matches!(
        statement,
        Statement::Drop {
            name,
            type_: Type::Future(..),
            ..
        } if name == "result"
    )));

    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("linear non-throwing taskgroup emits LLVM");
    assert_sanitized_execution(&llvm_ir, "child\nbody\ndone\n");

    let suspended_child = insert_test_suspension(&llvm_ir, "load");
    assert_sanitized_execution(&suspended_child, "body\nchild\ndone\n");
}

#[test]
fn awaiting_non_copyable_child_result_skips_its_dropped_frame_during_join() {
    let source = r#"
async fn load() -> String {
    return "child result"
}
fn main() {
    taskgroup {
        async const pending = load()
        const value = await pending
        print(value)
    }
    print("joined")
}
"#;
    let ast = parse(source).expect("taskgroup await source parses");
    let analysis = analyze(source, &ast).expect("taskgroup await source type-checks");
    let ir = lower(&ast, &analysis).expect("taskgroup await source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("awaiting an owned child result lowers through the group join");

    assert_sanitized_execution(&llvm_ir, "child result\njoined\n");
}

#[test]
fn taskgroup_round_robin_polls_multiple_suspended_children_before_joining() {
    let source = r#"
async fn first() -> Int {
    print("first")
    return 1
}
async fn second() -> Int {
    print("second")
    return 2
}
fn main() {
    taskgroup {
        async const firstResult = first()
        async const secondResult = second()
        print("body")
    }
    print("joined")
}
"#;
    let ast = parse(source).expect("two-child taskgroup source parses");
    let analysis = analyze(source, &ast).expect("two-child taskgroup type-checks");
    let ir = lower(&ast, &analysis).expect("two-child taskgroup lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("two direct async children emit through the shared executor");

    let suspended_children = insert_test_suspension(&llvm_ir, "first");
    let suspended_children = insert_test_suspension(&suspended_children, "second");
    // The child-to-child order checks this round-robin implementation, not a public order guarantee.
    assert_sanitized_execution(&suspended_children, "body\nfirst\nsecond\njoined\n");
}

#[test]
fn returning_from_taskgroup_cancels_suspended_child_and_cleans_owned_frames() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}
async fn hold(value: own String) -> String {
    await pause()
    print("child resumed")
    return value
}
fn main() {
    const message = "owned by child"
    taskgroup {
        task {
            const result = await hold(message)
            print(result)
        }
        if true {
            print("parent returning")
            return
        }
    }
}
"#;
    let ast = parse(source).expect("early-return taskgroup parses");
    let analysis = analyze(source, &ast).expect("early-return taskgroup type-checks");
    let ir = lower(&ast, &analysis).expect("early-return taskgroup lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("early return drops pending task frames");
    assert!(llvm_ir.contains("await.cancel"));
    assert!(llvm_ir.contains("taskgroup.cancel"));
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(&suspended_child, "parent returning\ncheckpoint\n");
}

#[test]
fn breaking_out_of_taskgroup_cancels_child_and_cleans_owned_frames() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}
async fn hold(value: own String) -> String {
    await pause()
    print("child resumed")
    return value
}
fn main() {
    while true {
        const message = "owned by child"
        taskgroup {
            task {
                const result = await hold(message)
                print(result)
            }
            print("parent breaking")
            break
        }
    }
    print("loop exited")
}
"#;
    let ast = parse(source).expect("break taskgroup source parses");
    let analysis = analyze(source, &ast).expect("break taskgroup type-checks");
    let ir = lower(&ast, &analysis).expect("break taskgroup lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("break drops children before leaving the group");
    assert!(llvm_ir.contains("await.cancel"));
    assert!(llvm_ir.contains("taskgroup.cancel"));
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(
        &suspended_child,
        "parent breaking\ncheckpoint\nloop exited\n",
    );
}

#[test]
fn continuing_out_of_taskgroup_cancels_child_and_cleans_owned_frames() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}
async fn hold(value: own String) -> String {
    await pause()
    print("child resumed")
    return value
}
fn main() {
    for index in 0..<1 {
        const message = "owned by child"
        taskgroup {
            task {
                const result = await hold(message)
                print(result)
            }
            print("parent continuing")
            continue
        }
    }
    print("loop exited")
}
"#;
    let ast = parse(source).expect("continue taskgroup source parses");
    let analysis = analyze(source, &ast).expect("continue taskgroup type-checks");
    let ir = lower(&ast, &analysis).expect("continue taskgroup lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("continue drops children before leaving the group");
    assert!(llvm_ir.contains("await.cancel"));
    assert!(llvm_ir.contains("taskgroup.cancel"));
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(
        &suspended_child,
        "parent continuing\ncheckpoint\nloop exited\n",
    );
}

#[test]
fn throwing_out_of_taskgroup_cancels_children_before_catching_error() {
    let source = r#"
enum Failure { case failed }
async fn pause() {
    print("checkpoint")
}
async fn hold(value: own String) {
    await pause()
    print("child after await")
    print(value)
}
fn main() {
    do {
        taskgroup {
            async const child = hold("owned by child")
            throw Failure.failed()
        }
    } catch error {
        print("caught")
    }
    print("done")
}
"#;
    let ast = parse(source).expect("throwing taskgroup source parses");
    let analysis = analyze(source, &ast).expect("throwing taskgroup source type-checks");
    let ir = lower(&ast, &analysis).expect("throwing taskgroup source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("throw exits should cancel children before propagating");
    assert!(llvm_ir.contains("taskgroup.cancel"));
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(&suspended_child, "checkpoint\ncaught\ndone\n");
}

#[test]
fn throwing_out_of_async_taskgroup_propagates_after_child_cleanup() {
    let source = r#"
enum Failure { case failed }
async fn pause() {
    print("checkpoint")
}
async fn hold(value: own String) {
    await pause()
    print("child after await")
    print(value)
}
async fn work() throws Failure -> Int {
    taskgroup {
        async const child = hold("owned by child")
        throw Failure.failed()
    }
    return 0
}
fn main() {
    taskgroup {
        do {
            const result = try await work()
            print(result)
        } catch error {
            print("caught")
        }
        print("group continues")
    }
}
"#;
    let ast = parse(source).expect("async throwing taskgroup source parses");
    let analysis = analyze(source, &ast).expect("async throwing taskgroup source type-checks");
    let ir = lower(&ast, &analysis).expect("async throwing taskgroup source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("throw exits from async taskgroups should propagate failures");
    assert!(llvm_ir.contains("taskgroup.cancel"));
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(&suspended_child, "checkpoint\ncaught\ngroup continues\n");
}

#[test]
fn breaking_an_inner_loop_keeps_taskgroup_child_for_normal_join() {
    let source = r#"
async fn work() {
    print("child resumed")
}
fn main() {
    taskgroup {
        async const child = work()
        while true {
            break
        }
        print("after inner loop")
    }
    print("joined")
}
"#;
    let ast = parse(source).expect("inner-loop taskgroup source parses");
    let analysis = analyze(source, &ast).expect("inner-loop taskgroup type-checks");
    let ir = lower(&ast, &analysis).expect("inner-loop taskgroup lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("inner loop break stays within the taskgroup");
    let suspended_child = insert_test_suspension(&llvm_ir, "work");

    assert_sanitized_execution(
        &suspended_child,
        "after inner loop\nchild resumed\njoined\n",
    );
}

#[test]
fn concurrent_is_an_executable_taskgroup_alias() {
    let source = "async fn child() { print(\"child\") } fn main() { concurrent { async const result = child() print(\"body\") } print(\"done\") }";
    let ast = parse(source).expect("concurrent source parses");
    let analysis = analyze(source, &ast).expect("concurrent source type-checks");
    let ir = lower(&ast, &analysis).expect("concurrent source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("concurrent alias emits through the taskgroup implementation");

    assert_sanitized_execution(&llvm_ir, "child\nbody\ndone\n");
}

#[test]
fn task_block_runs_as_a_group_child_and_joins_after_suspension() {
    let source = r#"
async fn work() -> String {
    print("child started")
    return "value \(1)"
}
fn main() {
    taskgroup {
        task {
            const message = await work()
            print("task child \(message)")
        }
        print("group body")
    }
    print("joined")
}
"#;
    let ast = parse(source).expect("task block source parses");
    let analysis = analyze(source, &ast).expect("task block source type-checks");
    let ir = lower(&ast, &analysis).expect("task block lowers to an async child");
    assert!(ir.functions.iter().any(|function| {
        function.name.starts_with("__ashe_task_")
            && function.return_type == Type::Future(Box::new(Type::Unit), None)
    }));
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("task block uses the existing taskgroup executor");
    assert_sanitized_execution(
        &llvm_ir,
        "child started\ntask child value 1\ngroup body\njoined\n",
    );

    let suspended_child = insert_test_suspension(&llvm_ir, "work");
    assert_sanitized_execution(
        &suspended_child,
        "group body\nchild started\ntask child value 1\njoined\n",
    );
}

#[test]
fn task_block_copies_immutable_copyable_captures_into_its_frame() {
    let source = r#"
async fn work(value: own String) -> String {
    print(value)
    return value
}
fn main() {
    const message = "captured"
    const number = 42
    taskgroup {
        task {
            const result = await work(message)
            print(result)
            print(number)
        }
    }
}
"#;
    let ast = parse(source).expect("captured task source parses");
    let analysis = analyze(source, &ast).expect("immutable Copyable captures type-check");
    let ir = lower(&ast, &analysis).expect("capture arguments lower into the task frame");
    let task = ir
        .functions
        .iter()
        .find(|function| function.name.starts_with("__ashe_task_"))
        .expect("task block is emitted as a synthetic async function");
    assert!(matches!(
        task.parameters.as_slice(),
        [message, number]
            if message.name == "message"
                && message.ownership == ashe_ir::ParameterOwnership::Copy
                && message.type_ == Type::String
                && number.name == "number"
                && number.ownership == ashe_ir::ParameterOwnership::Copy
                && number.type_ == Type::Int
    ));
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("captured task uses the existing async and ownership lowering");
    assert_sanitized_execution(&llvm_ir, "captured\ncaptured\n42\n");
}

#[test]
fn task_captures_propagate_through_nested_task_analysis_and_lowering() {
    let source =
        "fn main() { const value = 42 taskgroup { task { taskgroup { task { print(value) } } } } }";
    let ast = parse(source).expect("nested task source parses");
    let analysis = analyze(source, &ast).expect("nested capture is immutable and Copyable");
    let ir = lower(&ast, &analysis).expect("nested captures lower through the parent task");
    let tasks = ir
        .functions
        .iter()
        .filter(|function| function.name.starts_with("__ashe_task_"))
        .collect::<Vec<_>>();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().all(|task| matches!(
        task.parameters.as_slice(),
        [parameter]
            if parameter.name == "value"
                && parameter.ownership == ashe_ir::ParameterOwnership::Copy
                && parameter.type_ == Type::Int
    )));
}

#[test]
fn copyable_generic_captures_use_the_parent_specialization() {
    let source = "fn spawn<T: Copyable>(value: T) { taskgroup { task { const local = value } } } fn main() { spawn(42) }";
    let ast = parse(source).expect("generic task source parses");
    let analysis = analyze(source, &ast).expect("Copyable generic capture type-checks");
    let ir = lower(&ast, &analysis).expect("capture type resolves in each generic instance");
    let task = ir
        .functions
        .iter()
        .find(|function| function.name.starts_with("__ashe_task_"))
        .expect("generic task block is emitted");
    assert!(matches!(
        task.parameters.as_slice(),
        [parameter]
            if parameter.name == "value"
                && parameter.ownership == ashe_ir::ParameterOwnership::Copy
                && parameter.type_ == Type::Int
    ));
}

#[test]
fn task_block_moves_a_non_copyable_future_capture_once() {
    let source = r#"
async fn work() -> String {
    print("child")
    return "result"
}
fn main() {
    const pending = work()
    taskgroup {
        task {
            const result = await pending
            print(result)
        }
    }
}
"#;
    let ast = parse(source).expect("moved task source parses");
    let analysis = analyze(source, &ast).expect("last-use Future capture is transferable");
    let ir = lower(&ast, &analysis).expect("Future capture lowers as an ownership transfer");
    let task = ir
        .functions
        .iter()
        .find(|function| function.name.starts_with("__ashe_task_"))
        .expect("task block is emitted as a synthetic async function");
    assert!(matches!(
        task.parameters.as_slice(),
        [parameter]
            if parameter.name == "pending"
                && parameter.ownership == ashe_ir::ParameterOwnership::Own
                && parameter.type_ == Type::Future(Box::new(Type::String), None)
    ));
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("main function is present");
    let task_call = main
        .body
        .iter()
        .find_map(|statement| match statement {
            Statement::TaskGroup { body, .. } => {
                body.iter().find_map(|statement| match statement {
                    Statement::Binding {
                        async_child: true,
                        value,
                        ..
                    } => Some(value),
                    _ => None,
                })
            }
            _ => None,
        })
        .expect("task child binding is present");
    assert!(matches!(
        task_call.kind,
        ExpressionKind::Call { ref arguments, .. }
            if matches!(arguments.as_slice(), [ashe_ir::Expression { kind: ExpressionKind::Move(_), .. }])
    ));
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("moved Future capture emits through existing async ownership code");
    assert_sanitized_execution(&llvm_ir, "child\nresult\n");
}

#[test]
fn taskgroup_drops_unawaited_owned_results_after_join() {
    let source = r#"
async fn preserve(value: own String) -> String {
    print(value)
    return value
}
fn main() {
    var message = "owned child result"
    taskgroup {
        async const result = preserve(message)
    }
    print("joined")
}
"#;
    let ast = parse(source).expect("owned taskgroup source parses");
    let analysis = analyze(source, &ast).expect("owned taskgroup source type-checks");
    let ir = lower(&ast, &analysis).expect("owned taskgroup source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("owned taskgroup source emits LLVM");

    assert_sanitized_execution(&llvm_ir, "owned child result\njoined\n");
    let suspended_child = insert_test_suspension(&llvm_ir, "preserve");
    assert_sanitized_execution(&suspended_child, "owned child result\njoined\n");
}

#[test]
fn taskgroup_codegen_validation_scans_past_supported_statements() {
    let source = r#"
async fn load() -> Int { return 42 }
fn main() {
    taskgroup {
        print("started")
        if true {
            async const child = load()
        }
    }
}
"#;
    let ast = parse(source).expect("taskgroup source parses");
    let analysis = analyze(source, &ast).expect("taskgroup source type-checks");
    let ir = lower(&ast, &analysis).expect("taskgroup source lowers");

    let errors = emit(&ir).expect_err("nested child declaration is not yet executable");
    assert!(matches!(
        errors[0].kind,
        CodegenErrorKind::UnsupportedAsyncSyntax
    ));
    let child_start = source
        .find("async const child")
        .expect("child declaration exists");
    assert_eq!(errors[0].span.start, child_start);
}

#[test]
fn taskgroup_codegen_supports_break_exiting_the_group() {
    let source = r#"
fn main() {
    while true {
        taskgroup {
            print("started")
            break
        }
    }
}
"#;
    let ast = parse(source).expect("taskgroup source parses");
    let analysis = analyze(source, &ast).expect("taskgroup source type-checks");
    let ir = lower(&ast, &analysis).expect("taskgroup source lowers");

    assert!(emit(&ir).is_ok(), "break exits the taskgroup and its loop");
}

#[test]
fn synchronous_source_still_emits_llvm() {
    let source = "fn main() { print(42) }";
    let ast = parse(source).expect("synchronous source parses");
    let analysis = analyze(source, &ast).expect("synchronous source type-checks");
    let ir = lower(&ast, &analysis).expect("synchronous source lowers");

    assert!(emit(&ir).is_ok());
}

#[test]
fn cold_async_call_does_not_run_body_and_destroys_owned_frame() {
    let source = r#"
async fn preserve(value: own String) -> String {
    print("async body ran")
    return value
}
fn main() {
    var payload = "owned payload"
    const pending = preserve(payload)
    print("sync body ran")
}
"#;
    let ast = parse(source).expect("cold async source parses");
    let analysis = analyze(source, &ast).expect("cold async source type-checks");
    let ir = lower(&ast, &analysis).expect("cold async source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("cold async call is supported without await or taskgroup");
    assert!(llvm_ir.contains("presplitcoroutine"));
    assert!(llvm_ir.contains("@llvm.coro.destroy"));
    assert_sanitized_execution(&llvm_ir, "sync body ran\n");

    let resumed_ir = resume_emitted_coroutine(&llvm_ir, "preserve");
    assert_sanitized_execution(&resumed_ir, "async body ran\nsync body ran\n");

    let suspended_ir = insert_test_suspension(&llvm_ir, "preserve");
    let cancelled_ir = resume_emitted_coroutine(&suspended_ir, "preserve");
    assert_sanitized_execution(&cancelled_ir, "sync body ran\n");
}

#[test]
fn awaited_child_suspends_and_resumes_the_parent_coroutine() {
    let source = r#"
async fn load() -> Int {
    print("child resumed")
    return 40
}
async fn compute() -> Int {
    const pending = load()
    const value = await pending
    return value + 2
}
fn main() {
    const future = compute()
    print("sync body ran")
}
"#;
    let ast = parse(source).expect("await source parses");
    let analysis = analyze(source, &ast).expect("await source type-checks");
    let ir = lower(&ast, &analysis).expect("await source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("awaiting async functions emit native coroutine IR");
    let suspended_child = insert_test_suspension(&llvm_ir, "load");
    let resumed_parent = resume_and_print_integer_result(&suspended_child, "compute", 2);

    assert_sanitized_execution(&resumed_parent, "child resumed\n42\nsync body ran\n");

    let cancelled_parent = resume_emitted_coroutine(&suspended_child, "compute");
    assert_sanitized_execution(&cancelled_parent, "sync body ran\n");
}

fn resume_emitted_coroutine(llvm_ir: &str, function_name: &str) -> String {
    let main_start = llvm_ir
        .find("define void @ashe_main()")
        .expect("module contains Ashe main");
    let main_body = &llvm_ir[main_start..];
    let call_prefix = format!(" = call ptr @ashe_{function_name}(");
    let call_offset = main_body
        .find(&call_prefix)
        .expect("Ashe main constructs the requested async frame");
    let line_start = main_body[..call_offset]
        .rfind('\n')
        .map_or(0, |offset| offset + 1);
    let line_end = main_body[call_offset..]
        .find('\n')
        .map(|offset| call_offset + offset)
        .expect("async call ends at a newline");
    let result = main_body[line_start..call_offset].trim();
    assert!(result.starts_with('%'), "frame result is an SSA value");

    let insertion = main_start + line_end + 1;
    let mut resumed = llvm_ir.to_owned();
    resumed.insert_str(
        insertion,
        &format!("  call void @llvm.coro.resume(ptr {result})\n"),
    );
    resumed
}

fn resume_and_print_integer_result(llvm_ir: &str, function_name: &str, resumes: usize) -> String {
    let main_start = llvm_ir
        .find("define void @ashe_main()")
        .expect("module contains Ashe main");
    let main_body = &llvm_ir[main_start..];
    let call_prefix = format!(" = call ptr @ashe_{function_name}(");
    let call_offset = main_body
        .find(&call_prefix)
        .expect("Ashe main constructs the async frame");
    let line_start = main_body[..call_offset]
        .rfind('\n')
        .map_or(0, |offset| offset + 1);
    let line_end = main_body[call_offset..]
        .find('\n')
        .map(|offset| call_offset + offset)
        .expect("async call ends at a newline");
    let frame = main_body[line_start..call_offset].trim();
    assert!(frame.starts_with('%'), "frame result is an SSA value");

    let resumes = (0..resumes)
        .map(|_| format!("  call void @llvm.coro.resume(ptr {frame})\n"))
        .collect::<String>();
    let read_result = format!(
        "{resumes}  %test.async.promise = call ptr @llvm.coro.promise(ptr {frame}, i32 8, i1 false)\n  %test.async.result.slot = getelementptr %ashe.promise.i, ptr %test.async.promise, i32 0, i32 3\n  %test.async.result = load i64, ptr %test.async.result.slot\n  call i32 (ptr, ...) @printf(ptr @test.async.integer.format, i64 %test.async.result)\n"
    );
    let mut instrumented = llvm_ir.to_owned();
    instrumented.insert_str(main_start + line_end + 1, &read_result);
    instrumented.replacen(
        "declare i32 @printf(ptr, ...)",
        "@test.async.integer.format = private unnamed_addr constant [6 x i8] c\"%lld\\0A\\00\"\ndeclare i32 @printf(ptr, ...)",
        1,
    )
}

fn insert_test_suspension(llvm_ir: &str, function_name: &str) -> String {
    let function_start = llvm_ir
        .find(&format!("define ptr @ashe_{function_name}("))
        .expect("module contains the requested async function");
    let function = &llvm_ir[function_start..];
    let label = |prefix: &str| {
        function
            .lines()
            .find_map(|line| {
                let name = line.strip_suffix(':')?;
                name.starts_with(prefix).then(|| name.to_owned())
            })
            .expect("coroutine block label is present")
    };
    let initial_resume = label("async.initial.resume.");
    let destroy_label = label("async.destroy.");
    let end_label = label("async.end.");
    let body_call = function
        .find("  call void @ashe_print_string(")
        .expect("async body has a side effect after initial suspension");
    let initial_resume_offset = function
        .find(&format!("\n{initial_resume}:"))
        .expect("initial resume label is present");
    assert!(
        initial_resume_offset < body_call,
        "body follows initial suspension"
    );
    let instruction = format!(
        "  %test.async.suspend = call i8 @llvm.coro.suspend(token none, i1 false)\n  switch i8 %test.async.suspend, label %{end_label} [ i8 0, label %test.async.continue i8 1, label %{destroy_label} ]\ntest.async.continue:\n"
    );
    let insertion = function_start + body_call;
    let mut suspended = llvm_ir.to_owned();
    suspended.insert_str(insertion, &instruction);
    suspended
}
