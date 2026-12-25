use super::common;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct LocalTlsServer {
    child: Child,
    port: u16,
}

pub(super) struct LocalTlsFixtures {
    directory: PathBuf,
    pub(super) trusted_ca: PathBuf,
    pub(super) loopback_cert: PathBuf,
    pub(super) loopback_key: PathBuf,
    pub(super) untrusted_cert: PathBuf,
    pub(super) untrusted_key: PathBuf,
    pub(super) wrong_host_cert: PathBuf,
    pub(super) wrong_host_key: PathBuf,
    pub(super) expired_cert: PathBuf,
    pub(super) expired_key: PathBuf,
}

impl Drop for LocalTlsFixtures {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

pub(super) fn generate_tls_fixtures() -> LocalTlsFixtures {
    let id = common::NEXT_FILE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let directory =
        std::env::temp_dir().join(format!("ashe-io3-http-tls-{}-{id}", std::process::id()));
    std::fs::create_dir(&directory).expect("create temporary TLS fixture directory");
    let (trusted_ca, trusted_key) = create_test_ca(&directory, "trusted");
    let (untrusted_ca, untrusted_key) = create_test_ca(&directory, "untrusted");
    let (loopback_cert, loopback_key) = create_test_leaf(
        &directory,
        "localhost",
        "IP:127.0.0.1",
        &trusted_ca,
        &trusted_key,
    );
    let (untrusted_cert, untrusted_key) = create_test_leaf(
        &directory,
        "untrusted-leaf",
        "IP:127.0.0.1",
        &untrusted_ca,
        &untrusted_key,
    );
    let (wrong_host_cert, wrong_host_key) = create_test_leaf(
        &directory,
        "wrong-host",
        "DNS:localhost",
        &trusted_ca,
        &trusted_key,
    );
    let (expired_cert, expired_key) =
        create_expired_test_leaf(&directory, &trusted_ca, &trusted_key, "IP:127.0.0.1");
    LocalTlsFixtures {
        directory,
        trusted_ca,
        loopback_cert,
        loopback_key,
        untrusted_cert,
        untrusted_key,
        wrong_host_cert,
        wrong_host_key,
        expired_cert,
        expired_key,
    }
}

fn create_test_ca(directory: &Path, name: &str) -> (PathBuf, PathBuf) {
    let certificate = directory.join(format!("{name}-ca.pem"));
    let key = directory.join(format!("{name}-ca.key"));
    let mut command = Command::new("openssl");
    command
        .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout"])
        .arg(&key)
        .arg("-out")
        .arg(&certificate)
        .args(["-days", "2", "-subj", &format!("/CN=Ashe {name} test CA")]);
    run_openssl(command, "generate local test CA");
    (certificate, key)
}

fn create_test_leaf(
    directory: &Path,
    name: &str,
    subject_alt_name: &str,
    ca_certificate: &Path,
    ca_key: &Path,
) -> (PathBuf, PathBuf) {
    let (certificate, key, request) = create_test_request(directory, name);
    let extensions = write_test_server_extensions(directory, name, subject_alt_name);
    let mut command = Command::new("openssl");
    command
        .args(["x509", "-req", "-in"])
        .arg(request)
        .arg("-CA")
        .arg(ca_certificate)
        .arg("-CAkey")
        .arg(ca_key)
        .args(["-CAcreateserial", "-out"])
        .arg(&certificate)
        .args([
            "-days",
            "2",
            "-sha256",
            "-extensions",
            "server_ext",
            "-extfile",
        ])
        .arg(extensions);
    run_openssl(command, "sign local TLS test certificate");
    (certificate, key)
}

fn create_expired_test_leaf(
    directory: &Path,
    ca_certificate: &Path,
    ca_key: &Path,
    subject_alt_name: &str,
) -> (PathBuf, PathBuf) {
    let (certificate, key, request) = create_test_request(directory, "expired");
    let extensions = write_test_server_extensions(directory, "expired", subject_alt_name);
    let database = directory.join("expired-index.txt");
    let serial = directory.join("expired-serial");
    let new_certs = directory.join("newcerts");
    std::fs::create_dir(&new_certs).expect("create OpenSSL test CA database directory");
    std::fs::write(&database, "").expect("create OpenSSL test CA database");
    std::fs::write(&serial, "1000\n").expect("create OpenSSL test CA serial");
    let config = directory.join("expired-ca.cnf");
    std::fs::write(
        &config,
        format!(
            "[ ca ]\ndefault_ca = CA_default\n[ CA_default ]\ndir = {}\ndatabase = {}\nnew_certs_dir = {}\ncertificate = {}\nprivate_key = {}\nserial = {}\ndefault_md = sha256\npolicy = policy_any\nunique_subject = no\n[ policy_any ]\ncommonName = supplied\n",
            directory.display(),
            database.display(),
            new_certs.display(),
            ca_certificate.display(),
            ca_key.display(),
            serial.display(),
        ),
    )
    .expect("write temporary OpenSSL CA config");
    let mut command = Command::new("openssl");
    command
        .args(["ca", "-config"])
        .arg(config)
        .args(["-batch", "-notext", "-in"])
        .arg(request)
        .arg("-out")
        .arg(&certificate)
        .args([
            "-startdate",
            "20000101000000Z",
            "-enddate",
            "20000102000000Z",
            "-extensions",
            "server_ext",
            "-extfile",
        ])
        .arg(extensions);
    run_openssl(command, "generate expired local TLS test certificate");
    (certificate, key)
}

fn create_test_request(directory: &Path, name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let certificate = directory.join(format!("{name}.pem"));
    let key = directory.join(format!("{name}.key"));
    let request = directory.join(format!("{name}.csr"));
    let mut command = Command::new("openssl");
    command
        .args(["req", "-newkey", "rsa:2048", "-nodes", "-keyout"])
        .arg(&key)
        .arg("-out")
        .arg(&request)
        .args(["-subj", "/CN=localhost"]);
    run_openssl(command, "generate local TLS test key");
    (certificate, key, request)
}

fn write_test_server_extensions(directory: &Path, name: &str, subject_alt_name: &str) -> PathBuf {
    let extensions = directory.join(format!("{name}-extensions.cnf"));
    std::fs::write(
        &extensions,
        format!("[server_ext]\nbasicConstraints=CA:FALSE\nkeyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName={subject_alt_name}\n"),
    )
    .expect("write local TLS test certificate extensions");
    extensions
}

fn run_openssl(mut command: Command, purpose: &str) {
    let output = command.output().expect("run OpenSSL for local TLS tests");
    assert!(
        output.status.success(),
        "could not {purpose}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

impl LocalTlsServer {
    pub(super) fn port(&self) -> u16 {
        self.port
    }

    pub(super) fn stop(&mut self) {
        if self
            .child
            .try_wait()
            .expect("poll local TLS server")
            .is_none()
        {
            self.child.kill().expect("stop local TLS server");
        }
        let _ = self.child.wait();
    }
}

impl Drop for LocalTlsServer {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(super) fn local_tls_server(certificate: &Path, key: &Path) -> LocalTlsServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("reserve local TLS address");
    let port = listener
        .local_addr()
        .expect("read reserved TLS address")
        .port();
    drop(listener);
    let mut child = Command::new("openssl")
        .args([
            "s_server",
            "-quiet",
            "-www",
            "-accept",
            &format!("127.0.0.1:{port}"),
        ])
        .arg("-cert")
        .arg(certificate)
        .arg("-key")
        .arg(key)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start local OpenSSL TLS server");
    let address = format!("127.0.0.1:{port}");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().expect("check local TLS server startup") {
            panic!("local OpenSSL TLS server exited during startup: {status}");
        }
        if let Ok(stream) = TcpStream::connect(&address) {
            drop(stream);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "local OpenSSL TLS server did not listen"
        );
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(10));
    LocalTlsServer { child, port }
}
