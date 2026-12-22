use std::env;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/io_bridge.rs");
    println!("cargo:rerun-if-env-changed=PROFILE");
    println!("cargo:rerun-if-env-changed=RUSTC");
    println!("cargo:rerun-if-env-changed=ASHE_IO_BRIDGE_SANITIZER");
    println!("cargo:rerun-if-env-changed=ASHE_IO_BRIDGE_PANIC");

    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    let target = env::var("TARGET").expect("Cargo sets TARGET for build scripts");
    let profile = env::var("PROFILE").expect("Cargo sets PROFILE for build scripts");
    let sanitizer = env::var("ASHE_IO_BRIDGE_SANITIZER").unwrap_or_default();
    let panic_strategy = env::var("ASHE_IO_BRIDGE_PANIC").unwrap_or_else(|_| "unwind".into());
    if !matches!(panic_strategy.as_str(), "abort" | "unwind") {
        panic!("unsupported private I/O bridge panic strategy: {panic_strategy}");
    }
    let out_dir = env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR for build scripts");
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let source = std::path::PathBuf::from(manifest_dir)
        .join("src")
        .join("io_bridge.rs");

    let mut command = Command::new(rustc);
    command
        .arg("--crate-name")
        .arg("ashe_io_bridge")
        .arg("--crate-type=staticlib")
        .arg("--edition=2024")
        .arg("--target")
        .arg(&target)
        .arg("-Copt-level=2")
        .arg("-Cdebuginfo=0")
        .arg(format!("-Cpanic={panic_strategy}"));
    if !sanitizer.is_empty() {
        if !matches!(sanitizer.as_str(), "address" | "thread" | "leak") {
            panic!("unsupported private I/O bridge sanitizer: {sanitizer}");
        }
        command.arg(format!("-Zsanitizer={sanitizer}"));
    }
    if profile == "release" {
        command.arg("-Clto=thin");
    }
    let output = command
        .arg("--print=native-static-libs")
        .arg("--out-dir")
        .arg(&out_dir)
        .arg(source)
        .output()
        .unwrap_or_else(|error| {
            panic!("unable to invoke rustc for the private Ashe I/O bridge: {error}")
        });

    if !output.status.success() {
        panic!(
            "rustc failed to build the private Ashe I/O bridge for {target}:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let native_libs = stderr
        .lines()
        .find_map(|line| {
            line.split_once("native-static-libs:")
                .map(|(_, libs)| libs.trim())
        })
        .unwrap_or_else(|| {
            panic!(
                "rustc did not report native linker requirements for the private Ashe I/O bridge:\n{stderr}"
            )
        });
    println!("cargo:rustc-env=ASHE_IO_BRIDGE_NATIVE_STATIC_LIBS={native_libs}");
    println!(
        "cargo:rustc-env=ASHE_IO_BRIDGE_ARCHIVE={}",
        std::path::PathBuf::from(out_dir)
            .join("libashe_io_bridge.a")
            .display()
    );
    println!("cargo:rustc-env=ASHE_IO_BRIDGE_SANITIZER={sanitizer}");
    println!("cargo:rustc-env=ASHE_IO_BRIDGE_PANIC={panic_strategy}");
}
