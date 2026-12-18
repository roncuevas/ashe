use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{resolve_graph, update_lockfile};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ashe-package-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create temporary package root");
        Self(path)
    }

    fn package(&self, relative: &str, name: &str, version: &str, dependencies: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(&path).expect("create package directory");
        let manifest = format!("package \"{name}\" {{ version \"{version}\" {dependencies} }}");
        fs::write(path.join("Package.ashe"), manifest).expect("write package manifest");
        path
    }

    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn resolves_transitive_local_dependencies_and_renders_stable_lockfile() {
    let directory = Directory::new();
    directory.package("math", "Math", "1.0.0", "");
    directory.package(
        "shared",
        "Shared",
        "2.0.0",
        "dependencies { package \"Math\" path \"../math\" }",
    );
    directory.package(
        ".",
        "Demo",
        "0.1.0",
        "dependencies { package \"Shared\" path \"./shared\" }",
    );

    let graph = resolve_graph(directory.root()).expect("resolve local dependency graph");
    let repeated = resolve_graph(directory.root()).expect("repeat graph resolution");
    assert_eq!(graph, repeated);
    assert_eq!(graph.packages.len(), 3);
    assert_eq!(graph.direct_dependencies["Demo"], ["Shared"]);
    assert_eq!(graph.direct_dependencies["Shared"], ["Math"]);
    assert_eq!(
        graph.lock_contents,
        "ashe-lock 1\npackage \"Demo\" version \"0.1.0\"\npackage \"Math\" version \"1.0.0\"\npackage \"Shared\" version \"2.0.0\"\ndependency \"Demo\" -> \"Shared\" path \"shared\"\ndependency \"Shared\" -> \"Math\" path \"../math\"\n"
    );

    fs::write(
        directory.root().join("Sources.ashe"),
        "changed source contents",
    )
    .unwrap();
    assert_eq!(
        graph.lock_contents,
        resolve_graph(directory.root()).unwrap().lock_contents
    );
}

#[test]
fn locked_mode_requires_exact_lock_and_does_not_modify_stale_contents() {
    let directory = Directory::new();
    directory.package(".", "Demo", "0.1.0", "");
    let graph = resolve_graph(directory.root()).unwrap();
    assert!(update_lockfile(directory.root(), &graph.lock_contents, true).is_err());
    update_lockfile(directory.root(), &graph.lock_contents, false).unwrap();
    update_lockfile(directory.root(), &graph.lock_contents, true).unwrap();

    let lock_path = directory.root().join("Package.lock");
    fs::write(&lock_path, "user data\n").unwrap();
    let error = update_lockfile(directory.root(), &graph.lock_contents, true)
        .expect_err("stale lock must fail in locked mode");
    assert!(error.message.contains("stale"));
    assert_eq!(fs::read_to_string(lock_path).unwrap(), "user data\n");
}

#[test]
fn rejects_absolute_missing_mismatched_and_cyclic_dependencies() {
    let absolute = Directory::new();
    absolute.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"Outside\" path \"/tmp/outside\" }",
    );
    assert!(
        resolve_graph(absolute.root())
            .unwrap_err()
            .message
            .contains("relative")
    );

    let missing = Directory::new();
    missing.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"Missing\" path \"../missing\" }",
    );
    assert!(
        resolve_graph(missing.root())
            .unwrap_err()
            .message
            .contains("does not resolve")
    );

    let mismatch = Directory::new();
    mismatch.package("other", "Actual", "1", "");
    mismatch.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"Expected\" path \"other\" }",
    );
    assert!(
        resolve_graph(mismatch.root())
            .unwrap_err()
            .message
            .contains("manifest names")
    );

    let cycle = Directory::new();
    cycle.package(
        "a",
        "A",
        "1",
        "dependencies { package \"B\" path \"../b\" }",
    );
    cycle.package(
        "b",
        "B",
        "1",
        "dependencies { package \"A\" path \"../a\" }",
    );
    cycle.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"A\" path \"a\" }",
    );
    assert!(
        resolve_graph(cycle.root())
            .unwrap_err()
            .message
            .contains("cycle")
    );
}
