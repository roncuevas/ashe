mod common;

use common::{assert_ffi_sanitized_execution_with_real_bridge, build_real_bridge_consumer};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const HTTP_FIXTURE: &str = include_str!("fixtures/tokio_http.c");

#[test]
fn reqwest_get_runs_through_real_ashe_runtime_and_cleans_up() {
    let (url, server) = local_server(2, 200, 0);
    let fixture = fixture(&url, 64);
    let llvm = compile_consumer(1, false);
    assert!(llvm.contains("@ashe_http_get"));
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n0\n200\n1\n2\n0\n1\n");
    server.join().expect("local HTTP server completed");
}

#[test]
fn concurrent_gets_are_bounded_and_http_error_status_is_observable() {
    let (url, server) = local_server(8, 404, 0);
    let fixture = fixture(&url, 64);
    let llvm = compile_consumer(4, false);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm,
        &fixture,
        "10\n0\n404\n1\n0\n404\n1\n0\n404\n1\n0\n404\n1\n8\n0\n4\n",
    );
    server.join().expect("local HTTP server completed");
}

#[test]
fn response_limit_is_checked_before_body_growth() {
    let (url, server) = local_server(2, 200, 0);
    let fixture = fixture(&url, 5);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n1\n200\n0\n2\n0\n1\n");
    server.join().expect("local HTTP server completed");
}

#[test]
fn chunked_response_limit_is_checked_while_reading_the_body() {
    let (url, server) = local_chunked_server(2);
    let fixture = fixture(&url, 5);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n1\n200\n0\n2\n0\n1\n");
    server.join().expect("local chunked HTTP server completed");
}

#[test]
fn response_header_count_limit_is_enforced() {
    let (url, server) = local_header_overflow_server();
    let fixture = fixture(&url, 64);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n2\n0\n0\n2\n0\n1\n");
    server.join().expect("local header limit server completed");
}

#[test]
#[ignore = "diagnostic regression; run with ASHE_IO2_BENCH_INSTRUMENT=1"]
fn instrumented_http_provider_live_operation_metrics_balance() {
    assert_eq!(
        std::env::var("ASHE_IO2_BENCH_INSTRUMENT").as_deref(),
        Ok("1"),
        "the embedded bridge must be built with diagnostic metrics"
    );
    let (url, server) = local_server(2, 200, 0);
    let fixture = fixture(&url, 64);
    let llvm = compile_http_metric_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm,
        &fixture,
        "1\n0\n200\n1\n0\n1\n2\n0\n1\n",
    );
    server.join().expect("local HTTP metric server completed");
}

#[test]
fn runtime_http_admission_sheds_excess_work_without_losing_progress() {
    let (url, server) = local_server(64, 200, 50);
    let fixture = fixture(&url, 64);
    let llvm = compile_overload_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "820\n320800\n72\n0\n40\n");
    server.join().expect("local HTTP server completed");
}

#[test]
#[ignore = "manual diagnostic benchmark; run explicitly to collect HTTP link and runtime samples"]
fn benchmark_http_get_size_link_latency_and_cpu() {
    const SAMPLES: usize = 5;
    let request_counts = [1, 10, 32];
    let requests = request_counts.iter().sum::<usize>() * SAMPLES;
    let (url, server) = local_server_with_timeout(requests, 200, 0, Duration::from_secs(300));
    let fixture = fixture(&url, 64);
    for request_count in request_counts {
        let llvm = compile_consumer(request_count, true);
        let mut link_times = Vec::with_capacity(SAMPLES);
        let mut wall_times = Vec::with_capacity(SAMPLES);
        let mut cpu_times = Vec::with_capacity(SAMPLES);
        let mut archive_bytes = None;
        let mut consumer_bytes = None;
        let mut archive_hash = None;
        for _ in 0..SAMPLES {
            let consumer = build_real_bridge_consumer(&llvm, &fixture, "-O2");
            assert!(
                archive_bytes
                    .replace(consumer.archive_bytes)
                    .is_none_or(|value| value == consumer.archive_bytes)
            );
            assert!(
                consumer_bytes
                    .replace(consumer.consumer_bytes)
                    .is_none_or(|value| value == consumer.consumer_bytes)
            );
            assert!(
                archive_hash
                    .replace(consumer.archive_sha256.clone())
                    .is_none_or(|value| value == consumer.archive_sha256)
            );
            link_times.push(consumer.compile_time.as_micros() as u64);
            let (run_time, output) = consumer.run();
            assert!(
                output.status.success(),
                "HTTP benchmark consumer failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stderr.is_empty());
            let values = String::from_utf8(output.stdout).expect("consumer output is UTF-8");
            let lines = values.lines().collect::<Vec<_>>();
            let mut expected = vec![(request_count * (request_count + 1) / 2).to_string()];
            for _ in 0..request_count {
                expected.extend(["0".into(), "200".into(), "1".into()]);
            }
            expected.extend([
                (request_count * 2).to_string(),
                "0".into(),
                request_count.to_string(),
            ]);
            assert_eq!(
                &lines[..expected.len()],
                expected,
                "benchmark sample must contain only successful HTTP responses, two owner polls per request, no wrong-thread callback, and balanced handle release"
            );
            assert_eq!(
                lines.len(),
                expected.len() + 2,
                "wall and CPU metrics follow the exact result record"
            );
            wall_times.push(
                lines[expected.len()]
                    .parse::<u64>()
                    .expect("wall time in microseconds"),
            );
            cpu_times.push(
                lines[expected.len() + 1]
                    .parse::<u64>()
                    .expect("CPU time in microseconds"),
            );
            eprintln!(
                "io3-http sample requests={request_count} link_us={} process_us={} wall_us={} cpu_us={} archive_bytes={} consumer_bytes={} archive_sha256={}",
                consumer.compile_time.as_micros(),
                run_time.as_micros(),
                wall_times.last().unwrap(),
                cpu_times.last().unwrap(),
                consumer.archive_bytes,
                consumer.consumer_bytes,
                consumer.archive_sha256
            );
        }
        eprintln!(
            "io3-http summary requests={request_count} n={SAMPLES} link_p50_us={} wall_p50_us={} cpu_p50_us={} wall_range_us={}-{}",
            median(&mut link_times),
            median(&mut wall_times),
            median(&mut cpu_times),
            wall_times.iter().min().unwrap(),
            wall_times.iter().max().unwrap()
        );
    }
    server
        .join()
        .expect("local HTTP benchmark server completed");
}

#[test]
fn cancellation_during_http_request_releases_the_operation() {
    let (url, server) = local_server(2, 200, 400);
    let fixture = fixture(&url, 64);
    let source = r#"
foreign "C" from "fixture" {
    fn ashe_http_get(id: Int) -> Int
    fn ashe_http_delay() -> Int
    fn ashe_http_release_handles() -> Int
}
enum Failure { case failed }
async fn ready(value: copy Int) -> Int { return value }
async fn fetch() -> Int {
    const id = unsafe { ashe_http_get(1) }
    return await ready(id)
}
async fn pause() -> Int {
    const id = unsafe { ashe_http_delay() }
    return await ready(id)
}
async fn fail() throws Failure -> Int {
    const elapsed = await pause()
    throw Failure.failed()
}
fn main() {
    do {
        taskgroup {
            async const request = fetch()
            async const broken = fail()
        }
    } catch error {
        print("cancelled")
    }
    print(unsafe { ashe_http_release_handles() })
}
"#;
    let llvm = compile_ashe(source);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "cancelled\n2\n");
    server.join().expect("local HTTP server completed");
}

fn local_server(requests: usize, status: u16, delay_ms: u64) -> (String, JoinHandle<()>) {
    local_server_with_timeout(requests, status, delay_ms, Duration::from_secs(60))
}

fn local_server_with_timeout(
    requests: usize,
    status: u16,
    delay_ms: u64,
    accept_timeout: Duration,
) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind deterministic loopback server");
    listener
        .set_nonblocking(true)
        .expect("set deterministic server accept mode");
    let address = listener.local_addr().expect("read loopback address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + accept_timeout;
        for _ in 0..requests {
            let mut stream = accept_before(&listener, deadline);
            stream
                .set_nonblocking(false)
                .expect("set accepted request stream to blocking mode");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("set server read timeout");
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).expect("read request headers");
            if delay_ms > 0 {
                thread::sleep(Duration::from_millis(delay_ms));
            }
            let body = b"ashe-http-ok";
            let reason = if status == 200 { "OK" } else { "Not Found" };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    (format!("http://{address}/response"), server)
}

fn local_header_overflow_server() -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local header limit server");
    listener
        .set_nonblocking(true)
        .expect("set local header listener nonblocking");
    let address = listener
        .local_addr()
        .expect("read local header server address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut response = String::from("HTTP/1.1 200 OK\r\n");
        for header in 0..65 {
            response.push_str(&format!("X-Overflow-{header}: x\r\n"));
        }
        response.push_str("Content-Length: 0\r\nConnection: close\r\n\r\n");
        for _ in 0..2 {
            let mut stream = accept_before(&listener, deadline);
            stream
                .set_nonblocking(false)
                .expect("set local header stream blocking");
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).expect("read local HTTP request");
            stream
                .write_all(response.as_bytes())
                .expect("write oversized HTTP header list");
        }
    });
    (format!("http://{address}/headers"), server)
}

fn local_chunked_server(requests: usize) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback chunked server");
    listener
        .set_nonblocking(true)
        .expect("set chunked server accept mode");
    let address = listener
        .local_addr()
        .expect("read loopback chunked address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
        for _ in 0..requests {
            let mut stream = accept_before(&listener, deadline);
            stream
                .set_nonblocking(false)
                .expect("set accepted chunked stream to blocking mode");
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\nc\r\nashe-http-ok\r\n0\r\n\r\n",
            );
        }
    });
    (format!("http://{address}/chunked"), server)
}

fn accept_before(listener: &TcpListener, deadline: Instant) -> std::net::TcpStream {
    loop {
        match listener.accept() {
            Ok((stream, _)) => return stream,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("accept local HTTP request before deadline: {error}"),
        }
    }
}

fn fixture(url: &str, limit: usize) -> String {
    HTTP_FIXTURE
        .replace("__HTTP_URL__", url)
        .replace("__HTTP_LIMIT__", &limit.to_string())
}

fn compile_consumer(requests: usize, report_metrics: bool) -> String {
    let mut source = String::from(
        "foreign \"C\" from \"fixture\" {\n\
         fn ashe_http_get(id: Int) -> Int\n\
         fn ashe_http_result_code(id: Int) -> Int\n\
         fn ashe_http_status(id: Int) -> Int\n\
         fn ashe_http_body_matches(id: Int) -> Int\n\
         fn ashe_http_poll_count() -> Int\n\
         fn ashe_http_elapsed_us() -> Int\n\
         fn ashe_http_cpu_us() -> Int\n\
         fn ashe_http_wrong_thread_count() -> Int\n\
         fn ashe_http_release_handles() -> Int\n\
         }\n\
         async fn ready(value: copy Int) -> Int { return value }\n\
         async fn fetch(id: copy Int) -> Int {\n\
             const started = unsafe { ashe_http_get(id) }\n\
             return await ready(started)\n\
         }\n\
         fn main() { taskgroup {\n",
    );
    for id in 1..=requests {
        source.push_str(&format!("async const request{id} = fetch({id})\n"));
    }
    source.push_str("print(");
    for id in 1..=requests {
        if id > 1 {
            source.push_str(" + ");
        }
        source.push_str(&format!("await request{id}"));
    }
    source.push_str(" ) }\n");
    for id in 1..=requests {
        source.push_str(&format!(
            "print(unsafe {{ ashe_http_result_code({id}) }})\nprint(unsafe {{ ashe_http_status({id}) }})\nprint(unsafe {{ ashe_http_body_matches({id}) }})\n"
        ));
    }
    source.push_str("print(unsafe { ashe_http_poll_count() })\nprint(unsafe { ashe_http_wrong_thread_count() })\nprint(unsafe { ashe_http_release_handles() })\n}");
    if report_metrics {
        source.pop();
        source.push_str(
            "print(unsafe { ashe_http_elapsed_us() })\nprint(unsafe { ashe_http_cpu_us() })\n}",
        );
    }
    compile_ashe(&source)
}

fn median(samples: &mut [u64]) -> u64 {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

fn compile_overload_consumer() -> String {
    let source = r#"
foreign "C" from "fixture" {
    fn ashe_http_get(id: Int) -> Int
    fn ashe_http_admission_summary() -> Int
    fn ashe_http_poll_count() -> Int
    fn ashe_http_wrong_thread_count() -> Int
    fn ashe_http_release_handles() -> Int
}
async fn ready(value: copy Int) -> Int { return value }
async fn fetch(id: copy Int) -> Int {
    const started = unsafe { ashe_http_get(id) }
    return await ready(started)
}
fn main() {
    taskgroup {
        async const r01 = fetch(1)
        async const r02 = fetch(2)
        async const r03 = fetch(3)
        async const r04 = fetch(4)
        async const r05 = fetch(5)
        async const r06 = fetch(6)
        async const r07 = fetch(7)
        async const r08 = fetch(8)
        async const r09 = fetch(9)
        async const r10 = fetch(10)
        async const r11 = fetch(11)
        async const r12 = fetch(12)
        async const r13 = fetch(13)
        async const r14 = fetch(14)
        async const r15 = fetch(15)
        async const r16 = fetch(16)
        async const r17 = fetch(17)
        async const r18 = fetch(18)
        async const r19 = fetch(19)
        async const r20 = fetch(20)
        async const r21 = fetch(21)
        async const r22 = fetch(22)
        async const r23 = fetch(23)
        async const r24 = fetch(24)
        async const r25 = fetch(25)
        async const r26 = fetch(26)
        async const r27 = fetch(27)
        async const r28 = fetch(28)
        async const r29 = fetch(29)
        async const r30 = fetch(30)
        async const r31 = fetch(31)
        async const r32 = fetch(32)
        async const r33 = fetch(33)
        async const r34 = fetch(34)
        async const r35 = fetch(35)
        async const r36 = fetch(36)
        async const r37 = fetch(37)
        async const r38 = fetch(38)
        async const r39 = fetch(39)
        async const r40 = fetch(40)
        print(await r01 + await r02 + await r03 + await r04 + await r05 + await r06 + await r07 + await r08 + await r09 + await r10 + await r11 + await r12 + await r13 + await r14 + await r15 + await r16 + await r17 + await r18 + await r19 + await r20 + await r21 + await r22 + await r23 + await r24 + await r25 + await r26 + await r27 + await r28 + await r29 + await r30 + await r31 + await r32 + await r33 + await r34 + await r35 + await r36 + await r37 + await r38 + await r39 + await r40)
    }
    print(unsafe { ashe_http_admission_summary() })
    print(unsafe { ashe_http_poll_count() })
    print(unsafe { ashe_http_wrong_thread_count() })
    print(unsafe { ashe_http_release_handles() })
}
"#;
    compile_ashe(source)
}

fn compile_http_metric_consumer() -> String {
    let source = r#"
foreign "C" from "fixture" {
    fn ashe_http_get(id: Int) -> Int
    fn ashe_http_result_code(id: Int) -> Int
    fn ashe_http_status(id: Int) -> Int
    fn ashe_http_body_matches(id: Int) -> Int
    fn ashe_http_poll_count() -> Int
    fn ashe_http_wrong_thread_count() -> Int
    fn ashe_http_provider_live_operations() -> Int
    fn ashe_http_provider_max_operations() -> Int
    fn ashe_http_release_handles() -> Int
}
async fn ready(value: copy Int) -> Int { return value }
async fn fetch() -> Int {
    const id = unsafe { ashe_http_get(1) }
    return await ready(id)
}
fn main() {
    taskgroup { async const request = fetch() print(await request) }
    print(unsafe { ashe_http_result_code(1) })
    print(unsafe { ashe_http_status(1) })
    print(unsafe { ashe_http_body_matches(1) })
    print(unsafe { ashe_http_provider_live_operations() })
    print(unsafe { ashe_http_provider_max_operations() })
    print(unsafe { ashe_http_poll_count() })
    print(unsafe { ashe_http_wrong_thread_count() })
    print(unsafe { ashe_http_release_handles() })
}
"#;
    compile_ashe(source)
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("HTTP Ashe consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("HTTP Ashe consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("HTTP Ashe consumer lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("HTTP Ashe consumer emits")
}
