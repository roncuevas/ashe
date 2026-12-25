use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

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
    library_path: Option<&Path>,
) -> Output {
    let mut command = Command::new(ashe);
    command
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(output)
        .current_dir(working_directory)
        .env("PATH", path);
    if let Some(library_path) = library_path {
        command.env("LIBRARY_PATH", library_path);
    }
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
        let async_build = build(
            ashe,
            &async_source,
            &async_binary,
            release,
            &path,
            &root,
            None,
        );
        assert!(
            async_build.status.success(),
            "{profile} async build failed: {}",
            String::from_utf8_lossy(&async_build.stderr)
        );
        assert_output(&async_binary, &async_expected);
        let async_symbols = symbols(&async_binary);
        assert!(
            async_symbols.contains("ashe_io_bridge_abi_version"),
            "the native async consumer did not link and execute the Rust bridge"
        );
        let async_strings = strings(&async_binary);
        assert!(
            !async_symbols.contains("reqwest")
                && !async_symbols.contains("rustls")
                && !async_strings.contains("reqwest")
                && !async_strings.contains("rustls"),
            "the timer-only consumer unexpectedly links HTTP/TLS code"
        );
        assert!(
            !async_strings.contains(checkout.as_ref()),
            "the generated async consumer contains an absolute checkout path"
        );

        let sync_binary = directory.0.join(format!("sync-{profile}"));
        let sync_build = build(
            ashe,
            &sync_source,
            &sync_binary,
            release,
            &path,
            &root,
            None,
        );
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

#[test]
fn native_http_consumer_links_the_http_archive_without_cargo_or_rustc() {
    let directory = TempDirectory::new();
    let path = isolated_native_path(&directory.0);
    for tool in ["cargo", "rustc"] {
        assert!(
            Command::new(tool).env("PATH", &path).output().is_err(),
            "{tool} unexpectedly remains available to the HTTP consumer build"
        );
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local HTTP fixture");
    listener
        .set_nonblocking(true)
        .expect("set local HTTP listener nonblocking");
    let url = format!(
        "http://{}/response",
        listener.local_addr().expect("read local HTTP address")
    );
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(60);
        for _ in 0..2 {
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("accept local HTTP request before deadline: {error}"),
                }
            };
            stream
                .set_nonblocking(false)
                .expect("set local HTTP stream blocking");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("bound local HTTP request read");
            let mut request = [0; 2048];
            let request_bytes = stream.read(&mut request).expect("read local HTTP request");
            assert!(
                request_bytes > 0,
                "HTTP client closed before sending a request"
            );
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nashe-http-ok")
                .expect("write local HTTP response");
        }
    });

    let c_source = include_str!("fixtures/tokio_http.c")
        .replace("__HTTP_URL__", &url)
        .replace("__HTTP_LIMIT__", "64")
        .replace("__HTTP_BUFFER__", "64");
    let c_path = directory.0.join("http-fixture.c");
    let c_object = directory.0.join("http-fixture.o");
    let c_archive = directory.0.join("libfixture.a");
    std::fs::write(&c_path, c_source).expect("write local HTTP fixture");
    let c_build = Command::new("clang")
        .arg("-O2")
        .arg("-c")
        .arg(&c_path)
        .arg("-o")
        .arg(&c_object)
        .output()
        .expect("compile local HTTP fixture object");
    assert!(
        c_build.status.success(),
        "local HTTP fixture compile failed: {}",
        String::from_utf8_lossy(&c_build.stderr)
    );
    let archive_build = Command::new("ar")
        .arg("crs")
        .arg(&c_archive)
        .arg(&c_object)
        .output()
        .expect("archive local HTTP fixture object");
    assert!(
        archive_build.status.success(),
        "local HTTP fixture archive failed: {}",
        String::from_utf8_lossy(&archive_build.stderr)
    );

    let source_path = directory.0.join("http-consumer.ashe");
    let source = r#"
foreign "C" from "fixture" {
    fn ashe_http_get(id: Int) -> Int
    fn ashe_http_result_code(id: Int) -> Int
    fn ashe_http_status(id: Int) -> Int
    fn ashe_http_body_matches(id: Int) -> Int
    fn ashe_http_poll_count() -> Int
    fn ashe_http_wrong_thread_count() -> Int
    fn ashe_http_release_handles() -> Int
}
async fn ready(value: copy Int) -> Int { return value }
async fn fetch() -> Int {
    const started = unsafe { ashe_http_get(1) }
    return await ready(started)
}
fn main() {
    taskgroup {
        async const request = fetch()
        print(await request)
    }
    print(unsafe { ashe_http_result_code(1) })
    print(unsafe { ashe_http_status(1) })
    print(unsafe { ashe_http_body_matches(1) })
    print(unsafe { ashe_http_poll_count() })
    print(unsafe { ashe_http_wrong_thread_count() })
    print(unsafe { ashe_http_release_handles() })
}
"#
    .to_owned();
    std::fs::write(&source_path, source).expect("write real Ashe HTTP consumer");
    let ashe = Path::new(env!("CARGO_BIN_EXE_ashe"));
    for release in [false, true] {
        let profile = if release { "release" } else { "debug" };
        let binary = directory.0.join(format!("http-{profile}"));
        let output = build(
            ashe,
            &source_path,
            &binary,
            release,
            &path,
            &directory.0,
            Some(&directory.0),
        );
        assert!(
            output.status.success(),
            "{profile} HTTP consumer failed to link: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_output(&binary, "1\n0\n200\n1\n2\n0\n1\n");
        assert!(
            symbols(&binary).contains("ashe_io_tokio_http_get"),
            "{profile} HTTP consumer did not link the HTTP bridge archive"
        );
    }
    server.join().expect("local HTTP server completed");
}
