mod common;

use common::{NEXT_FILE_ID, Ordering, SourceFile};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ashe-rust-ffi-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create Rust FFI temporary directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn shared_library_path(directory: &std::path::Path, stem: &str) -> PathBuf {
    let extension = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    directory.join(format!("lib{stem}.{extension}"))
}

fn runtime_library_path_variable() -> &'static str {
    if cfg!(target_os = "macos") {
        "DYLD_LIBRARY_PATH"
    } else {
        "LD_LIBRARY_PATH"
    }
}

fn assert_success(output: &std::process::Output, description: &str) {
    assert!(
        output.status.success(),
        "{description} failed with {:?}: stdout={} stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn rust_and_ashe_exchange_scalar_values_and_statuses_without_unwinding() {
    let directory = TempDirectory::new();
    let rust_library_source = directory.0.join("rust_library.rs");
    fs::write(
        &rust_library_source,
        r#"
const _: [(); 8] = [(); std::mem::size_of::<i64>()];
const _: [(); 8] = [(); std::mem::align_of::<i64>()];
const _: [(); 8] = [(); std::mem::size_of::<f64>()];
const _: [(); 8] = [(); std::mem::align_of::<f64>()];

#[unsafe(no_mangle)]
pub extern "C" fn rust_add(lhs: i64, rhs: i64) -> i64 { lhs + rhs }

#[unsafe(no_mangle)]
pub extern "C" fn rust_scale(value: f64) -> f64 { value * 2.0 }

#[unsafe(no_mangle)]
pub extern "C" fn rust_status(value: i64) -> i64 {
    let result: Result<(), i64> = if value == 0 { Ok(()) } else { Err(value) };
    result.map_or_else(|error| error, |_| 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_caught_panic() -> i64 {
    std::panic::set_hook(Box::new(|_| {}));
    std::panic::catch_unwind(|| panic!("contained Rust panic"))
        .map_or(255, |_| 0)
}
"#,
    )
    .expect("write Rust C ABI wrapper");
    let rust_library = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--crate-type=cdylib")
        .arg("--crate-name=ashe_rust_stage_b")
        .arg(&rust_library_source)
        .arg("--out-dir")
        .arg(&directory.0)
        .output()
        .expect("build Rust cdylib");
    assert_success(&rust_library, "Rust cdylib build");

    let ashe_source = SourceFile::new(
        r#"
@export(abi: "C", name: "ashe_add")
fn ashe_add(lhs: Int, rhs: Int) -> Int { return lhs + rhs }

@export(abi: "C", name: "ashe_scale")
fn ashe_scale(value: Float64) -> Float64 { return value * 2.0 }

@export(abi: "C", name: "ashe_status")
fn ashe_status(value: Int) -> Int { return value }

foreign "C" from "ashe_rust_stage_b" {
    fn rust_add(lhs: Int, rhs: Int) -> Int
    fn rust_scale(value: Float64) -> Float64
    fn rust_status(value: Int) -> Int
    fn rust_caught_panic() -> Int
}

fn main() {
    print(unsafe { rust_add(20, 22) })
    print(unsafe { rust_scale(1.25) })
    print(unsafe { rust_status(0) })
    print(unsafe { rust_status(17) })
    print(unsafe { rust_caught_panic() })
}
"#,
    );
    let ashe_library = shared_library_path(&directory.0, "ashe_rust_to_ashe");
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(ashe_source.path())
        .arg("--library")
        .arg("-o")
        .arg(&ashe_library)
        .env("LIBRARY_PATH", &directory.0)
        .output()
        .expect("build Ashe shared library for the Rust consumer");
    assert_success(&build, "Ashe library build");

    let rust_consumer = directory.0.join("consumer.rs");
    fs::write(
        &rust_consumer,
        r#"
const _: [(); 8] = [(); std::mem::size_of::<i64>()];
const _: [(); 8] = [(); std::mem::align_of::<i64>()];
const _: [(); 8] = [(); std::mem::size_of::<f64>()];
const _: [(); 8] = [(); std::mem::align_of::<f64>()];

#[link(name = "ashe_rust_to_ashe")]
unsafe extern "C" {
    fn ashe_add(lhs: i64, rhs: i64) -> i64;
    fn ashe_scale(value: f64) -> f64;
    fn ashe_status(value: i64) -> i64;
}

fn status_result(status: i64) -> Result<(), i64> {
    if status == 0 { Ok(()) } else { Err(status) }
}

fn main() {
    let sum = unsafe { ashe_add(40, 2) };
    let scaled = unsafe { ashe_scale(1.25) };
    let success = status_result(unsafe { ashe_status(0) });
    let failure = status_result(unsafe { ashe_status(23) });
    println!("{sum}");
    println!("{scaled}");
    println!("{}", success.is_ok());
    println!("{}", failure.unwrap_err());
}
"#,
    )
    .expect("write Rust consumer");
    let executable = directory.0.join("rust_consumer");
    let mut consumer_build = Command::new("rustc");
    consumer_build
        .arg("--edition=2024")
        .arg(&rust_consumer)
        .arg("-L")
        .arg(format!("native={}", directory.0.display()))
        .arg("-l")
        .arg("dylib=ashe_rust_to_ashe");
    if cfg!(target_os = "linux") {
        // GNU ld must resolve the Ashe shared library's own Rust cdylib
        // dependency while linking the consumer, before runtime search paths
        // are relevant.
        consumer_build.arg("-C").arg(format!(
            "link-arg=-Wl,-rpath-link,{}",
            directory.0.display()
        ));
    }
    let compile = consumer_build
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("compile Rust consumer");
    assert_success(&compile, "Rust consumer compile");
    let output = Command::new(&executable)
        .env(runtime_library_path_variable(), &directory.0)
        .output()
        .expect("run Rust consumer of Ashe");
    assert_success(&output, "Rust consumer execution");
    assert_eq!(output.stdout, b"42\n2.5\ntrue\n23\n");
    assert!(output.stderr.is_empty());

    let ashe_caller = SourceFile::new(
        "foreign \"C\" from \"ashe_rust_stage_b\" { fn rust_add(lhs: Int, rhs: Int) -> Int fn rust_scale(value: Float64) -> Float64 fn rust_status(value: Int) -> Int fn rust_caught_panic() -> Int }\nfn main() { print(unsafe { rust_add(20, 22) }) print(unsafe { rust_scale(1.25) }) print(unsafe { rust_status(0) }) print(unsafe { rust_status(17) }) print(unsafe { rust_caught_panic() }) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(ashe_caller.path())
        .current_dir(&directory.0)
        .env("LIBRARY_PATH", &directory.0)
        .env(runtime_library_path_variable(), &directory.0)
        .output()
        .expect("run Ashe caller of the Rust wrapper");
    assert_success(&output, "Ashe consumer execution");
    assert_eq!(output.stdout, b"42\n2.5\n0\n17\n255\n");
    assert!(output.stderr.is_empty());
}
