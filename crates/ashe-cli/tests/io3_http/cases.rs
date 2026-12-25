use super::common::{
    assert_ffi_sanitized_execution_with_real_bridge,
    assert_ffi_sanitized_execution_with_real_bridge_and_env, build_real_bridge_consumer_staged,
};
use super::*;
use std::collections::BTreeMap;
use std::path::Path;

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
fn sequential_gets_reuse_the_http_client_connection() {
    let (url, server) = local_keep_alive_server();
    let fixture = fixture(&url, 64);
    let llvm = compile_sequential_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm,
        &fixture,
        "1\n2\n0\n200\n1\n0\n200\n1\n4\n0\n2\n",
    );
    server
        .join()
        .expect("local keep-alive HTTP server completed");
}

#[test]
fn standard_statuses_and_empty_bodies_are_preserved() {
    for (status, reason, body, matches) in [
        (200, "OK", "ashe-http-ok", 1),
        (204, "No Content", "", 0),
        (400, "Bad Request", "ashe-http-ok", 1),
        (404, "Not Found", "ashe-http-ok", 1),
        (500, "Internal Server Error", "ashe-http-ok", 1),
        (200, "OK", "", 0),
    ] {
        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (url, server) = local_raw_response_server(2, response.into_bytes());
        let fixture = fixture(&url, 64);
        let llvm = compile_consumer(1, false);
        assert_ffi_sanitized_execution_with_real_bridge(
            &llvm,
            &fixture,
            &format!("1\n0\n{status}\n{matches}\n2\n0\n1\n"),
        );
        server.join().expect("local status server completed");
    }
}

#[test]
fn incomplete_response_is_reported_as_transport_failure() {
    let response = b"HTTP/1.1 200 OK\r\nContent-Length: 32\r\nConnection: close\r\n\r\nshort";
    let (url, server) = local_raw_response_server(2, response.to_vec());
    let fixture = fixture(&url, 64);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n2\n200\n0\n2\n0\n1\n");
    server
        .join()
        .expect("local incomplete-response server completed");
}

#[test]
fn refused_connection_is_reported_as_transport_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("reserve loopback address");
    let address = listener
        .local_addr()
        .expect("read reserved loopback address");
    drop(listener);
    let fixture = fixture(&format!("http://{address}/refused"), 64);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n2\n0\n0\n2\n0\n1\n");
}

#[test]
fn redirect_is_returned_without_following_location() {
    let response = b"HTTP/1.1 302 Found\r\nLocation: /target\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (url, server) = local_raw_response_server(2, response.to_vec());
    let fixture = fixture(&url, 64);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n0\n302\n0\n2\n0\n1\n");
    server.join().expect("local redirect server completed");
}

#[test]
fn chunked_response_without_content_length_is_read_within_limit() {
    let response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\nc\r\nashe-http-ok\r\n0\r\n\r\n";
    let (url, server) = local_raw_response_server(2, response.to_vec());
    let fixture = fixture(&url, 64);
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "1\n0\n200\n1\n2\n0\n1\n");
    server
        .join()
        .expect("local chunked response server completed");
}

#[test]
#[ignore = "diagnostic timeout coverage; requires ASHE_IO2_BENCH_INSTRUMENT=1 and a short diagnostic timeout"]
fn response_header_and_body_timeouts_are_transport_errors() {
    assert_eq!(
        std::env::var("ASHE_IO3_DIAGNOSTIC_HTTP_TIMEOUT_MS").as_deref(),
        Ok("100"),
        "run with ASHE_IO3_DIAGNOSTIC_HTTP_TIMEOUT_MS=100"
    );
    for (header, first_body, final_body) in [
        (
            true,
            "",
            "HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nashe-http-ok",
        ),
        (false, "ashe-", "http-ok"),
    ] {
        let (url, server) = local_delayed_response_server(
            2,
            header,
            first_body.as_bytes().to_vec(),
            final_body.as_bytes().to_vec(),
            Duration::from_millis(500),
        );
        let fixture = fixture(&url, 64);
        let llvm = compile_consumer(1, false);
        let status = if header { 0 } else { 200 };
        assert_ffi_sanitized_execution_with_real_bridge(
            &llvm,
            &fixture,
            &format!("1\n2\n{status}\n0\n2\n0\n1\n"),
        );
        server.join().expect("local timeout server completed");
    }
}

#[test]
#[ignore = "diagnostic TLS coverage; requires ASHE_IO3_TEST_TLS=1, ASHE_IO2_BENCH_INSTRUMENT=1 and openssl"]
fn tls_test_ca_is_accepted_and_certificate_failures_are_rejected() {
    assert_eq!(std::env::var("ASHE_IO3_TEST_TLS").as_deref(), Ok("1"));
    let certificates = generate_tls_fixtures();
    let ca_path = certificates.trusted_ca.to_str().expect("CA path is UTF-8");
    for (certificate, key, host, expected) in [
        (
            &certificates.loopback_cert,
            &certificates.loopback_key,
            "127.0.0.1",
            "1\n0\n200\n0\n2\n0\n1\n",
        ),
        (
            &certificates.untrusted_cert,
            &certificates.untrusted_key,
            "127.0.0.1",
            "1\n2\n0\n0\n2\n0\n1\n",
        ),
        (
            &certificates.wrong_host_cert,
            &certificates.wrong_host_key,
            "127.0.0.1",
            "1\n2\n0\n0\n2\n0\n1\n",
        ),
        (
            &certificates.expired_cert,
            &certificates.expired_key,
            "127.0.0.1",
            "1\n2\n0\n0\n2\n0\n1\n",
        ),
    ] {
        let mut server = local_tls_server(certificate, key);
        let fixture =
            fixture_with_buffer(&format!("https://{}:{}/", host, server.port()), 8192, 8192);
        let llvm = compile_consumer(1, false);
        assert_ffi_sanitized_execution_with_real_bridge_and_env(
            &llvm,
            &fixture,
            expected,
            &[("ASHE_IO3_TEST_TLS_CA_PATH", ca_path)],
        );
        server.stop();
    }

    let (url, server) = local_bad_tls_server(2);
    let consumer_fixture = fixture(
        &format!("https://{}/", url.trim_start_matches("http://")),
        64,
    );
    let llvm = compile_consumer(1, false);
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm,
        &consumer_fixture,
        "1\n2\n0\n0\n2\n0\n1\n",
    );
    server
        .join()
        .expect("local failed-handshake server completed");

    let (url, server) = local_stalled_tls_server(2);
    let consumer_fixture = fixture(
        &format!("https://{}/", url.trim_start_matches("http://")),
        64,
    );
    let llvm = compile_cancellation_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &consumer_fixture, "cancelled\n2\n");
    server
        .join()
        .expect("local stalled-handshake server completed");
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
    let expected_bytes = url.len() + 64;
    assert_ffi_sanitized_execution_with_real_bridge(
        &llvm,
        &fixture,
        &format!("1\n0\n200\n1\n0\n1\n2\n0\n1\n0\n{expected_bytes}\n1\n"),
    );
    server.join().expect("local HTTP metric server completed");
}

#[test]
fn runtime_http_admission_sheds_excess_work_without_losing_progress() {
    let (url, server) = local_benchmark_server();
    let fixture = fixture(&url, 64);
    let llvm = compile_overload_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "820\n320800\n72\n0\n40\n");
    assert!(
        server.stop() <= 64,
        "two profiles can start at most 64 requests"
    );
}

#[test]
fn response_byte_budget_limits_admission_before_body_allocation() {
    let (url, server) = local_server(32, 200, 50);
    let fixture = fixture(&url, 1_048_000);
    let llvm = compile_overload_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "820\n162400\n56\n0\n40\n");
    server
        .join()
        .expect("local response-budget server completed");
}

#[test]
#[ignore = "manual diagnostic benchmark; run explicitly to collect HTTP link and runtime samples"]
fn benchmark_http_get_size_link_latency_and_cpu() {
    const COMPILE_SAMPLES: usize = 3;
    const RUNTIME_SAMPLES: usize = 40;
    let counts = [1usize, 2, 4, 8, 16, 32, 64];
    assert_eq!(
        std::env::var("ASHE_IO2_BENCH_INSTRUMENT").as_deref(),
        Ok("1")
    );
    let (url, server) = local_benchmark_server();
    let mut expected_network_requests = 0usize;
    let fixture_started = Instant::now();
    let c_fixture = fixture(&url, 64);
    let fixture_generation_us = fixture_started.elapsed().as_micros() as u64;
    let mut compile_samples: BTreeMap<usize, Vec<serde_json::Value>> = BTreeMap::new();
    let mut build_samples: BTreeMap<usize, Vec<serde_json::Value>> = BTreeMap::new();
    for round in 0..COMPILE_SAMPLES {
        let order = if round % 2 == 0 {
            counts.to_vec()
        } else {
            counts.iter().copied().rev().collect()
        };
        for tasks in order {
            let (llvm, phases) = compile_consumer_profiled(tasks, true);
            let (consumer, build) = build_real_bridge_consumer_staged(&llvm, &c_fixture);
            let active = tasks.to_string();
            let (process_time, output) =
                consumer.run_with_env(&[("ASHE_IO3_ACTIVE_REQUESTS", &active)]);
            let observations = validate_benchmark_output(&output, tasks, tasks);
            expected_network_requests += observations["successful"].as_u64().unwrap() as usize;
            compile_samples
                .entry(tasks)
                .or_default()
                .push(serde_json::json!({
                    "source_generation_us": phases.source_generation_us,
                    "lexer_us_non_additive": phases.lexer_us,
                    "parse_us_includes_internal_lexer": phases.parse_us,
                    "semantics_us": phases.semantics_us,
                    "lower_us_including_specialization": phases.lower_us,
                    "llvm_emit_us": phases.llvm_emit_us,
                    "source_bytes": phases.source_bytes,
                    "source_sha256": sha256_hex(consumer_source(tasks, true).as_bytes()),
                    "llvm_bytes": phases.llvm_bytes,
                    "llvm_sha256": sha256_hex(llvm.as_bytes()),
                    "llvm_functions": phases.llvm_functions,
                    "llvm_blocks": phases.llvm_blocks,
                    "coroutine_ids": phases.coroutine_ids,
                    "coroutine_begins": phases.coroutine_begins,
                    "process_wall_us": process_time.as_micros() as u64,
                    "archive_bytes": consumer.archive_bytes,
                    "archive_sha256": consumer.archive_sha256,
                    "consumer_bytes": consumer.consumer_bytes,
                    "consumer_sha256": consumer.consumer_sha256,
                    "observations": observations,
                }));
            build_samples
                .entry(tasks)
                .or_default()
                .push(serde_json::json!({
                    "archive_stage_us": build.archive_stage_us,
                    "llvm_opt_and_coroutine_lowering_us": build.llvm_opt_coro_us,
                    "native_codegen_us": build.native_codegen_us,
                    "c_compile_us": build.c_compile_us,
                    "link_us": build.link_us,
                }));
        }
    }

    let (runtime_llvm, runtime_phases) = compile_consumer_profiled(64, true);
    let (runtime_consumer, runtime_build) =
        build_real_bridge_consumer_staged(&runtime_llvm, &c_fixture);
    let mut runtime_samples: BTreeMap<usize, Vec<serde_json::Value>> = BTreeMap::new();
    for round in 0..RUNTIME_SAMPLES {
        let order = if round % 2 == 0 {
            counts.to_vec()
        } else {
            counts.iter().copied().rev().collect()
        };
        for requested in order {
            let active = requested.to_string();
            let (process_time, output) =
                runtime_consumer.run_with_env(&[("ASHE_IO3_ACTIVE_REQUESTS", &active)]);
            let observations = validate_benchmark_output(&output, 64, requested);
            expected_network_requests += observations["successful"].as_u64().unwrap() as usize;
            runtime_samples
                .entry(requested)
                .or_default()
                .push(serde_json::json!({
                    "process_wall_us": process_time.as_micros() as u64,
                    "observations": observations,
                }));
        }
    }

    let server_requests_served = server.stop();
    assert_eq!(server_requests_served, expected_network_requests);
    let report = serde_json::json!({
        "benchmark": "io3-b1-http-provider-hardening",
        "commit": git_head(),
        "working_tree_dirty": git_dirty(),
        "host": {"os": std::env::consts::OS, "arch": std::env::consts::ARCH},
        "toolchain": {"rustc": command_version("rustc", "--version"), "clang": command_version("clang", "--version")},
        "http_fixture_sha256": sha256_hex(HTTP_FIXTURE.as_bytes()),
        "c_fixture_sha256": sha256_hex(c_fixture.as_bytes()),
        "fixture_generation_us": fixture_generation_us,
        "server_requests_served": server_requests_served,
        "compile_samples_per_size": COMPILE_SAMPLES,
        "runtime_samples_per_size": RUNTIME_SAMPLES,
        "compile_and_link_by_unrolled_source_size": {
            "compile_phase_samples": compile_samples,
            "native_build_phase_samples": build_samples,
        },
        "runtime_concurrency_using_one_64_task_binary": {
            "requested_http_operations": runtime_samples,
            "source_bytes": runtime_phases.source_bytes,
            "llvm_bytes": runtime_phases.llvm_bytes,
            "archive_bytes": runtime_consumer.archive_bytes,
            "archive_sha256": runtime_consumer.archive_sha256,
            "consumer_bytes": runtime_consumer.consumer_bytes,
            "consumer_sha256": runtime_consumer.consumer_sha256,
            "build_stages": {
                "archive_stage_us": runtime_build.archive_stage_us,
                "llvm_opt_and_coroutine_lowering_us": runtime_build.llvm_opt_coro_us,
                "native_codegen_us": runtime_build.native_codegen_us,
                "c_compile_us": runtime_build.c_compile_us,
                "link_us": runtime_build.link_us,
            },
            "provider_http_active_limit": 32,
        },
        "method": {
            "compile_and_runtime_variants_interleaved_ascending_descending_by_round": true,
            "runtime_concurrency_changes_by_environment_in_same_compiled_64_task_binary": true,
            "sample_order_preserved": true,
            "p99_omitted_below_100_samples": true,
            "rss_unit": "KiB; getrusage RUSAGE_SELF ru_maxrss normalized across macOS and Linux",
            "provider_bytes_metric": "logical URL plus response reservation bytes; excludes allocator, pool, sockets, RSS and Ashe-owned bytes",
            "coroutine_transforms": "measured within the Clang LLVM optimization stage",
            "monomorphization": "no generic specialization in this workload; included in timed lowering",
        },
    });
    if let Some(output_path) = std::env::var_os("ASHE_IO3_BENCHMARK_OUTPUT") {
        let output_path = Path::new(&output_path);
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent).expect("create HTTP benchmark result directory");
        }
        std::fs::write(output_path, serde_json::to_vec_pretty(&report).unwrap())
            .expect("write reproducible HTTP benchmark JSON");
    }
    eprintln!("io3-http benchmark report: {report}");
}

#[test]
fn cancellation_during_http_request_releases_the_operation() {
    let (url, server) = local_server(2, 200, 400);
    let fixture = fixture(&url, 64);
    let llvm = compile_cancellation_consumer();
    assert_ffi_sanitized_execution_with_real_bridge(&llvm, &fixture, "cancelled\n2\n");
    server.join().expect("local HTTP server completed");
}
