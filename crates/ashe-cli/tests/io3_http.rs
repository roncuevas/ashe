#[path = "io3_http/cases.rs"]
mod cases;
mod common;
#[path = "io3_http/tls.rs"]
mod tls;
pub(crate) use tls::{generate_tls_fixtures, local_tls_server};

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Output};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const HTTP_FIXTURE: &str = include_str!("fixtures/tokio_http.c");

fn compile_cancellation_consumer() -> String {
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
    compile_ashe(source)
}

fn compile_sequential_consumer() -> String {
    let source = r#"
foreign "C" from "fixture" {
    fn ashe_http_get(id: Int) -> Int
    fn ashe_http_result_code(id: Int) -> Int
    fn ashe_http_status(id: Int) -> Int
    fn ashe_http_body_matches(id: Int) -> Int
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
        async const first = fetch(1)
        print(await first)
        async const second = fetch(2)
        print(await second)
    }
    print(unsafe { ashe_http_result_code(1) })
    print(unsafe { ashe_http_status(1) })
    print(unsafe { ashe_http_body_matches(1) })
    print(unsafe { ashe_http_result_code(2) })
    print(unsafe { ashe_http_status(2) })
    print(unsafe { ashe_http_body_matches(2) })
    print(unsafe { ashe_http_poll_count() })
    print(unsafe { ashe_http_wrong_thread_count() })
    print(unsafe { ashe_http_release_handles() })
}
"#;
    compile_ashe(source)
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

fn local_raw_response_server(requests: usize, response: Vec<u8>) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind deterministic loopback server");
    listener
        .set_nonblocking(true)
        .expect("set deterministic server accept mode");
    let address = listener.local_addr().expect("read loopback server address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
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
            let _ = stream.write_all(&response);
        }
    });
    (format!("http://{address}/response"), server)
}

struct LocalBenchmarkServer {
    stop: std::sync::mpsc::Sender<()>,
    join: JoinHandle<usize>,
}

impl LocalBenchmarkServer {
    fn stop(self) -> usize {
        let _ = self.stop.send(());
        self.join.join().expect("stop local benchmark HTTP server")
    }
}

fn local_benchmark_server() -> (String, LocalBenchmarkServer) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind HTTP benchmark server");
    listener
        .set_nonblocking(true)
        .expect("set HTTP benchmark server nonblocking");
    let address = listener
        .local_addr()
        .expect("read HTTP benchmark server address");
    let (stop, stopped) = std::sync::mpsc::channel();
    let join = thread::spawn(move || {
        let mut requests = 0usize;
        while stopped.try_recv().is_err() {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream
                        .set_nonblocking(false)
                        .expect("set accepted HTTP benchmark stream blocking");
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .expect("set HTTP benchmark request timeout");
                    let mut reader = BufReader::new(stream);
                    let mut line = String::new();
                    reader
                        .read_line(&mut line)
                        .expect("read HTTP benchmark request line");
                    assert!(line.starts_with("GET "), "benchmark sends GET: {line:?}");
                    loop {
                        line.clear();
                        reader
                            .read_line(&mut line)
                            .expect("read HTTP benchmark header line");
                        if line == "\r\n" {
                            break;
                        }
                        assert!(!line.is_empty(), "HTTP request ended before headers");
                    }
                    reader
                        .get_mut()
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nashe-http-ok",
                        )
                        .expect("write HTTP benchmark response");
                    requests += 1;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("accept HTTP benchmark request: {error}"),
            }
        }
        requests
    });
    (
        format!("http://{address}/response"),
        LocalBenchmarkServer { stop, join },
    )
}

fn local_keep_alive_server() -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind keep-alive HTTP server");
    let address = listener
        .local_addr()
        .expect("read keep-alive server address");
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (stream, _) = listener.accept().expect("accept pooled HTTP connection");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("set keep-alive read timeout");
            let mut reader = BufReader::new(stream);
            for _ in 0..2 {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read HTTP request line");
                assert!(
                    line.starts_with("GET "),
                    "expected HTTP GET line, got {line:?}"
                );
                loop {
                    line.clear();
                    reader
                        .read_line(&mut line)
                        .expect("read HTTP request header");
                    if line == "\r\n" {
                        break;
                    }
                    assert!(
                        !line.is_empty(),
                        "connection closed before request headers ended"
                    );
                }
                reader
                    .get_mut()
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: keep-alive\r\n\r\nashe-http-ok",
                    )
                    .expect("write keep-alive response");
            }
        }
    });
    (format!("http://{address}/pooled"), server)
}

fn local_bad_tls_server(requests: usize) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind failed TLS server");
    listener
        .set_nonblocking(true)
        .expect("set failed TLS server nonblocking");
    let address = listener
        .local_addr()
        .expect("read failed TLS server address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
        for _ in 0..requests {
            let mut stream = accept_before(&listener, deadline);
            let mut hello = [0u8; 64];
            let _ = stream.read(&mut hello);
            let _ = stream.write_all(b"not a TLS handshake");
        }
    });
    (format!("http://{address}"), server)
}

fn local_stalled_tls_server(requests: usize) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stalled TLS server");
    listener
        .set_nonblocking(true)
        .expect("set stalled TLS server nonblocking");
    let address = listener
        .local_addr()
        .expect("read stalled TLS server address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
        for _ in 0..requests {
            let mut stream = accept_before(&listener, deadline);
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("set stalled TLS read timeout");
            let mut hello = [0u8; 1024];
            let _ = stream.read(&mut hello);
            thread::sleep(Duration::from_millis(500));
        }
    });
    (format!("http://{address}"), server)
}

fn local_delayed_response_server(
    requests: usize,
    delay_before_headers: bool,
    first_body: Vec<u8>,
    final_body: Vec<u8>,
    delay: Duration,
) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind deterministic loopback server");
    listener
        .set_nonblocking(true)
        .expect("set deterministic server accept mode");
    let address = listener.local_addr().expect("read loopback server address");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
        for _ in 0..requests {
            let mut stream = accept_before(&listener, deadline);
            stream
                .set_nonblocking(false)
                .expect("set accepted request stream to blocking mode");
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).expect("read request headers");
            if delay_before_headers {
                thread::sleep(delay);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nashe-http-ok");
            } else {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    first_body.len() + final_body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&first_body);
                thread::sleep(delay);
                let _ = stream.write_all(&final_body);
            }
        }
    });
    (format!("http://{address}/delayed"), server)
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
    fixture_with_buffer(url, limit, 128)
}

fn fixture_with_buffer(url: &str, limit: usize, buffer: usize) -> String {
    HTTP_FIXTURE
        .replace("__HTTP_URL__", url)
        .replace("__HTTP_LIMIT__", &limit.to_string())
        .replace("__HTTP_BUFFER__", &buffer.to_string())
}

fn compile_consumer(requests: usize, report_metrics: bool) -> String {
    compile_ashe(&consumer_source(requests, report_metrics))
}

fn consumer_source(requests: usize, report_metrics: bool) -> String {
    let mut source = String::from(
        "foreign \"C\" from \"fixture\" {\n\
         fn ashe_http_get(id: Int) -> Int\n\
         fn ashe_http_result_code(id: Int) -> Int\n\
         fn ashe_http_status(id: Int) -> Int\n\
         fn ashe_http_body_matches(id: Int) -> Int\n\
         fn ashe_http_poll_count() -> Int\n\
         fn ashe_http_elapsed_us() -> Int\n\
         fn ashe_http_cpu_us() -> Int\n\
         fn ashe_http_max_rss_kib() -> Int\n\
         fn ashe_http_provider_metric(index: Int) -> Int\n\
         fn ashe_http_runtime_metric(index: Int) -> Int\n\
         fn ashe_http_wake_to_resume_ns(id: Int) -> Int\n\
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
        source.push_str("print(unsafe { ashe_http_elapsed_us() })\nprint(unsafe { ashe_http_cpu_us() })\nprint(unsafe { ashe_http_max_rss_kib() })\n");
        for metric in 0..16 {
            source.push_str(&format!(
                "print(unsafe {{ ashe_http_provider_metric({metric}) }})\n"
            ));
        }
        for metric in 0..30 {
            source.push_str(&format!(
                "print(unsafe {{ ashe_http_runtime_metric({metric}) }})\n"
            ));
        }
        for id in 1..=requests {
            source.push_str(&format!(
                "print(unsafe {{ ashe_http_wake_to_resume_ns({id}) }})\n"
            ));
        }
        source.push('}');
    }
    source
}

fn validate_benchmark_output(
    output: &Output,
    compiled_tasks: usize,
    active: usize,
) -> serde_json::Value {
    let admitted = active.min(32);
    assert!(
        output.status.success(),
        "benchmark consumer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "benchmark consumer wrote stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout.clone()).expect("benchmark output is UTF-8");
    let values = stdout
        .lines()
        .map(|line| {
            line.parse::<i64>()
                .expect("benchmark output line is an integer")
        })
        .collect::<Vec<_>>();
    let expected_lines = 1 + compiled_tasks * 3 + 3 + 3 + 16 + 30 + compiled_tasks;
    assert_eq!(
        values.len(),
        expected_lines,
        "unexpected benchmark output shape"
    );
    assert_eq!(
        values[0],
        (compiled_tasks * (compiled_tasks + 1) / 2) as i64
    );

    let mut successful = 0usize;
    let mut rejected = 0usize;
    for id in 1..=compiled_tasks {
        let result = values[1 + (id - 1) * 3];
        let status = values[2 + (id - 1) * 3];
        let matches = values[3 + (id - 1) * 3];
        if id <= admitted {
            assert_eq!((result, status, matches), (0, 200, 1));
            successful += 1;
        } else {
            assert_eq!((result, status, matches), (-2, 0, 0));
            rejected += 1;
        }
    }
    let summary_start = 1 + compiled_tasks * 3;
    let owner_polls = values[summary_start];
    assert!(
        owner_polls == (active + admitted) as i64,
        "unexpected owner poll count for {admitted} admitted requests: {owner_polls}"
    );
    assert_eq!(values[summary_start + 1], 0, "owner-thread violations");
    assert_eq!(values[summary_start + 2], active as i64, "released handles");
    let metric_start = summary_start + 6;
    let provider_metrics = &values[metric_start..metric_start + 16];
    assert_eq!(provider_metrics[0], 0, "provider operations remaining");
    assert_eq!(provider_metrics[7], 0, "provider work queue remaining");
    assert_eq!(provider_metrics[8], 0, "provider control queue remaining");
    assert_eq!(provider_metrics[14], 0, "provider bytes remaining");
    let runtime_metric_start = metric_start + 16;
    let runtime_metrics = &values[runtime_metric_start..runtime_metric_start + 30];
    assert_eq!(runtime_metrics[15], 1, "runtime creations");
    assert_eq!(runtime_metrics[16], 0, "runtimes remaining");
    assert_eq!(runtime_metrics[17], 1, "driver threads created");
    assert_eq!(runtime_metrics[18], 0, "driver threads remaining");
    assert_eq!(runtime_metrics[27], 0, "resume starts remaining");
    assert_eq!(runtime_metrics[28], 0, "opaque handles remaining");
    assert_eq!(runtime_metrics[29], admitted as i64, "wake latency samples");
    let latency_start = runtime_metric_start + 30;
    let wake_to_resume_ns = &values[latency_start..];
    assert!(
        wake_to_resume_ns[..admitted]
            .iter()
            .all(|latency| *latency > 0)
    );
    assert!(
        wake_to_resume_ns[admitted..]
            .iter()
            .all(|latency| *latency == 0)
    );
    serde_json::json!({
        "compiled_tasks": compiled_tasks,
        "requested_requests": active,
        "admitted_requests": admitted,
        "successful": successful,
        "rejected": rejected,
        "owner_polls": owner_polls,
        "owner_polls_per_admitted_request": owner_polls as f64 / admitted.max(1) as f64,
        "wrong_thread_callbacks": values[summary_start + 1],
        "released_handles": values[summary_start + 2],
        "wall_us": values[summary_start + 3],
        "cpu_us": values[summary_start + 4],
        "peak_rss_kib": values[summary_start + 5],
        "provider_metrics": provider_metrics,
        "runtime_metrics": runtime_metrics,
        "wake_to_resume_ns": wake_to_resume_ns,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn git_head() -> String {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("read benchmark source identity");
    assert!(output.status.success(), "git rev-parse failed");
    String::from_utf8(output.stdout)
        .expect("git hash is UTF-8")
        .trim()
        .to_owned()
}

fn git_dirty() -> bool {
    let output = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .expect("read benchmark working-tree state");
    assert!(output.status.success(), "git status failed");
    !output.stdout.is_empty()
}

fn command_version(program: &str, argument: &str) -> Option<String> {
    let output = Command::new(program).arg(argument).output().ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    })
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
    fn ashe_http_provider_live_bytes() -> Int
    fn ashe_http_provider_max_bytes() -> Int
    fn ashe_http_wake_to_resume_seen(id: Int) -> Int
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
    print(unsafe { ashe_http_provider_live_bytes() })
    print(unsafe { ashe_http_provider_max_bytes() })
    print(unsafe { ashe_http_wake_to_resume_seen(1) })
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

#[derive(Default)]
struct CompileStages {
    source_generation_us: u64,
    lexer_us: u64,
    parse_us: u64,
    semantics_us: u64,
    lower_us: u64,
    llvm_emit_us: u64,
    source_bytes: usize,
    llvm_bytes: usize,
    llvm_functions: usize,
    llvm_blocks: usize,
    coroutine_ids: usize,
    coroutine_begins: usize,
}

fn compile_consumer_profiled(requests: usize, report_metrics: bool) -> (String, CompileStages) {
    let mut stages = CompileStages::default();
    let started = Instant::now();
    let source = consumer_source(requests, report_metrics);
    stages.source_generation_us = started.elapsed().as_micros() as u64;
    stages.source_bytes = source.len();

    let started = Instant::now();
    let _tokens = ashe_lexer::lex(&source).expect("HTTP fixture lexes");
    stages.lexer_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    let ast = ashe_parser::parse(&source).expect("HTTP fixture parses");
    stages.parse_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    let analysis = ashe_semantics::analyze(&source, &ast).expect("HTTP fixture checks");
    stages.semantics_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    let program = ashe_ir::lower(&ast, &analysis).expect("HTTP fixture lowers");
    stages.lower_us = started.elapsed().as_micros() as u64;

    let started = Instant::now();
    let llvm = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("HTTP fixture emits LLVM");
    stages.llvm_emit_us = started.elapsed().as_micros() as u64;
    stages.llvm_bytes = llvm.len();
    stages.llvm_functions = llvm
        .lines()
        .filter(|line| line.starts_with("define "))
        .count();
    stages.llvm_blocks = llvm
        .lines()
        .filter(|line| line.trim_end().ends_with(':'))
        .count();
    stages.coroutine_ids = llvm.matches("@llvm.coro.id").count();
    stages.coroutine_begins = llvm.matches("@llvm.coro.begin").count();
    (llvm, stages)
}
