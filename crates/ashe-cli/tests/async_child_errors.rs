mod common;

use ashe_codegen_llvm::emit;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;
use common::*;

#[test]
fn implicit_join_propagates_a_typed_child_failure() {
    let source = "enum Failure { case failed } async fn load() throws Failure -> Int { throw Failure.failed() } async fn parent() throws Failure { taskgroup { async const pending = load() } } fn main() {}";
    let ast = parse(source).expect("async throwing source parses");
    let analysis = analyze(source, &ast).expect("async throwing source type-checks");
    let ir = lower(&ast, &analysis).expect("async throwing source lowers");

    emit(&ir).expect("matching typed error escapes after the implicit join");
}

#[test]
fn task_block_failure_uses_typed_join_and_cleans_cancelled_siblings() {
    let source = r#"
enum Failure { case failed }
async fn fail(value: own String) throws Failure -> Int {
    print(value)
    throw Failure.failed()
}
async fn pause() { print("cancellation cleanup") }
fn main() {
    do {
        taskgroup {
            task { const value = try await fail("task-owned value") }
            task { await pause() print("must not run") }
        }
    } catch error {
        print(error)
    }
}
"#;
    let ast = parse(source).expect("task failure source parses");
    let analysis = analyze(source, &ast).expect("task effect is inferred as Failure");
    let ir = lower(&ast, &analysis).expect("typed task failure lowers");
    let task = ir
        .functions
        .iter()
        .find(|function| function.name.starts_with("__ashe_task_"))
        .expect("generated task function exists");
    assert_eq!(
        task.return_type,
        ashe_ir::Type::Future(
            Box::new(ashe_ir::Type::Unit),
            Some(Box::new(ashe_ir::Type::Enum("Failure".into())))
        )
    );
    assert_eq!(
        task.throws_type,
        Some(ashe_ir::Type::Enum("Failure".into()))
    );

    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("task error uses the existing Future and join ABI");
    let suspended_sibling = insert_test_suspension(&llvm_ir, "pause");
    assert_sanitized_execution(
        &suspended_sibling,
        "task-owned value\ncancellation cleanup\nfailed\n",
    );
}

#[test]
fn task_local_catch_prevents_join_from_repropagating_failure() {
    let source = r#"
enum Failure { case failed }
async fn fail() throws Failure -> Int {
    print("body once")
    throw Failure.failed()
}
fn main() {
    taskgroup {
        task {
            do { const value = try await fail() }
            catch error { print("caught in task") }
        }
    }
    print("joined")
}
"#;
    let ast = parse(source).expect("locally caught task source parses");
    let analysis = analyze(source, &ast).expect("the task catches its own typed failure");
    let ir = lower(&ast, &analysis).expect("caught task error lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("handled task failures use existing catch and join codegen");

    assert_sanitized_execution(&llvm_ir, "body once\ncaught in task\njoined\n");
}

#[test]
fn typed_join_failure_crosses_the_async_future_abi() {
    let source = r#"
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
async fn parent() throws Failure -> Int {
    taskgroup {
        async const child = fail()
    }
    return 1
}
fn main() {
    taskgroup {
        async const parentFuture = parent()
        do {
            const value = try await parentFuture
            print(value)
        } catch error {
            print(error)
        }
    }
}
"#;
    let ast = parse(source).expect("typed async join source parses");
    let analysis = analyze(source, &ast).expect("typed join effects match");
    let ir = lower(&ast, &analysis).expect("typed async join source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("typed join error uses the existing Future ABI");

    assert_sanitized_execution(&llvm_ir, "failed\n");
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
fn implicit_join_cancels_siblings_and_catches_after_cleanup() {
    let source = r#"
enum Failure { case failed }
async fn fail(value: own String) throws Failure -> Int {
    print(value)
    throw Failure.failed()
}
async fn pause() { print("cancellation cleanup") }
async fn sibling() {
    await pause()
    print("must not run")
}
fn main() {
    do {
        taskgroup {
            async const failing = fail("primary")
            async const pending = sibling()
        }
    } catch error {
        print("caught join")
    }
}
"#;
    let ast = parse(source).expect("join failure source parses");
    let analysis = analyze(source, &ast).expect("outer catch handles the join failure");
    let ir = lower(&ast, &analysis).expect("join failure source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("typed join propagation lowers with cleanup");
    let suspended_sibling = insert_test_suspension(&llvm_ir, "pause");

    assert_sanitized_execution(
        &suspended_sibling,
        "primary\ncancellation cleanup\ncaught join\n",
    );
}

#[test]
fn repeated_await_of_copyable_string_reuses_one_future_execution() {
    let source = r#"
async fn load() -> String {
    print("body once")
    return "shared \(40)"
}
fn main() {
    taskgroup {
        async const future = load()
        const first = await future
        const second = await future
        print(first)
        print(second)
    }
}
"#;
    let ast = parse(source).expect("repeat await source parses");
    let analysis = analyze(source, &ast).expect("Copyable Future results may be awaited twice");
    let ir = lower(&ast, &analysis).expect("repeat await source lowers");
    let llvm_ir =
        ashe_codegen_llvm::emit_with_allocation_tracking(&ir).expect("repeat await source emits");

    assert!(llvm_ir.contains("%ashe.promise.s = type { i1, i1, i1, ptr, ptr, i1, i1 }"));
    assert_eq!(llvm_ir.matches("call ptr @ashe_load()").count(), 1);
    assert!(!llvm_ir.contains("atomicrmw") && !llvm_ir.contains("cmpxchg"));

    assert_sanitized_execution(&llvm_ir, "body once\nshared 40\nshared 40\n");
}

#[test]
fn repeated_await_adds_no_future_frame_allocation_call_site() {
    let single_await = r#"
async fn load() -> Int { return 1 }
async fn caller() -> Int {
    const future = load()
    const value = await future
    return value
}
fn main() { taskgroup { async const pending = caller() } }
"#;
    let repeated_await = r#"
async fn load() -> Int { return 1 }
async fn caller() -> Int {
    const future = load()
    const first = await future
    print(first)
    const second = await future
    return first + second
}
fn main() { taskgroup { async const pending = caller() } }
"#;
    let emit_source = |source: &str| {
        let ast = parse(source).expect("await allocation source parses");
        let analysis = analyze(source, &ast).expect("await allocation source type-checks");
        let ir = lower(&ast, &analysis).expect("await allocation source lowers");
        emit(&ir).expect("await allocation source emits")
    };

    let single_await_ir = emit_source(single_await);
    let repeated_await_ir = emit_source(repeated_await);
    let allocation_sites = |llvm_ir: &str| llvm_ir.matches("call ptr @malloc(i64 ").count();

    assert_eq!(
        allocation_sites(&repeated_await_ir),
        allocation_sites(&single_await_ir),
        "await replay must not add a per-await heap allocation site"
    );
    assert_eq!(
        repeated_await_ir.matches("call ptr @ashe_load()").count(),
        1
    );
}

#[test]
fn repeated_await_of_copyable_typed_result_reuses_completed_future() {
    let source = r#"
enum Failure { case failed }
async fn load() throws Failure -> String {
    print("body once")
    return "shared \(40)"
}
fn main() {
    taskgroup {
        async const future = load()
        do {
            const first = try await future
            print(first)
        } catch error {
            print("unexpected failure")
        }
        do {
            const second = try await future
            print(second)
        } catch error {
            print("unexpected failure")
        }
    }
}
"#;
    let ast = parse(source).expect("typed repeat-await source parses");
    let analysis = analyze(source, &ast).expect("result and failure are Copyable");
    let ir = lower(&ast, &analysis).expect("typed repeat-await source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("typed repeat-await source emits");

    assert_sanitized_execution(&llvm_ir, "body once\nshared 40\nshared 40\n");
}

#[test]
fn repeated_await_of_handled_copyable_failure_is_not_rethrown_by_join() {
    let source = r#"
enum Failure { case failed }
async fn fail() throws Failure -> Int {
    print("body once")
    throw Failure.failed()
}
fn main() {
    taskgroup {
        async const future = fail()
        do {
            const first = try await future
            print(first)
        } catch error {
            print("caught first")
        }
        do {
            const second = try await future
            print(second)
        } catch error {
            print("caught second")
        }
        print("group continues")
    }
}
"#;
    let ast = parse(source).expect("handled replay source parses");
    let analysis = analyze(source, &ast).expect("each await handles the typed failure");
    let ir = lower(&ast, &analysis).expect("handled replay source lowers");
    let llvm_ir =
        ashe_codegen_llvm::emit_with_allocation_tracking(&ir).expect("handled replay source emits");

    assert_sanitized_execution(
        &llvm_ir,
        "body once\ncaught first\ncaught second\ngroup continues\n",
    );
}

#[test]
fn implicit_join_prefers_the_earliest_created_failure_already_produced() {
    let source = r#"
enum FirstFailure {
    case first
}
enum SecondFailure {
    case second
}
async fn failFirst() throws FirstFailure -> Int { throw FirstFailure.first() }
async fn failSecond() throws SecondFailure -> Int { throw SecondFailure.second() }
fn main() {
    do {
        taskgroup {
            async const first = failFirst()
            async const second = failSecond()
        }
    } catch error {
        print(error)
    }
}
"#;
    let ast = parse(source).expect("multiple failure source parses");
    let analysis = analyze(source, &ast).expect("outer catch handles different child error types");
    let ir = lower(&ast, &analysis).expect("multiple failure source lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&ir)
        .expect("multiple typed failures lower");

    assert_sanitized_execution(&llvm_ir, "first\n");
}

#[test]
fn conditionally_awaited_child_requires_a_join_handler() {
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
    let errors = analyze(source, &ast)
        .expect_err("conditional local await does not cover the implicit join");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        ashe_semantics::SemanticErrorKind::UnhandledError(_)
    )));
}

#[test]
fn fallible_join_cancels_each_child_in_its_original_queue_slot() {
    for count in [2, 8, 32, 64] {
        let children = (0..count)
            .map(|index| format!("async const child{index} = fail()"))
            .collect::<Vec<_>>()
            .join("\n");
        let source = format!(
            "enum Failure {{ case failed }}
             async fn fail() throws Failure -> Int {{ throw Failure.failed() }}
             async fn parent() throws Failure {{ taskgroup {{ {children} }} }}
             fn main() {{}}"
        );
        let ast = parse(&source).unwrap();
        let analysis = analyze(&source, &ast).unwrap();
        let llvm = emit(&lower(&ast, &analysis).unwrap()).unwrap();
        let slots = llvm
            .lines()
            .skip_while(|line| !line.starts_with("taskgroup.cancel.remaining."))
            .take_while(|line| !line.starts_with("taskgroup.joined."))
            .filter(|line| line.contains("call void @ashe_io_queue_enter("))
            .map(|line| {
                let (_, slot) = line.rsplit_once("i32 ").unwrap();
                slot.trim_end_matches(')').parse::<usize>().unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(slots, (1..=count).collect::<Vec<_>>());
    }
}
