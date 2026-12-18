use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ashe_package::{resolve_graph, update_lockfile};

const GENERATED_FILES: [(&str, &str); 4] = [
    (
        "Package.ashe",
        "package \"PACKAGE_NAME\" {\n    version \"0.1.0\"\n}\n",
    ),
    (
        "Sources/main.ashe",
        "fn main() {\n    print(\"Hello, Ashe!\")\n}\n",
    ),
    ("Tests/Smoke.ashe", "fn main() {\n    print(\"smoke\")\n}\n"),
    ("Tests/Smoke.expected", "smoke\n"),
];

pub(super) fn init_current_directory() -> ExitCode {
    let root = match env::current_dir() {
        Ok(root) => root,
        Err(error) => return infrastructure_error("cannot determine current directory", error),
    };
    if let Err(error) = initialize(&root) {
        eprintln!("ashe init: {error}");
        return ExitCode::from(1);
    }
    println!("Initialized Ashe package in {}", root.display());
    ExitCode::SUCCESS
}

fn initialize(root: &Path) -> io::Result<()> {
    let directory_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "directory needs a UTF-8 name")
        })?;
    let package_name = portable_name(directory_name);
    let rendered = GENERATED_FILES.map(|(path, contents)| {
        let contents = contents.replace("PACKAGE_NAME", &package_name);
        (root.join(path), contents)
    });

    let mut created_directories = Vec::new();
    for directory in [root.join("Sources"), root.join("Tests")] {
        if let Ok(metadata) = fs::symlink_metadata(&directory) {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                rollback_directories(&created_directories);
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} exists and is not a real directory", directory.display()),
                ));
            }
        } else {
            match fs::create_dir(&directory) {
                Ok(()) => created_directories.push(directory),
                Err(error) => {
                    rollback_directories(&created_directories);
                    return Err(error);
                }
            }
        }
    }

    let mut created_files = Vec::new();
    for (path, contents) in rendered {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                created_files.push(path.clone());
                if let Err(error) = file.write_all(contents.as_bytes()) {
                    rollback_files(&created_files);
                    rollback_directories(&created_directories);
                    return Err(error);
                }
            }
            Err(error) => {
                rollback_files(&created_files);
                rollback_directories(&created_directories);
                return Err(if error.kind() == io::ErrorKind::AlreadyExists {
                    io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!("refusing to overwrite {}", path.display()),
                    )
                } else {
                    error
                });
            }
        }
    }
    Ok(())
}

fn portable_name(name: &str) -> String {
    let mut result = String::with_capacity(name.len());
    for (index, character) in name.chars().enumerate() {
        let valid = character.is_ascii_alphanumeric() || character == '_';
        if valid && (index != 0 || character.is_ascii_alphabetic() || character == '_') {
            result.push(character);
        } else {
            result.push('_');
        }
    }
    result
}

fn rollback_files(paths: &[PathBuf]) {
    for path in paths.iter().rev() {
        let _ = fs::remove_file(path);
    }
}

fn rollback_directories(paths: &[PathBuf]) {
    for path in paths.iter().rev() {
        let _ = fs::remove_dir(path);
    }
}

pub(super) fn test_current_directory() -> ExitCode {
    test_project(false)
}

pub(super) fn test_current_directory_locked() -> ExitCode {
    test_project(true)
}

fn test_project(locked: bool) -> ExitCode {
    let root = match env::current_dir() {
        Ok(root) => root,
        Err(error) => return infrastructure_error("cannot determine current directory", error),
    };
    let graph = match resolve_graph(&root) {
        Ok(graph) => graph,
        Err(error) => {
            package_cli_error(&root, &error);
            return ExitCode::from(2);
        }
    };
    if let Err(error) = update_lockfile(&root, &graph.lock_contents, locked) {
        package_cli_error(&root, &error);
        return ExitCode::from(2);
    }

    let tests_root = root.join("Tests");
    if fs::symlink_metadata(&tests_root).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        eprintln!("ashe test: Tests/ must not be a symlink");
        return ExitCode::from(2);
    }
    let mut sources = Vec::new();
    if let Err(error) = collect_tests(&tests_root, &root, &mut sources) {
        return infrastructure_error("cannot discover test sources", error);
    }
    sources.sort();
    if sources.is_empty() {
        eprintln!("ashe test: no .ashe test files found under Tests/");
        return ExitCode::from(2);
    }
    let total = sources.len();

    let mut failures = 0usize;
    for source in sources {
        if let Err(error) = validate_sidecars(&source) {
            eprintln!(
                "{}: invalid test sidecars: {error}",
                relative(&root, &source)
            );
            return ExitCode::from(2);
        }
        match execute_test(&source) {
            Ok(()) => println!("PASS {}", relative(&root, &source)),
            Err(message) => {
                failures += 1;
                eprintln!("FAIL {}: {message}", relative(&root, &source));
            }
        }
    }
    if failures == 0 {
        println!("All {total} Ashe tests passed");
        ExitCode::SUCCESS
    } else {
        eprintln!("{failures} Ashe test(s) failed");
        ExitCode::from(1)
    }
}

fn collect_tests(directory: &Path, root: &Path, results: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(io::Error::new(
                error.kind(),
                "Tests/ directory does not exist",
            ));
        }
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_tests(&entry.path(), root, results)?;
        } else if file_type.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "ashe")
        {
            let canonical = entry.path();
            if canonical.strip_prefix(root).is_err() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "test path escapes package root",
                ));
            }
            results.push(canonical);
        }
    }
    Ok(())
}

fn validate_sidecars(source: &Path) -> io::Result<()> {
    let expected = sidecar(source, "expected");
    let expected_bytes = fs::read(&expected).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("required {} is unavailable: {error}", expected.display()),
        )
    })?;
    std::str::from_utf8(&expected_bytes).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} must contain UTF-8 stdout: {error}", expected.display()),
        )
    })?;
    let exit = sidecar(source, "exit");
    if exit.exists() {
        let text = fs::read_to_string(&exit)?;
        let expectation = text.trim();
        if expectation == "signal" {
            return Ok(());
        }
        let digits = expectation;
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected exit must be `signal` or a decimal code from 0 to 255",
            ));
        }
        let code = digits.parse::<u16>().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "expected exit code must be 0..255",
            )
        })?;
        if code > 255 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected exit must be `signal` or a decimal code from 0 to 255",
            ));
        }
    }
    Ok(())
}

fn execute_test(source: &Path) -> Result<(), String> {
    let directory = create_test_directory()?;
    let _cleanup = crate::TemporaryPath(directory.clone());
    let executable = directory.join("test-program");
    let build = Command::new(env::current_exe().map_err(|error| error.to_string())?)
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(&executable)
        .current_dir(&directory)
        .env("TMPDIR", &directory)
        .env("TMP", &directory)
        .env("TEMP", &directory)
        .output()
        .map_err(|error| format!("cannot start compiler: {error}"))?;
    if !build.status.success() {
        return Err(format!(
            "compilation failed ({}): {}{}",
            build.status,
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let output = Command::new(&executable)
        .current_dir(&directory)
        .env("TMPDIR", &directory)
        .env("TMP", &directory)
        .env("TEMP", &directory)
        .output()
        .map_err(|error| format!("cannot start test program: {error}"))?;

    let expected_stdout =
        fs::read(sidecar(source, "expected")).map_err(|error| error.to_string())?;
    if output.stdout != expected_stdout {
        return Err(format!(
            "stdout mismatch: expected {:?}, got {:?}",
            String::from_utf8_lossy(&expected_stdout),
            String::from_utf8_lossy(&output.stdout)
        ));
    }
    match read_exit_expectation(source)? {
        ExpectedExit::Code(expected) => {
            let actual = normalized_exit_code(&output.status);
            if actual != Some(expected) {
                return Err(format!(
                    "expected exit code {expected}, got {actual:?}; stderr: {}",
                    String::from_utf8_lossy(&output.stderr)
                ));
            }
        }
        ExpectedExit::Signal if !terminated_by_signal(&output.status) => {
            return Err(format!(
                "expected process termination by signal, got {:?}; stderr: {}",
                normalized_exit_code(&output.status),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        ExpectedExit::Signal => {}
    }
    let stderr_fixture = sidecar(source, "stderr");
    if stderr_fixture.exists() {
        let expected_stderr = fs::read(stderr_fixture).map_err(|error| error.to_string())?;
        if output.stderr != expected_stderr {
            return Err(format!(
                "stderr mismatch: expected {:?}, got {:?}",
                String::from_utf8_lossy(&expected_stderr),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn normalized_exit_code(status: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
}

#[cfg(unix)]
fn terminated_by_signal(status: &std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.signal().is_some()
}

#[cfg(not(unix))]
fn terminated_by_signal(_: &std::process::ExitStatus) -> bool {
    false
}

enum ExpectedExit {
    Code(i32),
    Signal,
}

#[cfg(not(unix))]
fn normalized_exit_code(status: &std::process::ExitStatus) -> Option<i32> {
    status.code()
}

fn read_exit_expectation(source: &Path) -> Result<ExpectedExit, String> {
    let path = sidecar(source, "exit");
    if !path.exists() {
        return Ok(ExpectedExit::Code(0));
    }
    let contents = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let expectation = contents.trim();
    if expectation == "signal" {
        return Ok(ExpectedExit::Signal);
    }
    expectation
        .parse::<i32>()
        .map(ExpectedExit::Code)
        .map_err(|error| error.to_string())
}

fn sidecar(source: &Path, extension: &str) -> PathBuf {
    source.with_extension(extension)
}

fn create_test_directory() -> Result<PathBuf, String> {
    for _ in 0..32 {
        let id = crate::NEXT_TEMP_ID.fetch_add(1, crate::Ordering::Relaxed);
        let path = env::temp_dir().join(format!("ashe-test-{}-{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot create temporary test directory: {error}")),
        }
    }
    Err("cannot allocate a unique temporary test directory".to_owned())
}

fn package_cli_error(root: &Path, error: &ashe_package::PackageError) {
    crate::package_cli::report_error(root, error, "test", false);
}

fn infrastructure_error(action: &str, error: io::Error) -> ExitCode {
    eprintln!("ashe: {action}: {error}");
    ExitCode::from(2)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}
