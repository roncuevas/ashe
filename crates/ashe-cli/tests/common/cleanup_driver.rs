//! Shared driver for the cleanup regressions: it runs `work` or `run` with every
//! release traced, under ASan and UBSan with the allocation registry.

// Each test binary that includes this module uses a subset of it.
#![allow(dead_code)]

use crate::common::assert_sanitized_execution;

#[derive(Clone, Copy)]
pub(crate) enum End {
    /// Every child completes and `work` returns.
    Complete,
    /// Request cancellation while suspended, resume, then destroy the frame.
    Cancel { resumes: u32 },
    /// Destroy the suspended frame without resuming it.
    Destroy { resumes: u32 },
}

pub(crate) const PRELUDE: &str = r#"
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

pub(crate) const MAIN: &str = r#"
fn main() {
    taskgroup {
        async const started = ready()
        print(await started)
    }
}
"#;

pub(crate) fn emit(work: &str) -> String {
    let source = format!("{PRELUDE}\n{work}\n{MAIN}");
    let ast = ashe_parser::parse(&source).expect("source parses");
    let analysis = ashe_semantics::analyze(&source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits")
}

pub(crate) fn after<'a>(text: &'a str, needle: &str) -> &'a str {
    &text[text
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle}"))
        + needle.len()..]
}

pub(crate) fn replace_once(ir: &str, needle: &str, replacement: &str) -> String {
    assert_eq!(ir.matches(needle).count(), 1, "expected one {needle:?}");
    ir.replacen(needle, replacement, 1)
}

pub(crate) const TRACE_FORMATS: &str = r#"
@.trace.array = private constant [11 x i8] c"drop %lld\0A\00"
@.trace.nested = private constant [12 x i8] c"drop array\0A\00"
@.trace.string = private constant [11 x i8] c"drop '%s'\0A\00"
"#;

/// Prints the first element of each freed array and the text of each freed
/// heap string.
pub(crate) fn trace_releases(ir: &str) -> String {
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

pub(crate) fn drive(ir: &str, end: End) -> String {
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
pub(crate) fn check(work: &str, end: End, trace: &[&str]) {
    let ir = drive(&emit(work), end);
    let mut expected = String::from("7\n");
    for line in trace {
        expected.push_str(line);
        expected.push('\n');
    }
    assert_sanitized_execution(&ir, &expected);
}

pub(crate) fn completes(work: &str, drops: &[&str]) {
    let mut trace = drops.to_vec();
    trace.extend(["complete 1", "destroying"]);
    check(work, End::Complete, &trace);
}

/// Like [`completes`], for bodies whose completion order is not the point.
pub(crate) fn completes_unordered(work: &str, drops: &[&str]) {
    let mut ordered = drops.to_vec();
    ordered.sort_unstable_by(|left, right| right.cmp(left));
    completes(work, &ordered);
}

/// Cancels and, separately, destroys the frame at suspension number
/// `resumes + 1`. `before` is released on the way there, `pending` when the
/// frame goes away.
pub(crate) fn stops(work: &str, resumes: u32, before: &[&str], pending: &[&str]) {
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

/// Runs the synchronous `functions` and prints `run()`, under ASan and UBSan.
pub(crate) fn returns(functions: &str, trace: &[&str]) {
    let main = "fn main() {\n    print(run())\n}";
    check_program(&format!("{PRELUDE}\n{functions}\n{main}\n"), trace);
}

/// Runs `source` as emitted, with releases traced, under ASan and UBSan.
fn check_program(source: &str, trace: &[&str]) {
    let ast = ashe_parser::parse(source).expect("source parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("source checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("source lowers");
    let ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("source emits");
    let mut expected = trace.join("\n");
    expected.push('\n');
    assert_sanitized_execution(&trace_releases(&ir), &expected);
}

/// Like [`returns`], for an `async fn run` awaited from a taskgroup.
pub(crate) fn runs(functions: &str, trace: &[&str]) {
    let main = "fn main() {\n    taskgroup {\n        async const result = run()\n        print(await result)\n    }\n}";
    check_program(&format!("{PRELUDE}\n{functions}\n{main}\n"), trace);
}
