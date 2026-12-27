mod common;

use ashe_codegen_llvm::emit_with_allocation_tracking;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;
use common::{
    assert_debug_sanitized_execution, assert_sanitized_execution, insert_test_suspension,
    resume_and_print_integer_result,
};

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
    const values = [message]
    await pause()
    print(values[0])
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

#[test]
fn owned_local_survives_suspension_in_branch_and_loop() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}

async fn compute() -> Int {
    const message = "kept \(40)"
    if true {
        await pause()
    }
    var index = 0
    while index < 1 {
        await pause()
        index = index + 1
    }
    print(message)
    return 42
}
fn main() {
    const future = compute()
    print("sync body ran")
}
"#;
    let ast = parse(source).expect("async branch and loop source parses");
    let analysis = analyze(source, &ast).expect("async branch and loop source type-checks");
    let ir = lower(&ast, &analysis).expect("async branch and loop source lowers");
    let llvm_ir = emit_with_allocation_tracking(&ir)
        .expect("async local remains live across branch and loop awaits");
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");
    let resumed_parent = resume_and_print_integer_result(&suspended_child, "compute", 3);

    assert_sanitized_execution(
        &resumed_parent,
        "checkpoint\ncheckpoint\nkept 40\n42\nsync body ran\n",
    );
}

#[test]
fn owned_array_survives_await_and_drops_after_normal_completion() {
    let source = r#"
async fn pause() {
    print("checkpoint")
}
async fn compute() -> Int {
    const values = ["first", "kept second"]
    await pause()
    print(values[1])
    return 42
}
fn main() {
    const future = compute()
    print("sync body ran")
}
"#;
    let ast = parse(source).expect("async aggregate source parses");
    let analysis = analyze(source, &ast).expect("async aggregate source type-checks");
    let ir = lower(&ast, &analysis).expect("async aggregate source lowers");
    let llvm_ir =
        emit_with_allocation_tracking(&ir).expect("owned array can remain live across await");
    let suspended_child = insert_test_suspension(&llvm_ir, "pause");
    let resumed_parent = resume_and_print_integer_result(&suspended_child, "compute", 2);

    assert_sanitized_execution(
        &resumed_parent,
        "checkpoint\nkept second\n42\nsync body ran\n",
    );
}

#[test]
fn unchanged_group_shares_await_cleanup_and_scales_by_child_count() {
    let mut previous = 0;
    for size in [8, 16, 32, 64] {
        let mut source = String::from(
            "async fn leaf(n: copy Int) -> Int { return n } fn main() { taskgroup {\n",
        );
        for i in 0..size {
            source.push_str(&format!("async const c{i} = leaf({i})\n"));
        }
        let args = (0..size).map(|i| format!("await c{i}")).collect::<Vec<_>>();
        source.push_str(&format!("print({}) }} }}", args.join(" + ")));
        let ast = parse(&source).unwrap();
        let analysis = analyze(&source, &ast).unwrap();
        let llvm = ashe_codegen_llvm::emit(&lower(&ast, &analysis).unwrap()).unwrap();
        let blocks = llvm.lines().filter(|line| line.ends_with(':')).count();
        assert_eq!(llvm.matches("\nawait.cleanup.").count(), 1);
        // Leave room above 2x linear growth, below the 4x quadratic asymptote.
        assert!(
            previous == 0 || blocks < 3 * previous,
            "{previous} -> {blocks}"
        );
        previous = blocks;
    }
}

#[test]
fn cancel_at_each_await_with_owned_array_and_string() {
    let source = r#"
async fn first() { print("1") }
async fn second() { print("2") }
async fn third() { print("3") }
async fn work() {
    const value = "live \(42)"
    const values = [value]
    await first()
    await second()
    await third()
    print(values[0])
}
fn main() { taskgroup { async const pending = work() return } }
"#;
    let registered = source.replace(
        "await first()\n    await second()\n    await third()",
        "const a = first() const b = second() const c = third() await a await b await c",
    );
    let ast = parse(source).unwrap();
    let analysis = analyze(source, &ast).unwrap();
    let debug = ashe_codegen_llvm::emit_with_debug_info(
        &lower(&ast, &analysis).unwrap(),
        "async_cleanup.ashe",
        "/",
        source,
        false,
    )
    .unwrap();
    let work_start = debug.find("define ptr @ashe_work(").unwrap();
    let work_end = debug[work_start + 1..]
        .find("\ndefine ")
        .map_or(debug.len(), |offset| work_start + 1 + offset);
    let work = &debug[work_start..work_end];
    assert_eq!(
        work.lines()
            .filter(|line| line.starts_with("await.cleanup."))
            .count(),
        3
    );
    for (source, tails) in [(source, 3), (registered.as_str(), 1)] {
        let ast = parse(source).unwrap();
        let analysis = analyze(source, &ast).unwrap();
        let llvm = emit_with_allocation_tracking(&lower(&ast, &analysis).unwrap()).unwrap();
        assert_eq!(llvm.matches("\nawait.cleanup.").count(), tails);
        for (name, output) in [
            ("first", "1\n"),
            ("second", "1\n2\n"),
            ("third", "1\n2\n3\n"),
        ] {
            assert_sanitized_execution(&insert_test_suspension(&llvm, name), output);
        }
    }
}

#[test]
fn equivalent_fallible_awaits_share_with_and_without_debug_locations() {
    let mut source = String::from(
        "enum Failure { case failed } async fn leaf(fail: copy Bool) throws Failure -> Int { if fail { throw Failure.failed() } return 1 } fn main() { const resource = \"managed\"\n do { taskgroup {\n",
    );
    for index in 0..8 {
        source.push_str(&format!(
            "async const child_{index} = leaf({})\n",
            index == 7
        ));
    }
    source.push_str("print(");
    source.push_str(
        &(0..8)
            .map(|index| format!("try await child_{index}"))
            .collect::<Vec<_>>()
            .join(" + "),
    );
    source.push_str(" ) } } catch error { print(0) } print(resource) }");
    let ast = parse(&source).expect("fallible taskgroup parses");
    let analysis = analyze(&source, &ast).expect("fallible taskgroup type-checks");
    let ir = lower(&ast, &analysis).unwrap();
    let llvm = emit_with_allocation_tracking(&ir).unwrap();
    let main_start = llvm.find("define ptr @ashe_main(").unwrap();
    let main_end = llvm[main_start + 1..]
        .find("\ndefine ")
        .map_or(llvm.len(), |offset| main_start + 1 + offset);
    let main = &llvm[main_start..main_end];
    assert_eq!(
        main.lines()
            .filter(|line| line.starts_with("await.cleanup."))
            .count(),
        1
    );
    assert_eq!(
        main.lines()
            .filter(|line| line.starts_with("error.cleanup."))
            .count(),
        2
    );
    assert_sanitized_execution(&llvm, "0\nmanaged\n");

    let debug =
        ashe_codegen_llvm::emit_with_debug_info(&ir, "fallible.ashe", "/", &source, false).unwrap();
    let main_start = debug.find("define ptr @ashe_main(").unwrap();
    let main_end = debug[main_start + 1..]
        .find("\ndefine ")
        .map_or(debug.len(), |offset| main_start + 1 + offset);
    let main = &debug[main_start..main_end];
    assert_eq!(
        main.lines()
            .filter(|line| line.starts_with("error.cleanup."))
            .count(),
        2
    );
    let main_scope = debug
        .lines()
        .find(|line| line.contains("distinct !DISubprogram(name: \"main\""))
        .and_then(|line| line.split_once(" = ").map(|(id, _)| id))
        .expect("main has a debug subprogram");
    let implicit_location = debug
        .lines()
        .find(|line| {
            line.contains("!DILocation(line: 0, column: 0")
                && line.contains(&format!("scope: {main_scope},"))
                && line.contains("isImplicitCode: true")
        })
        .and_then(|line| line.split_once(" = ").map(|(id, _)| id))
        .expect("main has an implicit cleanup location");
    let mut in_cleanup = false;
    let mut in_cleanup_successor = false;
    let mut saw_cleanup_successor = false;
    let mut cleanup_successor_has_user_location = false;
    for line in main.lines() {
        if !line.starts_with("  ") && line.ends_with(':') {
            let cleanup_entry =
                line.starts_with("await.cleanup.") || line.starts_with("error.cleanup.");
            let cleanup_successor = line.starts_with("drop.live.")
                || line.starts_with("drop.end.")
                || line.starts_with("taskgroup.cancel.");
            in_cleanup = cleanup_entry || (in_cleanup && cleanup_successor);
            in_cleanup_successor = in_cleanup && cleanup_successor;
            saw_cleanup_successor |= in_cleanup_successor;
        }
        cleanup_successor_has_user_location |= in_cleanup_successor
            && line.starts_with("  ")
            && !line.contains(&format!("!dbg {implicit_location}"));
    }
    assert!(
        saw_cleanup_successor,
        "the managed taskgroup fixture must emit a cleanup successor block"
    );
    assert!(
        !cleanup_successor_has_user_location,
        "shared cleanup successor instructions in main must reference its implicit location"
    );
}

#[test]
fn shared_fallible_cleanup_preserves_the_selected_error_payload() {
    let source = r#"
enum Failure { case first case second }
async fn fail(value: copy Int) throws Failure -> Int {
    if value == 0 { throw Failure.first() }
    throw Failure.second()
}
fn main() {
    do {
        taskgroup {
            async const first = fail(0)
            async const second = fail(1)
            print(try await first)
            print(try await second)
        }
    } catch error {
        print(error)
    }
}
"#;
    let ast = parse(source).expect("distinct failure payloads parse");
    let analysis = analyze(source, &ast).expect("distinct failure payloads type-check");
    let ir = lower(&ast, &analysis).unwrap();
    let llvm = emit_with_allocation_tracking(&ir).unwrap();
    assert_sanitized_execution(&llvm, "first\n");
}

#[test]
fn fallible_switch_bindings_with_same_name_keep_distinct_cleanup_storage() {
    let source = r#"
enum Packet { case first(String) case second(String) }
enum Failure { case failed }
fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    const packet = Packet.second("selected payload")
    do {
        switch packet {
            case .first(value): print(try fail())
            case .second(value): print(try fail())
        }
    } catch error {
        print(error)
    }
}
"#;
    let ast = parse(source).expect("fallible payload switch parses");
    let analysis = analyze(source, &ast).expect("fallible payload switch type-checks");
    let llvm = emit_with_allocation_tracking(&lower(&ast, &analysis).unwrap()).unwrap();
    assert_eq!(llvm.matches("\nerror.cleanup.").count(), 3);
    assert_sanitized_execution(&llvm, "failed\n");
}

#[test]
fn fallible_cleanup_keeps_catch_targets_and_async_error_phases_distinct() {
    let source = r#"
enum Failure { case before case after }
async fn pause() { print("paused") }
fn fail_before() throws Failure -> Int { throw Failure.before() }
async fn fail_after() throws Failure -> Int {
    await pause()
    throw Failure.after()
}
fn main() {
    do {
        do { print(try fail_before()) }
        catch inner { print(inner) }
        taskgroup {
            async const child = fail_after()
            print(try await child)
        }
    } catch outer {
        print(outer)
    }
}
"#;
    let ast = parse(source).expect("nested fallible cleanup parses");
    let analysis = analyze(source, &ast).expect("nested fallible cleanup type-checks");
    let llvm = emit_with_allocation_tracking(&lower(&ast, &analysis).unwrap()).unwrap();
    assert_sanitized_execution(&llvm, "before\npaused\nafter\n");
}

#[test]
fn many_fallible_awaits_share_cleanup_and_preserve_catch_output() {
    let mut source = String::from(
        "enum Failure { case failed } async fn leaf(fail: copy Bool) throws Failure -> Int { if fail { throw Failure.failed() } return 1 } fn main() { do { taskgroup {\n",
    );
    for index in 0..64 {
        source.push_str(&format!(
            "async const child_{index} = leaf({})\n",
            index == 63
        ));
    }
    source.push_str("print(");
    source.push_str(
        &(0..64)
            .map(|index| format!("try await child_{index}"))
            .collect::<Vec<_>>()
            .join(" + "),
    );
    source.push_str(" ) } } catch error { print(0) } }");

    let ast = parse(&source).expect("64 fallible awaits parse");
    let analysis = analyze(&source, &ast).expect("64 fallible awaits type-check");
    let ir = lower(&ast, &analysis).unwrap();
    let llvm = emit_with_allocation_tracking(&ir).unwrap();
    let main_start = llvm.find("define ptr @ashe_main(").unwrap();
    let main = &llvm[main_start..];
    assert_eq!(
        main.lines()
            .filter(|line| line.starts_with("error.cleanup."))
            .count(),
        2
    );
    assert_sanitized_execution(&llvm, "0\n");
}

#[test]
fn ownership_changes_between_awaits_get_distinct_cleanup_tails() {
    let source = r#"
struct Box { values: Array<String> }
enum Packet { case box(Box) }
async fn first() { print("first") }
async fn second() { print("second") }
async fn third() { print("third") }
async fn work() {
    const before = ["before"]
    await first()
    const box = Box(values: [before[0], "after"])
    const alias = box
    await second()
    const packet = Packet.box(alias)
    const maybe: Box? = box
    await third()
    if const unwrapped = maybe { print(unwrapped.values[1]) }
    switch packet { case .box(value): print(value.values[0]) }
}
fn main() { taskgroup { async const pending = work() return } }
"#;
    let ast = parse(source).expect("heterogeneous async ownership parses");
    let analysis = analyze(source, &ast).expect("heterogeneous async ownership type-checks");
    let llvm = emit_with_allocation_tracking(&lower(&ast, &analysis).unwrap()).unwrap();
    assert_eq!(llvm.matches("\nawait.cleanup.").count(), 3);

    for (name, expected) in [
        ("first", "first\n"),
        ("second", "first\nsecond\n"),
        ("third", "first\nsecond\nthird\n"),
    ] {
        let cancelled = insert_test_suspension(&llvm, name);
        assert_sanitized_execution(&cancelled, expected);
    }
}

#[test]
fn shared_fallible_cleanup_keeps_implicit_dwarf_locations() {
    let source = include_str!("../../../benchmarks/fixtures/async-throws-cleanup-64.ashe");
    let ast = parse(source).expect("fallible debug fixture parses");
    let analysis = analyze(source, &ast).expect("fallible debug fixture type-checks");
    let ir = lower(&ast, &analysis).expect("fallible debug fixture lowers");
    let debug = ashe_codegen_llvm::emit_with_debug_info(
        &ir,
        "async-throws-cleanup-64.ashe",
        "/fixture",
        source,
        false,
    )
    .expect("fallible debug LLVM emits");
    let main_start = debug.find("define ptr @ashe_main(").unwrap();
    let main = &debug[main_start..];
    assert_eq!(
        main.lines()
            .filter(|line| line.starts_with("await.cleanup."))
            .count(),
        1
    );
    assert_eq!(
        main.lines()
            .filter(|line| line.starts_with("error.cleanup."))
            .count(),
        2
    );
    assert!(debug.contains("isImplicitCode: true"));
    assert_debug_sanitized_execution(&debug, "0\n");
}

#[test]
fn debug_shared_cleanup_cancels_owned_values_without_double_drop() {
    let source = r#"
async fn pause() { print("checkpoint") }
async fn work() {
    const message = "owned (42)"
    const values = [message]
    await pause()
    print(values[0])
}
fn main() { taskgroup { async const pending = work() return } }
"#;
    let ast = parse(source).expect("debug cancellation source parses");
    let analysis = analyze(source, &ast).expect("debug cancellation source type-checks");
    let ir = lower(&ast, &analysis).expect("debug cancellation source lowers");
    let llvm = ashe_codegen_llvm::emit_with_debug_info(
        &ir,
        "async_cleanup_cancel.ashe",
        "/fixture",
        source,
        false,
    )
    .expect("debug cancellation LLVM emits");
    let cancelled = insert_test_suspension(&llvm, "pause");
    assert_debug_sanitized_execution(&cancelled, "checkpoint\n");
}
