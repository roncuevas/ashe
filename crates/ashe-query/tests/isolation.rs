//! The query library must not depend on IR or LLVM (AI-2 contract, section 2).

use std::process::Command;

#[test]
fn query_dependency_closure_excludes_ir_and_llvm() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "-p",
            "ashe-query",
            "-e",
            "normal",
            "--prefix",
            "none",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8_lossy(&output.stdout);
    let closure: Vec<&str> = tree.lines().collect();
    assert!(closure.iter().any(|line| line.starts_with("ashe-loader ")));
    for forbidden in ["ashe-ir ", "ashe-codegen-llvm "] {
        assert!(
            !closure.iter().any(|line| line.starts_with(forbidden)),
            "ashe-query must not depend on {forbidden}"
        );
    }
}
