mod common;

use common::SourceFile;
use std::process::Command;

const DIRECT_BORROW_OWN: &str = r#"fn consume(value: own String) {}
fn unsafeAlias(view: borrow String, owner: own String) {
    consume(owner)
    print(view)
}
fn main() {
    const value = "managed-\(42)"
    unsafeAlias(value, value)
}"#;

const NESTED_MOVE_AFTER_BORROW: &str = r#"fn consume(value: own String) -> Int { return 0 }
fn observe(view: borrow String, later: Int) { print(view) }
fn main() {
    const value = "managed-\(42)"
    observe(value, consume(value))
}"#;

#[test]
fn check_and_build_reject_borrowed_values_moved_by_later_arguments() {
    for (name, source) in [
        ("direct borrow then own", DIRECT_BORROW_OWN),
        ("later nested argument move", NESTED_MOVE_AFTER_BORROW),
    ] {
        let source = SourceFile::new(source);
        for command in ["check", "build"] {
            let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
                .arg(command)
                .arg(source.path())
                .output()
                .unwrap_or_else(|error| panic!("run ashe {command} for {name}: {error}"));
            assert!(
                !output.status.success(),
                "ashe {command} accepted {name}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("while it is borrowed by an earlier argument"),
                "ashe {command} gave an unclear diagnostic for {name}: {stderr}"
            );
        }
    }
}

#[test]
fn independent_and_copied_values_remain_valid_under_asan_and_ubsan() {
    let source = r#"fn consume(value: own String) -> Int {
    print(value)
    return 0
}
fn observe(view: borrow String, snapshot: copy String, later: Int) {
    print(view)
    print(snapshot)
    print(later)
}
fn main() {
    const first = "first"
    const second = "second"
    observe(first, first, consume(second))
}"#;
    let ast = ashe_parser::parse(source).expect("parse valid ownership program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("analyze valid ownership program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower valid ownership program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit valid ownership program");

    common::assert_sanitized_execution(&llvm_ir, "second\nfirst\nfirst\n0\n");
}
