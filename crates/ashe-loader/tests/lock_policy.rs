//! Lockfile policy and error-shape tests for the package loader.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ashe_loader::{LoadError, LockPolicy, load_project};
use ashe_modules::ModuleSource;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A temporary package that is removed when dropped.
struct TempPackage(PathBuf);

impl TempPackage {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("ashe-loader-test-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Sources")).expect("create Sources");
        fs::write(
            root.join("Package.ashe"),
            "package \"Demo\" {\n    version \"0.1.0\"\n}\n",
        )
        .expect("write manifest");
        fs::write(root.join("Sources/main.ashe"), "fn main() {\n}\n").expect("write source");
        Self(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempPackage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn no_generated(_root: &Path, _package: &str) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

#[test]
fn ignore_policy_never_creates_a_lockfile() {
    let package = TempPackage::new();
    load_project(package.path(), LockPolicy::Ignore, &no_generated)
        .unwrap_or_else(|_| panic!("load must succeed"));
    assert!(!package.path().join("Package.lock").exists());
}

#[test]
fn ignore_policy_leaves_a_stale_lockfile_untouched() {
    let package = TempPackage::new();
    fs::write(package.path().join("Package.lock"), "stale\n").expect("write lock");
    load_project(package.path(), LockPolicy::Ignore, &no_generated)
        .unwrap_or_else(|_| panic!("load must succeed"));
    let contents = fs::read_to_string(package.path().join("Package.lock")).expect("read lock");
    assert_eq!(contents, "stale\n");
}

#[test]
fn verify_policy_rejects_a_missing_lockfile_without_writing_one() {
    let package = TempPackage::new();
    match load_project(package.path(), LockPolicy::Verify, &no_generated) {
        Err(LoadError::Package { error, .. }) => {
            assert!(
                error.message.contains("lockfile is missing"),
                "{}",
                error.message
            );
        }
        Err(_) => panic!("expected a package error"),
        Ok(_) => panic!("verify must fail without a lockfile"),
    }
    assert!(!package.path().join("Package.lock").exists());
}

#[test]
fn write_policy_creates_the_lockfile() {
    let package = TempPackage::new();
    load_project(package.path(), LockPolicy::Write, &no_generated)
        .unwrap_or_else(|_| panic!("load must succeed"));
    let contents = fs::read_to_string(package.path().join("Package.lock")).expect("read lock");
    assert!(contents.contains("Demo"), "{contents}");
}

#[test]
fn generated_hook_receives_the_root_package_name_once() {
    let package = TempPackage::new();
    let seen = RefCell::new(Vec::new());
    let hook = |_root: &Path, name: &str| {
        seen.borrow_mut().push(name.to_owned());
        Ok(Vec::new())
    };
    load_project(package.path(), LockPolicy::Ignore, &hook)
        .unwrap_or_else(|_| panic!("load must succeed"));
    assert_eq!(*seen.borrow(), vec!["Demo".to_owned()]);
}

#[test]
fn frontend_errors_keep_the_package_relative_display_path() {
    let package = TempPackage::new();
    fs::write(package.path().join("Sources/bad.ashe"), "fn (\n").expect("write bad source");
    match load_project(package.path(), LockPolicy::Ignore, &no_generated) {
        Err(LoadError::Frontend { path, .. }) => {
            assert_eq!(path, PathBuf::from("Sources/bad.ashe"));
        }
        Err(_) => panic!("expected a frontend error"),
        Ok(_) => panic!("a syntax error must fail the load"),
    }
}
