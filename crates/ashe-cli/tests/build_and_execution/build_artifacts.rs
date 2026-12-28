use super::common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn builds_to_an_explicit_output_path() {
    let source = SourceFile::new("fn main() { print(\"built\") }");
    let output_path = source.path().with_extension("native");
    let output_file = BuiltFile(output_path.clone());
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("-o")
        .arg(&output_path)
        .output()
        .expect("build native executable");

    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(output_file.0.is_file());
    let run = Command::new(&output_file.0)
        .output()
        .expect("run native output");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "built\n");
}
#[test]
fn builds_with_dwarf_source_line_tables() {
    let source = SourceFile::new(
        "fn helper() -> Int {\n    const value = 7\n    return value\n}\nfn main() {\n    print(helper())\n}",
    );
    let output_path = source.path().with_extension("debug-native");
    let output_file = BuiltFile(output_path.clone());
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("-o")
        .arg(&output_path)
        .output()
        .expect("build source with debug metadata");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let replacement = SourceFile::new("fn main() {\n    const value = 42\n    print(value)\n}");
    let rebuild = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(replacement.path())
        .arg("-o")
        .arg(&output_path)
        .output()
        .expect("replace executable and debug metadata");
    assert!(
        rebuild.status.success(),
        "{}",
        String::from_utf8_lossy(&rebuild.stderr)
    );
    let run = Command::new(&output_path)
        .output()
        .expect("run replaced native executable");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");

    let dump = if cfg!(target_os = "macos") {
        let mut debug_bundle = output_path.as_os_str().to_os_string();
        debug_bundle.push(".dSYM");
        let debug_bundle = PathBuf::from(debug_bundle);
        assert!(debug_bundle.is_dir());
        let debug_file = debug_bundle
            .join("Contents/Resources/DWARF")
            .join(output_path.file_name().expect("output path has a filename"));
        assert!(debug_file.is_file(), "{}", debug_file.display());
        Command::new("dwarfdump")
            .arg("--debug-line")
            .arg(debug_bundle)
            .output()
            .expect("inspect Mach-O DWARF line table")
    } else {
        Command::new("readelf")
            .arg("--debug-dump=decodedline")
            .arg(&output_path)
            .output()
            .expect("inspect ELF DWARF line table")
    };
    assert!(
        dump.status.success(),
        "{}",
        String::from_utf8_lossy(&dump.stderr)
    );
    let dump = String::from_utf8_lossy(&dump.stdout);
    let source_name = replacement
        .path()
        .file_name()
        .expect("source path has a filename")
        .to_string_lossy();
    assert!(dump.contains(source_name.as_ref()), "{dump}");
    let previous_source_name = source
        .path()
        .file_name()
        .expect("first source path has a filename")
        .to_string_lossy();
    assert!(!dump.contains(previous_source_name.as_ref()), "{dump}");
    assert!(dump.contains("2") && dump.contains("3"), "{dump}");
    drop(output_file);
}

#[test]
fn async_coroutines_preserve_source_lines_in_dwarf_tables() {
    let source = SourceFile::new(
        "async fn pause() {\n    print(\"paused\")\n}\nasync fn compute() -> Int {\n    await pause()\n    return 42\n}\nfn main() {\n    const pending = compute()\n}",
    );
    let output_path = source.path().with_extension("async-debug-native");
    let output_file = BuiltFile(output_path.clone());
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("-o")
        .arg(&output_path)
        .output()
        .expect("build async source with debug line tables");
    assert!(
        build.status.success(),
        "status: {}; stdout: {}; stderr: {}",
        build.status,
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let dump = if cfg!(target_os = "macos") {
        let mut debug_bundle = output_path.as_os_str().to_os_string();
        debug_bundle.push(".dSYM");
        Command::new("dwarfdump")
            .arg("--debug-line")
            .arg(PathBuf::from(debug_bundle))
            .output()
            .expect("inspect Mach-O async DWARF line table")
    } else {
        Command::new("readelf")
            .arg("--debug-dump=decodedline")
            .arg(&output_path)
            .output()
            .expect("inspect ELF async DWARF line table")
    };
    assert!(
        dump.status.success(),
        "{}",
        String::from_utf8_lossy(&dump.stderr)
    );
    let dump = String::from_utf8_lossy(&dump.stdout);
    let source_name = source
        .path()
        .file_name()
        .expect("async source path has a filename")
        .to_string_lossy();
    assert!(
        dump.contains(source_name.as_ref()),
        "source file is present: {dump}"
    );
    for line_number in ["5", "6"] {
        assert!(
            dump.lines()
                .any(|line| line.split_whitespace().any(|field| field == line_number)),
            "source line {line_number} is present: {dump}"
        );
    }
    let run = Command::new(&output_file.0)
        .output()
        .expect("run async debug-info executable");
    assert!(run.status.success());
    assert!(run.stdout.is_empty());
}
#[test]
fn produces_identical_artifacts_when_rebuilding_the_same_source() {
    assert_identical_rebuilds("fn main() {\n    print(42)\n}", "42\n");
}

#[test]
fn float_text_and_interpolation_rebuilds_are_identical() {
    // Links the vendored Float64 text unit, which is staged per build.
    assert_identical_rebuilds(
        "fn main() {\n    var x: Float64 = 0.1 + 0.2\n    print(x)\n    print(\"v=\\(x)\")\n}",
        "0.30000000000000004\nv=0.30000000000000004\n",
    );
}

#[test]
fn binary32_rebuilds_are_byte_identical_and_link_only_its_text_unit() {
    assert_identical_rebuilds(
        "fn main() {\n    const x: Float32 = 0.1\n    print(x + 0.2)\n    print(\"v=\\(x)\")\n}",
        "0.3\nv=0.1\n",
    );
}

#[test]
fn async_runtime_rebuilds_are_identical() {
    // Links the staged IO runtime unit, which is also compiled per build.
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/fixtures/ashe/async_taskgroup.ashe");
    let source = fs::read_to_string(&fixture).expect("read async fixture");
    let expected =
        fs::read_to_string(fixture.with_extension("stdout")).expect("read async fixture output");
    assert_identical_rebuilds(&source, &expected);
}

fn assert_identical_rebuilds(program: &str, expected_stdout: &str) {
    let source = SourceFile::new(program);
    let output_path = source.path().with_extension("reproducible-native");
    let output_file = BuiltFile(output_path.clone());
    let build = || {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("build")
            .arg(source.path())
            .arg("-o")
            .arg(&output_path)
            .output()
            .expect("build reproducible native executable")
    };

    let first_build = build();
    assert!(
        first_build.status.success(),
        "{}",
        String::from_utf8_lossy(&first_build.stderr)
    );
    let first_executable = fs::read(&output_path).expect("read first executable");
    let first_debug_bundle = if cfg!(target_os = "macos") {
        let debug_bundle = PathBuf::from(format!("{}.dSYM", output_path.display()));
        let files = snapshot_files(&debug_bundle);
        assert!(!files.is_empty(), "dSYM bundle has no files");
        Some(files)
    } else {
        None
    };

    let second_build = build();
    assert!(
        second_build.status.success(),
        "{}",
        String::from_utf8_lossy(&second_build.stderr)
    );
    assert_eq!(
        fs::read(&output_path).expect("read rebuilt executable"),
        first_executable,
        "rebuilding the same input changed executable bytes"
    );
    if let Some(first_debug_bundle) = first_debug_bundle {
        let debug_bundle = PathBuf::from(format!("{}.dSYM", output_path.display()));
        assert_eq!(
            snapshot_files(&debug_bundle),
            first_debug_bundle,
            "rebuilding the same input changed dSYM bundle contents"
        );
        let uuid_dump = Command::new("dwarfdump")
            .arg("--uuid")
            .arg(&output_path)
            .arg(&debug_bundle)
            .output()
            .expect("inspect executable and dSYM UUIDs");
        assert!(
            uuid_dump.status.success(),
            "{}",
            String::from_utf8_lossy(&uuid_dump.stderr)
        );
        let uuid_output = String::from_utf8_lossy(&uuid_dump.stdout);
        let uuids = uuid_output
            .lines()
            .filter_map(|line| line.split_whitespace().nth(1))
            .collect::<Vec<_>>();
        assert_eq!(uuids.len(), 2, "{uuid_dump:?}");
        assert_eq!(uuids[0], uuids[1], "executable and dSYM UUIDs differ");
    }

    let run = Command::new(&output_file.0)
        .output()
        .expect("run reproducibly built executable");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), expected_stdout);
}
#[test]
fn release_profile_runs_and_builds_with_the_same_program_behavior() {
    let source = SourceFile::new("fn main() { print(6 * 7) }");
    let run = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .arg("--release")
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run release profile");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
    assert!(run.stderr.is_empty());

    let output_path = source.path().with_extension("release-native");
    let output_file = BuiltFile(output_path.clone());
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("--release")
        .arg("-o")
        .arg(&output_path)
        .output()
        .expect("build release profile");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let executable = Command::new(&output_file.0)
        .output()
        .expect("run release executable");
    assert!(executable.status.success());
    assert_eq!(String::from_utf8_lossy(&executable.stdout), "42\n");

    let check_release = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--release")
        .output()
        .expect("reject release option on check");
    assert_eq!(check_release.status.code(), Some(2));
}
