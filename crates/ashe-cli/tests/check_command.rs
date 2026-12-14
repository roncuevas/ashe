use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FILE_ID: AtomicUsize = AtomicUsize::new(0);

struct SourceFile(PathBuf);

impl SourceFile {
    fn new(source: &str) -> Self {
        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-cli-check-{}-{file_id}.ashe",
            std::process::id()
        ));
        fs::write(&path, source).expect("write temporary source");
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct BuiltFile(PathBuf);

impl Drop for BuiltFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn run_check(path: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(path)
        .output()
        .expect("run ashe check")
}

#[test]
fn checks_a_valid_program() {
    let source = SourceFile::new(
        r#"fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1
    print("Hello, \(language)!")
    print(version)
    const maybeName: String? = language
    const displayName = maybeName ?? "Guest"
    if let name = maybeName {
        print(name)
    } else {
        print(displayName)
    }
    const absent: String? = nil
    print(absent ?? displayName)
}"#,
    );
    let output = run_check(source.path());

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}

#[test]
fn checks_optional_values_and_control_flow() {
    let source = SourceFile::new(
        r#"fn main() {
    const nickname: String? = nil
    const displayName = nickname ?? "Guest"
    if let name = nickname {
        print(name)
    } else {
        print(displayName)
    }
    while false {
        print(displayName)
    }
}"#,
    );
    let output = run_check(source.path());

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_constant_integer_overflow_during_check() {
    let source = SourceFile::new(&format!(
        "fn main() {{\n    const overflow = {} + 1\n}}",
        i64::MAX
    ));
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("integer overflow in constant expression"));
}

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
    if let name = maybeName {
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
fn runs_functions_that_return_from_both_conditional_branches() {
    let source = SourceFile::new(
        r#"fn describe(value: Int) -> String {
    if value > 0 {
        return "positive"
    } else {
        return "zero or negative"
    }
}

fn main() {
    print(describe(1))
    print(describe(0))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run conditional return program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "positive\nzero or negative\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_functions_that_return_from_if_let_and_do_catch_branches() {
    let source = SourceFile::new(
        r#"fn unwrap(value: String?) -> String {
    if let text = value {
        return text
    } else {
        return "missing"
    }
}

fn increment(value: Int) throws OverflowError -> Int {
    return try value + 1
}

fn recover(value: Int) -> Int {
    do {
        return try increment(value)
    } catch error {
        return 0
    }
}

fn main() {
    print(unwrap("Ashe"))
    print(unwrap(nil))
    print(recover(41))
    print(recover(9223372036854775807))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run conditional and error-handler return program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Ashe\nmissing\n42\n0\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_float_and_checked_integer_division() {
    let source = SourceFile::new(
        r#"fn quotient(left: Int, right: Int) throws DivisionError -> Int {
    return try left / right
}

fn main() {
    do { print(try quotient(-7, 3)) } catch error { print(error) }
    do { print(try quotient(10, 0)) } catch error { print(error) }
    do { print(try quotient(-9223372036854775808, -1)) } catch error { print(error) }
    print(7.0 / 2.0)
    print(1.0 / 0.0)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run checked integer division program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "-2\ndivision by zero\ninteger division overflow\n3.5\ninf\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn stores_returns_and_formats_interpolated_strings() {
    let source = SourceFile::new(
        r#"fn makeGreeting(name: String, count: Int, enabled: Bool) -> String {
    return "100%: \(name), \(count), \(enabled), \('ñ')"
}

fn main() {
    const greeting = makeGreeting("Ashe", 3, false)
    print(greeting)
    const missing: String? = nil
    const present: String? = "mundo"
    const missingText = "optional \(missing)"
    print(missingText)
    print("optional \(present)")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run interpolated-string value program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "100%: Ashe, 3, false, ñ\noptional nil\noptional mundo\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn interpolates_arrays_as_readable_lists() {
    let source = SourceFile::new(
        r#"fn describe(values: Array<Int>) -> String {
    return "values: \(values)"
}

fn main() {
    const values = [4, 8, 15]
    print("local \(values)")
    print(describe(values))
    const empty: Array<Int> = []
    print("empty \(empty)")
    const words = ["100%", "Ashe"]
    print("words \(words)")
    const groups = [[1, 2], [3]]
    print("groups \(groups)")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array interpolation program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "local [4, 8, 15]\nvalues: [4, 8, 15]\nempty []\nwords [100%, Ashe]\ngroups [[1, 2], [3]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn compiles_positional_tuples_as_structural_value_types() {
    let source = SourceFile::new(
        r#"fn swap(pair: (Int, String)) -> (String, Int) {
    return (pair.1, pair.0)
}

fn optionalize(pair: (String?, Int)) -> (String?, Int) {
    return pair
}

fn main() {
    const original = (42, "Ashe")
    print(original)
    const reversed = swap(original)
    const text = "reversed: \(reversed)"
    print(text)
    print(reversed.0)
    print(reversed.1)

    const optional: (Int, String)? = nil
    const fallback = optional ?? (0, "none")
    print(fallback.0)
    print(fallback.1)
    const lifted = optionalize(("value", 3))
    if let value = lifted.0 {
        print(value)
    }
    const optionalWords: Array<String?> = ["first", nil]
    print(optionalWords)
    const pairs = [(1, "one"), (2, "two")]
    print(pairs)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run tuple value program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "(42, Ashe)\nreversed: (Ashe, 42)\nAshe\n42\n0\nnone\nvalue\n[first, nil]\n[(1, one), (2, two)]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn rejects_invalid_tuple_arity_types_and_element_indices() {
    for (source_text, expected_code) in [
        (
            "fn main() { const pair = (1, \"one\") print(pair.2) }",
            "semantic.invalid_operands",
        ),
        (
            "fn accept(pair: (Int, String)) {} fn main() { accept((1, true)) }",
            "semantic.type_mismatch",
        ),
        (
            "fn accept(pair: (Int, String)) {} fn main() { accept((1, \"two\", true)) }",
            "semantic.invalid_operands",
        ),
        (
            "fn main() { const invalid = (1,) }",
            "parser.expected_expression",
        ),
        (
            "fn accept(value: (Int,)) {} fn main() {}",
            "parser.unexpected_token",
        ),
        (
            "fn accept(value: (Int?)?) {} fn main() {}",
            "parser.unexpected_token",
        ),
        (
            "fn make() -> (Int, Array<Int>) { return (1, [2]) } fn main() {}",
            "semantic.array_return_requires_owned_storage",
        ),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("check invalid tuple program");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("\"code\":\"{expected_code}\"")),
            "{stderr}"
        );
    }
}

#[test]
fn executes_mutable_while_and_if_else_control_flow() {
    let source = SourceFile::new(
        r#"fn main() {
    var shouldRun = true
    var value = 0
    do {
        while shouldRun {
            const previous = value
            value = try value + 1
            print(previous)
            shouldRun = false
        }
    } catch error {
        print(error)
    }

    if shouldRun {
        print("unexpected")
    } else {
        print(value)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run mutable-control-flow program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n1\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn propagates_and_catches_checked_integer_overflow() {
    let source = SourceFile::new(
        r#"fn increment(value: Int) throws OverflowError -> Int {
    return try value + 1
}

fn incrementTwice(value: Int) throws OverflowError -> Int {
    return try increment(value) + 1
}

fn main() {
    do {
        print(try incrementTwice(40))
    } catch error {
        print(error)
    }

    do {
        print(try incrementTwice(9223372036854775806))
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run compiled checked-arithmetic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "42\ninteger overflow\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn converts_numeric_values_and_catches_conversion_errors() {
    let source = SourceFile::new(
        r#"fn toInteger(value: Float64) throws ConversionError -> Int {
    return try Int(value)
}

fn main() {
    print(Float64(42))

    do {
        print(try toInteger(42.0))
        print(try toInteger(-9223372036854775808.0))
    } catch error {
        print(error)
    }

    do {
        print(try toInteger(42.5))
    } catch error {
        print(error)
    }

    do {
        print(try toInteger(9223372036854775808.0))
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run numeric-conversion program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "42\n42\n-9223372036854775808\nconversion error\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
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
fn emits_structured_json_diagnostics_with_stable_codes_and_ranges() {
    let source_text = "fn main() {\n    const value = missing\n}";
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run check with JSON diagnostics");

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("{\"schemaVersion\":1,\"command\":\"check\",\"success\":false"));
    assert!(stderr.contains("\"code\":\"semantic.unknown_name\""));
    assert!(stderr.contains(&format!("\"file\":\"{}\"", source.path().display())));
    assert!(stderr.contains("unknown name `missing`"));
    let start = source_text.find("missing").unwrap();
    assert!(stderr.contains(&format!(
        "\"range\":{{\"start\":{start},\"end\":{}}}",
        start + 7
    )));
    assert!(stderr.contains("\"location\":{\"line\":2,\"column\":19}"));
    assert_eq!(stderr.lines().count(), 1);
}

#[test]
fn reports_lexer_and_parser_failures_with_json_codes() {
    for (source_text, code) in [
        ("fn main() { § }", "lexer.unexpected_character"),
        ("fn main( { }", "parser.unexpected_token"),
    ] {
        let source = SourceFile::new(source_text);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(source.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("run check with JSON diagnostics");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(&format!("\"code\":\"{code}\"")), "{stderr}");
        assert!(stderr.starts_with("{\"schemaVersion\":1"), "{stderr}");
    }
}

#[test]
fn builds_integer_division_with_json_diagnostics_enabled() {
    let source = SourceFile::new(
        "fn divide(left: Int, right: Int) throws DivisionError -> Int { return try left / right } fn main() { do { print(try divide(10, 2)) } catch error { print(error) } }",
    );
    let output_path = source.path().with_extension("native");
    let output_file = BuiltFile(output_path.clone());
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source.path())
        .arg("-o")
        .arg(&output_path)
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("build with JSON diagnostics");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    let run = Command::new(&output_file.0)
        .output()
        .expect("run integer division output");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "5\n");
}

#[test]
fn reports_lexical_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  §\n}");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:3:", source.path().display())));
    assert!(stderr.contains("lexical error"));
}

#[test]
fn reports_syntax_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  const value = }\n");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("expected an expression"));
}

#[test]
fn reports_semantic_errors_with_the_path_and_location() {
    let source = SourceFile::new("fn main() {\n  print(missing)\n}");
    let output = run_check(source.path());
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&format!("{}:2:", source.path().display())));
    assert!(stderr.contains("unknown name `missing`"));
}

#[test]
fn missing_files_fail_with_a_path_and_read_error() {
    let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "ashe-cli-missing-{}-{file_id}.ashe",
        std::process::id()
    ));
    let output = run_check(&path);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains(&path.display().to_string()));
    assert!(stderr.contains("error reading source"));
}

#[test]
fn invalid_usage_returns_the_usage_exit_code() {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .output()
        .expect("run ashe without arguments");

    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: ashe check"));
}

#[test]
fn unsupported_commands_and_extra_arguments_return_usage() {
    let unsupported = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .output()
        .expect("run unsupported command");
    assert_eq!(unsupported.status.code(), Some(2));

    let source = SourceFile::new("fn main() {}");
    let extra_argument = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("unexpected")
        .output()
        .expect("run check with extra argument");
    assert_eq!(extra_argument.status.code(), Some(2));
}

#[test]
fn help_returns_success() {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("--help")
        .output()
        .expect("run ashe help");

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: ashe check"));
}

#[test]
fn runs_read_only_arrays_and_reports_catchable_bounds_errors() {
    let source = SourceFile::new(
        "fn read(values: Array<Int>, index: Int) throws BoundsError -> Int { return try values[index] }\
         fn main() { const values: Array<Int> = [10, 20, 30] print(values.count) do { print(try read(values, 1)) } catch error { print(error) } do { print(try read(values, 3)) } catch error { print(error) } do { print(try read(values, -1)) } catch error { print(error) } const empty: Array<Int> = [] print(empty.count) do { print(try empty[0]) } catch error { print(error) } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3\n20\narray index out of bounds\narray index out of bounds\n0\narray index out of bounds\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn rejects_heterogeneous_arrays_and_unhandled_subscripts() {
    for source in [
        "fn main() { const values = [1, true] }",
        "fn main() { const values = [] }",
        "fn main() { const values = [1] print(values[0]) }",
        "fn values() -> Array<Int> { return [1] } fn main() {}",
    ] {
        let file = SourceFile::new(source);
        let output = run_check(file.path());
        assert_eq!(output.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&output.stderr).is_empty());
    }
}

#[test]
fn reports_machine_readable_semantic_diagnostics() {
    for (source, expected_code) in [
        (
            "fn main() { const values = [] }",
            "semantic.cannot_infer_array",
        ),
        (
            "fn values() -> Array<Int> { return [1] } fn main() {}",
            "semantic.array_return_requires_owned_storage",
        ),
        (
            "fn main() { const values = [1] print(values[0]) }",
            "semantic.missing_try",
        ),
        (
            "fn main() { const result = 1 / 0 }",
            "semantic.integer_division_by_zero",
        ),
    ] {
        let file = SourceFile::new(source);
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(file.path())
            .arg("--diagnostics")
            .arg("json")
            .output()
            .expect("check array diagnostics");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("\"code\":\"{expected_code}\"")),
            "{stderr}"
        );
        assert_eq!(stderr.lines().count(), 1);
    }
}

#[test]
fn compares_values_and_reevaluates_mutable_loop_conditions() {
    let source = SourceFile::new(
        r#"fn main() {
    var count = 0
    do {
        while count < 3 {
            print(count)
            count = try count + 1
        }
    } catch error { print(error) }
    if count == 3 { print("equal") }
    if count != 4 { print("not equal") }
    if count <= 3 { print("less or equal") }
    if count >= 3 { print("greater or equal") }
    if 1.5 < 2.0 { print("float order") }
    if "Ashe" == "Ashe" { print("string equality") }
    if "ñ" == "ñ" { print("unicode equality") }
    if 'A' != 'B' { print("character equality") }
    if true == false { print("unexpected bool equality") }
    if 1 + 2 * 3 == 7 { print("precedence") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run comparison program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0\n1\n2\nequal\nnot equal\nless or equal\ngreater or equal\nfloat order\nstring equality\nunicode equality\ncharacter equality\nprecedence\n"
    );
}

#[test]
fn runs_half_open_and_inclusive_integer_ranges() {
    let source = SourceFile::new(
        r#"fn lower() -> Int { print("start") return 1 }
fn upper() -> Int { print("end") return 4 }
fn main() {
    for value in 0..<3 { print(value) }
    for value in 3...5 { print(value) }
    for value in 7...7 { print(value) }
    for value in 8..<8 { print("unexpected") }
    for value in 9223372036854775807...9223372036854775807 { print(value) }
    for value in lower()..<upper() { print(value) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run integer range program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0\n1\n2\n3\n4\n5\n7\n9223372036854775807\nstart\nend\n1\n2\n3\n"
    );
    assert!(output.stderr.is_empty());
}
