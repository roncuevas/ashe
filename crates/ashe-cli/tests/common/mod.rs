#![allow(dead_code)]

pub(crate) use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::Output;
use std::sync::atomic::AtomicUsize;
pub(crate) use std::sync::atomic::Ordering;

pub(crate) static NEXT_FILE_ID: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn add_sanitizer_attribute(llvm_ir: &str, attribute: &str) -> String {
    assert!(matches!(attribute, "sanitize_address" | "sanitize_thread"));
    let mut definitions = 0;
    let output = llvm_ir
        .lines()
        .map(|line| {
            if !line.starts_with("define ") {
                return line.to_owned();
            }
            definitions += 1;
            let body_start = line.rfind(" {").unwrap_or_else(|| {
                panic!("generated LLVM function definition has no body: {line}")
            });
            let signature_end = line[..body_start].rfind(')').unwrap_or_else(|| {
                panic!("generated LLVM function definition has no closing parameter list: {line}")
            });
            if line[signature_end + 1..body_start]
                .split_whitespace()
                .any(|word| word == attribute)
            {
                return line.to_owned();
            }
            format!(
                "{} {attribute}{}",
                &line[..=signature_end],
                &line[signature_end + 1..]
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        definitions > 0,
        "generated LLVM contains function definitions"
    );
    let attributed_definitions = output
        .lines()
        .filter(|line| {
            if !line.starts_with("define ") {
                return false;
            }
            let Some(body_start) = line.rfind(" {") else {
                return false;
            };
            let Some(signature_end) = line[..body_start].rfind(')') else {
                return false;
            };
            line[signature_end + 1..body_start]
                .split_whitespace()
                .any(|word| word == attribute)
        })
        .count();
    assert_eq!(
        attributed_definitions, definitions,
        "every generated LLVM function has the requested sanitizer attribute"
    );
    output
}

pub(crate) fn assert_generated_llvm_has_sanitizer_hooks(llvm_ir: &str) {
    let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-sanitizer-ir-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let object_path = stem.with_extension("o");

    for (attribute, sanitizer, hook) in [
        ("sanitize_address", "address", "__asan_load"),
        ("sanitize_thread", "thread", "__tsan_read"),
    ] {
        let instrumented_ir = add_sanitizer_attribute(llvm_ir, attribute);
        assert!(instrumented_ir.contains(attribute));
        fs::write(&llvm_path, &instrumented_ir).expect("write attributed LLVM IR");
        let mut command = Command::new("clang");
        command
            .arg("-O1")
            .arg(format!("-fsanitize={sanitizer}"))
            .args(["-x", "ir", "-c"])
            .arg(&llvm_path)
            .arg("-o")
            .arg(&object_path);
        if sanitizer == "address" {
            command.arg("-fsanitize-address-outline-instrumentation");
        }
        let compile = command
            .output()
            .expect("compile sanitizer-instrumented LLVM");
        assert!(
            compile.status.success(),
            "Clang could not instrument generated LLVM for {sanitizer}: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let symbols = Command::new("nm")
            .arg("-u")
            .arg(&object_path)
            .output()
            .expect("inspect sanitizer-instrumented object symbols");
        assert!(
            symbols.status.success(),
            "nm could not inspect sanitizer object"
        );
        let symbols = String::from_utf8_lossy(&symbols.stdout);
        assert!(
            symbols.contains(hook),
            "Clang emitted no {sanitizer} memory-access hooks for Ashe-generated LLVM"
        );
    }

    let _ = fs::remove_file(llvm_path);
    let _ = fs::remove_file(object_path);
}

pub(crate) fn assert_sanitizers_detect_intentional_faults() {
    let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!(
        "ashe-sanitizer-control-{}-{id}",
        std::process::id()
    ));
    let source_path = stem.with_extension("c");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    let _source_file = BuiltFile(source_path.clone());
    let _executable_file = BuiltFile(executable_path.clone());
    let cases = [
        (
            "address",
            "#include <stdlib.h>\nint main(void) { volatile int *p = malloc(sizeof(int)); *p = 1; free((void *)p); return *p; }\n",
            "ERROR: AddressSanitizer",
        ),
        (
            "undefined",
            "#include <limits.h>\nint main(void) { volatile int value = INT_MAX; return value + 1; }\n",
            "runtime error: signed integer overflow",
        ),
        (
            "thread",
            "#include <pthread.h>\nstatic volatile int value; static int ready, go; static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t changed = PTHREAD_COND_INITIALIZER; static void *run(void *p) { (void)p; pthread_mutex_lock(&lock); ready++; pthread_cond_broadcast(&changed); while (!go) pthread_cond_wait(&changed, &lock); pthread_mutex_unlock(&lock); value++; return 0; } int main(void) { pthread_t a, b; pthread_create(&a, 0, run, 0); pthread_create(&b, 0, run, 0); pthread_mutex_lock(&lock); while (ready < 2) pthread_cond_wait(&changed, &lock); go = 1; pthread_cond_broadcast(&changed); pthread_mutex_unlock(&lock); pthread_join(a, 0); pthread_join(b, 0); return 0; }\n",
            "ThreadSanitizer: data race",
        ),
    ];

    for (sanitizer, source, expected_diagnostic) in cases {
        fs::write(&source_path, source).expect("write isolated sanitizer control");
        let compile = Command::new("clang")
            .args(["-g", "-O1"])
            .arg(format!("-fsanitize={sanitizer}"))
            .arg("-fno-omit-frame-pointer")
            .args((sanitizer == "thread").then_some("-pthread"))
            .arg(&source_path)
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("compile intentional sanitizer control");
        assert!(
            compile.status.success(),
            "could not compile the {sanitizer} positive control: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let output = Command::new(&executable_path)
            .env("ASAN_OPTIONS", "halt_on_error=1")
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .env("TSAN_OPTIONS", "halt_on_error=1")
            .output()
            .expect("run intentional sanitizer control");
        let diagnostics = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success() && diagnostics.contains(expected_diagnostic),
            "{sanitizer} positive control was not detected: exit={}, diagnostics={diagnostics}",
            output.status
        );
    }
}

const ASYNC_RUNTIME_C: &str = include_str!("../../src/commands/io_runtime.c");
pub(crate) const IO_BRIDGE_TEST_STUB: &str = r#"
static uint64_t ashe_io_test_bridge_next_group = 1;
uint32_t ashe_io_bridge_abi_version(void) { return 2; }
uint64_t ashe_io_sink_create(void) { return 1; }
uint64_t ashe_io_sink_group_create(uint64_t owner) { (void)owner; return ashe_io_test_bridge_next_group++; }
int32_t ashe_io_sink_group_destroy(uint64_t owner, uint64_t group) { (void)owner; (void)group; return 0; }
uint64_t ashe_io_sink_operation_register(uint64_t owner, uint64_t group, uint32_t slot, uint32_t generation) { (void)owner; (void)group; (void)slot; (void)generation; return 1; }
uint64_t ashe_io_sink_operation_handle(uint64_t owner, uint64_t operation) { (void)owner; return operation + 10; }
int32_t ashe_io_sink_operation_cancel(uint64_t owner, uint64_t operation) { (void)owner; (void)operation; return 4; }
int32_t ashe_io_sink_operation_retire(uint64_t owner, uint64_t operation) { (void)owner; (void)operation; return 0; }
int32_t ashe_io_sink_operation_poll_or_register(uint64_t owner, uint64_t operation) { (void)owner; (void)operation; return 7; }
int32_t ashe_io_sink_operation_rearm_after_pending(uint64_t owner, uint64_t operation) { (void)owner; (void)operation; return 7; }
int32_t ashe_io_sink_operation_complete(uint64_t owner, uint64_t operation) { (void)owner; (void)operation; return 0; }
uint64_t ashe_io_sink_next_event(uint64_t owner) { (void)owner; return UINT64_MAX - 1; }
uint64_t ashe_io_sink_try_next_event(uint64_t owner) { (void)owner; return 0; }
int32_t ashe_io_sink_take_event(uint64_t owner, uint64_t operation) { (void)owner; (void)operation; return 0; }
int32_t ashe_io_sink_interrupt(uint64_t owner) { (void)owner; return 0; }
int32_t ashe_io_sink_close(uint64_t owner) { (void)owner; return 0; }
uint64_t ashe_io_wake_handle_retain(uint64_t handle) { return handle + 100; }
int32_t ashe_io_wake_handle_release(uint64_t handle) { (void)handle; return 0; }
int32_t ashe_io_wake_notify(uint64_t handle, uint32_t event) { (void)handle; (void)event; return 0; }
"#;

const IO_BRIDGE_ARCHIVE: &[u8] = include_bytes!(env!("ASHE_IO_BRIDGE_ARCHIVE"));
const IO_BRIDGE_NATIVE_LIBS: &str = env!("ASHE_IO_BRIDGE_NATIVE_STATIC_LIBS");
const IO_HTTP_BRIDGE_ARCHIVE: &[u8] = include_bytes!(env!("ASHE_IO_HTTP_BRIDGE_ARCHIVE"));
const IO_HTTP_BRIDGE_NATIVE_LIBS: &str = env!("ASHE_IO_HTTP_BRIDGE_NATIVE_STATIC_LIBS");

fn bridge_archive(llvm_ir: &str) -> (&'static [u8], &'static str) {
    if llvm_ir.contains("@ashe_http_") {
        (IO_HTTP_BRIDGE_ARCHIVE, IO_HTTP_BRIDGE_NATIVE_LIBS)
    } else {
        (IO_BRIDGE_ARCHIVE, IO_BRIDGE_NATIVE_LIBS)
    }
}
const IO_BRIDGE_SANITIZER: &str = env!("ASHE_IO_BRIDGE_SANITIZER");

pub(crate) const LIVE_ALLOCATIONS_PROBE: &str = r#"
@.ashe_test_live_format = private unnamed_addr constant [24 x i8] c"live allocations: %lld\0A\00"
define internal void @ashe_test_assert_no_live_allocations() {
entry:
  %head = load ptr, ptr @.ashe.allocations
  br label %loop
loop:
  %node = phi ptr [ %head, %entry ], [ %next, %advance ]
  %count = phi i64 [ 0, %entry ], [ %next_count, %advance ]
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %check, label %advance
advance:
  %next_slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %next = load ptr, ptr %next_slot
  %next_count = add i64 %count, 1
  br label %loop
check:
  %empty = icmp eq i64 %count, 0
  br i1 %empty, label %clean, label %leaked
leaked:
  call i32 (ptr, ...) @printf(ptr @.ashe_test_live_format, i64 %count)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
clean:
  ret void
}
"#;

pub(crate) fn assert_sanitized_execution(llvm_ir: &str, expected_stdout: &str) {
    assert_eq!(
        llvm_ir
            .matches("@.ashe.allocations = internal global ptr null")
            .count(),
        1
    );
    assert!(!llvm_ir.contains("call void @ashe_cleanup_allocations()"));
    let return_marker = "  ret i32 %exit.status\n}\n";
    assert_eq!(llvm_ir.matches(return_marker).count(), 1);
    let instrumented_ir = llvm_ir.replacen(
        return_marker,
        "  call void @ashe_test_assert_no_live_allocations()\n  call void @ashe_cleanup_allocations()\n  ret i32 %exit.status\n}\n",
        1,
    );
    let instrumented_ir = add_sanitizer_attribute(
        &format!("{instrumented_ir}{LIVE_ALLOCATIONS_PROBE}"),
        "sanitize_address",
    );
    let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem =
        std::env::temp_dir().join(format!("ashe-sanitizer-{}-{file_id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let _llvm_file = BuiltFile(llvm_path.clone());
    let _c_file = BuiltFile(c_path.clone());
    fs::write(&llvm_path, instrumented_ir).expect("write sanitizer LLVM IR");
    let uses_async_runtime = llvm_ir.contains("call ptr @ashe_io_queue_create")
        || llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr");
    if uses_async_runtime {
        fs::write(&c_path, format!("{ASYNC_RUNTIME_C}\n{IO_BRIDGE_TEST_STUB}"))
            .expect("write async runtime support source");
    }

    for (profile, optimization_flag) in [("debug", "-O0"), ("release", "-O2")] {
        let executable_path =
            stem.with_extension(format!("{profile}.{}", std::env::consts::EXE_EXTENSION));
        let _executable_file = BuiltFile(executable_path.clone());
        let compile = Command::new("clang")
            .arg("-g")
            .arg("-DASHE_IO_TESTING")
            .arg(optimization_flag)
            .arg("-fsanitize=address,undefined")
            .arg("-fsanitize-address-outline-instrumentation")
            .arg("-fno-omit-frame-pointer")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .args(uses_async_runtime.then_some("-x"))
            .args(uses_async_runtime.then_some("c"))
            .args(uses_async_runtime.then_some(c_path.as_os_str()))
            .args(uses_async_runtime.then_some("-pthread"))
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("run Clang with address and undefined behavior sanitizers");
        assert!(
            compile.status.success(),
            "{profile} sanitizer build failed:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );

        let asan_options = if cfg!(target_os = "macos") {
            "halt_on_error=1"
        } else {
            "detect_leaks=1:halt_on_error=1"
        };
        let output = Command::new(&executable_path)
            .env("ASAN_OPTIONS", asan_options)
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .output()
            .expect("run sanitizer-instrumented program");
        assert!(
            output.status.success(),
            "{profile} sanitizer run failed:\nstderr: {}\nstdout: {}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "unexpected FFI consumer stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stderr.is_empty(),
            "unexpected FFI test stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

pub(crate) fn assert_ffi_sanitized_execution(llvm_ir: &str, c_source: &str, expected_stdout: &str) {
    assert_ffi_sanitized_execution_inner(llvm_ir, c_source, expected_stdout, false, &[]);
}

pub(crate) fn assert_ffi_sanitized_execution_with_real_bridge(
    llvm_ir: &str,
    c_source: &str,
    expected_stdout: &str,
) {
    assert_ffi_sanitized_execution_inner(llvm_ir, c_source, expected_stdout, true, &[]);
}

pub(crate) fn assert_ffi_sanitized_execution_with_real_bridge_and_env(
    llvm_ir: &str,
    c_source: &str,
    expected_stdout: &str,
    environment: &[(&str, &str)],
) {
    assert_ffi_sanitized_execution_inner(llvm_ir, c_source, expected_stdout, true, environment);
}

pub(crate) struct RealBridgeConsumer {
    executable_path: PathBuf,
    _files: [BuiltFile; 4],
    pub(crate) compile_time: std::time::Duration,
    pub(crate) archive_bytes: usize,
    pub(crate) consumer_bytes: usize,
    pub(crate) archive_sha256: String,
    pub(crate) consumer_sha256: String,
}

pub(crate) struct RealBridgeBuildStages {
    pub(crate) archive_stage_us: u64,
    pub(crate) llvm_opt_coro_us: u64,
    pub(crate) native_codegen_us: u64,
    pub(crate) c_compile_us: u64,
    pub(crate) link_us: u64,
}

/// Upper bound for one client execution, measured from its launch. Compilation
/// happens before launch and is excluded.
pub(crate) const CLIENT_BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// Runs `command` to completion, killing it if it exceeds `budget` from launch.
/// The kill is sent to the process id, and the waiting thread is always joined,
/// so a hung client cannot block the caller indefinitely.
pub(crate) fn output_within_budget(
    mut command: Command,
    budget: std::time::Duration,
) -> std::io::Result<Output> {
    use std::sync::mpsc::{self, RecvTimeoutError};
    let child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let pid = child.id();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(child.wait_with_output());
    });
    match receiver.recv_timeout(budget) {
        Ok(output) => output,
        Err(RecvTimeoutError::Timeout) => {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
            // The waiter is bounded too: a grandchild holding stdout open must not
            // block the caller. An abandoned waiter ends with the test process.
            let _ = receiver.recv_timeout(std::time::Duration::from_secs(5));
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("client exceeded its {budget:?} budget and was killed"),
            ))
        }
        Err(RecvTimeoutError::Disconnected) => Err(std::io::Error::other(
            "client waiter ended without reporting its output",
        )),
    }
}

impl RealBridgeConsumer {
    pub(crate) fn run(&self) -> (std::time::Duration, Output) {
        self.run_with_env(&[])
    }

    pub(crate) fn run_with_env(
        &self,
        environment: &[(&str, &str)],
    ) -> (std::time::Duration, Output) {
        let started = std::time::Instant::now();
        let mut command = Command::new(&self.executable_path);
        command.envs(environment.iter().copied());
        match IO_BRIDGE_SANITIZER {
            "address" => {
                command.env("ASAN_OPTIONS", "halt_on_error=1");
                command.env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1");
            }
            "thread" => {
                command.env("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1");
            }
            "leak" => {
                command.env("LSAN_OPTIONS", "exitcode=23:report_objects=1");
            }
            _ => {}
        };
        let output = output_within_budget(command, CLIENT_BUDGET)
            .expect("run real bridge Ashe consumer within its budget");
        (started.elapsed(), output)
    }
}

pub(crate) fn build_real_bridge_consumer(
    llvm_ir: &str,
    c_source: &str,
    optimization: &str,
) -> RealBridgeConsumer {
    build_real_bridge_consumer_with_instrumentation(
        llvm_ir,
        c_source,
        optimization,
        std::env::var("ASHE_IO2_DIAGNOSTICS").as_deref() == Ok("1"),
        std::env::var("ASHE_IO2_BENCH_INSTRUMENT").as_deref() == Ok("1"),
    )
}

pub(crate) fn build_diagnostic_real_bridge_consumer(
    llvm_ir: &str,
    c_source: &str,
    optimization: &str,
) -> RealBridgeConsumer {
    build_real_bridge_consumer_with_instrumentation(llvm_ir, c_source, optimization, true, false)
}

pub(crate) fn build_real_bridge_consumer_staged(
    llvm_ir: &str,
    c_source: &str,
) -> (RealBridgeConsumer, RealBridgeBuildStages) {
    assert!(
        IO_BRIDGE_SANITIZER.is_empty(),
        "staged build timing requires an unsanitized bridge"
    );
    let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-io3-staged-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let bridge_path = stem.with_extension("a");
    let optimized_llvm_path = stem.with_extension("optimized.ll");
    let llvm_object_path = stem.with_extension("llvm.o");
    let c_object_path = stem.with_extension("c.o");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    let files = [
        BuiltFile(llvm_path.clone()),
        BuiltFile(c_path.clone()),
        BuiltFile(bridge_path.clone()),
        BuiltFile(executable_path.clone()),
    ];
    let _temporary_files = [
        BuiltFile(optimized_llvm_path.clone()),
        BuiltFile(llvm_object_path.clone()),
        BuiltFile(c_object_path.clone()),
    ];
    fs::write(&llvm_path, llvm_ir).expect("write staged LLVM input");
    fs::write(&c_path, format!("{ASYNC_RUNTIME_C}\n{c_source}")).expect("write staged C fixture");
    let (bridge_archive, bridge_native_libs) = bridge_archive(llvm_ir);
    let archive_started = std::time::Instant::now();
    fs::write(&bridge_path, bridge_archive).expect("stage embedded bridge archive");
    let archive_stage_us = archive_started.elapsed().as_micros() as u64;

    let llvm_opt_coro_us = run_clang_stage(
        Command::new("clang")
            .args([
                "-O2",
                "-Wno-override-module",
                "-S",
                "-emit-llvm",
                "-x",
                "ir",
            ])
            .arg(&llvm_path)
            .arg("-o")
            .arg(&optimized_llvm_path),
        "LLVM optimization/coroutine lowering",
    );
    let native_codegen_us = run_clang_stage(
        Command::new("clang")
            .args(["-O0", "-Wno-override-module", "-c", "-x", "ir"])
            .arg(&optimized_llvm_path)
            .arg("-o")
            .arg(&llvm_object_path),
        "native LLVM code generation",
    );
    let c_compile_us = run_clang_stage(
        Command::new("clang")
            .args([
                "-O2",
                "-DASHE_IO_TESTING",
                "-DASHE_IO2_BENCH_INSTRUMENT",
                "-pthread",
                "-c",
                "-x",
                "c",
            ])
            .arg(&c_path)
            .arg("-o")
            .arg(&c_object_path),
        "C runtime/fixture compilation",
    );
    let link_us = run_clang_stage(
        Command::new("clang")
            .arg(&llvm_object_path)
            .arg(&c_object_path)
            .arg("-pthread")
            .arg("-x")
            .arg("none")
            .arg(&bridge_path)
            .args(bridge_native_libs.split_whitespace())
            .arg("-o")
            .arg(&executable_path),
        "consumer link",
    );
    let consumer_bytes = fs::metadata(&executable_path)
        .expect("inspect staged consumer size")
        .len() as usize;
    let archive_sha256 = sha256_file(&bridge_path);
    let consumer_sha256 = sha256_file(&executable_path);
    (
        RealBridgeConsumer {
            executable_path,
            _files: files,
            compile_time: std::time::Duration::from_micros(
                llvm_opt_coro_us + native_codegen_us + c_compile_us + link_us,
            ),
            archive_bytes: bridge_archive.len(),
            consumer_bytes,
            archive_sha256,
            consumer_sha256,
        },
        RealBridgeBuildStages {
            archive_stage_us,
            llvm_opt_coro_us,
            native_codegen_us,
            c_compile_us,
            link_us,
        },
    )
}

fn run_clang_stage(command: &mut Command, label: &str) -> u64 {
    let started = std::time::Instant::now();
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("start {label}: {error}"));
    assert!(
        output.status.success(),
        "{label} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    started.elapsed().as_micros() as u64
}

fn build_real_bridge_consumer_with_instrumentation(
    llvm_ir: &str,
    c_source: &str,
    optimization: &str,
    diagnostics: bool,
    bridge_bench_instrumentation: bool,
) -> RealBridgeConsumer {
    assert!(matches!(optimization, "-O0" | "-O2"));
    let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-io2-scale-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let bridge_path = stem.with_extension("a");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    let files = [
        BuiltFile(llvm_path.clone()),
        BuiltFile(c_path.clone()),
        BuiltFile(bridge_path.clone()),
        BuiltFile(executable_path.clone()),
    ];
    let instrumented_ir = match IO_BRIDGE_SANITIZER {
        "address" => add_sanitizer_attribute(llvm_ir, "sanitize_address"),
        "thread" => add_sanitizer_attribute(llvm_ir, "sanitize_thread"),
        "" | "leak" => llvm_ir.to_owned(),
        other => panic!("unsupported real bridge sanitizer mode: {other}"),
    };
    fs::write(&llvm_path, instrumented_ir).expect("write generated Ashe LLVM");
    fs::write(&c_path, format!("{ASYNC_RUNTIME_C}\n{c_source}"))
        .expect("write scalable timer fixture");
    let (bridge_archive, bridge_native_libs) = bridge_archive(llvm_ir);
    fs::write(&bridge_path, bridge_archive).expect("stage real Rust bridge archive");
    let started = std::time::Instant::now();
    let sanitizer_flag = match IO_BRIDGE_SANITIZER {
        "address" => Some("-fsanitize=address,undefined"),
        "thread" => Some("-fsanitize=thread"),
        "leak" => Some("-fsanitize=leak"),
        "" => None,
        other => panic!("unsupported real bridge sanitizer mode: {other}"),
    };
    let compile = Command::new("clang")
        .arg(optimization)
        .arg("-DASHE_IO_TESTING")
        .args(diagnostics.then_some("-DASHE_IO2_DIAGNOSTICS"))
        .args(bridge_bench_instrumentation.then_some("-DASHE_IO2_BENCH_INSTRUMENT"))
        .arg("-Wno-override-module")
        .args(sanitizer_flag)
        .args(
            (IO_BRIDGE_SANITIZER == "address")
                .then_some("-fsanitize-address-outline-instrumentation"),
        )
        .arg("-x")
        .arg("ir")
        .arg(&llvm_path)
        .arg("-x")
        .arg("c")
        .arg(&c_path)
        .arg("-pthread")
        .arg("-x")
        .arg("none")
        .arg(&bridge_path)
        .args(bridge_native_libs.split_whitespace())
        .arg("-o")
        .arg(&executable_path)
        .output()
        .expect("compile real bridge Ashe consumer");
    let compile_elapsed = started.elapsed();
    assert!(
        compile.status.success(),
        "real bridge consumer failed to link: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let consumer_bytes = fs::metadata(&executable_path)
        .expect("inspect linked real bridge consumer")
        .len() as usize;
    let archive_sha256 = sha256_file(&bridge_path);
    let consumer_sha256 = sha256_file(&executable_path);
    RealBridgeConsumer {
        executable_path,
        _files: files,
        compile_time: compile_elapsed,
        archive_bytes: bridge_archive.len(),
        consumer_bytes,
        archive_sha256,
        consumer_sha256,
    }
}

fn sha256_file(path: &Path) -> String {
    for (program, arguments) in [("shasum", vec!["-a", "256"]), ("sha256sum", vec![])] {
        let Ok(output) = Command::new(program).args(arguments).arg(path).output() else {
            continue;
        };
        if output.status.success()
            && let Some(digest) = String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .next()
            && digest.len() == 64
        {
            return digest.to_owned();
        }
    }
    panic!(
        "cannot fingerprint benchmark artifact with shasum or sha256sum: {}",
        path.display()
    );
}

fn assert_ffi_sanitized_execution_inner(
    llvm_ir: &str,
    c_source: &str,
    expected_stdout: &str,
    real_bridge: bool,
    environment: &[(&str, &str)],
) {
    let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!(
        "ashe-ffi-sanitizer-{}-{file_id}",
        std::process::id()
    ));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let bridge_path = stem.with_extension("a");
    let _llvm_file = BuiltFile(llvm_path.clone());
    let _c_file = BuiltFile(c_path.clone());
    let _bridge_file = BuiltFile(bridge_path.clone());
    let bridge_instrumented = real_bridge && !IO_BRIDGE_SANITIZER.is_empty();
    let sanitizer = if bridge_instrumented {
        IO_BRIDGE_SANITIZER
    } else {
        "address"
    };
    let instrumented_ir = if llvm_ir.contains("@.ashe.allocations = internal global ptr null") {
        format!(
            "{llvm_ir}\n{}",
            LIVE_ALLOCATIONS_PROBE.replace(
                "define internal void @ashe_test_assert_no_live_allocations()",
                "define dso_local void @ashe_test_assert_no_live_allocations()"
            )
        )
    } else {
        llvm_ir.to_owned()
    };
    let instrumented_ir = match sanitizer {
        "address" => add_sanitizer_attribute(&instrumented_ir, "sanitize_address"),
        "thread" => add_sanitizer_attribute(&instrumented_ir, "sanitize_thread"),
        "leak" => instrumented_ir,
        other => panic!("unsupported real bridge sanitizer mode in test helper: {other}"),
    };
    fs::write(&llvm_path, instrumented_ir).expect("write FFI sanitizer LLVM IR");
    let full_c_source = if llvm_ir.contains("call ptr @ashe_io_queue_create")
        || llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr")
    {
        format!(
            "{ASYNC_RUNTIME_C}\n{}\n{c_source}",
            if real_bridge { "" } else { IO_BRIDGE_TEST_STUB }
        )
    } else {
        c_source.to_owned()
    };
    fs::write(&c_path, full_c_source).expect("write FFI sanitizer C source");
    if real_bridge {
        let (bridge_archive, _) = bridge_archive(llvm_ir);
        fs::write(&bridge_path, bridge_archive).expect("stage the real Rust bridge archive");
        if bridge_instrumented && (sanitizer == "address" || sanitizer == "thread") {
            let symbols = Command::new("llvm-nm")
                .arg("-u")
                .arg(&bridge_path)
                .output()
                .or_else(|_| Command::new("nm").arg("-u").arg(&bridge_path).output())
                .expect("inspect sanitizer hooks in the real bridge archive");
            let symbols = String::from_utf8_lossy(&symbols.stdout);
            let hook = if sanitizer == "address" {
                "__asan_"
            } else {
                "__tsan_"
            };
            let mut in_bridge_object = false;
            let hook_in_bridge_object = symbols.lines().any(|line| {
                if line.ends_with(".o:") {
                    in_bridge_object = line.contains("ashe_io_bridge");
                }
                in_bridge_object && line.contains(hook)
            });
            assert!(
                hook_in_bridge_object,
                "real Rust bridge object has no {sanitizer} hooks; nm output was: {symbols}"
            );
        }
    }

    for (profile, optimization_flag) in [("debug", "-O0"), ("release", "-O2")] {
        let executable_path =
            stem.with_extension(format!("{profile}.{}", std::env::consts::EXE_EXTENSION));
        let _executable_file = BuiltFile(executable_path.clone());
        let mut command = Command::new("clang");
        command
            .arg("-g")
            .arg("-DASHE_IO_TESTING")
            .args(
                (std::env::var("ASHE_IO2_BENCH_INSTRUMENT").as_deref() == Ok("1"))
                    .then_some("-DASHE_IO2_BENCH_INSTRUMENT"),
            )
            .arg(optimization_flag)
            .arg("-fno-omit-frame-pointer")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-x")
            .arg("c")
            .arg(&c_path)
            .arg("-pthread");
        command.arg(match sanitizer {
            "address" => "-fsanitize=address,undefined",
            "thread" => "-fsanitize=thread",
            "leak" => "-fsanitize=leak",
            _ => unreachable!(),
        });
        if sanitizer == "address" {
            command.arg("-fsanitize-address-outline-instrumentation");
        }
        if real_bridge {
            let (_, bridge_native_libs) = bridge_archive(llvm_ir);
            command
                .arg("-x")
                .arg("none")
                .arg(&bridge_path)
                .args(bridge_native_libs.split_whitespace());
        }
        let compile = command
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("run Clang with address and undefined behavior sanitizers for FFI");
        assert!(
            compile.status.success(),
            "{profile} FFI sanitizer build failed:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );

        let asan_options = if cfg!(target_os = "macos") {
            "halt_on_error=1"
        } else {
            "detect_leaks=1:halt_on_error=1"
        };
        let output = Command::new(&executable_path)
            .envs(environment.iter().copied())
            .env("ASAN_OPTIONS", asan_options)
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .output()
            .expect("run FFI sanitizer-instrumented program");
        assert!(
            output.status.success(),
            "{profile} FFI sanitizer run failed:\nstderr: {}\nstdout: {}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "unexpected FFI consumer stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stderr.is_empty(),
            "unexpected FFI test stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

pub(crate) fn insert_test_suspension(llvm_ir: &str, function_name: &str) -> String {
    let function_start = llvm_ir
        .find(&format!("define ptr @ashe_{function_name}("))
        .expect("module contains the requested async function");
    let function = &llvm_ir[function_start..];
    let label = |prefix: &str| {
        function
            .lines()
            .find_map(|line| {
                let name = line.strip_suffix(':')?;
                name.starts_with(prefix).then(|| name.to_owned())
            })
            .expect("coroutine block label is present")
    };
    let initial_resume = label("async.initial.resume.");
    let destroy_label = label("async.destroy.");
    let end_label = label("async.end.");
    let body_call = function
        .find("  call void @ashe_print_string(")
        .expect("async body has a side effect after initial suspension");
    let initial_resume_offset = function
        .find(&format!("\n{initial_resume}:"))
        .expect("initial resume label is present");
    assert!(
        initial_resume_offset < body_call,
        "body follows initial suspension"
    );
    let instruction = format!(
        "  %test.async.suspend = call i8 @llvm.coro.suspend(token none, i1 false)\n  switch i8 %test.async.suspend, label %{end_label} [ i8 0, label %test.async.continue i8 1, label %{destroy_label} ]\ntest.async.continue:\n"
    );
    let insertion = function_start + body_call;
    let mut suspended = llvm_ir.to_owned();
    suspended.insert_str(insertion, &instruction);
    suspended
}

pub(crate) fn resume_and_print_integer_result(
    llvm_ir: &str,
    function_name: &str,
    resumes: usize,
) -> String {
    let main_start = llvm_ir
        .find("define void @ashe_main()")
        .expect("module contains Ashe main");
    let main_body = &llvm_ir[main_start..];
    let call_prefix = format!(" = call ptr @ashe_{function_name}(");
    let call_offset = main_body
        .find(&call_prefix)
        .expect("Ashe main constructs the async frame");
    let line_start = main_body[..call_offset]
        .rfind('\n')
        .map_or(0, |offset| offset + 1);
    let line_end = main_body[call_offset..]
        .find('\n')
        .map(|offset| call_offset + offset)
        .expect("async call ends at a newline");
    let frame = main_body[line_start..call_offset].trim();
    assert!(frame.starts_with('%'), "frame result is an SSA value");

    let resumes = (0..resumes)
        .map(|_| format!("  call void @llvm.coro.resume(ptr {frame})\n"))
        .collect::<String>();
    let read_result = format!(
        "{resumes}  %test.async.promise = call ptr @llvm.coro.promise(ptr {frame}, i32 8, i1 false)\n  %test.async.result.slot = getelementptr %ashe.promise.i, ptr %test.async.promise, i32 0, i32 3\n  %test.async.result = load i64, ptr %test.async.result.slot\n  call i32 (ptr, ...) @printf(ptr @test.async.integer.format, i64 %test.async.result)\n"
    );
    let mut instrumented = llvm_ir.to_owned();
    instrumented.insert_str(main_start + line_end + 1, &read_result);
    instrumented.replacen(
        "declare i32 @printf(ptr, ...)",
        "@test.async.integer.format = private unnamed_addr constant [6 x i8] c\"%lld\\0A\\00\"\ndeclare i32 @printf(ptr, ...)",
        1,
    )
}

pub(crate) struct SourceFile(PathBuf);

impl SourceFile {
    pub(crate) fn new(source: &str) -> Self {
        Self::new_bytes(source.as_bytes())
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }

    pub(crate) fn new_bytes(bytes: &[u8]) -> Self {
        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-cli-check-{}-{file_id}.ashe",
            std::process::id()
        ));
        fs::write(&path, bytes).expect("write temporary source bytes");
        Self(path)
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn markdown_file(path: &str) -> String {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(repository.join(path))
        .unwrap_or_else(|error| panic!("read documentation file {path}: {error}"))
}

pub(crate) fn first_ashe_code_block(markdown: &str, path: &str) -> String {
    markdown
        .split_once("```ashe\n")
        .and_then(|(_, remainder)| remainder.split_once("\n```"))
        .map(|(example, _)| example.to_owned())
        .unwrap_or_else(|| panic!("documentation file {path} has no Ashe code block"))
}

pub(crate) fn first_ashe_markdown_example(path: &str) -> String {
    first_ashe_code_block(&markdown_file(path), path)
}

pub(crate) struct BuiltFile(pub(crate) PathBuf);

impl Drop for BuiltFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let mut debug_bundle = self.0.as_os_str().to_os_string();
        debug_bundle.push(".dSYM");
        let _ = fs::remove_dir_all(PathBuf::from(debug_bundle));
    }
}

pub(crate) fn snapshot_files(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn collect(
        root: &std::path::Path,
        directory: &std::path::Path,
        files: &mut Vec<(PathBuf, Vec<u8>)>,
    ) {
        for entry in fs::read_dir(directory).expect("read artifact directory") {
            let path = entry.expect("read artifact entry").path();
            if path.is_dir() {
                collect(root, &path, files);
            } else if path.is_file() {
                files.push((
                    path.strip_prefix(root)
                        .expect("artifact file is inside root")
                        .to_path_buf(),
                    fs::read(path).expect("read artifact file"),
                ));
            }
        }
    }

    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

pub(crate) fn run_check(path: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(path)
        .output()
        .expect("run ashe check")
}

#[cfg(test)]
mod client_budget_tests {
    use super::*;

    /// A client that outlives its launch budget is killed and reported as timed
    /// out, without waiting for the process to finish on its own.
    #[test]
    fn client_exceeding_its_budget_is_killed_and_reported() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let started = std::time::Instant::now();
        let error = output_within_budget(command, std::time::Duration::from_millis(200))
            .expect_err("a 30 s client must exceed a 200 ms budget");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "{error}");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    /// A client that finishes within its budget returns its output.
    #[test]
    fn client_within_its_budget_returns_output() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf ok"]);
        let output = output_within_budget(command, std::time::Duration::from_secs(10))
            .expect("a fast client finishes within its budget");
        assert_eq!(output.stdout, b"ok");
        assert!(output.status.success());
    }
}
