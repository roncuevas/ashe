mod common;

const FIXTURE: &str = include_str!("fixtures/tokio_scale.c");
const OPERATIONS: usize = 1_000;

#[test]
fn mass_timer_cancellation_retires_all_handles_at_10_50_and_100_percent() {
    for percentage in [10, 50, 100] {
        let cancelled = OPERATIONS * percentage / 100;
        let completed = OPERATIONS - cancelled + 1;
        let source = cancellation_source(OPERATIONS - cancelled, cancelled);
        let llvm = compile_ashe(&source);
        let consumer = common::build_real_bridge_consumer(&llvm, FIXTURE, "-O2");
        let (elapsed, output) = consumer.run();
        assert!(
            output.status.success(),
            "{percentage}% cancellation consumer failed after {elapsed:?}: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut lines = stdout.lines();
        assert_eq!(lines.next(), Some("cancelled"));
        assert_eq!(lines.next(), Some(completed.to_string().as_str()));
        let report: serde_json::Value =
            serde_json::from_str(lines.next().expect("final fixture report is present"))
                .expect("final fixture report is valid JSON");
        assert!(lines.next().is_none(), "unexpected extra stdout: {stdout}");
        assert_eq!(report["operations"], OPERATIONS + 1);
        assert_eq!(report["completed"], completed);
        assert_eq!(report["cancels"], cancelled);
        assert_eq!(report["handles_released"], OPERATIONS + 1);
        assert_eq!(report["wake_resume_count"], completed);
        assert_eq!(report["wrong_thread_resumes"], 0);
    }
}

fn cancellation_source(completed: usize, cancelled: usize) -> String {
    let mut source = String::from(
        r#"
foreign "C" from "fixture" {
    fn fixture_tokio_scale_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_scale_resumed(operation: Int) -> Int
    fn fixture_tokio_scale_cancel_report(expected_completed: Int, expected_cancelled: Int) -> Int
}
enum Failure { case failed }
async fn ready() -> Int { return 7 }
async fn timer(delay_ms: copy Int) -> Int {
    const operation = unsafe { fixture_tokio_scale_timer_begin(delay_ms) }
    const value = await ready()
    const resumed = unsafe { fixture_tokio_scale_resumed(operation) }
    return value
}
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
"#,
    );
    for index in 0..completed {
        source.push_str(&format!(
            "            async const completed_{index} = timer(10)\n"
        ));
    }
    source.push_str("        }\n        taskgroup {\n");
    for index in 0..cancelled {
        source.push_str(&format!(
            "            async const pending_{index} = timer(60000)\n"
        ));
    }
    source.push_str("            async const cancellation_barrier = timer(100)\n            const barrier_result = await cancellation_barrier\n");
    source.push_str(&format!(
        "            const failure = try await fail()\n        }}\n    }} catch error {{\n        print(\"cancelled\")\n    }}\n    print(unsafe {{ fixture_tokio_scale_cancel_report({}, {cancelled}) }})\n}}\n",
        completed + 1
    ));
    source
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("cancellation stress source parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("cancellation stress type-checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("cancellation stress lowers");
    ashe_codegen_llvm::emit(&program).expect("cancellation stress emits LLVM")
}
