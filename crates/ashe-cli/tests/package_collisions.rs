//! Declaration collisions inside one package module. A package must reject the
//! same pairs as a single file: `fn` with `foreign fn` of one name, and a
//! `protocol` with a `typealias` of one name, in either order. Pairs that the
//! single-file rules accept stay accepted in a package.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

/// A one-module package whose `Sources/main.ashe` is `source`.
struct Package(PathBuf);

/// Creates a one-package project under a fresh temporary directory, with
/// `Sources/<file>` for each entry.
fn create_project(files: &[(&str, &str)]) -> PathBuf {
    let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "ashe-package-collisions-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(path.join("Sources")).expect("create package");
    fs::write(
        path.join("Package.ashe"),
        "package \"Collisions\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write manifest");
    for (file, source) in files {
        fs::write(path.join("Sources").join(file), source).expect("write module");
    }
    path
}

impl Package {
    fn new(source: &str) -> Self {
        Self(create_project(&[("main.ashe", source)]))
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .arg(&self.0)
            .args(["--diagnostics", "json"])
            .current_dir(&self.0)
            .output()
            .expect("run Ashe CLI")
    }

    fn check(&self) -> Output {
        self.run(&["check"])
    }

    fn build(&self) -> (Output, PathBuf) {
        let artifact = self.0.join("out.bin");
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["build"])
            .arg(&self.0)
            .arg("-o")
            .arg(&artifact)
            .args(["--diagnostics", "json"])
            .current_dir(&self.0)
            .output()
            .expect("run Ashe CLI");
        (output, artifact)
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

const FOREIGN_F: &str = "foreign \"C\" from \"fixture\" {\n    fn f() -> Int\n}\n";

#[test]
fn package_rejects_fn_with_foreign_fn_of_one_name_in_check_and_build() {
    let package = Package::new(&format!(
        "{FOREIGN_F}fn f() -> Int {{ return 1 }}\nfn main() {{}}\n"
    ));
    let check = package.check();
    assert_eq!(check.status.code(), Some(1), "{}", text(&check));
    assert!(
        text(&check).contains("module.duplicate_declaration"),
        "{}",
        text(&check)
    );
    let (build, artifact) = package.build();
    assert_eq!(build.status.code(), Some(1), "{}", text(&build));
    assert!(
        text(&build).contains("module.duplicate_declaration"),
        "{}",
        text(&build)
    );
    assert!(
        !artifact.exists(),
        "a rejected package produces no artifact"
    );
}

#[test]
fn package_rejects_protocol_with_typealias_in_either_order_in_check_and_build() {
    for source in [
        "protocol P {}\ntypealias P = Int\nfn main() {}\n",
        "typealias P = Int\nprotocol P {}\nfn main() {}\n",
    ] {
        let package = Package::new(source);
        let check = package.check();
        assert_eq!(check.status.code(), Some(1), "{source}: {}", text(&check));
        assert!(
            text(&check).contains("module.duplicate_declaration"),
            "{source}: {}",
            text(&check)
        );
        let (build, artifact) = package.build();
        assert_eq!(build.status.code(), Some(1), "{source}: {}", text(&build));
        assert!(
            !artifact.exists(),
            "{source}: a rejected package produces no artifact"
        );
    }
}

#[test]
fn package_accepts_pairs_that_the_single_file_rules_accept() {
    for source in [
        "protocol P {}\nstruct P { value: Int }\nfn main() {}\n",
        "struct Point { x: Int }\nfn Point() -> Int { return 1 }\nfn main() {}\n",
        "protocol P {}\nfn P() -> Int { return 1 }\nfn main() {}\n",
    ] {
        let package = Package::new(source);
        let check = package.check();
        assert_eq!(check.status.code(), Some(0), "{source}: {}", text(&check));
    }
}

#[test]
fn two_foreign_symbols_of_one_name_keep_their_own_diagnostics() {
    let package = Package::new(&format!("{FOREIGN_F}{FOREIGN_F}fn main() {{}}\n"));
    let check = package.check();
    assert_eq!(check.status.code(), Some(1), "{}", text(&check));
    let output = text(&check);
    assert!(
        output.contains("semantic.duplicate_foreign_symbol"),
        "{output}"
    );
    assert!(!output.contains("module.duplicate_declaration"), "{output}");
}

/// A package with one source file per module, as in v0.5.
struct MultiModulePackage(PathBuf);

impl MultiModulePackage {
    fn new(files: &[(&str, &str)]) -> Self {
        Self(create_project(files))
    }

    fn check(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["check"])
            .arg(&self.0)
            .args(["--diagnostics", "json"])
            .current_dir(&self.0)
            .output()
            .expect("run Ashe CLI")
    }
}

impl Drop for MultiModulePackage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One name in two modules is not a collision: each file is its own module.
/// A `fn` and a `foreign fn` of one name, and a `protocol` and a `typealias`
/// of one name, are valid when they are in different modules of one package.
#[test]
fn one_name_in_different_modules_of_a_package_is_valid() {
    for files in [
        vec![
            ("main.ashe", "fn f() -> Int { return 1 }\nfn main() {}\n"),
            ("other.ashe", FOREIGN_F),
        ],
        vec![
            ("main.ashe", "protocol P {}\nfn main() {}\n"),
            ("other.ashe", "typealias P = Int\n"),
        ],
    ] {
        let package = MultiModulePackage::new(&files);
        let check = package.check();
        assert_eq!(check.status.code(), Some(0), "{files:?}: {}", text(&check));
    }
}

/// A foreign function is not a public symbol of its module: qualified access
/// from another module is rejected.
#[test]
fn a_foreign_function_is_not_reachable_through_a_qualified_name() {
    let package = MultiModulePackage::new(&[
        ("main.ashe", "import A\nfn main() { print(A.g()) }\n"),
        (
            "A.ashe",
            "foreign \"C\" from \"fixture\" {\n    fn g() -> Int\n}\n",
        ),
    ]);
    let check = package.check();
    assert_eq!(check.status.code(), Some(1), "{}", text(&check));
    assert!(
        text(&check).contains("semantic.unknown_name")
            || text(&check).contains("semantic.not_callable"),
        "{}",
        text(&check)
    );
}
