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

impl Package {
    fn new(source: &str) -> Self {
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
        fs::write(path.join("Sources/main.ashe"), source).expect("write source");
        Self(path)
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
