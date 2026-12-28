use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ashe_loader::{LoadError, LockPolicy, load_for_source, load_project, load_project_sources};
use ashe_modules::ModuleSource;

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let parent = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        for _ in 0..100 {
            let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("ashe-source-root-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create isolated test directory: {error}"),
            }
        }
        panic!("could not allocate a unique test directory");
    }

    fn package(&self, relative: &str, name: &str, dependencies: &str) -> PathBuf {
        let root = self.0.join(relative);
        fs::create_dir_all(&root).expect("create package root");
        fs::write(
            root.join("Package.ashe"),
            format!("package \"{name}\" {{ version \"0.1.0\" {dependencies} }}\n"),
        )
        .expect("write manifest");
        root
    }

    fn source(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("source parent")).expect("create source parent");
        fs::write(path, contents).expect("write source");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove owned test directory");
    }
}

fn no_generated(_root: &Path, _name: &str) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn invalid_source_root(result: Result<impl Sized, LoadError>) -> io::ErrorKind {
    match result {
        Err(LoadError::InvalidSourceRoot { error, .. }) => error.kind(),
        Err(_) => panic!("expected an invalid source-root error"),
        Ok(_) => panic!("expected the invalid source root to fail"),
    }
}

fn expect_loaded<T>(result: Result<T, LoadError>, message: &str) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("{message}"),
    }
}

#[test]
fn ordinary_and_missing_sources_keep_their_expected_load_outcome() {
    let scratch = Scratch::new();
    let valid = scratch.package("valid", "Demo", "");
    Scratch::source(&valid, "Sources/main.ashe", "fn main() {}\n");
    expect_loaded(
        load_project(&valid, LockPolicy::Ignore, &no_generated),
        "ordinary Sources loads",
    );

    let missing = scratch.package("missing", "Missing", "");
    assert_eq!(
        invalid_source_root(load_project(&missing, LockPolicy::Ignore, &no_generated)),
        io::ErrorKind::NotFound
    );
}

#[cfg(unix)]
#[test]
fn internal_sources_symlink_preserves_logical_identity_and_positions() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let ordinary = scratch.package("ordinary", "Demo", "");
    Scratch::source(
        &ordinary,
        "Sources/main.ashe",
        "fn main() {\n    print(1)\n}\n",
    );
    let linked = scratch.package("linked", "Demo", "");
    Scratch::source(
        &linked,
        "PrivateSources/main.ashe",
        "fn main() {\n    print(1)\n}\n",
    );
    symlink("PrivateSources", linked.join("Sources")).expect("link internal source root");

    let plain = expect_loaded(
        load_project_sources(&ordinary, LockPolicy::Ignore, &no_generated),
        "ordinary package loads",
    );
    let through_link = expect_loaded(
        load_project_sources(&linked, LockPolicy::Ignore, &no_generated),
        "internal source-root symlink loads",
    );
    let plain_module = &plain.modules()[0];
    let linked_module = &through_link.modules()[0];
    assert_eq!(plain_module.id, linked_module.id);
    assert_eq!(plain_module.display_path, "Sources/main.ashe");
    assert_eq!(plain_module.display_path, linked_module.display_path);
    assert_eq!(plain_module.source, linked_module.source);
    assert_eq!(
        plain_module.program.functions[0].span,
        linked_module.program.functions[0].span
    );
}

#[cfg(unix)]
#[test]
fn external_sources_and_similar_prefixes_are_rejected() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let package = scratch.package("pkg", "Demo", "");
    let outside = scratch.0.join("pkg-sibling");
    fs::create_dir_all(&outside).expect("create sibling target");
    symlink(&outside, package.join("Sources")).expect("link outside package");
    assert_eq!(
        invalid_source_root(load_project(&package, LockPolicy::Ignore, &no_generated)),
        io::ErrorKind::PermissionDenied
    );
}

#[cfg(unix)]
#[test]
fn source_root_target_must_be_a_strict_child_directory() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let package = scratch.package("pkg", "Demo", "");
    let file = package.join("sources.txt");
    fs::write(&file, "not a directory").expect("write file target");
    symlink(&file, package.join("Sources")).expect("link Sources to a file");
    assert_eq!(
        invalid_source_root(load_project(&package, LockPolicy::Ignore, &no_generated)),
        io::ErrorKind::NotADirectory
    );

    fs::remove_file(package.join("Sources")).expect("remove file link");
    symlink(".", package.join("Sources")).expect("link Sources to package root");
    assert_eq!(
        invalid_source_root(load_project(&package, LockPolicy::Ignore, &no_generated)),
        io::ErrorKind::PermissionDenied
    );
}

#[cfg(unix)]
#[test]
fn chained_source_links_are_resolved_and_broken_or_cyclic_links_fail() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let internal = scratch.package("internal", "Internal", "");
    Scratch::source(&internal, "RealSources/main.ashe", "fn main() {}\n");
    symlink("RealSources", internal.join("first")).expect("make first internal link");
    symlink("first", internal.join("Sources")).expect("make source-root link chain");
    expect_loaded(
        load_project(&internal, LockPolicy::Ignore, &no_generated),
        "internal chain loads",
    );

    let broken = scratch.package("broken", "Broken", "");
    symlink("missing-target", broken.join("Sources")).expect("make broken source link");
    assert_eq!(
        invalid_source_root(load_project(&broken, LockPolicy::Ignore, &no_generated)),
        io::ErrorKind::NotFound
    );

    let cyclic = scratch.package("cyclic", "Cyclic", "");
    symlink("second", cyclic.join("first")).expect("make first cyclic link");
    symlink("first", cyclic.join("second")).expect("make second cyclic link");
    symlink("first", cyclic.join("Sources")).expect("make cyclic source link");
    assert!(matches!(
        load_project(&cyclic, LockPolicy::Ignore, &no_generated),
        Err(LoadError::InvalidSourceRoot { .. })
    ));
}

#[cfg(unix)]
#[test]
fn local_dependency_is_allowed_but_its_sources_must_stay_in_its_own_root() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let dependency = scratch.package("dep", "Dep", "");
    Scratch::source(
        &dependency,
        "Sources/Api.ashe",
        "public fn api() -> Int { return 1 }\n",
    );
    let app = scratch.package(
        "app",
        "App",
        "dependencies { package \"Dep\" path \"../dep\" }",
    );
    Scratch::source(&app, "Sources/main.ashe", "fn main() {}\n");
    expect_loaded(
        load_project(&app, LockPolicy::Ignore, &no_generated),
        "external local dependency with contained sources loads",
    );

    let outside = scratch.0.join("shared");
    fs::create_dir(&outside).expect("create shared outside sources");
    fs::remove_dir_all(dependency.join("Sources")).expect("remove owned dependency sources");
    symlink(&outside, dependency.join("Sources")).expect("link dependency Sources outside");
    assert_eq!(
        invalid_source_root(load_project(&app, LockPolicy::Ignore, &no_generated)),
        io::ErrorKind::PermissionDenied
    );
}

#[cfg(unix)]
#[test]
fn standalone_source_tree_uses_the_same_containment_rule() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let package_root = scratch.0.join("standalone");
    fs::create_dir(&package_root).expect("create standalone root");
    Scratch::source(&package_root, "inside/main.ashe", "fn main() {}\n");
    symlink("inside", package_root.join("Sources")).expect("link internal standalone Sources");
    expect_loaded(
        load_for_source(
            &package_root.join("Sources/main.ashe"),
            LockPolicy::Ignore,
            &no_generated,
        ),
        "internal standalone Sources loads",
    );

    fs::remove_file(package_root.join("Sources")).expect("remove internal link");
    let outside = scratch.0.join("external");
    Scratch::source(&outside, "main.ashe", "fn main() {}\n");
    symlink(&outside, package_root.join("Sources")).expect("link external standalone Sources");
    assert_eq!(
        invalid_source_root(load_for_source(
            &package_root.join("Sources/main.ashe"),
            LockPolicy::Ignore,
            &no_generated,
        )),
        io::ErrorKind::PermissionDenied
    );
}

#[cfg(unix)]
#[test]
fn nested_symlinks_remain_skipped() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let package = scratch.package("pkg", "Demo", "");
    Scratch::source(&package, "Sources/main.ashe", "fn main() {}\n");
    let outside = scratch.0.join("outside.ashe");
    fs::write(&outside, "fn hidden() {}\n").expect("write external source");
    symlink(&outside, package.join("Sources/hidden.ashe")).expect("link nested external source");

    let loaded = expect_loaded(
        load_project_sources(&package, LockPolicy::Ignore, &no_generated),
        "nested source symlink is skipped",
    );
    assert_eq!(loaded.modules().len(), 1);
    assert_eq!(loaded.modules()[0].display_path, "Sources/main.ashe");
}

#[cfg(unix)]
#[test]
fn package_root_reached_through_a_symlink_still_loads() {
    use std::os::unix::fs::symlink;

    let scratch = Scratch::new();
    let package = scratch.package("actual", "Demo", "");
    Scratch::source(&package, "Sources/main.ashe", "fn main() {}\n");
    symlink(&package, scratch.0.join("alias")).expect("link package root");
    expect_loaded(
        load_project(&scratch.0.join("alias"), LockPolicy::Ignore, &no_generated),
        "symlinked package root remains supported",
    );
}
