mod common;

use std::process::Output;

const FIXTURE: &str = include_str!("fixtures/tokio_scale.c");

#[test]
#[ignore = "run with ASHE_IO2_BENCH_INSTRUMENT=1 and --ignored for end-to-end scale data"]
fn emits_real_ashe_tokio_scale_samples() {
    assert_eq!(
        std::env::var("ASHE_IO2_BENCH_INSTRUMENT").as_deref(),
        Ok("1"),
        "bridge instrumentation must be enabled for this benchmark"
    );
    let requested_runs = std::env::var("ASHE_IO2_SCALE_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(5usize);
    let sizes = [1usize, 10, 100, 1_000, 10_000];
    let selected = std::env::var("ASHE_IO2_SCALE_ONLY").ok();
    let mut records = String::new();
    for mode in ["concurrent", "sequential"] {
        for count in sizes {
            if selected
                .as_deref()
                .is_some_and(|value| value != format!("{mode}:{count}"))
            {
                continue;
            }
            let source = ashe_source(count, mode);
            let ashe_compile_started = std::time::Instant::now();
            let llvm = compile_ashe(&source);
            let ashe_compile_ns = ashe_compile_started.elapsed().as_nanos();
            let runs = if std::env::var_os("ASHE_IO2_SCALE_RUNS").is_some() {
                requested_runs
            } else if count == 10_000 {
                3
            } else {
                requested_runs
            };
            let (compile_time, archive_bytes, consumer_bytes, samples) =
                common::measure_real_bridge_consumer(&llvm, FIXTURE, "-O2", runs);
            for (index, (run_time, output)) in samples.into_iter().enumerate() {
                assert_success(&output, count);
                let stdout = String::from_utf8_lossy(&output.stdout);
                let report = stdout
                    .lines()
                    .find(|line| line.starts_with('{'))
                    .expect("fixture prints final provider metrics after runtime shutdown")
                    .to_owned();
                assert!(
                    report.starts_with(&format!("{{\"operations\":{count},\"completed\":{count},")),
                    "provider did not complete every real Ashe timer: {report}"
                );
                records.push_str(&format!(
                    "{{\"mode\":\"{mode}\",\"operations\":{count},\"sample\":{index},\"ashe_compile_emit_ns\":{ashe_compile_ns},\"compile_link_ns\":{},\"archive_bytes\":{archive_bytes},\"consumer_bytes\":{consumer_bytes},\"process_run_ns\":{},\"consumer_report\":{report}}}\n",
                    compile_time.as_nanos(),
                    run_time.as_nanos(),
                ));
            }
        }
    }
    if let Some(path) = std::env::var_os("ASHE_IO2_SCALE_OUTPUT") {
        std::fs::write(path, records).expect("write raw end-to-end measurements");
    } else {
        print!("{records}");
    }
}

fn ashe_source(count: usize, mode: &str) -> String {
    let mut source = String::from(
        r#"
foreign "C" from "fixture" {
    fn fixture_tokio_scale_timer_begin(delay_ms: Int) -> Int
    fn fixture_tokio_scale_resumed(operation: Int) -> Int
    fn fixture_tokio_scale_report(expected: Int) -> Int
}
async fn ready() -> Int { return 1 }
async fn timer(delay_ms: copy Int) -> Int {
    const operation = unsafe { fixture_tokio_scale_timer_begin(delay_ms) }
    const result = await ready()
    const resumed = unsafe { fixture_tokio_scale_resumed(operation) }
    return result
}
"#,
    );
    if mode == "concurrent" {
        let depth = count.ilog10() as usize;
        for level in 1..=depth {
            let child = if level == 1 {
                "timer(2)".to_owned()
            } else {
                format!("fanout_{}()", level - 1)
            };
            source.push_str(&format!(
                "async fn fanout_{level}() -> Int {{\n taskgroup {{\n"
            ));
            for index in 0..10 {
                source.push_str(&format!("  async const child_{index} = {child}\n"));
            }
            source.push_str(" }\n return 1\n}\n");
        }
        let root = if depth == 0 {
            "timer(2)"
        } else {
            "fanout_root()"
        };
        if depth > 0 {
            source.push_str(&format!(
                "async fn fanout_root() -> Int {{ return await fanout_{depth}() }}\n"
            ));
        }
        source.push_str(&format!(
            "fn main() {{\n taskgroup {{\n  async const root = {root}\n  print(await root)\n }}\n print(unsafe {{ fixture_tokio_scale_report("
        ));
    } else {
        source.push_str("async fn sequential(count: copy Int) -> Int {\n var done = 0\n while done < count {\n  const value = await timer(2)\n  done = done + 1\n }\n return done\n}\nfn main() {\n taskgroup { print(await sequential(");
        source.push_str(&count.to_string());
        source.push_str(")) }\n print(unsafe { fixture_tokio_scale_report(");
    }
    source.push_str(&count.to_string());
    source.push_str(") })\n}\n");
    source
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("scale consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("scale consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("scale consumer lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("scale consumer emits")
}

fn assert_success(output: &Output, count: usize) {
    assert!(
        output.status.success(),
        "scale consumer failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains(&format!("\"operations\":{count}")));
    assert!(output.stderr.is_empty());
}
