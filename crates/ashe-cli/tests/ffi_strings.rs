mod common;

use common::{NEXT_FILE_ID, Ordering};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ashe-ffi-strings-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create String FFI temporary directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn shared_library_path(directory: &Path) -> PathBuf {
    let extension = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    directory.join(format!("libashe_string_export.{extension}"))
}

fn runtime_library_path_variable() -> &'static str {
    if cfg!(target_os = "macos") {
        "DYLD_LIBRARY_PATH"
    } else {
        "LD_LIBRARY_PATH"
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

#[test]
fn c_and_rust_consumers_call_the_length_delimited_ashe_string_export() {
    let directory = TempDirectory::new();
    let source = directory.0.join("strings.ashe");
    fs::write(
        &source,
        r#"
@export(abi: "C", name: "ashe_transform")
fn transform(input: borrow String) -> String {
    return "A:\(input)"
}
"#,
    )
    .expect("write String export source");

    let library = shared_library_path(&directory.0);
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(&source)
        .arg("--library")
        .arg("-o")
        .arg(&library)
        .output()
        .expect("build Ashe String shared library");
    assert_success(&build, "Ashe String library build");

    let c_source = directory.0.join("c_consumer.c");
    fs::write(
        &c_source,
        r#"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

_Static_assert(sizeof(uint64_t) == 8, "wire length must be 64 bits");
int32_t ashe_transform(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
void ashe_transform_release(uint8_t *, uint64_t);

int main(void) {
    const uint8_t input[] = {'x', 0, 0xF0, 0x9F, 0x8C, 0x8D};
    const uint8_t expected[] = {'A', ':', 'x', 0, 0xF0, 0x9F, 0x8C, 0x8D};
    uint8_t *output = NULL;
    uint64_t length = 0;
    assert(ashe_transform(input, sizeof(input), &output, &length) == 0);
    assert(length == sizeof(expected));
    assert(memcmp(output, expected, sizeof(expected)) == 0);
    ashe_transform_release(output, length);

    output = (uint8_t *)1;
    length = 99;
    assert(ashe_transform(NULL, 0, &output, &length) == 0);
    assert(length == 2 && memcmp(output, "A:", 2) == 0);
    ashe_transform_release(output, length);
    ashe_transform_release(NULL, 0);

    const uint8_t invalid_utf8[] = {0xC0, 0xAF};
    output = (uint8_t *)1;
    length = 99;
    assert(ashe_transform(invalid_utf8, sizeof(invalid_utf8), &output, &length) == 2);
    assert(output == NULL && length == 0);
    assert(ashe_transform(NULL, 1, &output, &length) == 1);
    assert(output == NULL && length == 0);

    const uint8_t one_byte[] = {'x'};
    assert(ashe_transform(one_byte, UINT64_MAX, &output, &length) == 3);
    assert(output == NULL && length == 0);

    length = 99;
    assert(ashe_transform(one_byte, 1, NULL, &length) == 1);
    assert(length == 0);
    output = (uint8_t *)1;
    assert(ashe_transform(one_byte, 1, &output, NULL) == 1);
    assert(output == NULL);
    assert(ashe_transform(one_byte, 1, NULL, NULL) == 1);
    puts("C_OK");
    return 0;
}
"#,
    )
    .expect("write C String consumer");
    let c_executable = directory.0.join("c_consumer");
    let c_build = Command::new("clang")
        .arg(&c_source)
        .arg("-L")
        .arg(&directory.0)
        .arg("-lashe_string_export")
        .arg("-o")
        .arg(&c_executable)
        .output()
        .expect("compile C String consumer");
    assert_success(&c_build, "C consumer link");
    let c_run = Command::new(&c_executable)
        .env(runtime_library_path_variable(), &directory.0)
        .output()
        .expect("run C String consumer");
    assert_success(&c_run, "C consumer execution");
    assert_eq!(c_run.stdout, b"C_OK\n");
    assert!(c_run.stderr.is_empty());

    let rust_source = directory.0.join("rust_consumer.rs");
    fs::write(
        &rust_source,
        r#"
const _: [(); 8] = [(); std::mem::size_of::<u64>()];

#[link(name = "ashe_string_export")]
unsafe extern "C" {
    fn ashe_transform(input: *const u8, length: u64, output: *mut *mut u8, output_length: *mut u64) -> i32;
    fn ashe_transform_release(data: *mut u8, length: u64);
}

fn call(input: *const u8, length: u64) -> (i32, Vec<u8>) {
    let mut output = std::ptr::null_mut();
    let mut output_length = 0;
    let status = unsafe { ashe_transform(input, length, &mut output, &mut output_length) };
    if status != 0 || output.is_null() {
        assert!(output.is_null());
        assert_eq!(output_length, 0);
        return (status, Vec::new());
    }
    let bytes = unsafe { std::slice::from_raw_parts(output, output_length as usize) }.to_vec();
    unsafe { ashe_transform_release(output, output_length) };
    (status, bytes)
}

fn main() {
    let input = [b'x', 0, 0xF0, 0x9F, 0x8C, 0x8D];
    assert_eq!(call(input.as_ptr(), input.len() as u64), (0, vec![b'A', b':', b'x', 0, 0xF0, 0x9F, 0x8C, 0x8D]));
    assert_eq!(call(std::ptr::null(), 0), (0, b"A:".to_vec()));
    assert_eq!(call([0xC0, 0xAF].as_ptr(), 2), (2, Vec::new()));
    assert_eq!(call(std::ptr::null(), 1), (1, Vec::new()));
    assert_eq!(call(input.as_ptr(), u64::MAX), (3, Vec::new()));

    let mut output_length = 99;
    assert_eq!(unsafe { ashe_transform(input.as_ptr(), 1, std::ptr::null_mut(), &mut output_length) }, 1);
    assert_eq!(output_length, 0);
    let mut output = 1usize as *mut u8;
    assert_eq!(unsafe { ashe_transform(input.as_ptr(), 1, &mut output, std::ptr::null_mut()) }, 1);
    assert!(output.is_null());
    unsafe { ashe_transform_release(std::ptr::null_mut(), 0) };
    println!("RUST_OK");
}
"#,
    )
    .expect("write Rust String consumer");
    let rust_executable = directory.0.join("rust_consumer");
    let rust_build = Command::new("rustc")
        .arg("--edition=2024")
        .arg(&rust_source)
        .arg("-L")
        .arg(format!("native={}", directory.0.display()))
        .arg("-o")
        .arg(&rust_executable)
        .output()
        .expect("compile Rust String consumer");
    assert_success(&rust_build, "Rust consumer link");
    let rust_run = Command::new(&rust_executable)
        .env(runtime_library_path_variable(), &directory.0)
        .output()
        .expect("run Rust String consumer");
    assert_success(&rust_run, "Rust consumer execution");
    assert_eq!(rust_run.stdout, b"RUST_OK\n");
    assert!(rust_run.stderr.is_empty());
}
