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
fn runs_classified_readme_examples_and_independent_documentation_programs() {
    let readme = markdown_file("README.md");
    let mut classified = 0;
    for (header, source) in ashe_fences(&readme) {
        let class = header
            .strip_prefix("ashe ")
            .unwrap_or_else(|| panic!("README Ashe fence must have an explicit class: {header:?}"));
        match class {
            "run" => {
                classified += 1;
                let marker = "<!-- expect: ";
                let expected = readme[..readme
                    .find(&format!("```{header}\n{source}\n```"))
                    .expect("fence is in README")]
                    .lines()
                    .rev()
                    .find_map(|line| {
                        line.strip_prefix(marker)
                            .and_then(|v| v.strip_suffix(" -->"))
                    })
                    .unwrap_or_else(|| {
                        panic!("run example has no adjacent expected-output marker: {header}")
                    })
                    .replace("\\n", "\n");
                let file = SourceFile::new(&source);
                let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
                    .arg("run")
                    .arg(file.path())
                    .output()
                    .expect("run README program");
                assert!(
                    output.status.success(),
                    "{header}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    expected,
                    "{header}"
                );
                assert!(output.stderr.is_empty(), "{header}: unexpected stderr");
            }
            class if class.starts_with("diagnostic ") => {
                classified += 1;
                let expected_code = class.strip_prefix("diagnostic ").unwrap();
                let file = SourceFile::new(&source);
                let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
                    .arg("check")
                    .arg(file.path())
                    .arg("--diagnostics")
                    .arg("json")
                    .output()
                    .expect("check README diagnostic example");
                assert!(!output.status.success(), "{header} unexpectedly compiled");
                assert!(
                    String::from_utf8_lossy(&output.stderr).contains(expected_code),
                    "{header}: expected diagnostic {expected_code}, got {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            "fragment" | "diagnostic" | "future" => {
                classified += 1;
            }
            "package" | "library" => {
                classified += 1;
            }
            class if class.starts_with("package ") => {
                classified += 1;
            }
            other => panic!("unknown README Ashe example class {other:?}"),
        }
    }
    assert!(
        classified >= 10,
        "README example inventory unexpectedly shrank"
    );

    for path in ["docs/LANGUAGE_OVERVIEW.md", "docs/V0.1_SCOPE.md"] {
        let source = SourceFile::new(&first_ashe_markdown_example(path));
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("run")
            .arg(source.path())
            .output()
            .expect("run documentation program independently");
        assert!(
            output.status.success(),
            "{path}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "Hello, Ashe!\n0.1\n",
            "{path}"
        );
        assert!(output.stderr.is_empty(), "{path}: unexpected stderr");
    }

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

fn ashe_fences(markdown: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        let Some(header) = line.strip_prefix("```") else {
            continue;
        };
        if !header.starts_with("ashe") {
            continue;
        }
        let mut source = String::new();
        let mut closed = false;
        for line in lines.by_ref() {
            if line == "```" {
                closed = true;
                break;
            }
            source.push_str(line);
            source.push('\n');
        }
        assert!(closed, "unterminated Ashe fence: {header}");
        source.pop();
        result.push((header.to_owned(), source));
    }
    result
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
