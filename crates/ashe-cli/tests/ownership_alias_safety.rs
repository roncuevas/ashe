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

const OWN_TASK_CAPTURE_AFTER_BORROW: &str = r#"async fn make() {}
fn observe<T>(value: borrow T, later: Int) {}
fn main() {
    const value = make()
    observe(value, unsafe { taskgroup { task { await value } } 0 })
}"#;

#[test]
fn check_and_build_reject_borrowed_values_moved_by_later_arguments() {
    for (name, source) in [
        ("direct borrow then own", DIRECT_BORROW_OWN),
        ("later nested argument move", NESTED_MOVE_AFTER_BORROW),
        (
            "own task capture while borrowed",
            OWN_TASK_CAPTURE_AFTER_BORROW,
        ),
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

#[test]
fn copied_task_capture_does_not_inherit_an_outer_call_borrow() {
    let source = r#"fn consume(value: own String) { print(value) }
fn observe(value: borrow String, later: Int) {
    print(value)
    print(later)
}
fn main() {
    const value = "copied"
    observe(value, unsafe { taskgroup { task { consume(value) } } 0 })
}"#;
    let source_file = SourceFile::new(source);
    let check = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source_file.path())
        .output()
        .expect("check copied task-capture program");
    assert!(check.status.success(), "check rejected copied task capture");
    let clang = Command::new("clang")
        .arg("--version")
        .output()
        .expect("inspect the configured Clang version");
    let clang_version = String::from_utf8_lossy(&clang.stdout);
    if clang_version.contains("Apple clang version 21.") {
        eprintln!(
            "skipping coroutine execution: Apple Clang 21 is below Ashe's supported Clang 22"
        );
        return;
    }
    let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
    let executable = std::env::temp_dir().join(format!(
        "ashe-task-copy-capture-{}-{id}",
        std::process::id()
    ));
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source_file.path())
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("build copied task-capture program");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&executable)
        .output()
        .expect("run copied task-capture program");
    assert!(run.status.success(), "task-capture consumer failed");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "copied\ncopied\n0\n");
    let _ = std::fs::remove_file(executable);

    let ast = ashe_parser::parse(source).expect("parse copied task-capture program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("analyze copied task capture");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower copied task capture");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit copied task capture");
    common::assert_sanitized_execution(&llvm_ir, "copied\ncopied\n0\n");
}

#[test]
fn shadowed_if_const_binding_does_not_conflict_with_outer_borrow() {
    let source = r#"fn consume(value: own String) { print(value) }
fn observe(value: borrow String, later: Int) {
    print(value)
    print(later)
}
fn main() {
    const value = "outer"
    const other: String? = "inner"
    observe(value, unsafe { if const value = other { consume(value) } 0 })
}"#;
    let source_file = SourceFile::new(source);
    let check = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(source_file.path())
        .output()
        .expect("check shadowed if-const consumer");
    assert!(check.status.success(), "check rejected shadowing consumer");

    let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
    let executable =
        std::env::temp_dir().join(format!("ashe-shadowed-borrow-{}-{id}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(source_file.path())
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("build shadowed if-const consumer");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&executable)
        .output()
        .expect("run shadowed if-const consumer");
    assert!(run.status.success(), "shadowed if-const consumer failed");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "inner\nouter\n0\n");
    let _ = std::fs::remove_file(executable);

    let ast = ashe_parser::parse(source).expect("parse shadowed if-const consumer");
    let analysis = ashe_semantics::analyze(source, &ast).expect("analyze shadowed if-const");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower shadowed if-const");
    let llvm_ir =
        ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("emit shadowed if-const");
    common::assert_sanitized_execution(&llvm_ir, "inner\nouter\n0\n");
}
