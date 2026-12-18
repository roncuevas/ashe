mod common;

use common::{NEXT_FILE_ID, Ordering, fs};
use std::path::PathBuf;
use std::process::{Command, Output};

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ashe-rust-string-{}-{id}", std::process::id()));
        fs::create_dir_all(path.join("Sources")).expect("create adapter fixture sources");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_success(output: &Output, description: &str) {
    assert!(
        output.status.success(),
        "{description} failed with {:?}: stdout={} stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn runtime_library_path_variable() -> &'static str {
    if cfg!(target_os = "macos") {
        "DYLD_LIBRARY_PATH"
    } else {
        "LD_LIBRARY_PATH"
    }
}

#[test]
fn cli_runs_imported_ashe_module_through_rust_string_adapter() {
    let directory = TempDirectory::new();
    let release_log = directory.0.join("release.log");
    let rust_source = directory.0.join("adapter.rs");
    fs::write(
        &rust_source,
        r#"
use std::{
    alloc::{GlobalAlloc, Layout, System},
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

const _: [(); 4] = [(); std::mem::size_of::<i32>()];
const _: [(); 8] = [(); std::mem::size_of::<u64>()];
const _: [(); 8] = [(); std::mem::size_of::<*const u8>()];
const _: [(); 8] = [(); std::mem::align_of::<u64>()];
static OVERSIZED_OUTPUT: u8 = 0;
static PANIC_DROP_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ALLOCATION_FAILURE_DROP_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
struct FailOnceAllocator;
static FAIL_NEXT_RUST_ALLOCATION: AtomicBool = AtomicBool::new(false);
unsafe impl GlobalAlloc for FailOnceAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if FAIL_NEXT_RUST_ALLOCATION.swap(false, Ordering::Relaxed) {
            return ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout); }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if FAIL_NEXT_RUST_ALLOCATION.swap(false, Ordering::Relaxed) {
            return ptr::null_mut();
        }
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static TEST_ALLOCATOR: FailOnceAllocator = FailOnceAllocator;
struct PanicBuffer(Vec<u8>);
impl Drop for PanicBuffer {
    fn drop(&mut self) {
        let _ = self.0.len();
        PANIC_DROP_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}
struct PartialOutput(Vec<u8>);
impl Drop for PartialOutput {
    fn drop(&mut self) {
        let _ = self.0.len();
        ALLOCATION_FAILURE_DROP_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(path) = std::env::var("ASHE_ADAPTER_RELEASE_LOG") {
            use std::io::Write;
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = file.write_all(b"D");
            }
        }
    }
}

unsafe fn transform(
    input: *const u8,
    input_length: u64,
    output: *mut *mut u8,
    output_length: *mut u64,
) -> i32 {
    if output.is_null() || output_length.is_null() { return 1; }
    unsafe { output.write(ptr::null_mut()); output_length.write(0); }
    if input.is_null() && input_length != 0 { return 1; }
    if input_length > isize::MAX as u64 { return 3; }
    let bytes = if input_length == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(input, input_length as usize) }
    };
    let text = match std::str::from_utf8(bytes) { Ok(text) => text, Err(_) => return 2 };
    if text == "panic" { panic!("contained sidecar panic"); }
    if text == "panic-after-allocation" {
        let _tracked = PanicBuffer(vec![7; 64]);
        panic!("contained panic drops an intermediate allocation");
    }
    if text == "reject" { return 256; }
    if text == "allocation-failure" {
        let partial = PartialOutput(vec![9; 64]);
        let mut result: Vec<u8> = Vec::new();
        FAIL_NEXT_RUST_ALLOCATION.store(true, Ordering::Relaxed);
        if result.try_reserve_exact(bytes.len() + 12).is_err() {
            drop(partial);
            return 257;
        }
    }
    if text == "oversized-output" {
        unsafe { output.write((&OVERSIZED_OUTPUT as *const u8).cast_mut()); output_length.write(i64::MAX as u64 + 1); }
        return 0;
    }
    let result = if text == "invalid-output" {
        vec![0xff]
    } else if text.is_empty() {
        Vec::new()
    } else {
        let mut value = b"normalized:".to_vec();
        value.extend_from_slice(bytes);
        value
    };
    if result.is_empty() { return 0; }
    let boxed = result.into_boxed_slice();
    let length = boxed.len() as u64;
    let data = Box::into_raw(boxed) as *mut u8;
    unsafe { output.write(data); output_length.write(length); }
    if text == "status-with-output" { return 256; }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_normalize(
    input: *const u8,
    input_length: u64,
    output: *mut *mut u8,
    output_length: *mut u64,
) -> i32 {
    std::panic::set_hook(Box::new(|_| {}));
    if output.is_null() {
        if !output_length.is_null() { unsafe { output_length.write(0); } }
        return 1;
    }
    if output_length.is_null() { unsafe { output.write(ptr::null_mut()); } return 1; }
    unsafe { output.write(ptr::null_mut()); output_length.write(0); }
    match catch_unwind(AssertUnwindSafe(|| unsafe {
        transform(input, input_length, output, output_length)
    })) {
        Ok(status) => status,
        Err(_) => { unsafe { output.write(ptr::null_mut()); output_length.write(0); } 256 }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_normalize_release(data: *mut u8, length: u64) {
    if data.is_null() && length == 0 { return; }
    if data.is_null() || length == 0 || length > isize::MAX as u64 { return; }
    unsafe { drop(Box::from_raw(ptr::slice_from_raw_parts_mut(data, length as usize))); }
    if let Ok(path) = std::env::var("ASHE_ADAPTER_RELEASE_LOG") {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(b"R");
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn adapter_panic_drop_count() -> u64 {
    PANIC_DROP_COUNT.load(std::sync::atomic::Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn adapter_allocation_failure_drop_count() -> u64 {
    ALLOCATION_FAILURE_DROP_COUNT.load(std::sync::atomic::Ordering::Relaxed)
}
"#,
    )
    .expect("write Rust adapter source");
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
        .expect("build Rust adapter cdylib");
    assert_success(&rust_build, "Rust adapter build");

    let c_consumer = directory.0.join("adapter_sanitizer.c");
    fs::write(
        &c_consumer,
        r#"
#include <assert.h>
#include <stdint.h>
#include <string.h>
_Static_assert(sizeof(int32_t) == 4, "status width");
_Static_assert(sizeof(uint64_t) == 8, "length width");
_Static_assert(sizeof(void *) == 8, "supported target pointer width");
int32_t adapter_normalize(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
void adapter_normalize_release(uint8_t *, uint64_t);
int main(void) {
    const uint8_t input[] = {'a', 0, 0xf0, 0x9f, 0x8c, 0x8d};
    const uint8_t expected[] = {'n','o','r','m','a','l','i','z','e','d',':','a',0,0xf0,0x9f,0x8c,0x8d};
    uint8_t *output = 0;
    uint64_t length = 0;
    assert(adapter_normalize(input, sizeof(input), &output, &length) == 0);
    assert(output != 0 && length == sizeof(expected));
    assert(memcmp(output, expected, sizeof(expected)) == 0);
    adapter_normalize_release(output, length);
    const uint8_t invalid[] = {0xff};
    output = (uint8_t *)1;
    length = 99;
    assert(adapter_normalize(invalid, sizeof(invalid), &output, &length) == 2);
    assert(output == 0 && length == 0);
    adapter_normalize_release(0, 0);
    return 0;
}
"#,
    )
    .expect("write sanitizer C consumer");
    let sanitized_consumer = directory.0.join("adapter_sanitizer");
    let sanitizer_build = Command::new("clang")
        .args(["-fsanitize=address,undefined", "-fno-omit-frame-pointer"])
        .arg(&c_consumer)
        .arg("-L")
        .arg(&directory.0)
        .args(["-ladapter", "-o"])
        .arg(&sanitized_consumer)
        .output()
        .expect("build sanitizer-instrumented adapter consumer");
    assert_success(&sanitizer_build, "sanitizer adapter consumer build");
    let sanitizer_run = Command::new(&sanitized_consumer)
        .env(runtime_library_path_variable(), &directory.0)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitizer-instrumented adapter consumer");
    assert_success(&sanitizer_run, "sanitizer adapter consumer execution");
    assert!(sanitizer_run.stderr.is_empty());

    let rust_consumer = directory.0.join("adapter_contract.rs");
    fs::write(
        &rust_consumer,
        r#"
const _: [(); 4] = [(); std::mem::size_of::<i32>()];
const _: [(); 8] = [(); std::mem::size_of::<u64>()];
const _: [(); 8] = [(); std::mem::size_of::<*const u8>()];
unsafe extern "C" {
    fn adapter_normalize(input: *const u8, input_length: u64, output: *mut *mut u8, output_length: *mut u64) -> i32;
    fn adapter_normalize_release(data: *mut u8, length: u64);
    fn adapter_panic_drop_count() -> u64;
    fn adapter_allocation_failure_drop_count() -> u64;
}
fn main() {
    let mut output = 1usize as *mut u8;
    let mut length = 99u64;
    assert_eq!(unsafe { adapter_normalize(std::ptr::null(), 0, &mut output, &mut length) }, 0);
    assert!(output.is_null() && length == 0);
    unsafe { adapter_normalize_release(std::ptr::null_mut(), 0); }
    output = 1usize as *mut u8;
    length = 99;
    assert_eq!(unsafe { adapter_normalize(std::ptr::null(), 1, &mut output, &mut length) }, 1);
    assert!(output.is_null() && length == 0);
    let invalid = [0xffu8];
    assert_eq!(unsafe { adapter_normalize(invalid.as_ptr(), 1, &mut output, &mut length) }, 2);
    assert!(output.is_null() && length == 0);
    let valid = [b'x'];
    assert_eq!(unsafe { adapter_normalize(valid.as_ptr(), u64::MAX, &mut output, &mut length) }, 3);
    assert!(output.is_null() && length == 0);
    length = 99;
    assert_eq!(unsafe { adapter_normalize(valid.as_ptr(), 1, std::ptr::null_mut(), &mut length) }, 1);
    assert_eq!(length, 0);
    output = 1usize as *mut u8;
    assert_eq!(unsafe { adapter_normalize(valid.as_ptr(), 1, &mut output, std::ptr::null_mut()) }, 1);
    assert!(output.is_null());
    let panic_input = b"panic-after-allocation";
    assert_eq!(unsafe { adapter_normalize(panic_input.as_ptr(), panic_input.len() as u64, &mut output, &mut length) }, 256);
    assert!(output.is_null() && length == 0);
    assert_eq!(unsafe { adapter_panic_drop_count() }, 1);
    let failure_input = b"allocation-failure";
    assert_eq!(unsafe { adapter_normalize(failure_input.as_ptr(), failure_input.len() as u64, &mut output, &mut length) }, 257);
    assert!(output.is_null() && length == 0);
    assert_eq!(unsafe { adapter_allocation_failure_drop_count() }, 1);
}
"#,
    )
    .expect("write Rust adapter contract consumer");
    let contract_executable = directory.0.join("adapter_contract");
    let contract_build = Command::new("rustc")
        .args(["--edition=2024"])
        .arg(&rust_consumer)
        .arg("-L")
        .arg(format!("native={}", directory.0.display()))
        .args(["-l", "dylib=adapter", "-o"])
        .arg(&contract_executable)
        .output()
        .expect("build Rust adapter contract consumer");
    assert_success(&contract_build, "Rust adapter contract consumer build");
    let contract_output = Command::new(&contract_executable)
        .env(runtime_library_path_variable(), &directory.0)
        .output()
        .expect("run Rust adapter contract consumer");
    assert_success(&contract_output, "Rust adapter contract consumer execution");

    let sources = directory.0.join("Sources");
    fs::write(
        sources.join("JSON.ashe"),
        r#"
public enum JsonError {
    case invalidArgument
    case invalidUtf8
    case lengthOutOfRange
    case rejected
    case allocationFailure
    case unknownFailure
}
public fn normalize(input: borrow String) throws JsonError -> String {
    return "generated signature body"
}
"#,
    )
    .expect("write generated Ashe adapter module");
    let entry_source = r#"
import JSON
fn normalizeDocument(document: String) throws JsonError -> String {
    return try normalize(document)
}
fn main() {
    do { print(try normalizeDocument("hello 🌎")) } catch error { print(error) }
    do { print(try normalizeDocument("x\0y")) } catch error { print(error) }
    do { print(try normalizeDocument("")) } catch error { print(error) }
    do { print(try normalizeDocument("reject")) } catch error { print(error) }
    do { print(try normalizeDocument("allocation-failure")) } catch error { print(error) }
    do { print(try normalizeDocument("panic")) } catch error { print(error) }
    do { print(try normalizeDocument("invalid-output")) } catch error { print(error) }
    do { print(try normalizeDocument("status-with-output")) } catch error { print(error) }
    do { print(try normalizeDocument("oversized-output")) } catch error { print(error) }
}
"#
    .replace("\\0", "\0");
    let entry_path = sources.join("main.ashe");
    fs::write(&entry_path, entry_source).expect("write Ashe consumer");
    fs::write(
        sources.join("main.asheffi"),
        "ashe-string-adapter 1\nfunction normalize\nsymbol adapter_normalize\nlibrary adapter\nthrows JsonError\nstatus 1 invalidArgument\nstatus 2 invalidUtf8\nstatus 3 lengthOutOfRange\nstatus 256 rejected\nstatus 257 allocationFailure\nunknown unknownFailure\n",
    )
    .expect("write generated adapter metadata");

    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(&entry_path)
        .env("LIBRARY_PATH", &directory.0)
        .env(runtime_library_path_variable(), &directory.0)
        .env("ASHE_ADAPTER_RELEASE_LOG", &release_log)
        .output()
        .expect("run CLI against Ashe/Rust generated adapter");
    assert_success(&output, "Ashe/Rust adapter execution");
    assert_eq!(
        output.stdout,
        "normalized:hello 🌎\nnormalized:x\0y\n\nJsonError.rejected\nJsonError.allocationFailure\nJsonError.rejected\nJsonError.invalidUtf8\nJsonError.rejected\nJsonError.unknownFailure\n".as_bytes()
    );
    assert!(output.stderr.is_empty());
    assert_eq!(
        fs::read(&release_log).expect("read exact Rust buffer release log"),
        b"RRDRR"
    );

    fs::write(
        sources.join("main.asheffi"),
        "ashe-string-adapter 1\nfunction normalize\nsymbol adapter_normalize\nlibrary adapter\nthrows JsonError\nstatus 1 invalidArgument\nstatus 2 invalidUtf8\nstatus 3 lengthOutOfRange\nstatus 4 rejected\nunknown unknownFailure\n",
    )
    .expect("write invalid adapter status metadata");
    let invalid_metadata = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(&entry_path)
        .output()
        .expect("check malformed generated adapter metadata");
    assert!(!invalid_metadata.status.success());
    assert!(
        String::from_utf8_lossy(&invalid_metadata.stderr)
            .contains("invalid generated adapter metadata")
    );
}

#[test]
fn adapter_uses_the_qualified_throws_enum_and_rejects_ambiguous_functions() {
    let directory = TempDirectory::new();
    let sources = directory.0.join("Sources");
    fs::write(
        sources.join("JSON.ashe"),
        r#"
public enum AdapterError {
    case invalidArgument
    case invalidUtf8
    case lengthOutOfRange
    case rejected
    case unknownFailure
}
public fn normalize(input: borrow String) throws AdapterError -> String {
    return input
}
"#,
    )
    .expect("write adapter module");
    fs::write(
        sources.join("AAA.ashe"),
        "private enum AdapterError { case unrelated }\n",
    )
    .expect("write a colliding private enum in an earlier module");
    let entry_path = sources.join("main.ashe");
    fs::write(&entry_path, "import JSON\nfn main() {}\n").expect("write entry module");
    fs::write(
        sources.join("main.asheffi"),
        "ashe-string-adapter 1\nfunction normalize\nsymbol adapter_normalize\nlibrary adapter\nthrows AdapterError\nstatus 1 invalidArgument\nstatus 2 invalidUtf8\nstatus 3 lengthOutOfRange\nstatus 256 rejected\nunknown unknownFailure\n",
    )
    .expect("write generated adapter metadata");

    let valid_adapter = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(&entry_path)
        .output()
        .expect("check adapter with a colliding error enum name");
    assert_success(
        &valid_adapter,
        "adapter resolves the enum named by the function's qualified throws type",
    );

    fs::write(
        sources.join("AAA.ashe"),
        r#"
private enum AdapterError { case unrelated }
private fn normalize(input: borrow String) throws AdapterError -> String {
    return input
}
"#,
    )
    .expect("add a colliding function target");
    let ambiguous_target = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(&entry_path)
        .output()
        .expect("check an ambiguous adapter function target");
    assert!(!ambiguous_target.status.success());
    assert!(
        String::from_utf8_lossy(&ambiguous_target.stderr)
            .contains("generated adapter function `normalize` is ambiguous"),
        "unexpected diagnostic: {}",
        String::from_utf8_lossy(&ambiguous_target.stderr)
    );
}
