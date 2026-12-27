//! Declaration collisions inside one package module. A package must reject the
//! same pairs as a single file: `fn` with `foreign fn` of one name, and a
//! `protocol` with a `typealias` of one name, in either order. Pairs that the
//! single-file rules accept stay accepted in a package. A declaration that uses
//! a reserved builtin name gets the same diagnostics in a package as in a file.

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

/// Diagnostic codes in the order the CLI reports them.
fn codes(output: &Output) -> Vec<String> {
    text(output)
        .split("\"code\":\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap_or_default().to_owned())
        .collect()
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

/// A foreign function is private to its module, like a private `fn`.
const FOREIGN_G: &str = "foreign \"C\" from \"fixture\" {\n    fn g() -> Int\n}\n";

/// A foreign function of another module is inaccessible even after an import,
/// with the same diagnostic a private function gets.
#[test]
fn a_foreign_function_of_another_module_is_inaccessible_even_when_imported() {
    let package = MultiModulePackage::new(&[
        (
            "main.ashe",
            "import A\nfn main() { unsafe { print(g()) } }\n",
        ),
        ("A.ashe", FOREIGN_G),
    ]);
    let check = package.check();
    assert_eq!(check.status.code(), Some(1), "{}", text(&check));
    assert_eq!(
        codes(&check),
        ["module.inaccessible_symbol"],
        "{}",
        text(&check)
    );
}

/// Without an import, a foreign function of another module is unknown, and a
/// private function of another module behaves the same way.
#[test]
fn a_foreign_function_without_an_import_matches_a_private_function() {
    let foreign = MultiModulePackage::new(&[
        ("main.ashe", "fn main() { unsafe { print(g()) } }\n"),
        ("A.ashe", FOREIGN_G),
    ]);
    let private = MultiModulePackage::new(&[
        ("main.ashe", "fn main() { print(p()) }\n"),
        ("A.ashe", "fn p() -> Int { return 3 }\n"),
    ]);
    let foreign_check = foreign.check();
    let private_check = private.check();
    assert_eq!(
        codes(&foreign_check),
        ["semantic.unknown_function"],
        "{}",
        text(&foreign_check)
    );
    assert_eq!(
        codes(&foreign_check),
        codes(&private_check),
        "{}",
        text(&private_check)
    );
}

/// The owning module calls its own foreign function, and a public wrapper
/// exposes the result to an importer. The package builds and runs.
#[test]
fn the_owning_module_calls_its_foreign_function_and_the_package_runs() {
    let wrapper = "public fn absolute(value: Int) -> Int { return unsafe { labs(value) } }\n\
         foreign \"C\" from \"c\" {\n    fn labs(value: Int) -> Int\n}\n";
    let package = MultiModulePackage::new(&[
        (
            "main.ashe",
            "import Abs\nfn main() { print(absolute(-42)) }\n",
        ),
        ("Abs.ashe", wrapper),
    ]);
    let check = package.check();
    assert_eq!(check.status.code(), Some(0), "{}", text(&check));
    let (build, artifact) = package.build();
    assert_eq!(build.status.code(), Some(0), "{}", text(&build));
    let run = Command::new(&artifact).output().expect("run package");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}

/// A local function may share a name with another module's foreign function.
#[test]
fn a_local_function_may_share_a_name_with_another_modules_foreign_function() {
    let package = MultiModulePackage::new(&[
        (
            "main.ashe",
            "import A\nfn g() -> Int { return 7 }\nfn main() { print(g()) }\n",
        ),
        ("A.ashe", FOREIGN_G),
    ]);
    let check = package.check();
    assert_eq!(check.status.code(), Some(0), "{}", text(&check));
}

/// Two modules that declare one C symbol are rejected by the analyzer, as
/// before. Whether they may share it is an open language decision.
#[test]
fn two_modules_declaring_one_foreign_symbol_keep_the_duplicate_diagnostic() {
    let package = MultiModulePackage::new(&[
        ("main.ashe", "fn main() {}\n"),
        ("A.ashe", FOREIGN_G),
        ("B.ashe", FOREIGN_G),
    ]);
    let check = package.check();
    assert_eq!(check.status.code(), Some(1), "{}", text(&check));
    assert_eq!(
        codes(&check),
        ["semantic.duplicate_foreign_symbol"],
        "{}",
        text(&check)
    );
}

/// Runs `ashe check` on one source file outside any package.
fn check_single_file(source: &str) -> Output {
    let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ashe-single-file-{}-{id}", std::process::id()));
    fs::create_dir_all(&dir).expect("create single-file directory");
    let file = dir.join("main.ashe");
    fs::write(&file, source).expect("write source file");
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["check"])
        .arg(&file)
        .args(["--diagnostics", "json"])
        .output()
        .expect("run Ashe CLI");
    let _ = fs::remove_dir_all(&dir);
    output
}

/// Each reserved builtin type name, declared as a struct, an enum, or a
/// typealias, is rejected with the same code in a file and in a package.
#[test]
fn reserved_type_names_get_the_single_file_codes_in_packages() {
    let forms = [
        ("struct {} { value: Bool }", "semantic.duplicate_struct"),
        ("enum {} { case a }", "semantic.duplicate_enum"),
        ("typealias {} = Bool", "semantic.duplicate_type_alias"),
    ];
    for name in ["Int", "UInt8", "Float64", "Bool", "Result", "Error"] {
        for (template, expected) in forms {
            let source = format!("{}\nfn main() {{}}\n", template.replace("{}", name));
            let file = check_single_file(&source);
            let package = Package::new(&source).check();
            assert_eq!(file.status.code(), Some(1), "{source}: {}", text(&file));
            assert_eq!(
                codes(&package),
                codes(&file),
                "{source}: {}",
                text(&package)
            );
            assert_eq!(codes(&file), [expected], "{source}: {}", text(&file));
        }
    }
}

/// A reserved builtin protocol name keeps the single-file diagnostic in a package.
#[test]
fn reserved_protocol_names_get_the_single_file_code_in_packages() {
    let source = "protocol Copyable {}\nfn main() {}\n";
    let file = check_single_file(source);
    let package = Package::new(source).check();
    assert_eq!(file.status.code(), Some(1), "{}", text(&file));
    assert_eq!(codes(&package), codes(&file), "{}", text(&package));
    assert_eq!(
        codes(&file),
        ["semantic.unsupported_protocol"],
        "{}",
        text(&file)
    );
}

/// Pinned behavior: `protocol Int` is accepted in a file and in a package
/// until a decision says otherwise.
#[test]
fn protocol_named_like_a_builtin_type_stays_accepted_in_both_forms() {
    let source = "protocol Int {}\nfn main() {}\n";
    assert_eq!(check_single_file(source).status.code(), Some(0));
    assert_eq!(Package::new(source).check().status.code(), Some(0));
}

/// A reserved `struct Int` whose field is `Int` is a duplicate, not a
/// recursive struct: the field names the builtin, which is not the struct.
#[test]
fn struct_int_with_an_int_field_is_a_duplicate_in_packages() {
    let source = "struct Int { value: Int }\nfn main() {}\n";
    let package = Package::new(source).check();
    assert_eq!(
        codes(&package),
        ["semantic.duplicate_struct"],
        "{}",
        text(&package)
    );
}

/// A genuinely recursive struct is still reported as recursive in both forms.
#[test]
fn a_real_recursive_struct_is_still_recursive_in_packages() {
    let source = "struct Node { value: Int, next: Node }\nfn main() {}\n";
    let file = check_single_file(source);
    let package = Package::new(source).check();
    assert_eq!(
        codes(&file),
        ["semantic.recursive_struct"],
        "{}",
        text(&file)
    );
    assert_eq!(codes(&package), codes(&file), "{}", text(&package));
}

/// A reserved name declared in another module of the package is rejected too.
#[test]
fn a_reserved_name_declared_in_another_module_is_rejected() {
    let package = MultiModulePackage::new(&[
        ("main.ashe", "import A\nfn main() {}\n"),
        ("A.ashe", "struct Int { value: Bool }\n"),
    ]);
    let check = package.check();
    assert_eq!(check.status.code(), Some(1), "{}", text(&check));
    assert_eq!(
        codes(&check),
        ["semantic.duplicate_struct"],
        "{}",
        text(&check)
    );
}
