mod common;

use common::{BuiltFile, NEXT_FILE_ID, Ordering, SourceFile};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ashe-ffi-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create temporary FFI directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn shared_library_path(directory: &Path, stem: &str) -> PathBuf {
    let extension = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    directory.join(format!("lib{stem}.{extension}"))
}

fn compile_c_shared_library(source: &Path, output: &Path) {
    let mut clang = Command::new("clang");
    clang.arg("-fPIC");
    if cfg!(target_os = "macos") {
        clang.arg("-dynamiclib");
    } else {
        clang.arg("-shared");
    }
    let compile = clang
        .arg(source)
        .arg("-o")
        .arg(output)
        .output()
        .expect("run Clang to build the C fixture");
    assert!(
        compile.status.success(),
        "C fixture build failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
}

#[test]
fn calls_c_scalar_functions_from_ashe_through_unsafe() {
    let directory = TempDirectory::new();
    let c_source = directory.0.join("ffi_fixture.c");
    let c_library = shared_library_path(&directory.0, "ashe_ffi_fixture");
    fs::write(
        &c_source,
        "#include <stdint.h>\n_Static_assert(sizeof(int64_t) == 8 && _Alignof(int64_t) == 8, \"int64_t ABI\");\n_Static_assert(sizeof(double) == 8 && _Alignof(double) == 8, \"double ABI\");\nint64_t c_add(int64_t a, int64_t b) { return a + b; }\nint64_t c_identity(int64_t value) { return value; }\ndouble c_scale(double value) { return value * 2.0; }\nstatic int64_t reset_count = 0;\nvoid c_reset(void) { reset_count += 1; }\nint64_t c_reset_count(void) { return reset_count; }\n",
    )
    .expect("write C ABI fixture");
    compile_c_shared_library(&c_source, &c_library);

    let source = SourceFile::new(
        "foreign \"C\" from \"ashe_ffi_fixture\" { fn c_add(a: Int, b: Int) -> Int fn c_identity(value: Int) -> Int fn c_scale(value: Float64) -> Float64 fn c_reset() fn c_reset_count() -> Int }\nfn main() { print(unsafe { c_add(-20, 62) }) print(unsafe { c_identity(9223372036854775807) }) print(unsafe { c_identity(-9223372036854775808) }) print(unsafe { c_scale(1.25) }) unsafe { c_reset() } print(unsafe { c_reset_count() }) }",
    );
    for (profile, release) in [("debug", false), ("release", true)] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run");
        command.arg(source.path());
        command.current_dir(&directory.0);
        if release {
            command.arg("--release");
        }
        let output = command
            .env("LIBRARY_PATH", &directory.0)
            .env(
                if cfg!(target_os = "macos") {
                    "DYLD_LIBRARY_PATH"
                } else {
                    "LD_LIBRARY_PATH"
                },
                &directory.0,
            )
            .output()
            .expect("run Ashe against C scalar ABI fixture");
        assert!(
            output.status.success(),
            "{profile} import failed with {:?}: stdout={} stderr={}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.stdout, b"42\n9223372036854775807\n-9223372036854775808\n2.5\n1\n",
            "{profile} import result"
        );
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn reports_missing_logical_foreign_libraries_at_link_time() {
    let source = SourceFile::new(
        "foreign \"C\" from \"ashe_library_that_does_not_exist\" { fn missing() }\nfn main() { unsafe { missing() } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .output()
        .expect("run Ashe with an unresolved logical library");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(source.path().to_string_lossy().as_ref()),
        "{stderr}"
    );
    assert!(
        stderr.contains("ashe_library_that_does_not_exist"),
        "{stderr}"
    );
}

#[test]
fn reports_missing_foreign_symbols_in_existing_libraries_at_link_time() {
    let directory = TempDirectory::new();
    let c_source = directory.0.join("present_library.c");
    let c_library = shared_library_path(&directory.0, "ashe_ffi_present");
    fs::write(
        &c_source,
        "#include <stdint.h>\nint64_t c_present(void) { return 1; }\n",
    )
    .expect("write present-library fixture");
    compile_c_shared_library(&c_source, &c_library);

    let source = SourceFile::new(
        "foreign \"C\" from \"ashe_ffi_present\" { fn c_missing() -> Int }\nfn main() { print(unsafe { c_missing() }) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .current_dir(&directory.0)
        .env("LIBRARY_PATH", &directory.0)
        .output()
        .expect("run Ashe with a missing symbol in a present library");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let normalized_stderr = stderr.to_ascii_lowercase();
    assert!(stderr.contains("c_missing"), "{stderr}");
    assert!(
        normalized_stderr.contains("undefined symbol")
            || normalized_stderr.contains("undefined reference"),
        "{stderr}"
    );
}

#[test]
fn exports_only_explicit_scalar_c_symbols_from_a_shared_library() {
    let directory = TempDirectory::new();
    let c_source = directory.0.join("consumer.c");
    fs::write(
        &c_source,
        "#include <stdint.h>\nextern int64_t ashe_add(int64_t, int64_t);\nextern double ashe_scale(double);\nextern void ashe_flush(void);\nextern int64_t ashe_overflow(int64_t);\nint main(int argc, char **argv) { if (argc > 1) return (int)ashe_overflow(INT64_MAX); ashe_flush(); return ashe_add(40, 2) == 42 && ashe_scale(1.25) == 2.5 ? 0 : 1; }\n",
    )
    .expect("write C consumer");
    let source = SourceFile::new(
        "fn helper() -> Int { return 42 }\n@export(abi: \"C\", name: \"ashe_add\") public fn add(lhs: Int, rhs: Int) -> Int { return lhs + rhs }\n@export(abi: \"C\", name: \"ashe_scale\") fn scale(value: Float64) -> Float64 { return value * 2.0 }\n@export(abi: \"C\", name: \"ashe_flush\") public fn flush() {}\n@export(abi: \"C\", name: \"ashe_overflow\") fn overflow(value: Int) -> Int { return value + 1 }",
    );
    for (profile, release) in [("debug", false), ("release", true)] {
        let library = shared_library_path(&directory.0, &format!("ashe_ffi_fixture_{profile}"));
        let mut build = Command::new(env!("CARGO_BIN_EXE_ashe"));
        build.arg("build").arg(source.path()).arg("--library");
        if release {
            build.arg("--release");
        }
        let built = build
            .arg("-o")
            .arg(&library)
            .output()
            .expect("build Ashe shared library");
        assert!(
            built.status.success(),
            "{profile} library build failed: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let library_guard = BuiltFile(library.clone());
        assert!(library_guard.0.is_file());
        let mut nm = Command::new("nm");
        if cfg!(target_os = "macos") {
            nm.arg("-gU");
        } else {
            nm.arg("-D").arg("--defined-only");
        }
        let symbols = nm
            .arg(&library)
            .output()
            .expect("inspect shared library exports");
        assert!(
            symbols.status.success(),
            "nm failed: {}",
            String::from_utf8_lossy(&symbols.stderr)
        );
        let symbols = String::from_utf8_lossy(&symbols.stdout);
        let exported = symbols
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .map(|symbol| symbol.strip_prefix('_').unwrap_or(symbol))
            .collect::<Vec<_>>();
        let expected_exports = ["ashe_add", "ashe_flush", "ashe_overflow", "ashe_scale"];
        for expected in expected_exports {
            assert!(
                exported.contains(&expected),
                "missing {expected}: {symbols}"
            );
        }
        let mut actual_exports = exported.clone();
        actual_exports.sort_unstable();
        let mut expected_exports = expected_exports.to_vec();
        expected_exports.sort_unstable();
        assert_eq!(
            actual_exports, expected_exports,
            "unexpected public symbols: {symbols}"
        );
        assert!(
            !exported.contains(&"helper"),
            "unannotated function exported: {symbols}"
        );
        assert!(
            !exported
                .iter()
                .any(|symbol| symbol.starts_with("ashe_impl_")),
            "runtime helper exported: {symbols}"
        );

        let executable = directory.0.join(format!("consumer_{profile}"));
        let compile = Command::new("clang")
            .arg(&c_source)
            .arg(&library)
            .arg(format!("-Wl,-rpath,{}", directory.0.display()))
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("compile C consumer against Ashe library");
        assert!(
            compile.status.success(),
            "C consumer failed to link:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let output = Command::new(&executable)
            .current_dir(&directory.0)
            .output()
            .expect("run C consumer");
        assert!(
            output.status.success(),
            "{profile} consumer failed with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());

        let trapped = Command::new(&executable)
            .arg("trap")
            .current_dir(&directory.0)
            .output()
            .expect("run C child that calls a trapping Ashe export");
        assert!(
            !trapped.status.success(),
            "a runtime overflow across the C boundary must terminate fatally"
        );
    }
}
