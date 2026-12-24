mod common;

use std::process::Output;

const FIXTURE: &str = include_str!("fixtures/tokio_scale.c");

#[test]
#[ignore = "run with ASHE_IO2_BENCH_INSTRUMENT=1 and --ignored for end-to-end scale data"]
fn emits_real_ashe_tokio_scale_samples() {
    assert!(matches!(
        std::env::var("ASHE_IO2_BENCH_INSTRUMENT").as_deref(),
        Ok("0") | Ok("1")
    ));
    let requested_runs = std::env::var("ASHE_IO2_SCALE_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(5usize);
    let timer_delay_ms = std::env::var("ASHE_IO2_SCALE_TIMER_DELAY_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2u64);
    let sizes = [1usize, 10, 100, 250, 500, 1_000, 2_000, 5_000, 10_000];
    let selected = std::env::var("ASHE_IO2_SCALE_ONLY").ok();
    let mut records = String::new();
    let mut workloads = Vec::new();
    for mode in ["concurrent", "sequential"] {
        for count in sizes {
            if selected
                .as_deref()
                .is_some_and(|value| value != format!("{mode}:{count}"))
            {
                continue;
            }
            let source = ashe_source(count, mode, timer_delay_ms);
            let ashe_compile_started = std::time::Instant::now();
            let llvm = compile_ashe(&source);
            let ashe_compile_ns = ashe_compile_started.elapsed().as_nanos();
            let runs = if std::env::var_os("ASHE_IO2_SCALE_RUNS").is_some() {
                requested_runs
            } else if count >= 5_000 {
                3
            } else {
                requested_runs
            };
            let consumer = common::build_real_bridge_consumer(&llvm, FIXTURE, "-O2");
            workloads.push((mode, count, ashe_compile_ns, runs, consumer));
        }
    }

    let max_rounds = workloads
        .iter()
        .map(|workload| workload.3)
        .max()
        .unwrap_or(0);
    for round in 0..max_rounds {
        let mut order = (0..workloads.len()).collect::<Vec<_>>();
        if round % 2 == 1 {
            order.reverse();
        }
        for workload_index in order {
            let (mode, count, ashe_compile_ns, runs, consumer) = &workloads[workload_index];
            if round >= *runs {
                continue;
            }
            let (run_time, output) = consumer.run();
            let report = assert_success(&output, *count, mode);
            records.push_str(&format!(
                    "{{\"mode\":\"{mode}\",\"operations\":{count},\"round\":{round},\"sample\":{round},\"ashe_compile_emit_ns\":{ashe_compile_ns},\"compile_link_ns\":{},\"archive_bytes\":{},\"archive_sha256\":\"{}\",\"consumer_bytes\":{},\"consumer_sha256\":\"{}\",\"process_run_ns\":{},\"consumer_report\":{report}}}\n",
                    consumer.compile_time.as_nanos(),
                    consumer.archive_bytes,
                    consumer.archive_sha256,
                    consumer.consumer_bytes,
                    consumer.consumer_sha256,
                    run_time.as_nanos(),
                ));
        }
    }
    if let Some(path) = std::env::var_os("ASHE_IO2_SCALE_OUTPUT") {
        std::fs::write(path, records).expect("write raw end-to-end measurements");
    } else {
        print!("{records}");
    }
}

fn ashe_source(count: usize, mode: &str, timer_delay_ms: u64) -> String {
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
        let mut emitted = std::collections::BTreeSet::new();
        let root = append_fanout(&mut source, count, &mut emitted);
        source.push_str(&format!(
            "fn main() {{\n taskgroup {{\n  async const root = {root}\n  print(await root)\n }}\n print(unsafe {{ fixture_tokio_scale_report("
        ));
    } else {
        source.push_str("async fn sequential(count: copy Int) -> Int {\n var done = 0\n while done < count {\n  const value = await timer(2)\n  done = done + 1\n }\n return done\n}\nfn main() {\n taskgroup { print(await sequential(");
        source.push_str(&count.to_string());
        source.push_str(")) }\n print(unsafe { fixture_tokio_scale_report(");
    }
    source = source.replace("timer(2)", &format!("timer({timer_delay_ms})"));
    source.push_str(&count.to_string());
    source.push_str(") })\n}\n");
    source
}

fn append_fanout(
    source: &mut String,
    count: usize,
    emitted: &mut std::collections::BTreeSet<usize>,
) -> String {
    if count == 1 {
        return "timer(2)".to_owned();
    }
    let name = format!("fanout_{count}");
    if emitted.insert(count) {
        let child_size = if count <= 10 { 1 } else { count.div_ceil(10) };
        let mut children = Vec::new();
        let mut remaining = count;
        while remaining != 0 {
            let child_count = remaining.min(child_size);
            children.push(append_fanout(source, child_count, emitted));
            remaining -= child_count;
        }
        source.push_str(&format!("async fn {name}() -> Int {{\n taskgroup {{\n"));
        for (index, child) in children.iter().enumerate() {
            source.push_str(&format!("  async const child_{index} = {child}\n"));
        }
        source.push_str(" }\n return 1\n}\n");
    }
    format!("{name}()")
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("scale consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("scale consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("scale consumer lowers");
    if std::env::var("ASHE_IO2_ALLOCATION_TRACKING").as_deref() == Ok("0") {
        ashe_codegen_llvm::emit(&program).expect("scale consumer emits")
    } else {
        ashe_codegen_llvm::emit_with_allocation_tracking(&program)
            .expect("scale consumer emits with allocation tracking")
    }
}

fn assert_success(output: &Output, count: usize, mode: &str) -> String {
    assert!(
        output.status.success(),
        "scale consumer failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines();
    let first = if mode == "concurrent" { "1" } else { "count" };
    let expected_first = if first == "count" {
        count.to_string()
    } else {
        first.into()
    };
    assert_eq!(
        lines.next(),
        Some(expected_first.as_str()),
        "unexpected Ashe stdout: {stdout}"
    );
    assert_eq!(
        lines.next(),
        Some(count.to_string().as_str()),
        "unexpected Ashe stdout: {stdout}"
    );
    let report = lines
        .next()
        .expect("fixture prints one metrics report at shutdown");
    assert!(
        lines.next().is_none(),
        "unexpected additional Ashe output: {stdout}"
    );
    let metrics_report: serde_json::Value =
        serde_json::from_str(report).expect("fixture report is JSON");
    assert_eq!(metrics_report["operations"], count as u64, "{report}");
    let provider_metrics = metrics_report["provider_metrics"]
        .as_array()
        .expect("provider metrics are present");
    if metrics_report["bridge_metrics_enabled"].as_bool() == Some(true)
        && provider_metrics.len() == 14
    {
        let metric = |index: usize| {
            provider_metrics[index]
                .as_u64()
                .expect("provider metric is an unsigned integer")
        };
        assert!(
            metric(1) <= metric(9),
            "active operations exceeded admission capacity: {report}"
        );
        assert!(
            metric(4) <= metric(10),
            "work queue exceeded its capacity: {report}"
        );
        assert!(
            metric(5) <= metric(11),
            "control queue exceeded its capacity: {report}"
        );
        assert_eq!(
            metric(2) + metric(3),
            count as u64,
            "provider admission accounting did not balance: {report}"
        );
        assert_eq!(metric(6), 0, "provider control send was rejected: {report}");
        assert_eq!(metric(7), 0, "work queue remained pending: {report}");
        assert_eq!(metric(8), 0, "control queue remained pending: {report}");
        assert_eq!(metric(0), 0, "operation permits remained pending: {report}");
    }
    assert_eq!(
        metrics_report["completed"].as_u64().unwrap()
            + metrics_report["admission_rejected"].as_u64().unwrap(),
        count as u64,
        "{report}"
    );
    assert_eq!(
        metrics_report["polls"],
        metrics_report["completed"].as_u64().unwrap() * 2
            + metrics_report["admission_rejected"].as_u64().unwrap(),
        "consumer polled outside initial registration and one readiness wake: {report}"
    );
    assert_eq!(metrics_report["handles_released"], count as u64, "{report}");
    assert_eq!(metrics_report["wrong_thread_resumes"], 0, "{report}");
    if std::env::var("ASHE_IO2_DIAGNOSTICS").as_deref() == Ok("1") {
        let metrics = report
            .split_once("\"runtime_metrics\":[")
            .and_then(|(_, values)| values.split_once(']'))
            .map(|(values, _)| {
                values
                    .split(',')
                    .map(|value| value.parse::<u64>().expect("numeric runtime metric"))
                    .collect::<Vec<_>>()
            })
            .expect("consumer reports runtime diagnostics");
        assert_eq!(metrics[6], 0, "sink event lookup scanned runtime groups");
        assert_eq!(metrics[7], 0, "sink event lookup scanned operation slots");
        assert_eq!(metrics[5], 0, "frame lookup fell back to a slot scan");
        assert_eq!(
            metrics[17], 0,
            "resume timing instrumentation dropped samples"
        );
        assert!(
            metrics[16] <= count as u64 * 16,
            "operation hash index probe count exceeded the scale bound: {}",
            metrics[16]
        );
        assert!(
            metrics[18] >= count as u64,
            "frame lookups were not instrumented"
        );
    }
    report.to_owned()
}
