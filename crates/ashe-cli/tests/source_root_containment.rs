use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let parent = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        for _ in 0..100 {
            let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("source-root-cli-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create isolated test directory: {error}"),
            }
        }
        panic!("could not allocate a unique test directory");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove owned test directory");
    }
}

fn assert_source_root_diagnostic(output: Output, external_target: &Path) {
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let envelope: Value = serde_json::from_slice(&output.stderr).expect("diagnostic JSON");
    assert_eq!(envelope["success"], false);
    assert_eq!(
        envelope["diagnostics"][0]["code"],
        "module.invalid_source_root"
    );
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains(&external_target.display().to_string()),
        "diagnostic must not expose the external target path"
    );
}

fn symbols(root: &Path) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["symbols", "--format", "json"])
        .arg(root)
        .output()
        .expect("run symbols query");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("symbols JSON")
}

fn references(root: &Path) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["references", "--format", "json"])
        .arg(root)
        .args(["--symbol", "Demo.main#function:value"])
        .output()
        .expect("run references query");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("references JSON")
}

#[cfg(unix)]
#[test]
fn internal_sources_symlink_keeps_semantic_query_ids_and_positions() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let ordinary = scratch.0.join("ordinary");
    let linked = scratch.0.join("linked");
    let source = "fn value() -> Int { return 1 }\nfn main() { print(value()) }\n";
    for root in [&ordinary, &linked] {
        fs::create_dir_all(root).expect("create package root");
        fs::write(
            root.join("Package.ashe"),
            "package \"Demo\" { version \"0.1.0\" }\n",
        )
        .expect("write manifest");
    }
    fs::create_dir_all(ordinary.join("Sources")).expect("create ordinary Sources");
    fs::write(ordinary.join("Sources/main.ashe"), source).expect("write ordinary source");
    fs::create_dir_all(linked.join("InternalSources")).expect("create internal source target");
    fs::write(linked.join("InternalSources/main.ashe"), source).expect("write linked source");
    symlink("InternalSources", linked.join("Sources")).expect("link internal Sources");

    assert_eq!(symbols(&ordinary), symbols(&linked));
    assert_eq!(references(&ordinary), references(&linked));
}

#[cfg(unix)]
#[test]
fn compiler_and_semantic_queries_report_the_same_containment_error() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let package = scratch.0.join("package");
    let external = scratch.0.join("external-sources");
    fs::create_dir_all(&external).expect("create external sources");
    fs::write(external.join("main.ashe"), "fn main() {}\n").expect("write external source");
    fs::create_dir_all(&package).expect("create package root");
    fs::write(
        package.join("Package.ashe"),
        "package \"Demo\" { version \"0.1.0\" }\n",
    )
    .expect("write manifest");
    symlink(&external, package.join("Sources")).expect("link Sources outside package");

    for command_name in ["check", "build", "run"] {
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg(command_name)
            .arg(&package)
            .args(["--diagnostics", "json"])
            .output()
            .expect("run compiler command");
        assert_source_root_diagnostic(output, &external);
    }

    let symbols = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["symbols", "--format", "json"])
        .arg(&package)
        .output()
        .expect("run symbols query");
    assert_source_root_diagnostic(symbols, &external);

    let references = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["references", "--format", "json"])
        .arg(&package)
        .args(["--symbol", "Demo.main#function:main"])
        .output()
        .expect("run references query");
    assert_source_root_diagnostic(references, &external);
}
