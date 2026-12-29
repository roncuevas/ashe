//! CORE-3a reproducibility: the same program built from two different
//! directories produces the same generic specialization symbols, and no
//! symbol depends on the absolute path of the source.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROGRAM: &str = "fn identity<T>(value: T) -> T {\n    return value\n}\n\nfn main() {\n    print(identity(1))\n    print(identity(true))\n}\n";

fn build_in(root: &Path, label: &str) -> (PathBuf, Vec<String>) {
    let directory = root.join(label).join("nested");
    fs::create_dir_all(&directory).expect("create build directory");
    let source = directory.join("main.ashe");
    fs::write(&source, PROGRAM).expect("write source");
    let executable = directory.join("main.bin");
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .arg("--release")
        .output()
        .expect("run ashe build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&executable).output().expect("run executable");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "1\ntrue\n");
    assert!(run.stderr.is_empty(), "executable wrote to stderr");

    let symbols = Command::new("nm")
        .arg("-g")
        .arg(&executable)
        .output()
        .expect("run nm");
    let mut names = String::from_utf8_lossy(&symbols.stdout)
        .lines()
        .filter(|line| line.contains("identity$ashe$"))
        .map(|line| line.rsplit(' ').next().unwrap_or_default().to_owned())
        .collect::<Vec<_>>();
    names.sort();
    (directory, names)
}

#[test]
fn specialization_symbols_do_not_depend_on_the_build_directory() {
    let root = std::env::temp_dir().join(format!(
        "ashe-cli-specialization-identity-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);

    let (first_directory, first) = build_in(&root, "first");
    let (second_directory, second) = build_in(&root, "second");

    assert_eq!(first.len(), 2, "two distinct specializations: {first:?}");
    assert_eq!(first, second, "symbols must match across directories");
    for name in &first {
        let digest = name
            .rsplit("identity$ashe$")
            .next()
            .expect("symbol carries the digest");
        assert_eq!(digest.len(), 32, "digest width in {name}");
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        for directory in [&first_directory, &second_directory] {
            assert!(
                !name.contains(&*directory.to_string_lossy()),
                "symbol {name} contains a build path"
            );
        }
    }

    let _ = fs::remove_dir_all(&root);
}

/// A specialization of a generic function declared in an imported module is
/// named from that module's canonical identity, so it cannot be confused with
/// a same-named function that a different module declares.
#[test]
fn imported_generic_specializations_carry_their_module_identity() {
    let root = std::env::temp_dir().join(format!(
        "ashe-cli-imported-specialization-identity-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Sources/Geometry")).expect("create module directory");
    fs::write(
        root.join("Package.ashe"),
        "package \"Identity\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write manifest");
    fs::write(
        root.join("Sources/Geometry/Point.ashe"),
        "public fn identity<T>(value: T) -> T {\n    return value\n}\n",
    )
    .expect("write module");
    let main = root.join("Sources/main.ashe");
    fs::write(
        &main,
        "import Geometry.Point\nfn main() {\n    print(identity(42))\n}\n",
    )
    .expect("write main");

    let executable = root.join("main.bin");
    let build = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("build")
        .arg(&main)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("run ashe build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&executable).output().expect("run executable");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");

    let symbols = Command::new("nm")
        .arg("-g")
        .arg(&executable)
        .output()
        .expect("run nm");
    let names = String::from_utf8_lossy(&symbols.stdout);
    let specialized = names
        .lines()
        .filter_map(|line| line.rsplit(' ').next())
        .find(|symbol| symbol.contains("identity$ashe$"))
        .expect("imported generic has a specialization symbol");
    assert!(
        specialized.contains("Geometry"),
        "specialization symbol `{specialized}` must carry its module identity"
    );

    let _ = fs::remove_dir_all(&root);
}
