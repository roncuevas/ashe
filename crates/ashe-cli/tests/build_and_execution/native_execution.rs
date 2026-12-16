use super::common::*;
use std::process::Command;
use std::process::Stdio;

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
