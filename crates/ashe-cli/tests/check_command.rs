use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FILE_ID: AtomicUsize = AtomicUsize::new(0);

const LIVE_ALLOCATIONS_PROBE: &str = r#"
@.ashe_test_live_format = private unnamed_addr constant [24 x i8] c"live allocations: %lld\0A\00"
define internal void @ashe_test_assert_no_live_allocations() {
entry:
  %head = load ptr, ptr @.ashe.allocations
  br label %loop
loop:
  %node = phi ptr [ %head, %entry ], [ %next, %advance ]
  %count = phi i64 [ 0, %entry ], [ %next_count, %advance ]
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %check, label %advance
advance:
  %next_slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %next = load ptr, ptr %next_slot
  %next_count = add i64 %count, 1
  br label %loop
check:
  %empty = icmp eq i64 %count, 0
  br i1 %empty, label %clean, label %leaked
leaked:
  call i32 (ptr, ...) @printf(ptr @.ashe_test_live_format, i64 %count)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
clean:
  ret void
}
"#;

#[test]
fn reports_the_cli_version_with_long_and_short_flags() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg(flag)
            .output()
            .expect("run ashe version command");

        assert!(output.status.success(), "{flag} should succeed");
        assert_eq!(
            String::from_utf8(output.stdout).expect("version output is UTF-8"),
            format!("ashe {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(output.stderr.is_empty());
    }
}

struct SourceFile(PathBuf);

impl SourceFile {
    fn new(source: &str) -> Self {
        Self::new_bytes(source.as_bytes())
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn new_bytes(bytes: &[u8]) -> Self {
        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-cli-check-{}-{file_id}.ashe",
            std::process::id()
        ));
        fs::write(&path, bytes).expect("write temporary source bytes");
        Self(path)
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn markdown_file(path: &str) -> String {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(repository.join(path))
        .unwrap_or_else(|error| panic!("read documentation file {path}: {error}"))
}

fn first_ashe_code_block(markdown: &str, path: &str) -> String {
    markdown
        .split_once("```ashe\n")
        .and_then(|(_, remainder)| remainder.split_once("\n```"))
        .map(|(example, _)| example.to_owned())
        .unwrap_or_else(|| panic!("documentation file {path} has no Ashe code block"))
}

fn first_ashe_markdown_example(path: &str) -> String {
    first_ashe_code_block(&markdown_file(path), path)
}

struct BuiltFile(PathBuf);

impl Drop for BuiltFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let mut debug_bundle = self.0.as_os_str().to_os_string();
        debug_bundle.push(".dSYM");
        let _ = fs::remove_dir_all(PathBuf::from(debug_bundle));
    }
}

fn snapshot_files(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn collect(
        root: &std::path::Path,
        directory: &std::path::Path,
        files: &mut Vec<(PathBuf, Vec<u8>)>,
    ) {
        for entry in fs::read_dir(directory).expect("read artifact directory") {
            let path = entry.expect("read artifact entry").path();
            if path.is_dir() {
                collect(root, &path, files);
            } else if path.is_file() {
                files.push((
                    path.strip_prefix(root)
                        .expect("artifact file is inside root")
                        .to_path_buf(),
                    fs::read(path).expect("read artifact file"),
                ));
            }
        }
    }

    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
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
    if const name = maybeName {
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
fn check_validates_llvm_ir_without_needing_a_native_toolchain() {
    let source = SourceFile::new(
        r#"fn main() {
    const answer = 40 + 2
    print(answer)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .env("PATH", "")
        .output()
        .expect("run ashe check without a native toolchain on PATH");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_transparent_type_aliases_in_composed_type_positions() {
    let source = SourceFile::new(
        r#"typealias UserId = Identifier
typealias Identifier = Int
typealias UserIds = Array<UserId>
typealias MaybeId = UserId?
typealias UserLabel = (UserId, String)
protocol Identified { var id: UserId { get } }
struct User: Identified { id: UserId }
enum Event { case created(UserId) }
fn identity(value: UserId) -> Identifier { return value }
fn main() {
    const user = User(id: identity(42))
    const ids: UserIds = [user.id]
    const event = Event.created(user.id)
    do {
        const first = ids[0]
        const label: UserLabel = (first, "primary")
        const maybe: MaybeId = label.0
        print(maybe ?? 0)
        print(label.1)
        switch event {
        case .created(id) { print(id) }
        }
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run type alias program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\nprimary\n42\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn checks_optional_values_and_control_flow() {
    let source = SourceFile::new(
        r#"fn main() {
    const nickname: String? = nil
    const displayName = nickname ?? "Guest"
    if const name = nickname {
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
fn runs_both_nil_coalescing_spellings_with_lazy_fallbacks() {
    let source = SourceFile::new(
        r#"fn fallback() -> String {
    print("fallback evaluated")
    return "fallback"
}

fn main() {
    const present: String? = "present"
    const missing: String? = nil
    print(present ?? fallback())
    print(present otherwise fallback())
    print(missing ?? fallback())
    print(missing otherwise fallback())
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run both nil coalescing spellings");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "present\npresent\nfallback evaluated\nfallback\nfallback evaluated\nfallback\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_inferred_expression_body_functions() {
    let source = SourceFile::new(
        r#"fn echo(value: Int) = value
fn identity<T>(value: T) = value
fn later(value: Int) = value
fn forward(value: Int) = later(value)
fn main() {
    print(echo(4))
    print(identity("Ashe"))
    print(forward(8))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run expression-bodied functions");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "4\nAshe\n8\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_mixed_labeled_calls_and_reports_missing_call_labels() {
    let source_text = r#"fn combine(from left: Int, _ right: Int, with suffix: String) -> String {
    return "\(left + right)\(suffix)"
}
fn main() { print(combine(from: 2, 3, with: "!")) }"#;
    let source = SourceFile::new(source_text);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run labeled function call");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"5!\n");

    let invalid_source = "fn greet(to target: Int) {} fn main() { greet(1) }";
    let invalid = SourceFile::new(invalid_source);
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(invalid.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("check missing argument label");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("\"code\":\"semantic.argument_label\""));
    assert!(stderr.contains("missing label `to`"));
    assert!(stderr.contains("\"location\":{\"line\":1,"));
}

#[test]
fn short_circuits_logical_operators_and_evaluates_bool_expressions() {
    let source = SourceFile::new(
        r#"fn touched() -> Bool { print("right side ran") return true }
fn main() {
    const skippedAnd = false && touched()
    const skippedOr = true || touched()
    const skippedWordOr = true or touched()
    const evaluatedWordOr = false or touched()
    const negated = !false
    const grouped = (1 < 2) && (2 < 3) || false
    print(skippedAnd)
    print(skippedOr)
    print(skippedWordOr)
    print(evaluatedWordOr)
    print(negated)
    print(grouped)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run logical expression program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "right side ran\nfalse\ntrue\ntrue\ntrue\ntrue\ntrue\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_wildcard_enum_switch_and_rejects_nonfinal_wildcard() {
    let source = SourceFile::new(
        r#"enum Outcome { case accepted(String) case rejected(Int) case pending }
fn main() {
    const outcome = Outcome.rejected(409)
    switch outcome {
    case .accepted(message) { print(message) }
    case _ { print("not accepted") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run wildcard switch program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "not accepted\n");

    let invalid = SourceFile::new(
        "enum Outcome { case accepted case rejected } fn main() { switch Outcome.accepted { case _ {} case .rejected {} } }",
    );
    let output = run_check(invalid.path());
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("case _` must be the last"));

    let duplicate = SourceFile::new(
        "enum Outcome { case accepted case rejected } fn main() { switch Outcome.accepted { case _ {} case _ {} } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(duplicate.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("check duplicate wildcard diagnostics");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("semantic.duplicate_switch_case"));
}

#[test]
fn runs_enum_switch_with_discarded_associated_value() {
    let source = SourceFile::new(
        r#"enum Outcome { case accepted(String, Int) case rejected }
fn main() {
    const outcome = Outcome.accepted("saved", 201)
    switch outcome {
    case .accepted(_, status) { print(status) }
    case .rejected { print("rejected") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run discarded-payload switch program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "201\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_break_and_continue_in_nested_loops() {
    let source = SourceFile::new(
        r#"fn main() {
    var once = false
    while once == false {
        once = true
        continue
    }
    while true { break }
    for outer in 0..<3 {
        for inner in 0..<3 {
            if inner == 1 { continue }
            if inner == 2 { break }
            print(inner)
        }
        if outer == 1 { continue }
        print(outer)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested loop control program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "0\n0\n0\n0\n2\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_do_while_at_least_once_and_honors_loop_control() {
    let source = SourceFile::new(
        r#"fn main() {
    var keepGoing = true
    var first = true
    do {
        if first {
            first = false
            continue
        }
        print("again")
        keepGoing = false
    } while keepGoing
    var stop = false
    do { print("once") } while stop
    do { print("break") break } while true
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run do-while program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "again\nonce\nbreak\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn destructures_nested_tuples_once_with_binding_mutability() {
    let source = SourceFile::new(
        r#"fn makeValue() -> (Int, (String, Int)) {
    print("evaluated")
    return (7, ("seven", 9))
}

fn main() {
    const (number, (word, code)): (Int, (String, Int)) = makeValue()
    print(number)
    print(word)
    print(code)
    var (left, right) = (1, 2)
    left = 3
    right = 4
    print((left, right))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested tuple destructuring");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "evaluated\n7\nseven\n9\n(3, 4)\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn preserves_nul_bytes_in_string_equality_printing_and_interpolation() {
    let nul = '\0';
    let source = SourceFile::new(&format!(
        "fn echo(value: String) -> String {{ return value }}\nfn main() {{\n    const left = \"a{nul}b\"\n    const same = \"a{nul}b\"\n    const different = \"a{nul}c\"\n    const short = \"a{nul}\"\n    const zero: Char = \'{nul}\'\n    const returned = echo(left)\n    const maybe: String? = left\n    const values = [left]\n    print(left == same)\n    print(left == different)\n    print(left == short)\n    print(left)\n    print(returned)\n    print(\"value: \\(left)\")\n    print(\"char: \\(zero)\")\n    print(maybe)\n    print(values)\n    print((left, 1))\n}}\n"
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run NUL-containing strings");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"true\nfalse\nfalse\na\0b\na\0b\nvalue: a\0b\nchar: \0\na\0b\n[a\0b]\n(a\0b, 1)\n"
    );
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
fn runs_payload_free_enum_switches_with_exhaustive_native_dispatch() {
    let source = SourceFile::new(
        r#"enum Direction { case north case south }
fn opposite(direction: Direction) -> Direction {
    switch direction {
        case .north { return Direction.south }
        case .south { return Direction.north }
    }
}

fn main() {
    const direction = Direction.north
    print(opposite(direction) == Direction.south)
    print(direction)
    print("direction=\(direction)")
    switch direction {
        case .north { print("north") }
        case .south { print("south") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true\nnorth\ndirection=north\nnorth\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_associated_enum_payloads_and_switch_bindings() {
    let source = SourceFile::new(
        r#"struct Receipt { code: Int }
enum Outcome { case accepted(String, Receipt) case rejected(Int) case noContent }
enum Batch { case items(Array<Int>) }
fn makeMessage() -> String { print("message") return "saved" }
fn makeReceipt() -> Receipt { print("receipt") return Receipt(code: 201) }
fn makeOutcome() -> Outcome { return Outcome.accepted(makeMessage(), makeReceipt()) }
fn main() {
    const outcome = makeOutcome()
    switch outcome {
        case .accepted(message, receipt) {
            print(message)
            print(receipt.code)
        }
        case .rejected(reason) { print(reason) }
        case .noContent { print("empty") }
    }
    const batch = Batch.items([10, 20, 30])
    switch batch {
        case .items(values) { print(values.count) }
    }
    const rejected = Outcome.rejected(409)
    switch rejected {
        case .accepted(message, receipt) { print(message) }
        case .rejected(reason) { print(reason) }
        case .noContent { print("empty") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run associated enum program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "message\nreceipt\nsaved\n201\n3\n409\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn formats_enum_payloads_recursively_in_print_and_interpolation() {
    let source = SourceFile::new(
        r#"enum Detail { case values(Array<Int>, (Bool, String)) case empty }
enum Outcome { case success(Detail, String) case failure(Int) }
fn makeResult() -> Outcome {
    return Outcome.success(Detail.values([1, 2], (true, "ready")), "ok")
}
fn main() {
    print(makeResult())
    print("result=\(makeResult())")
    print(Detail.empty)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum payload formatting program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "success(values([1, 2], (true, ready)), ok)\nresult=success(values([1, 2], (true, ready)), ok)\nempty\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn formats_struct_fields_recursively_in_print_and_interpolation() {
    let source = SourceFile::new(
        r#"struct Point { x: Int, y: Int }
struct Map { label: String, origin: Point?, points: Array<Point>? }
fn makeMap(origin: Point, points: Array<Point>, label: String) -> Map {
    return Map(points: points, label: label, origin: origin)
}
fn main() {
    const origin = Point(y: 2, x: 1)
    var points = [origin, Point(y: 4, x: 3)]
    const label = "grid \(42)"
    const map = makeMap(origin, points, label)
    print(makeMap(origin, points, label))
    points.append(Point(y: 6, x: 5))
    print(origin)
    print(map)
    print("map=\(map)")
    const description = "map=\(map)"
    print(description)
    print(points)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run struct formatting program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = "Map(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\nPoint(x: 1, y: 2)\nMap(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\nmap=Map(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\nmap=Map(label: grid 42, origin: Point(x: 1, y: 2), points: [Point(x: 1, y: 2), Point(x: 3, y: 4)])\n[Point(x: 1, y: 2), Point(x: 3, y: 4), Point(x: 5, y: 6)]\n";
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_nested_tuple_patterns_in_enum_payloads() {
    let source = SourceFile::new(
        r#"enum Event { case record((String, (Int, Bool))) case empty }
fn main() {
    const event = Event.record(("order", (202, true)))
    switch event {
        case .record((name, (code, _))) { print(name) print(code) }
        case .empty { print("empty") }
    }
    const (_, retained) = (false, 7)
    print(retained)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested tuple enum pattern program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "order\n202\n7\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_struct_values_with_named_fields_and_preserves_argument_evaluation_order() {
    let source = SourceFile::new(
        r#"struct Point { x: Int, y: Int }
struct Box { point: Point }
struct Node { children: Array<Node>, value: Int }
fn makeX() -> Int { print("x") return 1 }
fn makeY() -> Int { print("y") return 2 }
fn echo(point: Point) -> Point { return point }
fn main() {
    const point = Point(y: makeY(), x: makeX())
    const copy = echo(point)
    print(copy.x)
    print(copy.y)
    var mutablePoint = Point(x: 3, y: 4)
    mutablePoint.x = 5
    const snapshot = mutablePoint
    mutablePoint.x = 8
    print(snapshot.x)
    print(mutablePoint.x)
    var box = Box(point: mutablePoint)
    box.point.y = 9
    print(box.point.y)
    const root = Node(value: 7, children: [])
    print(root.children.count)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run struct program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "y\nx\n1\n2\n5\n8\n9\n0\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn mutates_tuple_members_through_var_bindings_and_nested_aggregates() {
    let source = SourceFile::new(
        r#"struct Point { x: Int }
struct Box { point: Point, pair: (Int, Int) }
fn main() {
    var direct = (1, "before")
    direct.0 = 2
    direct.1 = "after"
    print(direct)

    var pair = ((1, "one"), (2, "two"))
    pair.0.1 = "changed"
    pair.1.0 = 9
    const snapshot = pair
    pair.0.0 = 8
    print(snapshot)
    print(pair)

    var box = Box(point: Point(x: 3), pair: (4, 5))
    box.pair.1 = 6
    var mixed = (box, Point(x: 7))
    mixed.0.point.x = 10
    mixed.1.x = 11
    print(mixed.0.pair)
    print(mixed.0.point.x)
    print(mixed.1.x)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run tuple mutation program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "(2, after)\n((1, changed), (9, two))\n((8, changed), (9, two))\n(4, 6)\n10\n11\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_machine_readable_missing_struct_fields() {
    let source =
        SourceFile::new("struct Point { x: Int, y: Int } fn main() { const point = Point(x: 1) }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run ashe check");
    assert!(!output.status.success());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostics.contains("\"code\":\"semantic.missing_struct_fields\""));
    assert!(diagnostics.contains("\"range\":{"));
}

#[test]
fn reports_machine_readable_invalid_assignment_target() {
    let source = SourceFile::new("fn main() { var values = [1] values.count = 2 }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .arg("--diagnostics")
        .arg("json")
        .output()
        .expect("run ashe check");
    assert!(!output.status.success());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostics.contains("\"code\":\"semantic.invalid_assignment_target\""));
}

#[test]
fn validates_representative_benchmark_fixtures() {
    for source in [
        include_str!("../../../benchmarks/fixtures/ashe/core.ashe"),
        include_str!("../../../benchmarks/fixtures/ashe/collections.ashe"),
        include_str!("../../../benchmarks/fixtures/ashe/errors.ashe"),
        include_str!("../../../benchmarks/fixtures/ashe/performance.ashe"),
        include_str!("../../../benchmarks/fixtures/performance/ashe/checked_sum.ashe"),
        include_str!("../../../benchmarks/fixtures/tokenizer/ashe/invoice.canonical.ashe"),
    ] {
        let file = SourceFile::new(source);
        let output = run_check(file.path());
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn runs_representative_cpu_benchmark_fixture() {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../benchmarks/fixtures/ashe/performance.ashe"
        ))
        .output()
        .expect("run the CPU benchmark fixture");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "4999950000\n");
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
    if const text = value {
        return text
    } else {
        return "missing"
    }
}

fn increment(value: Int) -> Int {
    return value + 1
}

fn recover(value: Float64) -> Int {
    do {
        return try Int(value)
    } catch error {
        return 0
    }
}

fn main() {
    print(unwrap("Ashe"))
    print(unwrap(nil))
    print(increment(41))
    print(recover(41.0))
    print(recover(9223372036854775808.0))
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
        "Ashe\nmissing\n42\n41\n0\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_float_and_checked_integer_division() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, ArithmeticError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    print(-7 / 3)
    show(10.checkedDivide(0))
    show((-9223372036854775808).checkedDivide(-1))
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
        "-2\nfailure divisionByZero\nfailure overflow\n3.5\ninf\n"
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
fn releases_array_temporaries_after_printing_and_interpolating_them() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> { return [4, 8] }
fn main() {
    print(makeValues())
    print("inline: \(makeValues())")
    const description = "saved: \(makeValues())"
    print(description)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run printing and interpolation of array temporaries");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[4, 8]\ninline: [4, 8]\nsaved: [4, 8]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn specializes_generic_functions_for_distinct_argument_types() {
    let source = SourceFile::new(
        "struct Point { x: Int } fn identity<T>(value: T) -> T { return value } fn pair<A, B>(left: A, right: B) -> (A, B) { return (left, right) } fn count<T>(values: Array<T>) -> Int { return values.count } fn countOr<T>(values: Array<T>, fallback: T) -> Int { return values.count } fn fallback<T>(value: T?, other: T) -> T { return value ?? other } fn main() { const number = identity(42) const repeated = identity(7) const label = identity(\"Ashe\") const point = identity(Point(x: 9)) const values = pair(number, label) const intCount = count([1, 2]) const stringCount = count([\"a\", \"b\", \"c\"]) const selected = fallback(nil, 11) const emptyCount = countOr([], 12) print(number) print(repeated) print(label) print(point.x) print(values.0) print(values.1) print(intCount) print(stringCount) print(selected) print(emptyCount) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run generic program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "42\n7\nAshe\n9\n42\nAshe\n2\n3\n11\n0\n"
    );
}

#[test]
fn runs_equatable_constrained_generic_functions() {
    let source = SourceFile::new(
        r#"struct Point: Equatable { x: Int }
enum Direction: Equatable { case north case south }
fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right }
fn alsoSame<U: Equatable>(left: U, right: U) -> Bool { return same(left, right) }
fn main() {
    print(alsoSame(7, 7))
    print(same("Ashe", "Swift"))
    print(same(Point(x: 3), Point(x: 3)))
    print(same(Direction.north, Direction.south))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run Equatable-constrained generic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true\nfalse\ntrue\nfalse\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_user_defined_marker_protocol_constrained_generics() {
    let source = SourceFile::new(
        r#"protocol PacketMarker {}
protocol SecondaryMarker {}
struct Message: PacketMarker, SecondaryMarker { text: String }
enum Event: PacketMarker { case delivered }
fn forward<T: PacketMarker>(value: T) -> T { return value }
fn nested<U: PacketMarker>(value: U) -> U { return forward(value) }
fn main() {
    print(nested(Message(text: "ready")).text)
    print(forward(Event.delivered))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run marker-protocol generic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ready\ndelivered\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_generics_with_composed_protocol_constraints() {
    let source = SourceFile::new(
        r#"protocol Marker {}
struct Point: Equatable, Marker { x: Int }
fn same<T: Equatable & Marker>(left: T, right: T) -> Bool { return left == right }
fn forward<U: Equatable & Marker>(left: U, right: U) -> Bool { return same(left, right) }
fn main() { print(forward(Point(x: 5), Point(x: 5))) }"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run a composed-protocol generic program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_generics_that_read_protocol_properties() {
    let source = SourceFile::new(
        r#"protocol Identifiable { var id: Int { get } }
protocol Named { var name: String { get } }
struct User: Identifiable, Named { id: Int, name: String }
fn describe<T: Identifiable & Named>(value: T) -> String {
    return "\(value.id): \(value.name)"
}
fn getName<T: Named>(value: T) -> String { return value.name }
fn main() {
    const user = User(id: 42, name: "Ashe")
    print(describe(user))
    print(getName(user))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run generic protocol-property program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42: Ashe\nAshe\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn runs_generic_calls_between_generic_functions() {
    let source = SourceFile::new(
        r#"fn identity<T>(value: T) -> T { return value }
fn select<T>(value: T, fallback: T?, unused: Array<T>) -> T { return fallback otherwise value }
fn wrap<U>(value: U) -> U { return select(identity(value), nil, []) }
fn reset<T>(value: T, recurse: Bool) { if recurse { reset(0, false) } }
fn main() {
    reset("start", true)
    print(wrap(42))
    print(wrap("Ashe"))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run nested generic calls");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\nAshe\n");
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
    if const value = lifted.0 {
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
            value = value + 1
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
fn checked_integer_overflow_returns_a_result() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, ArithmeticError>) {
    switch result {
        case .success(value) { print(value) }
        case .failure(error) { print(error) }
    }
}
fn main() {
    show(41.checkedAdd(1))
    show(9223372036854775807.checkedAdd(1))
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
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\noverflow\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_caught_errors_returned_through_generic_functions() {
    let source = SourceFile::new(
        r#"fn identity<T>(value: T) -> T { return value }
fn failConversion(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn main() {
    do {
        print(try failConversion(1.5))
    } catch error {
        const escaped = identity(error)
        print(escaped)
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run generic error-ownership program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\nconversion error\n"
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
    print(Float(43))
    const alias: Float = Float(0.5)
    print(alias)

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
        "42\n43\n0.5\n42\n-9223372036854775808\nconversion error\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn user_function_named_float_takes_precedence_over_the_type_alias_constructor() {
    let source =
        SourceFile::new("fn Float(value: Int) -> Int { return 43 } fn main() { print(Float(42)) }");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run a function that shares the Float type alias name");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "43\n");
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
fn reports_invalid_utf8_source_with_a_byte_range_for_all_compile_commands() {
    for (bytes, range) in [
        (
            b"fn main() {\n  \xFF\n}".as_slice(),
            "\"start\":14,\"end\":15",
        ),
        (
            b"fn main() {\n  \xE2\x82".as_slice(),
            "\"start\":14,\"end\":16",
        ),
    ] {
        let source = SourceFile::new_bytes(bytes);
        for command in ["check", "build", "run"] {
            let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
                .arg(command)
                .arg(source.path())
                .arg("--diagnostics")
                .arg("json")
                .output()
                .expect("run command with invalid UTF-8 source");

            assert_eq!(output.status.code(), Some(1), "{command}");
            assert!(output.stdout.is_empty(), "{command}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("\"code\":\"source.invalid_utf8\""),
                "{stderr}"
            );
            assert!(
                stderr.contains(&format!("\"range\":{{{range}}}")),
                "{stderr}"
            );
            assert!(
                stderr.contains("\"location\":{\"line\":2,\"column\":3}"),
                "{stderr}"
            );
        }
    }

    let source = SourceFile::new_bytes(b"fn main() {\n  \xFF\n}");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source.path())
        .output()
        .expect("run check with invalid UTF-8 source and text diagnostics");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(":2:3: source is not valid UTF-8"),
        "{stderr}"
    );
}

#[test]
fn reports_compiler_failures_with_json_codes() {
    for (source_text, code) in [
        ("fn main() { § }", "lexer.unexpected_character"),
        ("fn main( { }", "parser.unexpected_token"),
        ("fn helper() {}", "semantic.missing_entry_point"),
        ("fn main(value: Int) {}", "semantic.invalid_entry_point"),
        ("fn main<T>() {}", "semantic.invalid_entry_point"),
        (
            "fn main() -> Int { return 1 }",
            "semantic.invalid_entry_point",
        ),
        ("fn main() = 1", "semantic.invalid_entry_point"),
        (
            "enum Failure { case stopped } fn main() throws Failure {}",
            "semantic.invalid_entry_point",
        ),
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
    let source = SourceFile::new("fn main() { print(10 / 2) }");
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
fn runs_read_only_arrays_and_checked_bounds_results() {
    let source = SourceFile::new(
        r#"fn show(result: Result<Int, BoundsError>) {
    switch result {
        case .success(value) { print("success \(value)") }
        case .failure(error) { print("failure \(error)") }
    }
}
fn main() {
    const values: Array<Int> = [10, 20, 30]
    print(values.count)
    show(values.checkedAt(1))
    show(values.checkedAt(3))
    show(values.checkedAt(-1))
    const empty: Array<Int> = []
    print(empty.count)
    show(empty.checkedAt(0))
}"#,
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
        "3\nsuccess 20\nfailure array index out of bounds\nfailure array index out of bounds\n0\nfailure array index out of bounds\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn throws_and_catches_user_defined_enum_errors() {
    let source = SourceFile::new(
        r#"enum LookupError { case missing(Int) case invalid(String) }
fn find(id: Int) throws LookupError -> String {
    if id < 0 { throw LookupError.missing(id) }
    throw LookupError.invalid("bad id")
}
fn forward(id: Int) throws LookupError -> String { return try find(id) }
fn main() {
    do { print(try forward(-7)) } catch error { print(error) }
    do { print(try forward(3)) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run custom enum error program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "missing(-7)\ninvalid(bad id)\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn catches_payload_free_errors_and_releases_the_error_descriptor() {
    let source = SourceFile::new(
        "enum Failure { case unavailable } fn fail() throws Failure { throw Failure.unavailable } fn main() { do { try fail() } catch error { print(error) } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run payload-free error program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "unavailable\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn array_append_grows_geometrically_and_detaches_shared_nested_values() {
    let source = SourceFile::new(
        r#"fn main() {
    var numbers: Array<Int> = []
    for value in 0..<12 { numbers.append(value) }
    var original = numbers
    numbers.append(12)
    print(numbers.count)
    print(numbers)
    print(original.count)
    print(original)

    var inner = [1]
    var groups: Array<Array<Int>> = []
    groups.append(inner)
    inner.append(2)
    groups.append([3])
    groups.append(inner)
    print(groups)
    print(inner)

    var transferred: Array<Array<Int>> = [[8]]
    transferred.append([9])
    print(transferred)
    var sharedNested = [[4]]
    var sharedNestedCopy = sharedNested
    sharedNested.append([5])
    print(sharedNested)
    print(sharedNestedCopy)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array append program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "13\n[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]\n12\n[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]\n[[1], [3], [1, 2]]\n[1, 2]\n[[8], [9]]\n[[4], [5]]\n[[4]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn array_append_rejects_immutable_roots_and_type_mismatches() {
    let immutable = SourceFile::new("fn main() { const values = [1] values.append(2) }");
    let rejected = run_check(immutable.path());
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("immutable"));

    let mismatch = SourceFile::new("fn main() { var values = [1] values.append(true) }");
    let rejected = run_check(mismatch.path());
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("expected type Int"));
}

#[test]
fn array_append_propagates_errors_from_the_value_expression() {
    let source = SourceFile::new(
        r#"fn makeValues(value: Float64) throws ConversionError -> Array<Int> {
    return [try Int(value)]
}
fn main() {
    var groups = [[1]]
    do { groups.append(try makeValues(1.5)) } catch error { print(error) }
    print(groups)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array append with a throwing value expression");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n[[1]]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn compares_owned_dynamic_strings() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    print(makeText(7) == makeText(7))
    print(makeText(7) != makeText(8))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string comparison program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\ntrue\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn catches_errors_from_values_inside_interpolated_string_expressions() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "text=\(value)" }
fn makeValues() -> Array<String> { return [makeText(1)] }
fn fail() throws ConversionError -> String { const ignored = try Int(1.5) return "unreachable" }
fn main() {
    do {
        const message = "prefix \(makeText(2)) \(try fail())"
        print(message)
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run string interpolation with a throwing expression");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn interpolates_caught_error_without_freeing_static_error_text() {
    let source = SourceFile::new(
        r#"fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn main() {
    do { const value = try fail() }
    catch error {
        const message = "caught: \(error)"
        print(message)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run error interpolation program");

    assert!(
        output.status.success(),
        "status: {:?}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "caught: conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_replaced_dynamic_strings_in_bindings_and_struct_fields() {
    let source = SourceFile::new(
        r#"struct Label { value: String }
fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    var text = makeText(0)
    text = makeText(1)
    var label = Label(value: makeText(2))
    label.value = makeText(3)
    print(text)
    print(label.value)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string replacement program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "value=1\nvalue=3\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_dynamic_strings_when_copying_bindings() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn forward(value: String) -> String { return value }
fn main() {
    const first = makeText(7)
    const alias = first
    const returned = forward(alias)
    const maybe: String? = returned
    if const visible = maybe { print(visible) }
    const values = [first, alias, returned]
    var changed = values
    changed.append(makeText(9))
    for index in 0..<1000 {
        const transient = makeText(index)
    }
    print(values)
    print(changed)
    print(makeText(11))
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run string value-copy program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "value=7\n[value=7, value=7, value=7]\n[value=7, value=7, value=7, value=9]\nvalue=11\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_array_storage_when_copying_nested_value_types() {
    let source = SourceFile::new(
        r#"struct Box { items: Array<Int> }
enum Envelope { case box(Box) }
fn echo(value: Box) -> Box { return value }
fn main() {
    const original = Box(items: [10, 20])
    const alias = original
    const pair = (alias, original)
    const optional: Box? = alias
    const selected = optional ?? original
    const returned = echo(selected)
    const envelope = Envelope.box(returned)
    var replaceable = original
    replaceable = alias
    if const unwrapped = optional { print(unwrapped.items.count) } else { print(0) }
    switch envelope { case .box(value) { print(value.items.count) } }
    print(pair.0.items.count)
    print(replaceable.items.count)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array value-copy program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2\n2\n2\n2\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn returns_heap_backed_arrays_through_functions_and_compound_values() {
    let source = SourceFile::new(
        r#"enum Packet { case values(Array<Int>) }
fn makeValues() -> Array<Int> { return [10, 20] }
fn identity<T>(value: T) -> T { return value }
fn makePacket() -> (String, Array<Int>, Packet) {
    return ("saved", identity(makeValues()), Packet.values([30, 40]))
}
fn main() {
    const (label, values, packet) = makePacket()
    print(label)
    print(values.count)
    print(values[1])
    switch packet { case .values(nested) { print(nested.count) } }
    const empty = makeEmpty()
    print(empty.count)
}
fn makeEmpty() -> Array<Int> { return [] }"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run program that returns heap-backed arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "saved\n2\n20\n2\n0\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_array_temporaries_after_reading_their_count() {
    let source = SourceFile::new(
        "fn makeValues() -> Array<Int> { return [10, 20] } fn main() { print(makeValues().count) }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array count on a temporary return value");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_owned_string_arguments_when_later_argument_throws() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn combine(text: String, value: Int) -> String { return text }
fn main() {
    do { print(try combine(makeText(7), fail())) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run call with a string argument before a throwing argument");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_earlier_owned_call_arguments_when_a_later_argument_throws() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> { return [10, 20] }
fn fail() throws ConversionError -> Int { return try Int(1.5) }
fn combine(values: Array<Int>, value: Int) -> Int { return value }
fn main() {
    do { print(try combine(makeValues(), fail())) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run call with a throwing later argument");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn cleans_up_owned_enum_payloads_when_a_later_payload_throws() {
    let source = SourceFile::new(
        r#"enum Packet { case contents(Array<Int>, Int) }
fn fail(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn main() {
    do {
        const packet = Packet.contents([10, 20], try fail(1.5))
        print(packet)
    } catch error { print(error) }
    print("continued")
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum construction with a throwing later payload");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\ncontinued\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn transfers_array_elements_before_releasing_temporary_subscript_bases() {
    let source = SourceFile::new(
        r#"fn makeGroups() -> Array<Array<Int>> { return [[10, 20], [30]] }
fn read(index: Int) -> Array<Int> {
    return makeGroups()[index]
}
fn failIndex() throws ConversionError -> Int { return try Int(1.5) }
fn readWithFailingIndex() throws ConversionError -> Int {
    return try [10][try failIndex()]
}
fn main() {
    print(read(0))
    do { print(try readWithFailingIndex()) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array subscripting from an owned temporary");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[10, 20]\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn transfers_array_fields_before_releasing_temporary_aggregates() {
    let source = SourceFile::new(
        r#"struct Box { items: Array<Int> }
fn makeBox() -> Box { return Box(items: [10, 20]) }
fn makePair() -> (String, Array<Int>) { return ("values", [30, 40, 50]) }
fn main() {
    const items = makeBox().items
    print(items)
    print(makeBox().items.count)
    print(makePair().1.count)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run member accesses from owned aggregate temporaries");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[10, 20]\n2\n3\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_discarded_arrays_in_tuple_and_enum_payload_patterns() {
    let source = SourceFile::new(
        r#"enum Packet { case pair(Array<Int>, (Array<Int>, Int)) }
fn makePair() -> (Array<Int>, Array<Int>) { return ([1, 2], [3, 4]) }
fn main() {
    const (_, retained) = makePair()
    print(retained)
    const packet = Packet.pair([5], ([6, 7], 8))
    switch packet {
        case .pair(_, (_, count)) { print(count) }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run tuple and enum destructuring with discarded arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[3, 4]\n8\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn destructures_dynamic_string_tuples_without_consuming_a_borrowed_source() {
    let source = SourceFile::new(
        r#"fn makePair() -> (String, (String, String)) {
    return ("head=\(1)", ("middle=\(2)", "tail=\(3)"))
}
fn inspect(pair: (String, (String, String))) {
    const (head, (middle, _)) = pair
    print(head)
    print(middle)
}
fn main() {
    const pair = makePair()
    inspect(pair)
    print(pair)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run dynamic string tuple destructuring program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "head=1\nmiddle=2\n(head=1, (middle=2, tail=3))\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_owned_values_built_before_later_aggregate_elements_throw() {
    let source = SourceFile::new(
        r#"struct Pair { first: Array<Int>, second: Array<Int> }
enum Packet { case pair(Array<Int>, Array<Int>) }
fn makeNested() -> Array<Array<Int>> { return [[9]] }
fn fail() throws ConversionError -> Array<Int> { const ignored = try Int(1.5) return [] }
fn main() {
    do { const value = [[1], try fail()] } catch error { print(error) }
    do { const value = ([1], try fail()) } catch error { print(error) }
    do { const value = Pair(first: [1], second: try fail()) } catch error { print(error) }
    do { const value = Packet.pair([1], try fail()) } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run aggregates whose later values throw");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "conversion error\n".repeat(4)
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn releases_owned_arrays_in_optional_and_enum_control_flow() {
    let source = SourceFile::new(
        r#"enum Payload {
    case empty
    case values(Array<Int>)
}
fn makeValues() -> Array<Int>? { return [1, 2] }
fn makeNone() -> Array<Int>? { return nil }
fn makePayload() -> Payload { return Payload.values([3, 4]) }
fn main() {
    const coalesced = makeValues() ?? [9]
    print(coalesced)
    if const values = makeValues() { print(values) }
    if const absent = makeNone() { print(absent) } else { print("none") }
    print(makePayload())
    switch makePayload() {
        case .empty { print("empty") }
        case _ { print("payload") }
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run optional and enum ownership branches");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[1, 2]\n[1, 2]\nnone\nvalues([3, 4])\npayload\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn retains_returned_local_arrays_before_dropping_the_callee_scope() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> {
    const values = [10, 20]
    return values
}
fn main() {
    const values = makeValues()
    print(values[1])
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run function returning its owned local array");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn drops_owned_arrays_when_errors_are_propagated_and_caught() {
    let source = SourceFile::new(
        r#"fn fail() throws ConversionError -> Int {
    const local = [10]
    return try Int(1.5)
}
fn main() {
    const outer = [1]
    do {
        const scoped = [3]
        print(try fail())
    } catch error {
        print(outer.count)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run handled error after dropping owned arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn drops_replaced_arrays_in_bindings_and_aggregate_fields() {
    let source = SourceFile::new(
        r#"struct Box { values: Array<Int> }
fn main() {
    var box = Box(values: [10])
    box.values = [20]
    var values = [30]
    values = [40]
    do {
        print(box.values[0])
        print(values[0])
    } catch error {
        print(error)
    }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run assignments that replace owned arrays");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\n40\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn rejects_heterogeneous_arrays_and_invalid_subscript_types() {
    for source in [
        "fn main() { const values = [1, true] }",
        "fn main() { const values = [] }",
        "fn main() { const values = [1] print(values[true]) }",
    ] {
        let file = SourceFile::new(source);
        let output = run_check(file.path());
        assert_eq!(output.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&output.stderr).is_empty());
    }
}

#[test]
fn array_element_replacement_is_copy_on_write_and_preserves_nested_values() {
    let source = SourceFile::new(
        r#"struct Box { values: Array<Int> }
enum Payload {
    case values(Array<Int>)
    case empty
}
fn main() {
    var values = [10, 20]
    var copy = values
    values[0] = 90
    values[1] = 80
    print(values)
    print(copy)

    var groups = [[1], [2]]
    var groupsCopy = groups
    groups[0] = [9]
    print(groups)
    print(groupsCopy)

    var boxes = [Box(values: [4])]
    var boxesCopy = boxes
    boxes[0] = Box(values: [8])
    print(boxes[0].values)
    print(boxesCopy[0].values)

    var payloads = [Payload.values([5])]
    var payloadsCopy = payloads
    payloads[0] = Payload.values([6])
    switch payloads[0] {
            case .values(items) { print(items) }
            case .empty { print("empty") }
        }
        switch payloadsCopy[0] {
            case .values(items) { print(items) }
            case .empty { print("empty") }
        }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array copy-on-write replacement");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[90, 80]\n[10, 20]\n[[9], [2]]\n[[1], [2]]\n[8]\n[4]\n[6]\n[5]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn array_element_replacement_rejects_immutable_roots() {
    let immutable = SourceFile::new("fn main() { const values = [1] values[0] = 2 }");
    let rejected = run_check(immutable.path());
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("immutable"));

    let ordinary = SourceFile::new("fn main() { var values = [1] values[0] = 2 }");
    let accepted = run_check(ordinary.path());
    assert!(
        accepted.status.success(),
        "ordinary array writes need no try: {}",
        String::from_utf8_lossy(&accepted.stderr)
    );
}

#[test]
fn array_element_replacement_handles_returned_arrays_branches_loops_and_propagation() {
    let source = SourceFile::new(
        r#"fn makeValues() -> Array<Int> { return [1, 2] }
fn main() {
    var values = makeValues()
    var original = values
    if true {
        values[0] = 7
    }
    for index in 0..<1 {
        values[1] = index
    }
    print(values)
    print(original)
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run array mutations through control-flow and error routes");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[7, 0]\n[1, 2]\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn collection_iteration_uses_stable_snapshots_and_cleans_loop_owners() {
    let source = SourceFile::new(
        r#"fn first(values: Array<Array<Int>>) -> Array<Int> {
    for value in values { return value }
    return []
}
fn makeText() -> String { return "Aé水🙂\(42)" }
fn firstCharacter(text: String) -> Char {
    for character in text { return character }
    return '!'
}
fn makeValues() -> Array<Int> { print("source") return [12, 13] }
fn fail(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn main() {
    const values = [1, 2, 3]
    var sum = 0
    for value in values {
        sum = sum + value
    }
    print(sum)

    var changed = [1, 2, 3]
    for value in changed {
        print(value)
        if value == 2 { changed.append(4) }
    }
    print(changed)

    const empty: Array<Int> = []
    for value in empty { print(value) }

    for value in [5, 6, 7] {
        if value == 5 { continue }
        if value == 6 { break }
        print(value)
    }

    for value in [20] {
        const owned = [value]
        break
    }
    for value in [21] {
        const owned = [value]
        continue
    }

    print(first([[8, 9]]))
    for value in makeValues() { print(value) }
    var text = makeText()
    for character in text {
        print(character)
        if character == 'A' { text = "changed" }
    }
    print(text)
    for character in "" { print(character) }
    const dynamicText = makeText()
    print(firstCharacter(dynamicText))
    for character in dynamicText {
        print(character)
        break
    }
    for character in dynamicText {
        if character == 'A' { continue }
        print(character)
        break
    }
    do {
        for character in makeText() { const ignored = try fail(1.5) }
    } catch error { print(error) }
    for value in [10] {
        do { const ignored = try fail(1.5) } catch error { print(error) }
        print(value)
    }
    do {
        for value in [11] { const ignored = try fail(1.5) }
    } catch error { print(error) }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run collection iteration program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "6\n1\n2\n3\n[1, 2, 3, 4]\n[8, 9]\nsource\n12\n13\nA\né\n水\n🙂\n4\n2\nchanged\nA\nA\né\nconversion error\nconversion error\n10\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn reports_machine_readable_semantic_diagnostics() {
    for (source, expected_code) in [
        (
            "typealias Missing = NotAType fn main() {}",
            "semantic.unknown_type",
        ),
        (
            "typealias Value = Int typealias Value = String fn main() {}",
            "semantic.duplicate_type_alias",
        ),
        (
            "typealias First = Second typealias Second = First fn main() {}",
            "semantic.recursive_type_alias",
        ),
        (
            "fn identity<T, T>(value: T) -> T { return value } fn main() {}",
            "semantic.duplicate_type_parameter",
        ),
        (
            "protocol Marker {} fn identity<T: Marker & Marker>(value: T) -> T { return value } fn main() {}",
            "semantic.duplicate_protocol_constraint",
        ),
        (
            "fn empty<T>() -> T { return nil } fn main() { const value = empty() }",
            "semantic.cannot_infer_type_parameter",
        ),
        (
            "fn unresolved() = unresolved() fn main() {}",
            "semantic.cannot_infer_return_type",
        ),
        (
            "fn grow<T>(value: T) { grow((value, 0)) } fn main() { grow(1) }",
            "semantic.recursive_generic_instantiation",
        ),
        (
            "fn identity<T: Printable>(value: T) -> T { return value } fn main() {}",
            "semantic.unsupported_type_parameter_constraint",
        ),
        (
            "struct Point: Printable { x: Int } fn main() {}",
            "semantic.unsupported_protocol",
        ),
        (
            "struct Point: Equatable, Equatable { x: Int } fn main() {}",
            "semantic.duplicate_protocol_conformance",
        ),
        (
            "protocol Named { var name: String { get } var name: String { get } } fn main() {}",
            "semantic.duplicate_protocol_property",
        ),
        (
            "protocol Named {} fn read<T: Named>(value: T) -> String { return value.name } fn main() {}",
            "semantic.unknown_protocol_property",
        ),
        (
            "protocol Left { var value: Int { get } } protocol Right { var value: String { get } } fn read<T: Left & Right>(value: T) -> Int { return value.value } fn main() {}",
            "semantic.conflicting_protocol_property",
        ),
        (
            "protocol Named { var name: String { get } var name: String { get } } fn main() {}",
            "semantic.duplicate_protocol_property",
        ),
        (
            "protocol Named {} fn read<T: Named>(value: T) -> String { return value.name } fn main() {}",
            "semantic.unknown_protocol_property",
        ),
        (
            "protocol Left { var value: Int { get } } protocol Right { var value: String { get } } fn read<T: Left & Right>(value: T) -> Int { return value.value } fn main() {}",
            "semantic.conflicting_protocol_property",
        ),
        (
            "protocol PacketMarker {} protocol PacketMarker {} fn main() {}",
            "semantic.duplicate_protocol_declaration",
        ),
        (
            "struct Point: PacketMarker { x: Int } fn main() {}",
            "semantic.unsupported_protocol",
        ),
        (
            "protocol PacketMarker {} fn send<T: PacketMarker>(value: T) -> T { return value } fn main() { const value = send(1) }",
            "semantic.type_does_not_conform",
        ),
        (
            "fn same<T: Equatable>(left: T, right: T) -> Bool { return left == right } fn main() { const result = same([1], [1]) }",
            "semantic.type_does_not_conform",
        ),
        (
            "fn main() { const values = [] }",
            "semantic.cannot_infer_array",
        ),
        ("fn main() { break }", "semantic.loop_control_outside_loop"),
        (
            "fn main() { for value in 1 { print(value) } }",
            "semantic.for_in_requires_iterable",
        ),
        (
            "fn main() { const values = [1] print(values[true]) }",
            "semantic.type_mismatch",
        ),
        (
            "fn main() { const result = 1 / 0 }",
            "semantic.integer_division_by_zero",
        ),
        (
            "fn main() { const (left, right) = 42 }",
            "semantic.invalid_tuple_pattern",
        ),
        (
            "fn main() { const (left, right) = (1, 2, 3) }",
            "semantic.invalid_tuple_pattern",
        ),
        (
            "fn main() { const (left, (middle, right)) = (1, 2) }",
            "semantic.invalid_tuple_pattern",
        ),
        (
            "fn main() { const (value, (value, other)) = (1, (2, 3)) }",
            "semantic.duplicate_name",
        ),
        (
            "fn main() { const (left, right) = (1, 2) left = 3 }",
            "semantic.immutable_assignment",
        ),
        (
            "enum Direction { case north case south } fn main() { switch Direction.north { case .north {} } }",
            "semantic.missing_switch_cases",
        ),
        (
            "enum Direction { case north case south } fn main() { switch Direction.north { case .north {} case .north {} case .south {} } }",
            "semantic.duplicate_switch_case",
        ),
        (
            "enum Direction { case north } enum Direction { case south } fn main() {}",
            "semantic.duplicate_enum",
        ),
        (
            "enum Direction { case north case north } fn main() {}",
            "semantic.duplicate_enum_case",
        ),
        (
            "enum Response { case value(String, Int) } fn main() { const result = Response.value(\"ok\") }",
            "semantic.enum_payload_arity",
        ),
        (
            "enum Node { case next(Node) } fn main() {}",
            "semantic.recursive_value_type",
        ),
        (
            "enum Direction { case north } fn main() { const direction = Direction.east }",
            "semantic.unknown_enum_case",
        ),
        (
            "enum Direction { case north } fn main() { switch Direction.north { case .east {} } }",
            "semantic.unknown_enum_case",
        ),
        (
            "fn main() { switch 42 { case .value {} } }",
            "semantic.switch_requires_enum",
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
            count = count + 1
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
fn compares_struct_fields_recursively() {
    let source = SourceFile::new(
        r#"struct Point { x: Int, label: String }
struct Place { point: Point, active: Bool }
fn main() {
    const first = Place(point: Point(x: 4, label: "home"), active: true)
    const same = Place(point: Point(x: 4, label: "home"), active: true)
    const different = Place(point: Point(x: 5, label: "home"), active: true)
    if first == same { print("equal") }
    if first != different { print("different") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run struct equality program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "equal\ndifferent\n"
    );
}

#[test]
fn compares_optional_values_only_when_payloads_are_present() {
    let source = SourceFile::new(
        r#"fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    const empty: String? = nil
    const anotherEmpty: String? = nil
    const first: String? = makeText(1)
    const same: String? = makeText(1)
    const different: String? = makeText(2)
    if empty == anotherEmpty { print("both nil") }
    if empty != first { print("nil differs") }
    if first == same { print("payload equal") }
    if first != different { print("payload differs") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run optional equality program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "both nil\nnil differs\npayload equal\npayload differs\n"
    );
}

#[test]
fn compares_enum_payloads_only_after_matching_tags() {
    let source = SourceFile::new(
        r#"enum Outcome { case success(String, Int) case failure(Int) case empty }
fn makeText(value: Int) -> String { return "value=\(value)" }
fn main() {
    const first = Outcome.success(makeText(1), 7)
    const same = Outcome.success(makeText(1), 7)
    const changed = Outcome.success(makeText(2), 7)
    const failure = Outcome.failure(7)
    const sameFailure = Outcome.failure(7)
    const empty = Outcome.empty
    const anotherEmpty = Outcome.empty
    if first == same { print("equal payload") }
    if first != changed { print("different payload") }
    if first != failure { print("different case") }
    if failure == sameFailure { print("equal failure") }
    if empty == anotherEmpty { print("equal empty") }
}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("run")
        .arg(source.path())
        .output()
        .expect("run enum payload equality program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "equal payload\ndifferent payload\ndifferent case\nequal failure\nequal empty\n"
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

#[test]
fn aborts_before_array_and_string_reference_count_overflow() {
    let source = "fn main() {}";
    let ast = ashe_parser::parse(source).expect("parse probe program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check probe program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower probe program");
    let llvm_ir = ashe_codegen_llvm::emit(&program).expect("emit probe program");
    let main_call = "  call void @ashe_main()\n";
    let probes = [
        (
            "string",
            "  %test.descriptor = alloca { i64, ptr, i64 }, align 8\n  %test.string.references = getelementptr { i64, ptr, i64 }, ptr %test.descriptor, i32 0, i32 2\n  store i64 9223372036854775807, ptr %test.string.references\n  call void @ashe_string_retain(ptr %test.descriptor)\n",
        ),
        (
            "array",
            "  %test.buffer = alloca [32 x i8], align 8\n  %test.array.data = getelementptr [32 x i8], ptr %test.buffer, i32 0, i32 16\n  %test.array.header = getelementptr i8, ptr %test.array.data, i64 -16\n  store i64 9223372036854775807, ptr %test.array.header\n  call void @ashe_array_retain(ptr %test.array.data)\n",
        ),
    ];

    for (name, probe) in probes {
        let instrumented_ir = llvm_ir.replacen(main_call, &format!("{probe}{main_call}"), 1);
        assert_ne!(instrumented_ir, llvm_ir, "found generated main call");

        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let stem = std::env::temp_dir().join(format!(
            "ashe-refcount-overflow-{}-{file_id}-{name}",
            std::process::id()
        ));
        let llvm_path = stem.with_extension("ll");
        let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
        fs::write(&llvm_path, instrumented_ir).expect("write overflow probe LLVM IR");

        let compile = Command::new("clang")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("compile overflow probe with Clang");
        if !compile.status.success() {
            let _ = fs::remove_file(&llvm_path);
            let _ = fs::remove_file(&executable_path);
            panic!("Clang failed: {}", String::from_utf8_lossy(&compile.stderr));
        }

        let output = Command::new("sh")
            .arg("-c")
            .arg("ulimit -c 0; exec \"$1\"")
            .arg("ashe-refcount-overflow")
            .arg(&executable_path)
            .current_dir(std::env::temp_dir())
            .output()
            .expect("run overflow probe");
        let _ = fs::remove_file(&llvm_path);
        let _ = fs::remove_file(&executable_path);

        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert!(
                matches!(output.status.signal(), Some(4 | 6)),
                "{name} retain must terminate through its abort/trap path before the signed counter overflows; signal: {:?}; stdout: {}; stderr: {}",
                output.status.signal(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        #[cfg(not(unix))]
        assert!(
            !output.status.success(),
            "{name} retain must terminate before the signed counter overflows"
        );
    }
}

#[test]
fn executes_heap_and_c_runtime_paths_under_sanitizers() {
    let source = r#"struct Bag { name: String, values: Array<String> }
struct Label { text: String }
struct TextPair { first: String, second: String }
enum Packet { case values(String, Array<String>) }
fn makeText(value: Int) -> String { return "item-\(value)" }
fn makeBag() -> Bag { return Bag(name: makeText(0), values: [makeText(1), makeText(2)]) }
fn makeTexts() -> Array<String> { return [makeText(9), makeText(10)] }
fn makeNestedTexts() -> Array<Array<String>> { return [[makeText(19)]] }
fn makeTextTuple() -> (String, (String, String)) {
    return (makeText(35), (makeText(36), makeText(37)))
}
fn firstDynamicText(values: Array<String>) -> String {
    for text in values { return text }
    return ""
}
fn firstDynamicChar(text: String) -> Char {
    for scalar in text { return scalar }
    return '!'
}
fn makePacket() -> Packet { return Packet.values(makeText(31), [makeText(32)]) }
fn failPacket(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn failIndex() throws ConversionError -> Int { return try Int(1.5) }
fn readWithFailingIndex() throws ConversionError -> Array<String> {
    return try makeNestedTexts()[try failIndex()]
}
fn readCheckedWithFailingIndex() throws ConversionError -> Result<String, BoundsError> {
    return try makeTexts().checkedAt(try failIndex())
}
fn failText(value: Float64) throws ConversionError -> String {
    const ignored = try Int(value)
    return "unreachable"
}
fn makeThrowingTexts() throws ConversionError -> Array<String> {
    return [makeText(14), try failText(1.5)]
}
fn firstText(values: Array<String>) -> String { return values[0] }
fn secondText(bag: Bag) -> String { return bag.values[1] }
fn bagName(value: Bag) -> String { return value.name }
fn ignorePair(pair: (String, Bag), later: String) {}
fn optionalText(value: Int) -> String? {
    if value == 0 { return nil }
    return makeText(value)
}
fn returnOptionalPayload(value: String?) -> String? {
    if const text = value { return text }
    return nil
}
fn returnOptionalArray(value: Array<String>?) -> Array<String>? {
    if const items = value { return items }
    return nil
}
fn combineText(text: String, value: Int) -> String { return text }
fn throwAfterOptionalBinding(value: String?) throws ConversionError -> String {
    if const text = value {
        const ignored = try failInt(1.5)
        return text
    }
    return ""
}
fn failInt(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn maximum() -> Int { return 9223372036854775807 }
fn main() {
    const optionalPayload = returnOptionalPayload(makeText(60)) ?? makeText(61)
    const optionalArrayPayload = returnOptionalArray(makeTexts()) ?? makeTexts()
    makeBag().values[0]
    do {
        const unreachableOptionalPayload = try throwAfterOptionalBinding(makeText(64))
    } catch error {
        const ignoredError = error
    }
    var bag = makeBag()
    var values = bag.values
    const snapshot = values
    values.append(makeText(3))
    do {
        values[1] = makeText(4)
    } catch error {
        print(error)
    }
    bag.values = values
    print(bag)
    print(snapshot)
    print(values)
    var stringValues = makeTexts()
    var stringCopy = stringValues
    do {
        stringValues[0] = makeText(20)
        stringValues[1] = makeText(21)
    } catch error {
        print(error)
    }
    print(stringValues)
    print(stringCopy)
    var sourceStrings = [makeText(25)]
    var appendedStrings: Array<String> = []
    do {
        appendedStrings.append(sourceStrings[0])
        sourceStrings[0] = makeText(26)
    } catch error {
        print(error)
    }
    print(appendedStrings)
    print(sourceStrings)
    var nestedAppend: Array<Array<String>> = []
    do {
        nestedAppend.append([makeText(43), try failText(1.5)])
    } catch error {
        print(error)
    }
    print(nestedAppend)
    var selfAliasingStrings = [makeText(27), makeText(28)]
    do {
        selfAliasingStrings[0] = selfAliasingStrings[1]
        selfAliasingStrings[0] = selfAliasingStrings[0]
    } catch error {
        print(error)
    }
    print(selfAliasingStrings)
    const pair = (makeText(5), [makeText(6), makeText(7)])
    print(pair)
    print(makeBag().name)
    print(makeTextTuple().1.0)
    print(makeNestedTexts()[0][0])
    const optional: String? = makeText(8)
    print(optional ?? "empty")
    print(optionalText(0) ?? makeText(22))
    print(optionalText(23) ?? makeText(24))
    print("items \(values.count): \(bag.name)")
    print(optionalText(0) otherwise makeText(11))
    print(optionalText(12) ?? "fallback")
    print(makeText(16) == makeText(16))
    print(optionalText(17) == optionalText(17))
    print(Label(text: makeText(18)) == Label(text: makeText(18)))
    switch makePacket() {
        case .values(packetText, packetValues) {
            print(packetText)
            print(packetValues)
        }
    }
    const borrowedPacket = makePacket()
    switch borrowedPacket {
        case .values(borrowedPacketText, borrowedPacketValues) {
            print(borrowedPacketText)
            print(borrowedPacketValues)
        }
    }
    print(borrowedPacket)
    do {
        switch borrowedPacket {
            case .values(errorBorrowedPacketText, errorBorrowedPacketValues) {
                const ignoredError = try failPacket(1.5)
                print(errorBorrowedPacketText)
                print(errorBorrowedPacketValues)
            }
        }
    } catch error {
        const ignoredError = error
    }
    print(borrowedPacket)
    const borrowedTextTuple = makeTextTuple()
    const (borrowedTupleHead, (borrowedTupleMiddle, borrowedTupleTail)) = borrowedTextTuple
    print(borrowedTupleHead)
    print(borrowedTupleMiddle)
    print(borrowedTupleTail)
    print(borrowedTextTuple)
    do {
        switch makePacket() {
            case .values(errorPacketText, errorPacketValues) {
                const enumErrorIgnored = try failPacket(1.5)
                print(errorPacketText)
                print(errorPacketValues)
            }
        }
    } catch error {
        print(error)
    }
    do {
        const ignoredStruct = TextPair(first: makeText(54), second: try failText(1.5))
        print(ignoredStruct)
    } catch error {
        print(error)
    }
    do {
        const ignoredCoalescedStruct = TextPair(first: optionalText(55) ?? makeText(56), second: try failText(1.5))
        print(ignoredCoalescedStruct)
    } catch error {
        print(error)
    }
    for text in makeTexts() { print(text) }
    for scalar in makeText(13) { print(scalar) }
    print(firstDynamicText([makeText(38)]))
    for text in [makeText(39)] {
        const breakOwner = makeText(40)
        print(text)
        break
    }
    for text in [makeText(41)] {
        const continueOwner = makeText(42)
        continue
    }
    do {
        for text in [makeText(43)] {
            const errorOwner = makeText(44)
            const ignored = try failText(1.5)
            print(text)
        }
    } catch error {
        print(error)
    }
    print(firstDynamicChar(makeText(45)))
    for scalar in makeText(46) {
        const breakOwner = makeText(47)
        break
    }
    for scalar in makeText(48) {
        const continueOwner = makeText(49)
        continue
    }
    for index in 0..<16 {
        makeText(index)
        makeTexts()
        makeTextTuple()
        makeBag()
        makePacket()
        optionalText(index)
    }
    for index in 0..<4 {
        switch makeTexts().checkedAt(index) {
            case .success(_) {}
            case .failure(_) {}
        }
    }
    const borrowedIterationSource = [makeText(71)]
    do {
        for text in borrowedIterationSource {
            const ignored = try failText(1.5)
            print(text)
        }
    } catch error {
        const ignoredError = error
    }
    print(borrowedIterationSource)
    do {
        for scalar in makeText(50) {
            const errorOwner = makeText(51)
            const ignored = try failText(1.5)
            print(scalar)
        }
    } catch error {
        print(error)
    }
    var loopMutation = [makeText(52)]
    for text in loopMutation {
        print(text)
        loopMutation.append(makeText(53))
    }
    print(loopMutation)
    do {
        print(firstText(makeTexts()))
        print(bagName(makeBag()))
        print(secondText(makeBag()))
    } catch error {
        print(error)
    }
    do {
        const result = try failInt(1.5)
        print(result)
    } catch error {
        print(error)
    }
    do {
        const discarded = try makeThrowingTexts()
        print(discarded)
    } catch error {
        print(error)
    }
    do {
        const equal = makeText(15) == (try failText(1.5))
        print(equal)
    } catch error {
        print(error)
    }
    do {
        const ignoredTuple = (makeText(57), makeBag(), try failText(1.5))
        print(ignoredTuple)
    } catch error {
        const ignoredError = error
    }
    do {
        ignorePair((makeText(58), makeBag()), try failText(1.5))
    } catch error {
        const ignoredError = error
    }
    do {
        const unreachable = try readWithFailingIndex()
        print(unreachable)
    } catch error {
        print(error)
    }
    do {
        const unreachableChecked = try readCheckedWithFailingIndex()
        print(unreachableChecked)
    } catch error {
        print(error)
    }
    do {
        const unreachableMemberSubscript = try makeBag().values[try failIndex()]
        print(unreachableMemberSubscript)
    } catch error {
        const ignoredError = error
    }
    do {
        const unreachableCoalescedArgument = try combineText(optionalText(0) ?? makeText(70), failInt(1.5))
        print(unreachableCoalescedArgument)
    } catch error {
        const ignoredError = error
    }
    do {
        if const boundText = optionalText(21) {
            const ignored = try failText(1.5)
            print(boundText)
        }
    } catch error {
        print(error)
    }
    do {
        if const boundTexts = returnOptionalArray(makeTexts()) {
            const ignored = try failText(1.5)
            print(boundTexts)
        }
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredInterpolation = "prefix \(makeTexts()) \(try failText(1.5))"
        print(ignoredInterpolation)
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredPacket = Packet.values(makeText(72), [makeText(73), try failText(1.5)])
        print(ignoredPacket)
    } catch error {
        const ignoredError = error
    }
}"#;
    let ast = ashe_parser::parse(source).expect("parse sanitizer program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check sanitizer program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower sanitizer program");
    let llvm_ir = ashe_codegen_llvm::emit(&program).expect("emit sanitizer program");
    let cleanup_call = "  call void @ashe_cleanup_allocations()\n";
    assert_eq!(llvm_ir.matches(cleanup_call).count(), 1);
    let llvm_ir = llvm_ir.replace(
        cleanup_call,
        "  call void @ashe_test_assert_no_live_allocations()\n  call void @ashe_cleanup_allocations()\n",
    );
    let llvm_ir = format!("{llvm_ir}{LIVE_ALLOCATIONS_PROBE}");

    let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem =
        std::env::temp_dir().join(format!("ashe-sanitizer-{}-{file_id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    fs::write(&llvm_path, llvm_ir).expect("write sanitizer LLVM IR");

    let compile = Command::new("clang")
        .arg("-g")
        .arg("-fsanitize=address,undefined")
        .arg("-fno-omit-frame-pointer")
        .arg("-Wno-override-module")
        .arg("-x")
        .arg("ir")
        .arg(&llvm_path)
        .arg("-o")
        .arg(&executable_path)
        .output()
        .expect("run Clang with address and undefined behavior sanitizers");
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let asan_options = if cfg!(target_os = "macos") {
        "halt_on_error=1"
    } else {
        "detect_leaks=1:halt_on_error=1"
    };
    let output = Command::new(&executable_path)
        .env("ASAN_OPTIONS", asan_options)
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitizer-instrumented program");
    let _ = fs::remove_file(&llvm_path);
    let _ = fs::remove_file(&executable_path);

    assert!(
        output.status.success(),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Bag(name: item-0, values: [item-1, item-4, item-3])\n[item-1, item-2]\n[item-1, item-4, item-3]\n[item-20, item-21]\n[item-9, item-10]\n[item-25]\n[item-26]\nconversion error\n[]\n[item-28, item-28]\n(item-5, [item-6, item-7])\nitem-0\nitem-36\nitem-19\nitem-8\nitem-22\nitem-23\nitems 3: item-0\nitem-11\nitem-12\ntrue\ntrue\ntrue\nitem-31\n[item-32]\nitem-31\n[item-32]\nvalues(item-31, [item-32])\nvalues(item-31, [item-32])\nitem-35\nitem-36\nitem-37\n(item-35, (item-36, item-37))\nconversion error\nconversion error\nconversion error\nitem-9\nitem-10\ni\nt\ne\nm\n-\n1\n3\nitem-38\nitem-39\nconversion error\ni\n[item-71]\nconversion error\nitem-52\n[item-52, item-53]\nitem-9\nitem-0\nitem-2\nconversion error\nconversion error\nconversion error\nconversion error\nconversion error\nconversion error\n"
    );
    assert!(output.stderr.is_empty());
}
