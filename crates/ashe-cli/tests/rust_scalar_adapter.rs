mod common;

use common::{NEXT_FILE_ID, Ordering, fs};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const RUST_API: &str = include_str!("fixtures/rust_scalar_api/src/lib.rs");
const RUST_API_MANIFEST: &str = include_str!("fixtures/rust_scalar_api/Cargo.toml");

const SIDECAR: &str = r#"
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(panic = "abort")]
compile_error!("Ashe scalar adapters require panic=unwind");

use std::panic::{UnwindSafe, catch_unwind};

unsafe fn with_i64(output: *mut i64, operation: impl FnOnce() -> i64 + UnwindSafe) -> i32 {
    if output.is_null() {
        return 1;
    }
    // SAFETY: the C adapter contract requires a live, aligned, writable output slot.
    unsafe { output.write(0); }
    match catch_unwind(operation) {
        Ok(value) => {
            // SAFETY: this writes to the same caller-provided output slot after success.
            unsafe { output.write(value); }
            0
        }
        Err(_) => 256,
    }
}

unsafe fn with_f64(output: *mut f64, operation: impl FnOnce() -> f64 + UnwindSafe) -> i32 {
    if output.is_null() {
        return 1;
    }
    // SAFETY: the C adapter contract requires a live, aligned, writable output slot.
    unsafe { output.write(0.0); }
    match catch_unwind(operation) {
        Ok(value) => {
            // SAFETY: this writes to the same caller-provided output slot after success.
            unsafe { output.write(value); }
            0
        }
        Err(_) => 256,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_add(left: i64, right: i64, output: *mut i64) -> i32 {
    // SAFETY: forwarded C callers must satisfy the adapter output-slot contract.
    unsafe { with_i64(output, || rust_scalar_api_fixture::add(left, right)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_scale(value: f64, output: *mut f64) -> i32 {
    // SAFETY: forwarded C callers must satisfy the adapter output-slot contract.
    unsafe { with_f64(output, || rust_scalar_api_fixture::scale(value)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn adapter_record() -> i32 {
    match catch_unwind(rust_scalar_api_fixture::record) {
        Ok(()) => 0,
        Err(_) => 256,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_panic_value(output: *mut i64) -> i32 {
    // SAFETY: forwarded C callers must satisfy the adapter output-slot contract.
    unsafe { with_i64(output, rust_scalar_api_fixture::panic_value) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_reject(_value: i64, output: *mut i64) -> i32 {
    if output.is_null() {
        return 1;
    }
    // SAFETY: the C adapter contract requires a live, aligned, writable output slot.
    unsafe { output.write(0); }
    257
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_unknown(_value: i64, output: *mut i64) -> i32 {
    if output.is_null() {
        return 1;
    }
    // SAFETY: the C adapter contract requires a live, aligned, writable output slot.
    unsafe { output.write(0); }
    999
}

#[unsafe(no_mangle)]
pub extern "C" fn adapter_record_count() -> u64 {
    rust_scalar_api_fixture::record_count() as u64
}
"#;

const RUST_MODULE: &str = r#"
public enum RustBridgeError {
    case invalidArgument
    case panicked
    case rejected
    case adapterFailure
}

public fn add(left: Int, right: Int) throws RustBridgeError -> Int { return 0 }
public fn scale(value: Float64) throws RustBridgeError -> Float64 { return 0.0 }
public fn record() throws RustBridgeError {}
public fn panicValue() throws RustBridgeError -> Int { return 0 }
public fn reject(value: Int) throws RustBridgeError -> Int { return value }
public fn unknown(value: Int) throws RustBridgeError -> Int { return value }
public fn unsupported(value: String) throws RustBridgeError -> String { return value }
"#;

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "ashe-rust-scalar-adapter-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("Sources")).expect("create Ashe fixture sources");
        fs::write(
            root.join("Package.ashe"),
            "package \"ScalarDemo\" { version \"0.1.0\" }",
        )
        .expect("write Ashe package manifest");
        fs::write(root.join("Sources/RustApi.ashe"), RUST_MODULE)
            .expect("write typed Ashe adapter module");
        fs::write(
            root.join("Sources/Other.ashe"),
            "private enum RustBridgeError { case unrelated }\n",
        )
        .expect("write colliding short error enum in another module");
        fs::create_dir_all(root.join("Fixture/rust_scalar_api/src"))
            .expect("create unmodified Rust fixture");
        fs::write(
            root.join("Fixture/rust_scalar_api/Cargo.toml"),
            RUST_API_MANIFEST,
        )
        .expect("copy unmodified fixture manifest");
        fs::write(root.join("Fixture/rust_scalar_api/src/lib.rs"), RUST_API)
            .expect("copy unmodified fixture source");

        let sidecar = root.join("Generated/ScalarAdapter");
        fs::create_dir_all(sidecar.join("src")).expect("create generated sidecar");
        fs::write(
            sidecar.join("Cargo.toml"),
            "[package]\nname = \"ashe_scalar_test_adapter\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nrust_scalar_api_fixture = { path = \"../../Fixture/rust_scalar_api\" }\n\n[workspace]\n\n[profile.dev]\npanic = \"unwind\"\n\n[profile.release]\npanic = \"unwind\"\n",
        )
        .expect("write isolated generated sidecar manifest");
        fs::write(sidecar.join("src/lib.rs"), SIDECAR).expect("write Rust adapter sidecar");
        Self(root)
    }

    fn build_sidecar(&self) -> PathBuf {
        let manifest = self.0.join("Generated/ScalarAdapter/Cargo.toml");
        let lock = Command::new("cargo")
            .args(["generate-lockfile", "--offline", "--manifest-path"])
            .arg(&manifest)
            .output()
            .expect("generate sidecar Cargo.lock");
        assert_success(&lock, "sidecar lockfile generation");
        assert!(manifest.with_file_name("Cargo.lock").is_file());

        let target = self.0.join("Generated/ScalarAdapter/target");
        let build = Command::new("cargo")
            .args(["build", "--locked", "--offline", "--manifest-path"])
            .arg(&manifest)
            .arg("--target-dir")
            .arg(&target)
            .output()
            .expect("build panic-contained Rust sidecar with Cargo");
        assert_success(&build, "sidecar Cargo build");

        let abort_target = self.0.join("Generated/ScalarAdapter/target-abort");
        let abort_build = Command::new("cargo")
            .args(["check", "--locked", "--offline", "--manifest-path"])
            .arg(&manifest)
            .arg("--target-dir")
            .arg(abort_target)
            .env("CARGO_PROFILE_DEV_PANIC", "abort")
            .output()
            .expect("verify sidecar rejects panic=abort");
        assert!(!abort_build.status.success());
        assert!(
            String::from_utf8_lossy(&abort_build.stderr)
                .contains("Ashe scalar adapters require panic=unwind"),
            "panic=abort rejection did not come from the generated compile-time guard: {}",
            String::from_utf8_lossy(&abort_build.stderr)
        );

        let extension = if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        };
        target
            .join("debug")
            .join(format!("libashe_scalar_test_adapter.{extension}"))
    }

    fn run_consumer(&self, function: &str, symbol: &str, source: &str) -> Output {
        fs::write(
            self.0.join("Sources/main.ashe"),
            format!("import Other\n{source}"),
        )
        .expect("write Ashe consumer");
        fs::write(
            self.0.join("Sources/main.asheffi"),
            format!(
                "ashe-rust-scalar-adapter 1\nmodule RustApi\nfunction {function}\nsymbol {symbol}\nlibrary ashe_scalar_test_adapter\nthrows RustBridgeError\nstatus 1 invalidArgument\nstatus 256 panicked\nstatus 257 rejected\nunknown adapterFailure\n"
            ),
        )
        .expect("write scalar adapter metadata");
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("run")
            .arg(self.0.join("Sources/main.ashe"))
            .env(
                "LIBRARY_PATH",
                self.0.join("Generated/ScalarAdapter/target/debug"),
            )
            .env(
                runtime_library_path_variable(),
                self.0.join("Generated/ScalarAdapter/target/debug"),
            )
            .output()
            .expect("run Ashe CLI consumer")
    }

    fn check(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(self.0.join("Sources/main.ashe"))
            .output()
            .expect("check Ashe adapter metadata")
    }

    fn build(&self, output_path: &Path) -> Output {
        let library_directory = self.0.join("Generated/ScalarAdapter/target/debug");
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("build")
            .arg(self.0.join("Sources/main.ashe"))
            .arg("-o")
            .arg(output_path)
            .env("LIBRARY_PATH", &library_directory)
            .env(runtime_library_path_variable(), library_directory)
            .output()
            .expect("build Ashe scalar adapter consumer")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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
fn cli_calls_rust_scalar_sidecar_with_typed_errors_and_contained_panics() {
    let project = Project::new();
    let library = project.build_sidecar();
    assert!(library.is_file(), "Cargo did not produce {library:?}");
    assert_eq!(
        fs::read(project.0.join("Fixture/rust_scalar_api/src/lib.rs")).unwrap(),
        RUST_API.as_bytes(),
        "sidecar generation must leave the Rust fixture source unchanged"
    );

    let scenarios = [
        (
            "add",
            "adapter_add",
            "import RustApi\nfn main() { do { print(try add(20, 22)) } catch error { print(error) } }\n",
            "42\n",
            "",
        ),
        (
            "scale",
            "adapter_scale",
            "import RustApi\nfn main() { do { print(try scale(1.5)) } catch error { print(error) } }\n",
            "3.75\n",
            "",
        ),
        (
            "record",
            "adapter_record",
            "import RustApi\nfn main() { do { try record()\n print(\"unit-ok\") } catch error { print(error) } }\n",
            "unit-ok\n",
            "",
        ),
        (
            "panicValue",
            "adapter_panic_value",
            "import RustApi\nfn main() { do { print(try panicValue()) } catch error { print(error) } }\n",
            "RustBridgeError.panicked\n",
            "panicked",
        ),
        (
            "reject",
            "adapter_reject",
            "import RustApi\nfn main() { do { print(try reject(1)) } catch error { print(error) } }\n",
            "RustBridgeError.rejected\n",
            "",
        ),
        (
            "unknown",
            "adapter_unknown",
            "import RustApi\nfn main() { do { print(try unknown(1)) } catch error { print(error) } }\n",
            "RustBridgeError.adapterFailure\n",
            "",
        ),
    ];
    for (function, symbol, source, expected, expected_stderr) in scenarios {
        let output = project.run_consumer(function, symbol, source);
        assert_success(&output, &format!("Ashe consumer `{function}`"));
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        if expected_stderr.is_empty() {
            assert!(output.stderr.is_empty());
        } else {
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(expected_stderr),
                "expected stderr to contain `{expected_stderr}`, got: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    let forward_source = "import RustApi\nfn forward() throws RustBridgeError = try record()\nfn main() { do { try forward()\n print(\"forward-ok\") } catch error { print(error) } }\n";
    let run = project.run_consumer("record", "adapter_record", forward_source);
    assert_success(&run, "Ashe run for unit expression-body forwarding");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "forward-ok\n");
    assert!(run.stderr.is_empty());
    let check = project.check();
    assert_success(&check, "Ashe check for unit expression-body forwarding");
    let executable = project.0.join("Generated/forward-unit");
    let build = project.build(&executable);
    assert_success(&build, "Ashe build for unit expression-body forwarding");
    let built_run = Command::new(&executable)
        .env(
            "LIBRARY_PATH",
            project.0.join("Generated/ScalarAdapter/target/debug"),
        )
        .env(
            runtime_library_path_variable(),
            project.0.join("Generated/ScalarAdapter/target/debug"),
        )
        .output()
        .expect("run built Ashe unit expression-body consumer");
    assert_success(&built_run, "built Ashe unit expression-body consumer");
    assert_eq!(String::from_utf8_lossy(&built_run.stdout), "forward-ok\n");
    assert!(built_run.stderr.is_empty());

    fs::write(
        project.0.join("Sources/main.ashe"),
        "import Other\nimport RustApi\nfn main() {}\n",
    )
    .expect("write metadata negative-case consumer");
    fs::write(
        project.0.join("Sources/main.asheffi"),
        "ashe-rust-scalar-adapter 1\nmodule RustApi\nfunction unsupported\nsymbol adapter_add\nlibrary ashe_scalar_test_adapter\nthrows RustBridgeError\nstatus 1 invalidArgument\nstatus 256 panicked\nunknown adapterFailure\n",
    )
    .expect("write invalid scalar adapter metadata");
    let invalid_abi = project.check();
    assert!(!invalid_abi.status.success());
    assert!(
        String::from_utf8_lossy(&invalid_abi.stderr).contains("signature does not match"),
        "unexpected invalid-signature diagnostic: {}",
        String::from_utf8_lossy(&invalid_abi.stderr)
    );

    test_sanitized_c_consumer(&project.0);
}

fn test_sanitized_c_consumer(root: &Path) {
    let source = root.join("Generated/ScalarAdapter/contract.c");
    fs::write(
        &source,
        r#"
#include <assert.h>
#include <stdint.h>
int32_t adapter_add(int64_t left, int64_t right, int64_t *output);
int32_t adapter_scale(double value, double *output);
int32_t adapter_record(void);
uint64_t adapter_record_count(void);
int32_t adapter_panic_value(int64_t *output);
int32_t adapter_reject(int64_t value, int64_t *output);
int32_t adapter_unknown(int64_t value, int64_t *output);
int main(void) {
    int64_t output = -1;
    assert(adapter_add(20, 22, &output) == 0 && output == 42);
    assert(adapter_add(20, 22, 0) == 1);
    double float_output = 0.0;
    assert(adapter_scale(1.5, &float_output) == 0 && float_output == 3.75);
    output = -1;
    assert(adapter_panic_value(&output) == 256 && output == 0);
    output = -1;
    assert(adapter_reject(1, &output) == 257 && output == 0);
    output = -1;
    assert(adapter_unknown(1, &output) == 999 && output == 0);
    assert(adapter_record() == 0);
    assert(adapter_record_count() == 1);
    return 0;
}
"#,
    )
    .expect("write scalar ABI C contract consumer");
    let executable = root.join("Generated/ScalarAdapter/contract");
    let target = root.join("Generated/ScalarAdapter/target/debug");
    let build = Command::new("clang")
        .args(["-fsanitize=address,undefined", "-fno-omit-frame-pointer"])
        .arg(&source)
        .arg("-L")
        .arg(&target)
        .args(["-lashe_scalar_test_adapter", "-o"])
        .arg(&executable)
        .output()
        .expect("build sanitized scalar C consumer");
    assert_success(&build, "sanitized C consumer build");
    let run = Command::new(executable)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .env(runtime_library_path_variable(), target)
        .output()
        .expect("run sanitized scalar C consumer");
    assert_success(&run, "sanitized C consumer execution");
    assert!(
        String::from_utf8_lossy(&run.stderr)
            .contains("fixture panic for scalar adapter containment test"),
        "the preserved panic hook should be allowed to report: {}",
        String::from_utf8_lossy(&run.stderr)
    );
}
