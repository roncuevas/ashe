//! Float32 at the Rust scalar adapter boundary.
//!
//! The adapter ABI is `Int`/`Float64` only. A generated scalar adapter whose
//! Ashe signature uses `Float32` must be rejected explicitly, while the same
//! shape with `Float64` is accepted. The control keeps the negative case from
//! passing for an unrelated reason.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const MANIFEST: &str = "ashe-rust-scalar-adapter 1\nmodule RustApi\nfunction scale\nsymbol adapter_scale\nlibrary ashe_scalar_test_adapter\nthrows RustBridgeError\nstatus 1 invalidArgument\nstatus 256 panicked\nunknown adapterFailure\n";

fn api_source(float: &str) -> String {
    format!(
        "public enum RustBridgeError {{\n    case invalidArgument\n    case panicked\n    case adapterFailure\n}}\npublic fn scale(_ value: {float}) throws RustBridgeError -> {float} {{\n    return value\n}}\n"
    )
}

/// Checks a project whose adapter takes `float` and returns its status.
fn check_adapter(float: &str, name: &str) -> std::process::Output {
    let root = std::env::temp_dir().join(format!("ashe_f32_adapter_{name}_{}", std::process::id()));
    let sources: PathBuf = root.join("Sources");
    fs::create_dir_all(&sources).expect("create adapter project");
    fs::write(sources.join("RustApi.ashe"), api_source(float)).expect("write Ashe API module");
    fs::write(
        sources.join("main.ashe"),
        "import RustApi\nfn main() {\n    do { print(try scale(1.5)) } catch error { print(error) }\n}\n",
    )
    .expect("write consumer");
    fs::write(sources.join("main.asheffi"), MANIFEST).expect("write adapter metadata");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(sources.join("main.ashe"))
        .output()
        .expect("run ashe check");
    let _ = fs::remove_dir_all(&root);
    output
}

#[test]
fn rust_scalar_adapter_accepts_float64_as_a_control() {
    let output = check_adapter("Float64", "control");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn rust_scalar_adapter_rejects_float32_explicitly() {
    let output = check_adapter("Float32", "reject");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "generated adapter `scale` signature does not match its declared ABI or exact `throws` type `RustBridgeError`"
        ),
        "{stderr}"
    );
}
