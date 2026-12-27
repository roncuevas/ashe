//! Shared helpers for `ashe symbols` integration tests. Temporary packages live
//! under `CARGO_TARGET_TMPDIR`, never in the repository tree.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_PACKAGE: AtomicUsize = AtomicUsize::new(0);

pub fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/ai-native/corpus/project")
        .join(name)
}

/// Writes a package named `Fixture` with the given `Sources/` files.
pub fn write_package(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let id = NEXT_PACKAGE.fetch_add(1, Ordering::Relaxed);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("symbols-{label}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Sources")).expect("create sources");
    fs::write(
        root.join("Package.ashe"),
        "package \"Fixture\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write manifest");
    for (path, source) in files {
        let file = root.join("Sources").join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("create directory");
        fs::write(file, source).expect("write source");
    }
    root
}

/// `ashe check <file>` on a standalone source with no package manifest around it.
pub fn check_standalone(label: &str, source: &str) -> Output {
    let id = NEXT_PACKAGE.fetch_add(1, Ordering::Relaxed);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("standalone-{label}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create directory");
    let file = dir.join("main.ashe");
    fs::write(&file, source).expect("write source");
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(&file)
        .args(["--diagnostics", "json"])
        .output()
        .expect("run ashe check")
}

pub fn symbols(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["symbols", "--format", "json"])
        .arg(root)
        .output()
        .expect("run ashe symbols")
}

pub fn stdout_json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "expected success: {}",
        stderr(output)
    );
    serde_json::from_slice(&output.stdout).expect("stdout is JSON")
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Diagnostic codes from the failure envelope on stderr.
pub fn failure_codes(output: &Output) -> Vec<String> {
    assert!(!output.status.success(), "expected failure");
    assert!(
        output.stdout.is_empty(),
        "failure must print no symbol list"
    );
    let envelope: Value = serde_json::from_slice(&output.stderr).expect("stderr is the envelope");
    assert_eq!(envelope["success"], Value::Bool(false));
    envelope["diagnostics"]
        .as_array()
        .expect("diagnostics array")
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().expect("code").to_owned())
        .collect()
}

/// The canonical ids in the listing, in output order.
pub fn ids(value: &Value) -> Vec<String> {
    value["symbols"]
        .as_array()
        .expect("symbols array")
        .iter()
        .map(|symbol| symbol["id"].as_str().expect("id").to_owned())
        .collect()
}
