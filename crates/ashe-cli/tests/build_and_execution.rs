mod common;
use common::*;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[test]
fn runs_a_native_program_through_llvm_and_clang() {
    let source = SourceFile::new(
        r#"fn main() {
    const fromReturn = optionalName()
    const fromArgument = identity("Ashe")
    const language = "Ashe"
    const version: Float64 = 0.1
    print("Hello, \(language)!")
    print("""line one
line two""")
    print(version)
    print(true)
    print(false)
    print(1 == 1)
    print('A')
    print('ñ')
    const greeting: Char = 'λ'
    print(greeting)
    printCharacter('😀')
    const maybeName: String? = language
    const displayName = maybeName ?? "Guest"
    if const name = maybeName {
        print(name)
    } else {
        print(displayName)
    }
    const absent: String? = nil
    print(absent ?? displayName)
    print(fromReturn ?? "Missing")
    print(fromArgument ?? "Missing")
    while false {
        print("unreachable")
    }
}

fn optionalName() -> String? { var current: String? = "Ashe" current = "Ashe" return current }
fn identity(value: String?) -> String? { return value }
fn printCharacter(value: Char) { print(value) }"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run compiled Ashe program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Hello, Ashe!\nline one\nline two\n0.1\ntrue\nfalse\ntrue\nA\nñ\nλ\n😀\nAshe\nAshe\nAshe\nAshe\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_canonical_documentation_programs() {
    let paths = [
        "README.md",
        "docs/LANGUAGE_OVERVIEW.md",
        "docs/V0.1_SCOPE.md",
    ];
    let examples = paths.map(first_ashe_markdown_example);
    assert!(
        examples.windows(2).all(|pair| pair[0] == pair[1]),
        "canonical getting-started examples drifted across documentation files"
    );

    let source = SourceFile::new(&examples[0]);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run the canonical documentation program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Hello, Ashe!\n0.1\n"
    );
    assert!(output.stderr.is_empty());

    let syntax_example = SourceFile::new(&first_ashe_markdown_example("docs/SYNTAX.md"));
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(syntax_example.path())
        .output()
        .expect("run the basic program documented in the syntax guide");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "Hello, Ashe!\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_recursive_fibonacci() {
    let path = "docs/SYNTAX.md";
    let markdown = markdown_file(path);
    let recursion_section = markdown
        .split_once("### Recursive functions\n")
        .map(|(_, section)| section)
        .unwrap_or_else(|| panic!("documentation file {path} has no recursion section"));
    let source = SourceFile::new(&first_ashe_code_block(recursion_section, path));
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run recursive Fibonacci program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "55\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_stdout_write_failure_as_a_nonzero_program_status() {
    let source = SourceFile::new(
        r#"fn main() {
    for index in 0..<100000 {
        print("output")
    }
}"#,
    );
    let mut child = Command::new("sh")
        .arg("-c")
        .arg("trap '' PIPE; exec \"$1\" run \"$2\"")
        .arg("ashe-stdout-error-test")
        .arg(env!("CARGO_BIN_EXE_ashe"))
        .arg(source.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run ashe with a closed stdout reader");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait for ashe");

    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "the program should compile before stdout fails: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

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
fn produces_identical_artifacts_when_rebuilding_the_same_source() {
    let source = SourceFile::new("fn main() {\n    print(42)\n}");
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
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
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

#[test]
fn ordinary_integer_overflow_traps_in_debug_and_release() {
    let cases = [
        (
            "addition",
            format!(
                "fn calculate(value: Int) -> Int {{ return value + 1 }} fn main() {{ print(calculate({})) }}",
                i64::MAX
            ),
        ),
        (
            "subtraction",
            format!(
                "fn calculate(value: Int) -> Int {{ return value - 1 }} fn main() {{ print(calculate({})) }}",
                i64::MIN
            ),
        ),
        (
            "multiplication",
            format!(
                "fn calculate(value: Int) -> Int {{ return value * 2 }} fn main() {{ print(calculate({})) }}",
                i64::MAX
            ),
        ),
        (
            "unary negation",
            format!(
                "fn calculate(value: Int) -> Int {{ return -value }} fn main() {{ print(calculate({})) }}",
                i64::MIN
            ),
        ),
    ];

    for (operation, source_text) in cases {
        let source = SourceFile::new(&source_text);
        for profile in [None, Some("--release")] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(source.path());
            if let Some(profile) = profile {
                command.arg(profile);
            }
            let output = command.output().expect("run overflowing integer program");
            assert!(
                !output.status.success(),
                "{operation} overflow must trap in {profile:?}"
            );
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !stderr.contains("semantic error") && !stderr.contains("unhandled error"),
                "{operation} overflow must not become a recoverable language error: {stderr}"
            );
        }
    }
}

#[test]
fn ordinary_integer_division_traps_in_debug_and_release() {
    for (numerator, denominator) in [(1, 0), (i64::MIN, -1)] {
        let source = SourceFile::new(&format!(
            "fn divide(left: Int, right: Int) -> Int {{ return left / right }} fn main() {{ print(divide({numerator}, {denominator})) }}"
        ));
        for profile in [None, Some("--release")] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(source.path());
            if let Some(profile) = profile {
                command.arg(profile);
            }
            let output = command.output().expect("run invalid integer division");
            assert!(
                !output.status.success(),
                "division must trap in {profile:?}"
            );
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !stderr.contains("semantic error") && !stderr.contains("unhandled error"),
                "division must not become a recoverable language error: {stderr}"
            );
        }
    }
}

#[test]
fn ordinary_array_reads_and_writes_trap_on_invalid_bounds_without_try() {
    let valid = SourceFile::new(
        "fn main() { var values = [10, 20] print(values[1]) values[0] = 30 print(values[0]) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(valid.path())
        .output()
        .expect("run ordinary array reads and writes");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\n30\n");

    for (operation, source_text) in [
        ("read", "fn main() { const values = [1] print(values[1]) }"),
        ("write", "fn main() { var values = [1] values[-1] = 2 }"),
    ] {
        let source = SourceFile::new(source_text);
        for profile in [None, Some("--release")] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
            command.arg("run").arg(source.path());
            if let Some(profile) = profile {
                command.arg(profile);
            }
            let output = command.output().expect("run invalid array access");
            assert!(
                !output.status.success(),
                "ordinary array {operation} must trap in {profile:?}"
            );
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !stderr.contains("semantic error") && !stderr.contains("unhandled error"),
                "array bounds violations must trap, not become recoverable errors: {stderr}"
            );
        }
    }
}

#[test]
fn integer_wrapping_and_saturating_operations_cover_boundaries() {
    let source = SourceFile::new(
        "fn main() { const max = 9223372036854775807 const min = -9223372036854775808 print(max.wrappingAdd(1)) print(min.wrappingSubtract(1)) print(max.wrappingMultiply(2)) print(max.saturatingAdd(1)) print(min.saturatingSubtract(1)) print(max.saturatingMultiply(2)) print(min.saturatingMultiply(2)) }",
    );
    for profile in [None, Some("--release")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run").arg(source.path());
        if let Some(profile) = profile {
            command.arg(profile);
        }
        let output = command
            .output()
            .expect("run wrapping and saturating integer operations");
        assert!(
            output.status.success(),
            "profile {profile:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "-9223372036854775808\n9223372036854775807\n-2\n9223372036854775807\n-9223372036854775808\n9223372036854775807\n-9223372036854775808\n"
        );
    }
}

#[test]
fn checked_integer_operations_return_result_cases() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, ArithmeticError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    const maximum = 9223372036854775807
    const minimum = -9223372036854775808
    show(1.checkedAdd(2))
    show(maximum.checkedAdd(1))
    show(minimum.checkedSubtract(1))
    show(maximum.checkedMultiply(2))
    show(1.checkedDivide(0))
    show(minimum.checkedDivide(-1))
    show(12.checkedDivide(3))
}"#,
    );
    for profile in [None, Some("--release")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run").arg(source.path());
        if let Some(profile) = profile {
            command.arg(profile);
        }
        let output = command.output().expect("run checked integer operations");
        assert!(
            output.status.success(),
            "status: {:?}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "success 3\nfailure overflow\nfailure overflow\nfailure overflow\nfailure divisionByZero\nfailure overflow\nsuccess 4\n"
        );
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn checked_array_access_returns_success_or_bounds_failure() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, BoundsError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    const values = [10, 20]
    show(values.checkedAt(1))
    show(values.checkedAt(-1))
    show(values.checkedAt(2))
}"#,
    );
    for profile in [None, Some("--release")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ashe"));
        command.arg("run").arg(source.path());
        if let Some(profile) = profile {
            command.arg(profile);
        }
        let output = command.output().expect("run checked array access");
        assert!(
            output.status.success(),
            "status: {:?}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "success 20\nfailure array index out of bounds\nfailure array index out of bounds\n"
        );
        assert!(output.stderr.is_empty());
    }
}
