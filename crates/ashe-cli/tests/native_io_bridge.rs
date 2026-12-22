use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ashe-native-bridge-{}-{id}", std::process::id()));
        std::fs::create_dir(&path).expect("create native bridge test directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn isolated_native_path(directory: &Path) -> OsString {
    let search_paths = std::env::var_os("PATH").unwrap_or_default();
    for tool in ["clang", "ld", "dsymutil"] {
        let source = std::env::split_paths(&search_paths)
            .map(|path| path.join(tool))
            .find(|path| path.is_file());
        if let Some(source) = source {
            let source = source.canonicalize().expect("resolve native tool path");
            #[cfg(unix)]
            std::os::unix::fs::symlink(source, directory.join(tool))
                .expect("expose native tool in isolated PATH");
        }
    }
    directory.as_os_str().to_owned()
}

fn build(
    ashe: &Path,
    source: &Path,
    output: &Path,
    release: bool,
    path: &OsString,
    working_directory: &Path,
) -> Output {
    let mut command = Command::new(ashe);
    command
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(output)
        .current_dir(working_directory)
        .env("PATH", path);
    if release {
        command.arg("--release");
    }
    command
        .output()
        .expect("run Ashe native compiler without Cargo/rustc on PATH")
}

fn symbols(path: &Path) -> String {
    let output = Command::new("nm")
        .arg("-g")
        .arg(path)
        .output()
        .expect("inspect native consumer symbols");
    assert!(
        output.status.success(),
        "nm failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn dependencies(path: &Path) -> String {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("otool");
        command.arg("-L");
        command
    } else {
        Command::new("ldd")
    };
    let output = command
        .arg(path)
        .output()
        .expect("inspect native consumer dependencies");
    assert!(
        output.status.success(),
        "dependency inspection failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn strings(path: &Path) -> String {
    let output = Command::new("strings")
        .arg(path)
        .output()
        .expect("inspect native consumer strings");
    assert!(
        output.status.success(),
        "strings failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_output(path: &Path, expected: &str) {
    let output = Command::new(path)
        .output()
        .expect("run native Ashe consumer");
    assert!(
        output.status.success(),
        "consumer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[test]
fn native_consumers_link_the_bundled_bridge_only_when_async_runtime_is_used() {
    let directory = TempDirectory::new();
    let path = isolated_native_path(&directory.0);
    for tool in ["cargo", "rustc"] {
        assert!(
            Command::new(tool).env("PATH", &path).output().is_err(),
            "{tool} unexpectedly remains available to the consumer build"
        );
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../")
        .canonicalize()
        .expect("canonicalize Ashe checkout");
    let fixtures = root.join("benchmarks/fixtures/ashe");
    let async_source = fixtures.join("async_taskgroup.ashe");
    let async_expected = std::fs::read_to_string(fixtures.join("async_taskgroup.stdout"))
        .expect("read async consumer output fixture");
    let sync_source = fixtures.join("async_taskgroup_sync_baseline.ashe");
    let sync_expected =
        std::fs::read_to_string(fixtures.join("async_taskgroup_sync_baseline.stdout"))
            .expect("read synchronous consumer output fixture");
    let ashe = Path::new(env!("CARGO_BIN_EXE_ashe"));
    let checkout = root.to_string_lossy();
    for release in [false, true] {
        let profile = if release { "release" } else { "debug" };
        let async_binary = directory.0.join(format!("async-{profile}"));
        let async_build = build(ashe, &async_source, &async_binary, release, &path, &root);
        assert!(
            async_build.status.success(),
            "{profile} async build failed: {}",
            String::from_utf8_lossy(&async_build.stderr)
        );
        assert_output(&async_binary, &async_expected);
        assert!(
            symbols(&async_binary).contains("ashe_io_bridge_abi_version"),
            "the native async consumer did not link and execute the Rust bridge"
        );
        assert!(
            !strings(&async_binary).contains(checkout.as_ref()),
            "the generated async consumer contains an absolute checkout path"
        );

        let sync_binary = directory.0.join(format!("sync-{profile}"));
        let sync_build = build(ashe, &sync_source, &sync_binary, release, &path, &root);
        assert!(
            sync_build.status.success(),
            "{profile} synchronous build failed: {}",
            String::from_utf8_lossy(&sync_build.stderr)
        );
        assert_output(&sync_binary, &sync_expected);
        assert!(
            !symbols(&sync_binary).contains("ashe_io_bridge_abi_version"),
            "the synchronous consumer unexpectedly linked the Rust bridge"
        );
        let sync_dependencies = dependencies(&sync_binary);
        assert!(
            !sync_dependencies.contains("ashe-io-bridge") && !sync_dependencies.contains("libstd"),
            "the synchronous consumer unexpectedly depends on the Rust bridge: {sync_dependencies}"
        );
        assert!(
            !strings(&sync_binary).contains(checkout.as_ref()),
            "the generated synchronous consumer contains an absolute checkout path"
        );
    }
}
