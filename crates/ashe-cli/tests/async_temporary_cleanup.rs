//! Owned temporaries that are pending while a coroutine is suspended must be
//! destroyed exactly once, whether the frame completes, is cancelled or is
//! destroyed while suspended (issue #147), including owners registered inside `unsafe` blocks (#160) and
//! early returns out of them (#161).
//!
//! Most tests drive `work` directly from rewritten LLVM IR, with no provider or
//! threads: a child future only advances while the driver's budget lasts, so
//! `work` stops at a chosen suspension. Every release of an array or a heap
//! string prints a line, which checks destruction order and count, and the
//! sanitized runner checks that no allocation is left.

mod common;

use common::{assert_ffi_sanitized_execution_with_real_bridge, assert_sanitized_execution};

const SAFE_WAKE_FIXTURE: &str = include_str!("fixtures/safe_external_wakeup.c");

#[derive(Clone, Copy)]
enum End {
    /// Every child completes and `work` returns.
    Complete,
    /// Request cancellation while suspended, resume, then destroy the frame.
    Cancel { resumes: u32 },
    /// Destroy the suspended frame without resuming it.
    Destroy { resumes: u32 },
}

const PRELUDE: &str = r#"
enum Failure { case failed }
struct Box { values: Array<Int> }
enum Holder { case full(Array<Int>) }
async fn ready() -> Int { return 7 }
async fn zero() -> Int { return 0 }
async fn numbers() -> Array<Int> {
    const base = await zero()
    return [70 + base]
}
async fn label() -> String { return "L" }
async fn failing() throws Failure -> Int { throw Failure.failed() }
async fn sink(_ values: own Array<Int>) -> Int { return values[0] }
fn prefix(_ n: copy Int) -> String { return "p\(n)" }
fn one(_ a: own Array<Int>, _ x: Int) -> Int { return a[0] + x }
fn two(_ a: own Array<Int>, _ b: own Array<Int>, _ x: Int) -> Int { return a[0] + b[0] + x }
fn interleaved(_ a: own Array<Int>, _ x: Int, _ b: own Array<Int>, _ y: Int) -> Int { return a[0] + x + b[0] + y }
fn text(_ s: own String, _ x: Int) -> Int { return x }
fn both(_ s: own String, _ t: own String) -> Int { return 1 }
fn boxed(_ b: own Box, _ x: Int) -> Int { return b.values[0] + x }
fn held(_ h: own Holder, _ x: Int) -> Int { return x }
fn pair(_ t: own (Array<Int>, String), _ x: Int) -> Int { return x }
fn maybe(_ v: own Array<Int>?, _ x: Int) -> Int { return x }
fn words(_ v: own Array<String>, _ x: Int) -> Int { return x }
fn copied(_ a: copy Array<Int>, _ x: Int) -> Int { return a[0] + x }
"#;

const MAIN: &str = r#"
fn main() {
    taskgroup {
        async const started = ready()
        print(await started)
    }
}
"#;

fn emit(work: &str) -> String {
    let source = format!("{PRELUDE}\n{work}\n{MAIN}");
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits")
}

fn after<'a>(text: &'a str, needle: &str) -> &'a str {
    &text[text
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle}"))
        + needle.len()..]
}

fn replace_once(ir: &str, needle: &str, replacement: &str) -> String {
    assert_eq!(ir.matches(needle).count(), 1, "expected one {needle:?}");
    ir.replacen(needle, replacement, 1)
}

const TRACE_FORMATS: &str = r#"
@.trace.array = private constant [11 x i8] c"drop %lld\0A\00"
@.trace.nested = private constant [12 x i8] c"drop array\0A\00"
@.trace.string = private constant [11 x i8] c"drop '%s'\0A\00"
"#;

/// Prints the first element of each freed array and the text of each freed
/// heap string.
fn trace_releases(ir: &str) -> String {
    let dropper = "  %has_dropper = icmp ne ptr %drop_element, null\n";
    let ir = if ir.contains(dropper) {
        replace_once(
            ir,
            dropper,
            &format!(
                "  %trace.first = load i64, ptr %data\n  %trace.nested = icmp ne ptr %drop_element, null\n  %trace.format = select i1 %trace.nested, ptr @.trace.nested, ptr @.trace.array\n  call i32 (ptr, ...) @printf(ptr %trace.format, i64 %trace.first)\n{dropper}"
            ),
        )
    } else {
        ir.to_owned()
    };
    let ir = format!("{ir}{TRACE_FORMATS}");
    let Some(start) = ir.find("define internal void @ashe_string_release") else {
        return ir;
    };
    let (head, tail) = ir.split_at(start);
    let data = "%data = call ptr @ashe_string_data(ptr %string)\n";
    let tail = tail.replacen(
        data,
        &format!("{data}  call i32 (ptr, ...) @printf(ptr @.trace.string, ptr %data)\n"),
        1,
    );
    format!("{head}{tail}")
}

fn drive(ir: &str, end: End) -> String {
    let start = ir.find("define ptr @ashe_work(").expect("work is emitted");
    let length = ir[start..].find("\n}\n").expect("work ends") + 3;
    let work = &ir[start..start + length];
    let promise = after(work, "store %ashe.promise.")
        .split(' ')
        .next()
        .expect("promise type");
    let alignment = after(work, "@llvm.coro.id(i32 ")
        .split(',')
        .next()
        .expect("promise alignment");
    let gated = work.replace(
        "call void @ashe_runtime_future_resume(",
        "call void @trace.resume(",
    );
    let ir = format!("{}{gated}{}", &ir[..start], &ir[start + length..]);

    let (budget, cancel) = match end {
        End::Complete => (1000, false),
        End::Cancel { resumes } => (resumes, true),
        End::Destroy { resumes } => (resumes, false),
    };
    let request = if cancel {
        format!(
            "  %slot = getelementptr %ashe.promise.{promise}, ptr %promise, i32 0, i32 5\n  store i1 true, ptr %slot\n  call void @ashe_runtime_future_resume(ptr %frame)\n  %after = call i1 @ashe_runtime_future_is_complete(ptr %frame)\n  %after.value = zext i1 %after to i32\n  call i32 (ptr, ...) @printf(ptr @.trace.cancelled, i32 %after.value)\n"
        )
    } else {
        String::new()
    };
    let driver = format!(
        r#"
@.trace.complete = private constant [13 x i8] c"complete %d\0A\00"
@.trace.cancelled = private constant [14 x i8] c"cancelled %d\0A\00"
@.trace.destroying = private constant [12 x i8] c"destroying\0A\00"
@trace.budget = internal global i32 {budget}
define internal void @trace.resume(ptr %frame) {{
entry:
  %left = load i32, ptr @trace.budget
  %go = icmp sgt i32 %left, 0
  br i1 %go, label %resume, label %done
resume:
  %next = sub i32 %left, 1
  store i32 %next, ptr @trace.budget
  call void @ashe_runtime_future_resume(ptr %frame)
  br label %done
done:
  ret void
}}
define internal void @trace.drive() {{
entry:
  %frame = call ptr @ashe_work()
  call void @ashe_runtime_future_resume(ptr %frame)
  %complete = call i1 @ashe_runtime_future_is_complete(ptr %frame)
  %complete.value = zext i1 %complete to i32
  call i32 (ptr, ...) @printf(ptr @.trace.complete, i32 %complete.value)
  %promise = call ptr @llvm.coro.promise(ptr %frame, i32 {alignment}, i1 false)
{request}  call i32 (ptr, ...) @printf(ptr @.trace.destroying)
  call void @ashe_runtime_future_destroy(ptr %frame)
  ret void
}}
"#
    );
    let ir = replace_once(
        &ir,
        "  ret i32 %exit.status\n}\n",
        "  call void @trace.drive()\n  ret i32 %exit.status\n}\n",
    );
    format!("{}{driver}", trace_releases(&ir))
}

/// Runs `work` to the given end in Debug and Release under ASan and UBSan.
/// `trace` lists what happens from the first line the driver prints.
fn check(work: &str, end: End, trace: &[&str]) {
    let ir = drive(&emit(work), end);
    let mut expected = String::from("7\n");
    for line in trace {
        expected.push_str(line);
        expected.push('\n');
    }
    assert_sanitized_execution(&ir, &expected);
}

fn completes(work: &str, drops: &[&str]) {
    let mut trace = drops.to_vec();
    trace.extend(["complete 1", "destroying"]);
    check(work, End::Complete, &trace);
}

/// Like [`completes`], for bodies whose completion order is not the point.
fn completes_unordered(work: &str, drops: &[&str]) {
    let mut ordered = drops.to_vec();
    ordered.sort_unstable_by(|left, right| right.cmp(left));
    completes(work, &ordered);
}

/// Cancels and, separately, destroys the frame at suspension number
/// `resumes + 1`. `before` is released on the way there, `pending` when the
/// frame goes away.
fn stops(work: &str, resumes: u32, before: &[&str], pending: &[&str]) {
    let mut cancelled = before.to_vec();
    cancelled.push("complete 0");
    cancelled.extend(pending);
    cancelled.extend(["cancelled 1", "destroying"]);
    check(work, End::Cancel { resumes }, &cancelled);

    let mut destroyed = before.to_vec();
    destroyed.extend(["complete 0", "destroying"]);
    destroyed.extend(pending);
    check(work, End::Destroy { resumes }, &destroyed);
}

#[test]
fn pending_array_argument() {
    let work = "async fn work() -> Int { return one([1], await ready()) }";
    completes(work, &["drop 1"]);
    stops(work, 0, &[], &["drop 1"]);
}

#[test]
fn array_bound_to_a_constant_is_the_control() {
    let work = "async fn work() -> Int {
    const values = [1]
    const extra = await ready()
    return values[0] + extra
}";
    completes(work, &["drop 1"]);
    stops(work, 0, &[], &["drop 1"]);
}

#[test]
fn several_pending_arguments_are_destroyed_newest_first() {
    let work = "async fn work() -> Int { return two([1], [2], await ready()) }";
    stops(work, 0, &[], &["drop 2", "drop 1"]);
}

#[test]
fn nested_calls_destroy_the_inner_temporary_first() {
    let work = "async fn work() -> Int { return one([1], one([2], await ready())) }";
    stops(work, 0, &[], &["drop 2", "drop 1"]);
}

#[test]
fn each_suspension_destroys_what_is_pending_there() {
    let work = "async fn work() -> Int {
    return interleaved([1], await ready(), [2], await ready())
}";
    completes(work, &["drop 2", "drop 1"]);
    stops(work, 0, &[], &["drop 1"]);
    stops(work, 1, &[], &["drop 2", "drop 1"]);
}

#[test]
fn ownership_transferred_before_the_suspension_is_not_destroyed_again() {
    let work = "async fn work() -> Int {
    const first = one([1], 0)
    return first + await ready()
}";
    stops(work, 0, &["drop 1"], &[]);
}

#[test]
fn ownership_transferred_to_the_awaited_child_is_destroyed_by_it() {
    let work = "async fn work() -> Int { return await sink([1]) }";
    completes(work, &["drop 1"]);
    stops(work, 0, &[], &["drop 1"]);
}

#[test]
fn pending_owned_types() {
    // (expression, released while building it, released with the frame)
    let cases: [(&str, &[&str], &[&str]); 7] = [
        (
            r#"text("s\(1)", await ready())"#,
            &["drop '1'"],
            &["drop 's1'"],
        ),
        ("boxed(Box(values: [1]), await ready())", &[], &["drop 1"]),
        ("held(Holder.full([1]), await ready())", &[], &["drop 1"]),
        (
            r#"pair(([1], "t\(1)"), await ready())"#,
            &["drop '1'"],
            &["drop 1", "drop 't1'"],
        ),
        ("maybe([1], await ready())", &[], &["drop 1"]),
        (
            r#"words(["w\(1)"], await ready())"#,
            &["drop '1'"],
            &["drop array", "drop 'w1'"],
        ),
        ("copied([1], await ready())", &[], &["drop 1"]),
    ];
    for (expression, before, pending) in cases {
        let work = format!("async fn work() -> Int {{ return {expression} }}");
        stops(&work, 0, before, pending);
    }
}

#[test]
fn pending_operands_of_other_expressions() {
    // Binary operand.
    stops(
        r#"async fn work() -> Int {
    const same = "a\(1)" == await label()
    return 1
}"#,
        0,
        &["drop '1'"],
        &["drop 'a1'"],
    );
    // Array literal element.
    stops(
        "async fn work() -> Int {
    const nested = [[1], await numbers()]
    return 1
}",
        0,
        &[],
        &["drop 1"],
    );
    // Subscript target while its index suspends.
    stops(
        "async fn work() -> Int { return [1][await zero()] }",
        0,
        &[],
        &["drop 1"],
    );
    // Interpolation part held while a later part suspends.
    stops(
        r#"async fn work() -> Int {
    const part = 1
    const shown = "\(prefix(part)) \(await ready())"
    return 1
}"#,
        0,
        &["drop '1'"],
        &["drop 'p1'"],
    );
}

#[test]
fn for_in_snapshot_is_destroyed_when_the_body_is_suspended() {
    let work = "async fn work() -> Int {
    var total = 0
    for value in [1, 2] {
        total = total + await ready()
    }
    return total
}";
    completes(work, &["drop 1"]);
    stops(work, 0, &[], &["drop 1"]);
    stops(work, 1, &[], &["drop 1"]);

    let text = r#"async fn work() -> Int {
    var total = 0
    for character in "c\(1)" {
        total = total + await ready()
    }
    return total
}"#;
    completes(text, &["drop '1'", "drop 'c1'"]);
    stops(text, 0, &["drop '1'"], &["drop 'c1'"]);
}

#[test]
fn error_after_suspension_destroys_once_and_later_cancellation_is_clean() {
    let work = "async fn work() -> Int {
    do {
        const value = one([1], try await failing())
    } catch error {
    }
    return await ready()
}";
    completes(work, &["drop 1"]);
    // The first resume lets `failing` throw; cancel at the following await.
    stops(work, 1, &["drop 1"], &[]);
}

#[test]
fn consumed_temporaries_are_not_destroyed_again() {
    let work = "async fn work() -> Int {
    const first = one([1], await ready())
    const second = await ready()
    return first + second
}";
    completes(work, &["drop 1"]);
    stops(work, 1, &["drop 1"], &[]);
}

#[test]
fn early_return_after_a_suspension() {
    completes(
        "async fn work() -> Int {
    const kept = [2]
    if one([1], await ready()) > 0 {
        return 1
    }
    return 0
}",
        &["drop 1", "drop 2"],
    );
}

#[test]
fn loop_iterations_reuse_the_pending_temporary() {
    let work = "async fn work() -> Int {
    var index = 0
    var total = 0
    while index < 2 {
        total = total + one([1], await ready())
        index = index + 1
    }
    return total
}";
    completes(work, &["drop 1", "drop 1"]);
    stops(work, 1, &["drop 1"], &["drop 1"]);
}

#[test]
fn leaving_a_for_in_body_releases_the_snapshot_once() {
    for exit in ["break", "return 1"] {
        let work = format!(
            "async fn work() -> Int {{
    for value in [1] {{
        {exit}
    }}
    return await ready()
}}"
        );
        if exit == "break" {
            completes(&work, &["drop 1"]);
            stops(&work, 0, &["drop 1"], &[]);
        } else {
            completes(&work, &["drop 1"]);
        }
    }
    let work = "async fn work() -> Int {
    do {
        for value in [1] {
            const failed = try await failing()
        }
    } catch error {
    }
    return await ready()
}";
    completes(work, &["drop 1"]);
    stops(work, 1, &["drop 1"], &[]);
}

#[test]
fn for_in_exits_after_a_suspension_release_the_snapshot_once() {
    for exit in ["continue", "break", "return x"] {
        let work = format!(
            "async fn work() -> Int {{
    for value in [1] {{
        const x = await ready()
        {exit}
    }}
    return await ready()
}}"
        );
        completes(&work, &["drop 1"]);
        stops(&work, 0, &[], &["drop 1"]);
        if exit != "return x" {
            stops(&work, 1, &["drop 1"], &[]);
        }
    }
}

#[test]
fn bound_and_nested_collections_are_each_released_once() {
    let bound = "async fn work() -> Int {
    const values = [1]
    for value in values {
        const x = await ready()
    }
    return values[0]
}";
    completes(bound, &["drop 1"]);
    stops(bound, 0, &[], &["drop 1"]);

    let nested = "async fn work() -> Int {
    for outer in [1, 1] {
        for inner in [2] {
            const x = one([3], await ready())
        }
    }
    return 0
}";
    completes(nested, &["drop 3", "drop 2", "drop 3", "drop 2", "drop 1"]);
    stops(
        nested,
        1,
        &["drop 3", "drop 2"],
        &["drop 3", "drop 2", "drop 1"],
    );
}

/// Cancels `work` through the real runtime while it is suspended on an external
/// wake, and checks that its pending temporary is released by the cancellation.
fn cancelled_by_a_failing_sibling(work: &str) {
    let source = format!(
        r#"
foreign "C" from "fixture" {{
    fn fixture_safe_begin(mode: Int) -> Int
    fn fixture_safe_join() -> Int
}}
enum Failure {{ case failed }}
fn one(_ a: own Array<Int>, _ x: Int) -> Int {{ return a[0] + x }}
async fn ready() -> Int {{ return 7 }}
async fn external(mode: copy Int) -> Int {{
    const started = unsafe {{ fixture_safe_begin(mode) }}
    return await ready()
}}
async fn fail() throws Failure -> Int {{ throw Failure.failed() }}
{work}
fn main() {{
    do {{
        taskgroup {{
            async const pending = work()
            async const broken = fail()
        }}
    }} catch error {{
        print("cancelled")
    }}
    print(unsafe {{ fixture_safe_join() }})
}}
"#
    );
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    let ir = replace_once(
        &ir,
        "  ret i32 %exit.status\n}\n",
        "  call void @ashe_test_assert_no_live_allocations()\n  call void @ashe_cleanup_allocations()\n  ret i32 %exit.status\n}\n",
    );
    assert_ffi_sanitized_execution_with_real_bridge(
        &trace_releases(&ir),
        SAFE_WAKE_FIXTURE,
        "drop 1\ncancelled\n1\n",
    );
}

#[test]
fn provider_cancellation_destroys_a_pending_argument() {
    cancelled_by_a_failing_sibling("async fn work() -> Int { return one([1], await external(4)) }");
}

#[test]
fn cancellation_during_a_taskgroup_join_destroys_a_pending_argument() {
    cancelled_by_a_failing_sibling(
        "async fn work() -> Int {
    return one([1], unsafe {
        taskgroup {
            async const child = external(4)
        }
        2
    })
}",
    );
}

// Issue #160: owners registered inside an `unsafe` block must stay obligations
// of the destroy path after the emitter has left the block.

#[test]
fn owners_inside_unsafe_are_released_with_the_frame() {
    // (body of `work`, pending at the first suspension)
    let cases: [(&str, &[&str]); 7] = [
        (
            "return unsafe {
        const values = [1]
        const x = await ready()
        values[0] + x
    }",
            &["drop 1"],
        ),
        ("return one([1], unsafe { await ready() })", &["drop 1"]),
        (
            "return unsafe {
        const outer = [1]
        unsafe {
            const inner = [2]
            const x = await ready()
            outer[0] + inner[0] + x
        }
    }",
            &["drop 2", "drop 1"],
        ),
        (
            "const outer = [1]
    return two([2], [3], unsafe {
        const inner = [4]
        await ready() + inner[0] + outer[0]
    })",
            // Temporaries are registered at the suspension, after `inner`.
            &["drop 3", "drop 2", "drop 4", "drop 1"],
        ),
        (
            "const kept = unsafe {
        const values = [1]
        const x = await ready()
        values
    }
    return kept[0]",
            &["drop 1"],
        ),
        (
            "unsafe {
        for value in [1] {
            const x = await ready()
        }
    }
    return 0",
            &["drop 1"],
        ),
        (
            "if true {
        unsafe {
            const values = [1]
            const x = await ready()
        }
    }
    return 0",
            &["drop 1"],
        ),
    ];
    for (body, pending) in cases {
        let work = format!("async fn work() -> Int {{\n    {body}\n}}");
        let mut all = pending.to_vec();
        // Completion releases each owner once, in the order the scopes end.
        all.sort_unstable();
        completes_unordered(&work, &all);
        stops(&work, 0, &[], pending);
    }
}

#[test]
fn owners_of_a_left_unsafe_block_are_not_released_twice() {
    let later = "async fn work() -> Int {
    const first = unsafe {
        const values = [1]
        values[0] + await ready()
    }
    const kept = [2]
    return first + await ready() + kept[0]
}";
    completes(later, &["drop 1", "drop 2"]);
    stops(later, 1, &["drop 1"], &["drop 2"]);

    // The argument is held inside the block and again after it.
    let held_twice = "async fn work() -> Int {
    return interleaved([1], unsafe { await ready() }, [2], await ready())
}";
    completes(held_twice, &["drop 2", "drop 1"]);
    stops(held_twice, 0, &[], &["drop 1"]);
    stops(held_twice, 1, &[], &["drop 2", "drop 1"]);

    let looped = "async fn work() -> Int {
    var index = 0
    while index < 2 {
        unsafe {
            const values = [1]
            const x = await ready()
        }
        index = index + 1
    }
    return 0
}";
    completes(looped, &["drop 1", "drop 1"]);
    stops(looped, 1, &["drop 1"], &["drop 1"]);

    let caught = "async fn work() -> Int {
    do {
        unsafe {
            const values = [1]
            const x = try await failing()
        }
    } catch error {
    }
    return await ready()
}";
    completes(caught, &["drop 1"]);
    stops(caught, 1, &["drop 1"], &[]);
}

#[test]
fn provider_cancellation_releases_a_binding_inside_unsafe() {
    cancelled_by_a_failing_sibling(
        "async fn work() -> Int {
    return unsafe {
        const values = [1]
        const x = await external(4)
        values[0] + x
    }
}",
    );
}

// Issue #161: a `return` inside an `unsafe` expression releases the
// temporaries still pending in the enclosing expressions, then the bindings,
// which is the order error propagation already uses.

/// Runs the synchronous `functions` and prints `run()`, under ASan and UBSan.
fn returns(functions: &str, trace: &[&str]) {
    let source = format!("{PRELUDE}\n{functions}\nfn main() {{\n    print(run())\n}}\n");
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    let mut expected = trace.join("\n");
    expected.push('\n');
    assert_sanitized_execution(&trace_releases(&ir), &expected);
}

const EARLY: &str = "unsafe {
        if true {
            return 5
        }
        2
    }";

#[test]
fn return_inside_an_argument_releases_pending_temporaries() {
    // (expression around the returning block, released in order)
    let cases: [(&str, &[&str]); 7] = [
        ("one([1], EARLY)", &["drop 1"]),
        ("two([1], [2], EARLY)", &["drop 2", "drop 1"]),
        ("one([1], one([2], EARLY))", &["drop 2", "drop 1"]),
        ("one([1], unsafe { EARLY })", &["drop 1"]),
        (r#"text("s\(1)", EARLY)"#, &["drop '1'", "drop 's1'"]),
        ("boxed(Box(values: [1]), EARLY)", &["drop 1"]),
        ("[1][EARLY]", &["drop 1"]),
    ];
    for (expression, drops) in cases {
        let expression = expression.replace("EARLY", EARLY);
        let mut trace = drops.to_vec();
        trace.push("5");
        returns(
            &format!("fn run() -> Int {{\n    return {expression}\n}}"),
            &trace,
        );
    }
}

#[test]
fn return_inside_a_partly_built_value_releases_it() {
    returns(
        "fn run() -> Int {
    const nested = [[1], unsafe {
        if true {
            return 5
        }
        [2]
    }]
    return 0
}",
        &["drop 1", "5"],
    );
    returns(
        r#"fn run() -> Int {
    const shown = "\(prefix(1)) \(unsafe {
        if true {
            return 5
        }
        2
    })"
    return 0
}"#,
        &["drop '1'", "drop 'p1'", "5"],
    );
}

#[test]
fn return_releases_temporaries_before_bindings_and_keeps_the_result() {
    returns(
        "fn run() -> Int {
    const kept = [1]
    return one([2], unsafe {
        const inner = [3]
        if inner[0] > 0 {
            return inner[0] + kept[0]
        }
        2
    })
}",
        &["drop 2", "drop 3", "drop 1", "4"],
    );
    // The returned array is transferred to the caller.
    returns(
        "fn make() -> Array<Int> {
    const unused = one([1], unsafe {
        const result = [9]
        if true {
            return result
        }
        2
    })
    return [0]
}
fn run() -> Int {
    return make()[0]
}",
        &["drop 1", "drop 9", "9"],
    );
    // The branch is not taken: each value is still released once.
    returns(
        "fn run() -> Int {
    return one([1], unsafe {
        if false {
            return 5
        }
        2
    })
}",
        &["drop 1", "3"],
    );
    returns(
        "fn run() -> Int {
    for value in [3] {
        const unused = one([1], unsafe {
            if true {
                return value
            }
            2
        })
    }
    return 0
}",
        &["drop 1", "drop 3", "3"],
    );
}

#[test]
fn return_after_a_suspension_releases_pending_temporaries() {
    let work = "async fn work() -> Int {
    return one([1], unsafe {
        const x = await ready()
        if x > 0 {
            return x
        }
        2
    })
}";
    completes(work, &["drop 1"]);
    stops(work, 0, &[], &["drop 1"]);

    let later = "async fn work() -> Int {
    return one([1], unsafe {
        if true {
            return await ready()
        }
        2
    })
}";
    completes(later, &["drop 1"]);
    stops(later, 0, &[], &["drop 1"]);
}

#[test]
fn leaving_from_other_value_positions_releases_everything() {
    let leave = "unsafe {
        if true {
            return 5
        }
        2
    }";
    // (statement, released in order before the result is printed)
    let cases: [(&str, &[&str]); 5] = [
        ("const pair = ([1], EARLY)", &["drop 1"]),
        ("const n = held(Holder.full([1]), EARLY)", &["drop 1"]),
        ("const n = maybe([1], EARLY)", &["drop 1"]),
        (
            "var xs = [[0]]\n    xs.append(unsafe {
        if true {
            return 5
        }
        [2]
    })",
            &["drop array", "drop 0"],
        ),
        (
            "var xs = [[0]]\n    xs[0] = [[1], unsafe {
        if true {
            return 5
        }
        [2]
    }][0]",
            &["drop 1", "drop array", "drop 0"],
        ),
    ];
    for (statement, drops) in cases {
        let statement = statement.replace("EARLY", leave);
        let mut trace = drops.to_vec();
        trace.push("5");
        returns(
            &format!("fn run() -> Int {{\n    {statement}\n    return 0\n}}"),
            &trace,
        );
    }
    // A `throw` out of the same position, caught by the caller.
    returns(
        "fn inner() throws Failure -> Int {
    return one([1], unsafe {
        if true {
            throw Failure.failed()
        }
        2
    })
}
fn run() -> Int {
    do {
        return try inner()
    } catch error {
    }
    return 5
}",
        &["drop 1", "5"],
    );
}

#[test]
fn a_child_future_declared_inside_unsafe_is_released_with_the_frame() {
    let work = "async fn work() -> Int {
    return unsafe {
        taskgroup {
            async const child = numbers()
            const values = [1]
            const x = await ready()
        }
        2
    }
}";
    completes(work, &["drop 1", "drop 70"]);
    // Cancellation releases the group's children before the other owners; the
    // destroy path releases newest first.
    check(
        work,
        End::Cancel { resumes: 0 },
        &[
            "complete 0",
            "drop 70",
            "drop 1",
            "cancelled 1",
            "destroying",
        ],
    );
    check(
        work,
        End::Destroy { resumes: 0 },
        &["complete 0", "destroying", "drop 1", "drop 70"],
    );
}
