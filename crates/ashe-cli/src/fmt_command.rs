//! `ashe fmt [--check] [<file.ashe> | <directory>]`: the files and their
//! safety. What the text becomes is `ashe_fmt::format`.
//!
//! Every file is read and formatted before any is written, so one that is
//! refused leaves them all untouched. A file is replaced by renaming a
//! finished temporary file over it, and only if it still holds what was
//! formatted.
//!
//! - Symbolic links are never followed: one named is refused, one found in a
//!   directory is skipped with a note.
//! - The permissions are kept. A read-only file, or one with other hard links,
//!   is refused rather than replaced. Ownership and extended attributes are
//!   those of a new file.
//! - A failed write leaves that file as it was. Files already replaced stay
//!   replaced; the error says where it stopped.
//! - Another program writing between the comparison and the rename, a window
//!   of one system call, is not detected.

use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::Ordering;

use crate::{NEXT_TEMP_ID, usage_error};

/// Directories that a walk does not enter: hidden ones, build output, and
/// modules that a bridge generates and checks against its recipe.
const SKIPPED_DIRECTORIES: [&str; 2] = ["target", "Generated"];

/// A package manifest has its own grammar, which this formatter does not know.
const MANIFEST: &str = "Package.ashe";

struct Change {
    path: PathBuf,
    original: String,
    formatted: String,
}

pub(crate) fn run(arguments: &[OsString]) -> ExitCode {
    let mut check = false;
    let mut path = None;
    for argument in arguments {
        if argument == OsStr::new("--check") && !check {
            check = true;
        } else if path.is_none() && !argument.to_string_lossy().starts_with('-') {
            path = Some(PathBuf::from(argument));
        } else {
            return usage_error();
        }
    }
    let Some(path) = path.or_else(current_project) else {
        return usage_error();
    };

    let mut files = Vec::new();
    if let Err(error) = collect(&path, &mut files) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }

    let mut changes = Vec::new();
    let mut refused = false;
    for file in files {
        match prepare(&file, check) {
            Ok(Some(change)) => changes.push(change),
            Ok(None) => {}
            Err(error) => {
                eprintln!("{}: {error}", file.display());
                refused = true;
            }
        }
    }
    if refused {
        if !check {
            eprintln!("no file was changed");
        }
        return ExitCode::FAILURE;
    }

    if check {
        for change in &changes {
            println!("{}", change.path.display());
        }
        return if changes.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    for change in &changes {
        if let Err(error) = replace(change) {
            eprintln!("{}: {error}", change.path.display());
            eprintln!("stopped here; files listed before are formatted");
            return ExitCode::FAILURE;
        }
        println!("{}", change.path.display());
    }
    ExitCode::SUCCESS
}

fn current_project() -> Option<PathBuf> {
    let current = std::env::current_dir().ok()?;
    crate::module_loader::project_root(&current)
}

fn is_source(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("ashe"))
}

/// The files to format, in a stable order.
fn collect(path: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let described = |error: std::io::Error| format!("{}: {error}", path.display());
    let kind = fs::symlink_metadata(path).map_err(described)?.file_type();
    if kind.is_symlink() {
        return Err(format!("{}: is a symbolic link", path.display()));
    }
    if kind.is_file() {
        if !is_source(path) {
            return Err(format!("{}: not an .ashe file", path.display()));
        }
        if path.file_name() == Some(OsStr::new(MANIFEST)) {
            return Err(format!(
                "{}: a package manifest is not formatted",
                path.display()
            ));
        }
        files.push(path.to_path_buf());
        return Ok(());
    }
    if !kind.is_dir() {
        return Err(format!("{}: not a file or a directory", path.display()));
    }
    let mut entries = fs::read_dir(path)
        .map_err(described)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(described)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let child = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type().map_err(described)?;
        if kind.is_symlink() {
            if child.is_dir() || is_source(&child) {
                eprintln!("{}: skipped symbolic link", child.display());
            }
        } else if kind.is_dir() {
            if !SKIPPED_DIRECTORIES.iter().any(|skip| name == *skip) {
                collect(&child, files)?;
            }
        } else if kind.is_file() && is_source(&child) && name != MANIFEST {
            files.push(child);
        }
    }
    Ok(())
}

/// Reads and formats one file without writing anything.
fn prepare(path: &Path, check: bool) -> Result<Option<Change>, String> {
    let original = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let formatted = ashe_fmt::format(&original).map_err(|error| error.to_string())?;
    if formatted == original {
        return Ok(None);
    }
    if !check {
        let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if metadata.permissions().readonly() {
            return Err("is read-only".to_owned());
        }
        if metadata.nlink() > 1 {
            return Err("has other hard links, which replacing it would leave behind".to_owned());
        }
    }
    // `--check` only names the files, so it keeps none of their text.
    let (original, formatted) = if check {
        (String::new(), String::new())
    } else {
        (original, formatted)
    };
    Ok(Some(Change {
        path: path.to_path_buf(),
        original,
        formatted,
    }))
}

fn replace(change: &Change) -> Result<(), String> {
    let name = change.path.file_name().unwrap_or_default();
    let mut temporary_name = OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(format!(
        ".{}-{}.ashe-fmt",
        std::process::id(),
        NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let temporary = change.path.with_file_name(temporary_name);
    let mut file = create_private(&temporary).map_err(|error| format!("cannot write: {error}"))?;
    let outcome = (|| {
        let failed = |error: std::io::Error| format!("cannot write: {error}");
        file.write_all(change.formatted.as_bytes())
            .map_err(failed)?;
        let metadata = fs::symlink_metadata(&change.path).map_err(failed)?;
        file.set_permissions(metadata.permissions())
            .map_err(failed)?;
        file.sync_all().map_err(failed)?;
        // Last: the file must still be the regular file that was formatted.
        if !metadata.is_file()
            || fs::read(&change.path).map_err(failed)? != change.original.as_bytes()
        {
            return Err("changed while being formatted; left as it is".to_owned());
        }
        fs::rename(&temporary, &change.path).map_err(failed)
    })();
    if outcome.is_err() {
        // The temporary file is this function's own.
        let _ = fs::remove_file(&temporary);
    }
    outcome
}

/// A new file that only the owner can open, so that a private source is never
/// readable through its temporary copy. The original's permissions follow.
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "ashe-fmt-replace-{}-{}",
            std::process::id(),
            NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create directory");
        path
    }

    #[test]
    fn a_file_changed_after_it_was_read_is_not_replaced() {
        let directory = directory();
        let path = directory.join("a.ashe");
        fs::write(&path, "someone else's text\n").expect("write");
        let change = Change {
            path: path.clone(),
            original: "what was formatted\n".to_owned(),
            formatted: "formatted\n".to_owned(),
        };
        let error = replace(&change).expect_err("refused");
        assert!(error.contains("changed while being formatted"), "{error}");
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            "someone else's text\n"
        );
        assert_eq!(fs::read_dir(&directory).expect("list").count(), 1);
        fs::remove_dir_all(directory).expect("remove");
    }

    #[test]
    fn a_temporary_file_is_private_from_its_creation() {
        let directory = directory();
        let path = directory.join("t");
        create_private(&path).expect("create");
        let mode = fs::metadata(&path).expect("metadata").mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        create_private(&path).expect_err("never reuses a file");
        fs::remove_dir_all(directory).expect("remove");
    }

    #[test]
    fn a_file_that_disappeared_is_not_recreated() {
        let directory = directory();
        let change = Change {
            path: directory.join("gone.ashe"),
            original: String::new(),
            formatted: "x\n".to_owned(),
        };
        replace(&change).expect_err("refused");
        assert_eq!(fs::read_dir(&directory).expect("list").count(), 0);
        fs::remove_dir_all(directory).expect("remove");
    }
}
