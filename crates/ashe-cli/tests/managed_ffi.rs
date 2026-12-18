mod common;

use common::{NEXT_FILE_ID, Ordering, SourceFile};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ashe-managed-ffi-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create managed FFI temporary directory");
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
    directory.join(format!("libashe_managed_handle.{extension}"))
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

const RUST_HANDLE_LIBRARY: &str = r#"
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);
static BUFFERS: OnceLock<Mutex<HashMap<i64, Vec<u8>>>> = OnceLock::new();

fn buffers() -> &'static Mutex<HashMap<i64, Vec<u8>>> {
    BUFFERS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_buffer_create() -> i64 {
    let handle = match NEXT_HANDLE.fetch_update(
        Ordering::Relaxed,
        Ordering::Relaxed,
        |next| next.checked_add(1),
    ) {
        Ok(handle) => handle,
        Err(_) => return -2,
    };
    match buffers().lock() {
        Ok(mut buffers) => {
            buffers.insert(handle, b"A\xCE\xBB\0".to_vec());
            handle
        }
        Err(_) => -3,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_buffer_length(handle: i64) -> i64 {
    if handle <= 0 {
        return -1;
    }
    match buffers().lock() {
        Ok(buffers) => buffers.get(&handle).map_or(-1, |bytes| bytes.len() as i64),
        Err(_) => -3,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_buffer_byte(handle: i64, index: i64) -> i64 {
    if handle <= 0 || index < 0 {
        return -1;
    }
    match buffers().lock() {
        Ok(buffers) => buffers
            .get(&handle)
            .and_then(|bytes| bytes.get(usize::try_from(index).ok()?))
            .map_or(-1, |byte| i64::from(*byte)),
        Err(_) => -3,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_buffer_release(handle: i64) -> i64 {
    if handle <= 0 {
        return -1;
    }
    match buffers().lock() {
        Ok(mut buffers) => {
            if buffers.remove(&handle).is_some() { 0 } else { -1 }
        }
        Err(_) => -3,
    }
}
"#;

#[test]
fn opaque_rust_buffer_handle_has_explicit_owner_lifetime_and_utf8_bytes() {
    let directory = TempDirectory::new();
    let rust_source = directory.0.join("managed_handle.rs");
    fs::write(&rust_source, RUST_HANDLE_LIBRARY).expect("write Rust handle library");
    let rust_build = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--crate-type=cdylib")
        .arg("--crate-name=ashe_managed_handle")
        .arg(&rust_source)
        .arg("--out-dir")
        .arg(&directory.0)
        .output()
        .expect("build Rust opaque-handle cdylib");
    assert_success(&rust_build, "Rust handle library build");

    let source = SourceFile::new(
        r#"
foreign "C" from "ashe_managed_handle" {
    fn rust_buffer_create() -> Int
    fn rust_buffer_length(handle: Int) -> Int
    fn rust_buffer_byte(handle: Int, index: Int) -> Int
    fn rust_buffer_release(handle: Int) -> Int
}

fn main() {
    const handle = unsafe { rust_buffer_create() }
    const alias = handle
    print(unsafe { rust_buffer_length(handle) })
    print(unsafe { rust_buffer_byte(handle, 0) })
    print(unsafe { rust_buffer_byte(handle, 1) })
    print(unsafe { rust_buffer_byte(handle, 2) })
    print(unsafe { rust_buffer_byte(handle, 3) })
    print(unsafe { rust_buffer_byte(handle, -1) })
    print(unsafe { rust_buffer_byte(handle, 4) })
    print(unsafe { rust_buffer_length(999) })
    print(unsafe { rust_buffer_release(handle) })
    print(unsafe { rust_buffer_length(alias) })
    print(unsafe { rust_buffer_byte(alias, 0) })
    print(unsafe { rust_buffer_release(alias) })
    const next = unsafe { rust_buffer_create() }
    print(unsafe { rust_buffer_length(alias) })
    print(unsafe { rust_buffer_length(next) })
    print(unsafe { rust_buffer_release(next) })
}
"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .current_dir(&directory.0)
        .env("LIBRARY_PATH", &directory.0)
        .env(runtime_library_path_variable(), &directory.0)
        .output()
        .expect("run Ashe opaque-handle consumer");
    assert_success(&output, "Ashe managed-handle consumer");
    assert_eq!(
        output.stdout,
        b"4\n65\n206\n187\n0\n-1\n-1\n-1\n0\n-1\n-1\n-1\n-1\n4\n0\n"
    );
    assert!(output.stderr.is_empty());

    let c_source = directory.0.join("sanitized_consumer.c");
    fs::write(
        &c_source,
        r#"
#include <stdint.h>
_Static_assert(sizeof(int64_t) == 8 && _Alignof(int64_t) == 8, "handle ABI");
extern int64_t rust_buffer_create(void);
extern int64_t rust_buffer_length(int64_t);
extern int64_t rust_buffer_byte(int64_t, int64_t);
extern int64_t rust_buffer_release(int64_t);

int main(void) {
    int64_t handle = rust_buffer_create();
    if (handle <= 0 || rust_buffer_length(handle) != 4) return 1;
    if (rust_buffer_byte(handle, 0) != 65) return 2;
    if (rust_buffer_byte(handle, 1) != 206) return 3;
    if (rust_buffer_byte(handle, 2) != 187) return 4;
    if (rust_buffer_byte(handle, 3) != 0) return 5;
    if (rust_buffer_byte(handle, -1) != -1) return 6;
    if (rust_buffer_byte(handle, 4) != -1) return 7;
    if (rust_buffer_length(999) != -1) return 8;
    if (rust_buffer_release(handle) != 0) return 9;
    if (rust_buffer_length(handle) != -1) return 10;
    if (rust_buffer_release(handle) != -1) return 11;
    int64_t next = rust_buffer_create();
    if (next <= handle || rust_buffer_length(handle) != -1) return 12;
    if (rust_buffer_length(next) != 4 || rust_buffer_release(next) != 0) return 13;
    return 0;
}
"#,
    )
    .expect("write sanitized C handle consumer");
    let sanitized_executable = directory.0.join("sanitized_consumer");
    let library = shared_library_path(&directory.0);
    let compile = Command::new("clang")
        .arg("-std=c11")
        .arg("-g")
        .arg("-O1")
        .arg("-fsanitize=address,undefined")
        .arg("-fno-omit-frame-pointer")
        .arg(&c_source)
        .arg(&library)
        .arg(format!("-Wl,-rpath,{}", directory.0.display()))
        .arg("-o")
        .arg(&sanitized_executable)
        .output()
        .expect("compile ASan/UBSan C handle consumer");
    assert_success(&compile, "sanitized C handle consumer compile");
    let asan_options = if cfg!(target_os = "macos") {
        "halt_on_error=1"
    } else {
        "detect_leaks=1:halt_on_error=1"
    };
    let sanitized = Command::new(&sanitized_executable)
        .env("ASAN_OPTIONS", asan_options)
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run ASan/UBSan C handle consumer");
    assert_success(&sanitized, "sanitized C handle consumer execution");
    assert!(sanitized.stdout.is_empty());
    assert!(sanitized.stderr.is_empty());
}
