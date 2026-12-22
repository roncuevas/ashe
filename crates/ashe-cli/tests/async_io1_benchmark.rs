mod common;

use std::process::Command;
use std::time::Instant;

use ashe_codegen_llvm::emit;
use ashe_ir::lower;
use ashe_parser::parse;
use ashe_semantics::analyze;
use sha2::{Digest, Sha256};

const SAMPLE_COUNT: usize = 31;
static NEXT_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const C_FIXTURE: &str = r#"
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <time.h>

typedef struct {
    void *queue;
    uint64_t token;
    uint32_t slot;
    pthread_t thread;
    uint64_t wake_ns;
    uint64_t resume_ns;
    uint64_t polls_before_wake;
    uint64_t polls_at_wake;
} BenchmarkJob;

static BenchmarkJob jobs[31];
static size_t job_count;
static struct timespec wall_start;
static struct timespec cpu_start;

static void cancel_benchmark(void *opaque, uint64_t token) {
    BenchmarkJob *job = opaque;
    AsheIoQueue *queue = job->queue;
    if (pthread_mutex_lock(&queue->mutex) != 0) abort();
    if (pthread_cond_broadcast(&queue->changed) != 0) abort();
    if (pthread_mutex_unlock(&queue->mutex) != 0) abort();
    if (pthread_join(job->thread, NULL) != 0) abort();
    ashe_io_wake_cancelled(job->queue, token);
    ashe_io_retire(job->queue, token);
}

static uint64_t elapsed_ns(struct timespec start, struct timespec end) {
    uint64_t start_ns = (uint64_t)start.tv_sec * UINT64_C(1000000000) +
                        (uint64_t)start.tv_nsec;
    uint64_t end_ns = (uint64_t)end.tv_sec * UINT64_C(1000000000) +
                      (uint64_t)end.tv_nsec;
    return end_ns - start_ns;
}

static uint64_t now_ns(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) abort();
    return (uint64_t)now.tv_sec * UINT64_C(1000000000) + (uint64_t)now.tv_nsec;
}

static BenchmarkJob *job_for(uint64_t token) {
    for (size_t index = 0; index < job_count; ++index) {
        if (jobs[index].token == token) return &jobs[index];
    }
    abort();
}

static void *wake_after_park(void *opaque) {
    BenchmarkJob *job = opaque;
    AsheIoQueue *queue = job->queue;
    if (pthread_mutex_lock(&queue->mutex) != 0) abort();
    while (!queue->slots[job->slot].parked &&
           queue->slots[job->slot].state == ASHE_IO_WAITING) {
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) abort();
    }
    if (queue->slots[job->slot].state == ASHE_IO_CANCEL_REQUESTED) {
        if (pthread_mutex_unlock(&queue->mutex) != 0) abort();
        return NULL;
    }
    job->polls_before_wake = queue->slots[job->slot].poll_count;
    if (pthread_mutex_unlock(&queue->mutex) != 0) abort();

    struct timespec delay = {.tv_sec = 0, .tv_nsec = 2000000};
    while (nanosleep(&delay, &delay) != 0) {}
    job->wake_ns = now_ns();
    if (pthread_mutex_lock(&queue->mutex) != 0) abort();
    job->polls_at_wake = queue->slots[job->slot].poll_count;
    if (pthread_mutex_unlock(&queue->mutex) != 0) abort();
    ashe_io_wake_complete(job->queue, job->token);
    ashe_io_retire(job->queue, job->token);
    return NULL;
}

int64_t bench_start(void) {
    if (clock_gettime(CLOCK_MONOTONIC, &wall_start) != 0 ||
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_start) != 0) abort();
    return 0;
}

int64_t bench_begin(void) {
    if (job_count == 31) abort();
    BenchmarkJob *job = &jobs[job_count++];
    job->queue = ashe_io_current_queue();
    job->token = ashe_io_register_current(cancel_benchmark, job);
    job->slot = (uint32_t)job->token;
    if (pthread_create(&job->thread, NULL, wake_after_park, job) != 0) abort();
    return (int64_t)job->token;
}

int64_t bench_record(int64_t token) {
    BenchmarkJob *job = job_for((uint64_t)token);
    job->resume_ns = now_ns();
    return 0;
}

int64_t bench_report(void) {
    uint64_t latencies[31];
    for (size_t index = 0; index < job_count; ++index) {
        if (pthread_join(jobs[index].thread, NULL) != 0) abort();
        latencies[index] = jobs[index].resume_ns - jobs[index].wake_ns;
        printf("SAMPLE %zu %llu %llu\n", index,
               (unsigned long long)latencies[index],
               (unsigned long long)(jobs[index].polls_at_wake -
                                    jobs[index].polls_before_wake));
    }
    for (size_t index = 0; index < job_count; ++index) {
        for (size_t next = index + 1; next < job_count; ++next) {
            if (latencies[next] < latencies[index]) {
                uint64_t swap = latencies[index];
                latencies[index] = latencies[next];
                latencies[next] = swap;
            }
        }
    }
    struct timespec wall_end, cpu_end;
    struct rusage usage;
    if (clock_gettime(CLOCK_MONOTONIC, &wall_end) != 0 ||
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_end) != 0 ||
        getrusage(RUSAGE_SELF, &usage) != 0) abort();
    printf("SUMMARY %llu %llu %llu %llu %ld\n",
           (unsigned long long)latencies[(job_count - 1) / 2],
           (unsigned long long)latencies[(job_count * 95 / 100)],
           (unsigned long long)elapsed_ns(wall_start, wall_end),
           (unsigned long long)elapsed_ns(cpu_start, cpu_end), usage.ru_maxrss);
    return 1;
}
"#;

#[test]
fn measures_io1_wakeup_and_idle_behavior_in_native_profiles() {
    let rustc_version = Command::new("rustc")
        .arg("--version")
        .output()
        .expect("read Rust toolchain version");
    let clang_version = Command::new("clang")
        .arg("--version")
        .output()
        .expect("read Clang toolchain version");
    println!(
        "IO1 environment os={} arch={} rustc={} clang={}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        String::from_utf8_lossy(&rustc_version.stdout)
            .lines()
            .next()
            .unwrap_or("unknown"),
        String::from_utf8_lossy(&clang_version.stdout)
            .lines()
            .next()
            .unwrap_or("unknown")
    );
    let source = format!(
        r#"
foreign "C" from "fixture" {{
    fn bench_start() -> Int
    fn bench_begin() -> Int
    fn bench_record(token: Int) -> Int
    fn bench_report() -> Int
}}
async fn ready() -> Int {{ return 1 }}
async fn wait_once() {{
    const token = unsafe {{ bench_begin() }}
    const value = await ready()
    const recorded = unsafe {{ bench_record(token) }}
}}
async fn measured() {{
    for sample in 0..<{SAMPLE_COUNT} {{
        await wait_once()
    }}
}}
fn main() {{
    const started = unsafe {{ bench_start() }}
    taskgroup {{
        async const child = measured()
        await child
    }}
    const result = unsafe {{ bench_report() }}
}}
"#
    );
    let ast = parse(&source).expect("benchmark source parses");
    let analysis = analyze(&source, &ast).expect("benchmark source type-checks");
    let program = lower(&ast, &analysis).expect("benchmark source lowers");
    let llvm_ir = emit(&program).expect("benchmark source emits");

    for (profile, optimization) in [("debug", "-O0"), ("release", "-O2")] {
        let (stdout, compile_times_ms, binary_bytes, binary_sha256) =
            compile_and_run(&llvm_ir, optimization, profile);
        let mut latencies = Vec::new();
        let mut poll_deltas = Vec::new();
        let mut summary = None;
        for line in stdout.lines() {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            match fields.as_slice() {
                ["SAMPLE", _, latency, poll_delta] => {
                    latencies.push(latency.parse::<u64>().expect("numeric latency"));
                    poll_deltas.push(poll_delta.parse::<u64>().expect("numeric poll delta"));
                }
                ["SUMMARY", p50, p95, wall, cpu, rss] => {
                    summary = Some((
                        p50.parse::<u64>().unwrap(),
                        p95.parse::<u64>().unwrap(),
                        wall.parse::<u64>().unwrap(),
                        cpu.parse::<u64>().unwrap(),
                        rss.parse::<u64>().unwrap(),
                    ));
                }
                _ => panic!("unexpected benchmark output: {line}"),
            }
        }
        assert_eq!(latencies.len(), SAMPLE_COUNT);
        assert!(
            poll_deltas.iter().all(|delta| *delta == 0),
            "polls while waiting: {poll_deltas:?}"
        );
        let (p50, p95, wall_ns, cpu_ns, peak_rss) = summary.expect("benchmark summary");
        println!(
            "IO1 profile={profile} samples={SAMPLE_COUNT} wake_to_resume_p50_ns={p50} wake_to_resume_p95_ns={p95} latency_samples_ns={latencies:?} polls_while_waiting=0 wall_ns={wall_ns} process_cpu_ns={cpu_ns} peak_rss_native_units={peak_rss} clang_compile_link_samples_ms={compile_times_ms:?} binary_bytes={binary_bytes} binary_sha256={binary_sha256} fixture_c_sha256={} runtime_c_sha256={} fixture_ir_sha256={}",
            sha256(C_FIXTURE.as_bytes()),
            sha256(include_str!("../src/commands/io_runtime.c").as_bytes()),
            sha256(llvm_ir.as_bytes())
        );
    }

    let sync_source = "fn main() { print(42) }";
    let sync_ast = parse(sync_source).expect("synchronous fixture parses");
    let sync_analysis = analyze(sync_source, &sync_ast).expect("synchronous fixture checks");
    let sync_program = lower(&sync_ast, &sync_analysis).expect("synchronous fixture lowers");
    let sync_ir = emit(&sync_program).expect("synchronous fixture emits");
    assert!(!sync_ir.contains("call ptr @ashe_io_queue_create"));
    assert!(!sync_ir.contains("call i1 @ashe_io_prepare_park(ptr"));
    let (sync_output, sync_compile_ms, sync_binary_bytes, sync_sha256) =
        compile_and_run_sync(&sync_ir);
    assert_eq!(sync_output, "42\n");
    println!(
        "IO1 synchronous_profile=release runtime_linked=false output=42 clang_compile_samples_ms={sync_compile_ms:?} binary_bytes={sync_binary_bytes} binary_sha256={sync_sha256} fixture_ir_sha256={}",
        sha256(sync_ir.as_bytes())
    );
}

fn compile_and_run(
    llvm_ir: &str,
    optimization: &str,
    profile: &str,
) -> (String, Vec<u128>, u64, String) {
    let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-io1-bench-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let executable = stem.with_extension(format!("{profile}.{}", std::env::consts::EXE_EXTENSION));
    let runtime = include_str!("../src/commands/io_runtime.c");
    std::fs::write(&llvm_path, llvm_ir).expect("write benchmark IR");
    std::fs::write(
        &c_path,
        format!("{runtime}\n{}\n{C_FIXTURE}", common::IO_BRIDGE_TEST_STUB),
    )
    .expect("write benchmark C fixture");
    let mut compile_times_ms = Vec::new();
    for _ in 0..5 {
        let compile_started = Instant::now();
        let compile = Command::new("clang")
            .arg("-g")
            .arg(optimization)
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-x")
            .arg("c")
            .arg(&c_path)
            .arg("-pthread")
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("run Clang for IO1 benchmark");
        assert!(
            compile.status.success(),
            "Clang: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        compile_times_ms.push(compile_started.elapsed().as_millis());
    }
    let binary_bytes = std::fs::metadata(&executable)
        .expect("stat benchmark executable")
        .len();
    let binary_sha256 = sha256(&std::fs::read(&executable).expect("read benchmark executable"));
    let run = Command::new(&executable)
        .output()
        .expect("run IO1 benchmark");
    assert!(
        run.status.success(),
        "benchmark failed (status {}): stdout={} stderr={}",
        run.status,
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr),
    );
    assert!(run.stderr.is_empty());
    let _ = std::fs::remove_file(llvm_path);
    let _ = std::fs::remove_file(c_path);
    let _ = std::fs::remove_file(executable);
    (
        String::from_utf8(run.stdout).expect("benchmark stdout is UTF-8"),
        compile_times_ms,
        binary_bytes,
        binary_sha256,
    )
}

fn compile_and_run_sync(llvm_ir: &str) -> (String, Vec<u128>, u64, String) {
    let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-io1-sync-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let executable = stem.with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::write(&llvm_path, llvm_ir).expect("write synchronous IR");
    let mut compile_times_ms = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let compile = Command::new("clang")
            .arg("-g")
            .arg("-O2")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("compile synchronous IO1 fixture");
        assert!(
            compile.status.success(),
            "Clang: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        compile_times_ms.push(start.elapsed().as_millis());
    }
    let binary_bytes = std::fs::metadata(&executable)
        .expect("stat synchronous executable")
        .len();
    let binary_sha256 = sha256(&std::fs::read(&executable).expect("read synchronous executable"));
    let output = Command::new(&executable)
        .output()
        .expect("run synchronous fixture");
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let _ = std::fs::remove_file(llvm_path);
    let _ = std::fs::remove_file(executable);
    (
        String::from_utf8(output.stdout).expect("sync stdout is UTF-8"),
        compile_times_ms,
        binary_bytes,
        binary_sha256,
    )
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
