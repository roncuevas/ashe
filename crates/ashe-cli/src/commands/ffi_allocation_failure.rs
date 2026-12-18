use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::emit::emit_source;
use crate::BuildProfile;

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-ffi-allocation-failure-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(path.join("Sources")).expect("create allocation-failure fixture");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_success(output: &Output, what: &str) {
    assert!(
        output.status.success(),
        "{what} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn with_fail_at(mut llvm: String, fail_at: u64) -> String {
    let allocation_call = "call ptr @malloc(i64 ";
    let allocation_sites = llvm.matches(allocation_call).count();
    assert_eq!(
        allocation_sites,
        3,
        "fixture should have input conversion, output copy, and String descriptor allocations:\n{}",
        llvm.lines()
            .filter(|line| line.contains(allocation_call))
            .collect::<Vec<_>>()
            .join("\n")
    );
    llvm = llvm.replace(allocation_call, "call ptr @ashe_test_ffi_malloc(i64 ");
    llvm = llvm.replace(
        "call void @free(ptr %data)",
        "call void @ashe_test_ffi_free(ptr %data)",
    );
    let injection = format!(
        r#"
@.ashe.test.ffi.allocations = internal global i64 0
@.ashe.test.ffi.fail_at = internal constant i64 {fail_at}
@.ashe.test.ffi.freed_marker = private unnamed_addr constant [1 x i8] c"F"
@.ashe.test.ffi.allocated_marker = private unnamed_addr constant [1 x i8] c"A"
declare i64 @write(i32, ptr, i64)

define internal ptr @ashe_test_ffi_malloc(i64 %size) {{
entry:
  %previous = atomicrmw add ptr @.ashe.test.ffi.allocations, i64 1 monotonic
  %index = add i64 %previous, 1
  %fail.at = load i64, ptr @.ashe.test.ffi.fail_at
  %fail = icmp eq i64 %index, %fail.at
  br i1 %fail, label %failed, label %allocate
failed:
  ret ptr null
allocate:
  %memory = call ptr @malloc(i64 %size)
  %is.null = icmp eq ptr %memory, null
  br i1 %is.null, label %return, label %record
record:
  %allocated = call i64 @write(i32 2, ptr @.ashe.test.ffi.allocated_marker, i64 1)
  br label %return
return:
  ret ptr %memory
}}

define internal void @ashe_test_ffi_free(ptr %memory) {{
entry:
  call void @free(ptr %memory)
  %written = call i64 @write(i32 2, ptr @.ashe.test.ffi.freed_marker, i64 1)
  ret void
}}
"#
    );
    llvm.push_str(&injection);
    llvm
}

#[test]
fn injected_ashe_alloc_failures_release_foreign_output_and_copied_memory_once() {
    let directory = TempDirectory::new();
    let sources = directory.0.join("Sources");
    let rust_source = directory.0.join("adapter.rs");
    fs::write(
        &rust_source,
        r#"
use std::{io::Write, ptr};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_echo(
    input: *const u8,
    input_length: u64,
    output: *mut *mut u8,
    output_length: *mut u64,
) -> i32 {
    if output.is_null() || output_length.is_null() { return 1; }
    unsafe { output.write(ptr::null_mut()); output_length.write(0); }
    if input.is_null() && input_length != 0 { return 1; }
    let input = if input_length == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(input, input_length as usize) } };
    let mut output_bytes = b"normalized:".to_vec();
    output_bytes.extend_from_slice(input);
    let boxed = output_bytes.into_boxed_slice();
    let length = boxed.len() as u64;
    unsafe { output.write(Box::into_raw(boxed) as *mut u8); output_length.write(length); }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_echo_release(data: *mut u8, length: u64) {
    if data.is_null() && length == 0 { return; }
    if data.is_null() || length == 0 || length > isize::MAX as u64 { return; }
    unsafe { drop(Box::from_raw(ptr::slice_from_raw_parts_mut(data, length as usize))); }
    if let Ok(path) = std::env::var("ASHE_ADAPTER_RELEASE_LOG") {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(b"R");
        }
    }
}
"#,
    )
    .expect("write allocation-failure Rust adapter");
    let rust_build = Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-type=cdylib",
            "--crate-name=adapter",
        ])
        .arg(&rust_source)
        .arg("--out-dir")
        .arg(&directory.0)
        .output()
        .expect("build allocation-failure Rust adapter");
    assert_success(&rust_build, "Rust adapter build");

    fs::write(
        sources.join("Bridge.ashe"),
        "public enum AdapterError { case invalidArgument case invalidUtf8 case lengthOutOfRange case unknownFailure } public fn echo(input: borrow String) throws AdapterError -> String { return \"signature\" }",
    )
    .expect("write adapter module");
    let source_path = sources.join("main.ashe");
    fs::write(
        &source_path,
        "import Bridge\nfn main() { do { const output = try echo(\"payload\") } catch error { print(error) } }",
    )
    .expect("write Ashe adapter caller");
    fs::write(
        sources.join("main.asheffi"),
        "ashe-string-adapter 1\nfunction echo\nsymbol adapter_echo\nlibrary adapter\nthrows AdapterError\nstatus 1 invalidArgument\nstatus 2 invalidUtf8\nstatus 3 lengthOutOfRange\nunknown unknownFailure\n",
    )
    .expect("write adapter metadata");
    let emitted = emit_source(
        &source_path,
        "build",
        false,
        BuildProfile::Debug,
        false,
        false,
        false,
    )
    .expect("emit real Ashe adapter caller");

    for fail_at in [1, 2] {
        let release_log = directory.0.join(format!("release-{fail_at}.log"));
        let llvm_path = directory.0.join(format!("allocation-{fail_at}.ll"));
        fs::write(&llvm_path, with_fail_at(emitted.llvm_ir.clone(), fail_at))
            .expect("write failure-injected LLVM");
        let executable = directory.0.join(format!("allocation-{fail_at}"));
        let link = Command::new("clang")
            .args([
                "-g",
                "-O1",
                "-fsanitize=address,undefined",
                "-fno-omit-frame-pointer",
                "-Wno-override-module",
                "-x",
                "ir",
            ])
            .arg(&llvm_path)
            .arg("-L")
            .arg(&directory.0)
            .args(["-ladapter", "-o"])
            .arg(&executable)
            .output()
            .expect("link failure-injected Ashe program");
        assert_success(&link, "sanitized LLVM link");

        let run = Command::new(&executable)
            .env(
                if cfg!(target_os = "macos") {
                    "DYLD_LIBRARY_PATH"
                } else {
                    "LD_LIBRARY_PATH"
                },
                &directory.0,
            )
            .env("ASHE_ADAPTER_RELEASE_LOG", &release_log)
            .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .output()
            .expect("run failure-injected Ashe program");
        assert!(
            !run.status.success(),
            "allocation failure must remain fatal"
        );
        assert_eq!(
            fs::read(&release_log).expect("read producer release log"),
            b"R"
        );
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(
            stderr.matches('F').count(),
            usize::from(fail_at == 2),
            "Ashe's copied buffer must be freed exactly once: {stderr}"
        );
        assert!(!stderr.contains("ERROR: AddressSanitizer"), "{stderr}");
        assert!(!stderr.contains("ERROR: LeakSanitizer"), "{stderr}");
        assert!(!stderr.contains("detected memory leaks"), "{stderr}");
        assert!(!stderr.contains("attempting double-free"), "{stderr}");
        assert!(
            !stderr.contains("attempting free on address which was not malloc()-ed"),
            "{stderr}"
        );
        assert!(!stderr.contains("runtime error:"), "{stderr}");
    }

    let release_log = directory.0.join("release-success.log");
    let llvm_path = directory.0.join("allocation-success.ll");
    fs::write(&llvm_path, with_fail_at(emitted.llvm_ir, 0)).expect("write allocation-counted LLVM");
    let executable = directory.0.join("allocation-success");
    let link = Command::new("clang")
        .args([
            "-g",
            "-O1",
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
            "-Wno-override-module",
            "-x",
            "ir",
        ])
        .arg(&llvm_path)
        .arg("-L")
        .arg(&directory.0)
        .args(["-ladapter", "-o"])
        .arg(&executable)
        .output()
        .expect("link allocation-counted Ashe program");
    assert_success(&link, "sanitized allocation-counted LLVM link");
    let run = Command::new(&executable)
        .env(
            if cfg!(target_os = "macos") {
                "DYLD_LIBRARY_PATH"
            } else {
                "LD_LIBRARY_PATH"
            },
            &directory.0,
        )
        .env("ASHE_ADAPTER_RELEASE_LOG", &release_log)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run allocation-counted Ashe program");
    assert_success(&run, "allocation-counted Ashe execution");
    assert_eq!(
        fs::read(release_log).expect("read producer release log"),
        b"R"
    );
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(
        stderr.matches('A').count(),
        2,
        "two Ashe allocations per returned String: {stderr}"
    );
    assert_eq!(
        stderr.matches('F').count(),
        1,
        "copied bytes are freed once at scope exit: {stderr}"
    );
    assert!(!stderr.contains("ERROR: AddressSanitizer"), "{stderr}");
    assert!(!stderr.contains("ERROR: LeakSanitizer"), "{stderr}");
    assert!(!stderr.contains("runtime error:"), "{stderr}");
}
