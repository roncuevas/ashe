//! `ashe fmt` as a command: what it reads, writes and refuses.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

const UGLY: &str = "fn main(){\nprint( 1 )\n}\n";
const TIDY: &str = "fn main() {\n    print(1)\n}\n";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ashe-fmt-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create directory");
        Self(path)
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(&path, content).expect("write");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("read")
}

fn ashe(arguments: &[&str], path: &Path) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("fmt")
        .args(arguments)
        .arg(path)
        .output()
        .expect("run ashe");
    (
        output.status.code().expect("exit code"),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8(output.stderr).expect("UTF-8"),
    )
}

/// Every entry under `path` with what it holds and when it changed.
fn snapshot(path: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path).expect("list") {
        let child = entry.expect("entry").path();
        let modified = fs::symlink_metadata(&child)
            .and_then(|metadata| metadata.modified())
            .expect("time");
        if child.is_dir() {
            entries.push((child.clone(), Vec::new(), modified));
            entries.extend(snapshot(&child));
        } else {
            entries.push((
                child.clone(),
                fs::read(&child).unwrap_or_default(),
                modified,
            ));
        }
    }
    entries.sort();
    entries
}

#[test]
fn check_lists_what_would_change_and_writes_nothing() {
    let scratch = Scratch::new();
    scratch.write("b.ashe", UGLY);
    scratch.write("a/a.ashe", UGLY);
    scratch.write("c.ashe", TIDY);
    let before = snapshot(&scratch.0);

    let (code, stdout, stderr) = ashe(&["--check"], &scratch.0);
    assert_eq!((code, stderr.as_str()), (1, ""));
    let expected = format!(
        "{}\n{}\n",
        scratch.0.join("a/a.ashe").display(),
        scratch.0.join("b.ashe").display()
    );
    assert_eq!(stdout, expected);
    assert_eq!(snapshot(&scratch.0), before);

    let (code, stdout, stderr) = ashe(&["--check"], &scratch.0.join("c.ashe"));
    assert_eq!((code, stdout.as_str(), stderr.as_str()), (0, "", ""));
}

#[test]
fn formats_a_directory_and_leaves_what_it_must_not_touch() {
    let scratch = Scratch::new();
    let formatted = scratch.write("src/main.ashe", UGLY);
    let skipped = [
        scratch.write(".ashe/cached.ashe", UGLY),
        scratch.write("target/built.ashe", UGLY),
        scratch.write("Generated/bridge.ashe", UGLY),
        scratch.write("notes.txt", UGLY),
        scratch.write("Package.ashe", "package \"demo\"\n"),
    ];
    let outside = Scratch::new();
    let linked = outside.write("linked.ashe", UGLY);
    symlink(&linked, scratch.0.join("link.ashe")).expect("link");

    let (code, stdout, stderr) = ashe(&[], &scratch.0);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout, format!("{}\n", formatted.display()));
    assert!(stderr.contains("skipped symbolic link"), "{stderr}");
    assert_eq!(read(&formatted), TIDY);
    for path in skipped.iter().chain([&linked]) {
        let expected = if path.ends_with("Package.ashe") {
            "package \"demo\"\n"
        } else {
            UGLY
        };
        assert_eq!(read(path), expected, "{path:?}");
    }
    let (code, _, stderr) = ashe(&["--check"], &scratch.0.join("Package.ashe"));
    assert_eq!(code, 1);
    assert!(stderr.contains("package manifest"), "{stderr}");
    // A second run has nothing to do, and no temporary file is left.
    let before = snapshot(&scratch.0);
    let (code, stdout, _) = ashe(&[], &scratch.0);
    assert_eq!((code, stdout.as_str()), (0, ""));
    assert_eq!(snapshot(&scratch.0), before);
}

#[test]
fn one_refused_file_leaves_every_file_untouched() {
    let scratch = Scratch::new();
    scratch.write("a.ashe", UGLY);
    scratch.write("z.ashe", "fn main( {\n");
    let before = snapshot(&scratch.0);
    for arguments in [&[][..], &["--check"]] {
        let (code, stdout, stderr) = ashe(arguments, &scratch.0);
        assert_eq!((code, stdout.as_str()), (1, ""), "{arguments:?}");
        assert!(stderr.contains("z.ashe: "), "{stderr}");
        assert_eq!(snapshot(&scratch.0), before);
    }
    scratch.write("z.ashe", "fn z() {}\n");
    fs::write(scratch.0.join("y.ashe"), [0xff, 0xfe]).expect("write");
    let (code, _, stderr) = ashe(&[], &scratch.0);
    assert_eq!(code, 1);
    assert!(stderr.contains("y.ashe: "), "{stderr}");
    assert_eq!(read(&scratch.0.join("a.ashe")), UGLY);
}

#[test]
fn keeps_permissions_and_refuses_links_and_read_only_files() {
    let scratch = Scratch::new();
    let path = scratch.write("a.ashe", UGLY);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).expect("chmod");
    assert_eq!(ashe(&[], &path).0, 0);
    let mode = fs::metadata(&path).expect("metadata").permissions().mode();
    assert_eq!((mode & 0o777, read(&path).as_str()), (0o750, TIDY));

    let read_only = scratch.write("r.ashe", UGLY);
    fs::set_permissions(&read_only, fs::Permissions::from_mode(0o444)).expect("chmod");
    let hard = scratch.write("h.ashe", UGLY);
    fs::hard_link(&hard, scratch.0.join("h.other")).expect("link");
    let link = scratch.0.join("s.ashe");
    symlink(&path, &link).expect("link");
    for (target, reason) in [
        (&read_only, "read-only"),
        (&hard, "hard links"),
        (&link, "symbolic link"),
        (&scratch.0.join("h.other"), "not an .ashe file"),
        (&scratch.0.join("missing.ashe"), "No such file"),
    ] {
        let (code, _, stderr) = ashe(&[], target);
        assert_eq!(code, 1, "{target:?}");
        assert!(stderr.contains(reason), "{stderr}");
    }
    assert_eq!(read(&read_only), UGLY);
    assert_eq!(read(&hard), UGLY);
    // Looking is allowed where writing is not.
    assert_eq!(ashe(&["--check"], &read_only).0, 1);
}

#[test]
fn a_directory_that_cannot_be_written_keeps_its_file() {
    let scratch = Scratch::new();
    let path = scratch.write("locked/a.ashe", UGLY);
    let locked = scratch.0.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).expect("chmod");
    let probe = fs::write(locked.join("probe"), "");
    // A privileged user writes anyway; then there is nothing to observe.
    if probe.is_err() {
        let (code, stdout, stderr) = ashe(&[], &path);
        assert_eq!((code, stdout.as_str()), (1, ""));
        assert!(stderr.contains("cannot write"), "{stderr}");
        assert_eq!(read(&path), UGLY);
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod");
}

#[test]
fn rejects_unknown_arguments() {
    let scratch = Scratch::new();
    for arguments in [&["--fix"][..], &["--check", "--check"], &["other.ashe"]] {
        assert_eq!(ashe(arguments, &scratch.0).0, 2, "{arguments:?}");
    }
}

#[test]
fn text_over_the_output_limit_is_refused_with_and_without_check() {
    // 500 nested blocks indent each of 40,000 lines by 2,000 bytes: 80 MB.
    let source = format!(
        "fn main() {{\n{}const x = [\n{}1\n]\n{}}}\n",
        "if true {\n".repeat(500),
        "1,\n".repeat(40_000),
        "}\n".repeat(500)
    );
    let scratch = Scratch::new();
    let path = scratch.write("deep.ashe", &source);
    // It sorts first and could be formatted; the refusal leaves it alone too.
    let other = scratch.write("a.ashe", UGLY);
    for arguments in [&["--check"][..], &[]] {
        let (status, stdout, stderr) = ashe(arguments, &scratch.0);
        assert_eq!(status, 1, "{stderr}");
        assert_eq!(stdout, "");
        assert!(
            stderr.contains("over the formatter's limit of 67108864"),
            "{stderr}"
        );
        assert_eq!(read(&path), source);
        assert_eq!(read(&other), UGLY);
    }
    // The limit is the formatter's only.
    let checked = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("run ashe");
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}
