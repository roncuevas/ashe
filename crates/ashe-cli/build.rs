use std::env;
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(io2_bench_instrumentation)");
    println!("cargo:rustc-check-cfg=cfg(io3_test_tls)");
    // Keep Tokio in Cargo's outer resolved graph for vendoring the nested bridge manifest.
    let _ = std::any::type_name::<tokio::runtime::Builder>();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/io_bridge.rs");
    println!("cargo:rerun-if-changed=src/io_bridge_http.rs");
    println!("cargo:rerun-if-changed=src/tokio_provider.rs");
    println!("cargo:rerun-if-changed=src/io2_metrics.rs");
    println!("cargo:rerun-if-changed=io-bridge/Cargo.toml.in");
    println!("cargo:rerun-if-changed=io-bridge/Cargo.lock.in");
    println!("cargo:rerun-if-env-changed=PROFILE");
    println!("cargo:rerun-if-env-changed=RUSTC");
    println!("cargo:rerun-if-env-changed=CARGO");
    println!("cargo:rerun-if-env-changed=ASHE_IO_BRIDGE_SANITIZER");
    println!("cargo:rerun-if-env-changed=ASHE_IO_BRIDGE_PANIC");
    println!("cargo:rerun-if-env-changed=ASHE_IO2_BENCH_INSTRUMENT");
    println!("cargo:rerun-if-env-changed=ASHE_IO3_TEST_TLS");
    println!("cargo:rerun-if-env-changed=ASHE_IO2_BENCH_BRIDGE_PROFILE");

    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    let target = env::var("TARGET").expect("Cargo sets TARGET for build scripts");
    let profile = env::var("PROFILE").expect("Cargo sets PROFILE for build scripts");
    let benchmark_bridge_profile = env::var("ASHE_IO2_BENCH_BRIDGE_PROFILE").unwrap_or_default();
    if !benchmark_bridge_profile.is_empty()
        && !matches!(benchmark_bridge_profile.as_str(), "debug" | "release")
    {
        panic!("unsupported IO2 benchmark bridge profile: {benchmark_bridge_profile}");
    }
    let bridge_release = profile == "release" || benchmark_bridge_profile == "release";
    let bridge_profile = if bridge_release { "release" } else { "debug" };
    let sanitizer = env::var("ASHE_IO_BRIDGE_SANITIZER").unwrap_or_default();
    let panic_strategy = env::var("ASHE_IO_BRIDGE_PANIC").unwrap_or_else(|_| "unwind".into());
    if !matches!(panic_strategy.as_str(), "abort" | "unwind") {
        panic!("unsupported private I/O bridge panic strategy: {panic_strategy}");
    }
    let out_dir = env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR for build scripts");
    let manifest_dir = std::path::PathBuf::from(manifest_dir);
    let generated_bridge_dir = std::path::PathBuf::from(&out_dir).join("io-bridge");
    std::fs::create_dir_all(&generated_bridge_dir)
        .expect("create generated private I/O bridge manifest directory");
    let bridge_target_dir = std::path::PathBuf::from(&out_dir).join("io-bridge-target");
    let bridge_manifest = generated_bridge_dir.join("Cargo.toml");
    let bridge_lock = generated_bridge_dir.join("Cargo.lock");
    let bridge_manifest_template =
        std::fs::read_to_string(manifest_dir.join("io-bridge").join("Cargo.toml.in"))
            .expect("private I/O bridge manifest template is included in the package");
    let bridge_source = manifest_dir.join("src").join("io_bridge.rs");
    let bridge_source = bridge_source.to_string_lossy().replace('\\', "\\\\");
    let bridge_manifest_contents =
        bridge_manifest_template.replace("__ASHE_IO_BRIDGE_SOURCE__", &bridge_source);
    std::fs::write(&bridge_manifest, bridge_manifest_contents)
        .expect("write generated private I/O bridge manifest");
    std::fs::copy(
        manifest_dir.join("io-bridge").join("Cargo.lock.in"),
        &bridge_lock,
    )
    .expect("private I/O bridge lockfile template is included in the package");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut encoded_rustflags = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    if !encoded_rustflags.is_empty() {
        encoded_rustflags.push('\x1f');
    }
    encoded_rustflags.push_str(&format!("--remap-path-prefix={}=.", manifest_dir.display()));
    if let Some(cargo_home) = env::var_os("CARGO_HOME")
        && let Ok(cargo_home) = std::path::PathBuf::from(cargo_home).canonicalize()
    {
        encoded_rustflags.push('\x1f');
        encoded_rustflags.push_str(&format!(
            "--remap-path-prefix={}=.cargo-home",
            cargo_home.display()
        ));
    }
    if !sanitizer.is_empty() {
        if !matches!(sanitizer.as_str(), "address" | "thread" | "leak") {
            panic!("unsupported private I/O bridge sanitizer: {sanitizer}");
        }
        encoded_rustflags.push('\x1f');
        encoded_rustflags.push_str(&format!("-Zsanitizer={sanitizer}"));
    }
    encoded_rustflags.push_str("\x1f--check-cfg=cfg(io2_bench_instrumentation)");
    if env::var_os("ASHE_IO2_BENCH_INSTRUMENT").is_some_and(|value| value == "1") {
        encoded_rustflags.push_str("\x1f--cfg=io2_bench_instrumentation");
    }
    if env::var_os("ASHE_IO3_TEST_TLS").is_some_and(|value| value == "1") {
        encoded_rustflags.push_str("\x1f--cfg=io3_test_tls");
    }
    let out_dir = std::path::PathBuf::from(out_dir);
    let build_bridge = |feature: Option<&str>, archive_name: &str| {
        let mut command = Command::new(&cargo);
        command.arg("rustc");
        if sanitizer == "thread" {
            // TSan changes Rust crate ABI, so its sysroot must be built with the same flag.
            command.arg("-Zbuild-std=std");
        }
        command
            .arg("--manifest-path")
            .arg(&bridge_manifest)
            .arg("--locked")
            .arg("--target")
            .arg(&target)
            .arg("--target-dir")
            .arg(&bridge_target_dir);
        if let Some(feature) = feature {
            command.arg("--features").arg(feature);
        }
        if bridge_release {
            command.arg("--release");
        }
        let output = command
            .env("CARGO_PROFILE_DEV_OPT_LEVEL", "2")
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .env("CARGO_PROFILE_DEV_PANIC", &panic_strategy)
            .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "2")
            .env("CARGO_PROFILE_RELEASE_DEBUG", "0")
            .env("CARGO_PROFILE_RELEASE_PANIC", &panic_strategy)
            .env("CARGO_PROFILE_RELEASE_LTO", "thin")
            .env("CARGO_ENCODED_RUSTFLAGS", &encoded_rustflags)
            .arg("--lib")
            .arg("--")
            .arg("--print=native-static-libs")
            .output()
            .unwrap_or_else(|error| {
                panic!("unable to invoke Cargo for the private Ashe I/O bridge: {error}")
            });
        if !output.status.success() {
            panic!(
                "Cargo failed to build the private Ashe I/O bridge ({archive_name}) for {target}:\n{}",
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
                    "rustc did not report native linker requirements for {archive_name}:\n{stderr}"
                )
            });
        let archive = bridge_target_dir
            .join(&target)
            .join(bridge_profile)
            .join("libashe_io_bridge.a");
        let bundled_archive = out_dir.join(archive_name);
        std::fs::copy(&archive, &bundled_archive)
            .unwrap_or_else(|error| panic!("unable to bundle {archive_name}: {error}"));
        (native_libs.to_owned(), bundled_archive)
    };
    let (native_libs, bundled_archive) = build_bridge(None, "libashe_io_bridge.a");
    let (http_native_libs, http_archive) = build_bridge(Some("http"), "libashe_io_http_bridge.a");
    println!("cargo:rustc-env=ASHE_IO_BRIDGE_NATIVE_STATIC_LIBS={native_libs}");
    println!("cargo:rustc-env=ASHE_IO_HTTP_BRIDGE_NATIVE_STATIC_LIBS={http_native_libs}");
    println!(
        "cargo:rustc-env=ASHE_IO_BRIDGE_ARCHIVE={}",
        bundled_archive.display()
    );
    println!(
        "cargo:rustc-env=ASHE_IO_HTTP_BRIDGE_ARCHIVE={}",
        http_archive.display()
    );
    println!("cargo:rustc-env=ASHE_IO_BRIDGE_SANITIZER={sanitizer}");
    println!("cargo:rustc-env=ASHE_IO_BRIDGE_PANIC={panic_strategy}");
}
