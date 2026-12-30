use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ashe_loader::{LoadError, PolicyGeneratedModules};
use ashe_modules::ModuleSource;
use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};
use ashe_query::{Facts, Snapshot};

const SIZES: [usize; 3] = [100, 1_000, 10_000];
const WARMUPS: usize = 3;
const SAMPLES: usize = 20;
const CONSECUTIVE_REQUESTS: usize = 3;
const CONSECUTIVE_SAMPLES: usize = 10;

fn main() {
    println!(
        "os={} arch={} warmups={} paired_samples={} toolchain=record externally",
        std::env::consts::OS,
        std::env::consts::ARCH,
        WARMUPS,
        SAMPLES
    );
    for files in SIZES {
        measure(files);
    }
}

fn measure(files: usize) {
    let fixture = fixture(files);
    let policy = policy(&fixture.roots);
    let generated: PolicyGeneratedModules<'_> = &no_generated;
    for _ in 0..WARMUPS {
        let _ = Snapshot::load(&fixture.root, &no_generated_legacy, Facts::ALL)
            .unwrap_or_else(|_| panic!("permissive warmup failed for {files} files"));
        let _ = Snapshot::load_with_policy(&fixture.root, generated, Facts::ALL, &policy)
            .unwrap_or_else(|_| panic!("restrictive warmup failed for {files} files"));
    }

    let mut permissive = Vec::with_capacity(SAMPLES);
    let mut restrictive = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let permissive_snapshot = Snapshot::load(&fixture.root, &no_generated_legacy, Facts::ALL)
            .unwrap_or_else(|_| panic!("permissive request failed for {files} files"));
        permissive.push(started.elapsed());

        let started = Instant::now();
        let restrictive_snapshot =
            Snapshot::load_with_policy(&fixture.root, generated, Facts::ALL, &policy)
                .unwrap_or_else(|_| panic!("restrictive request failed for {files} files"));
        restrictive.push(started.elapsed());
        assert_eq!(
            signature(permissive_snapshot.symbols()),
            signature(restrictive_snapshot.symbols()),
            "policy changes the result for {files} files"
        );
    }

    println!("files={files}");
    stats("permissive_request_ms", &permissive);
    stats("restrictive_request_ms", &restrictive);
    println!("paired_samples_ms={:?}", pairs(&permissive, &restrictive));

    measure_consecutive(&fixture, &policy, files);
    let _ = fs::remove_dir_all(fixture.base);
}

fn measure_consecutive(fixture: &Fixture, server_policy: &AccessPolicy, files: usize) {
    let request_roots = fixture.roots.clone();
    let mut composition = Vec::with_capacity(CONSECUTIVE_SAMPLES);
    let mut fresh_requests = Vec::with_capacity(CONSECUTIVE_SAMPLES);
    let mut one_snapshot = Vec::with_capacity(CONSECUTIVE_SAMPLES);

    for _ in 0..WARMUPS {
        for _ in 0..CONSECUTIVE_REQUESTS {
            let request = server_policy
                .restricted_to_roots(request_roots.clone())
                .expect("canonical request roots");
            let _ = Snapshot::load_with_policy(&fixture.root, &no_generated, Facts::ALL, &request)
                .unwrap_or_else(|_| panic!("consecutive request warmup failed"));
        }
        let request = server_policy
            .restricted_to_roots(request_roots.clone())
            .expect("canonical request roots");
        let _ = Snapshot::load_with_policy(&fixture.root, &no_generated, Facts::ALL, &request)
            .unwrap_or_else(|_| panic!("snapshot reuse warmup failed"));
    }

    for _ in 0..CONSECUTIVE_SAMPLES {
        let started = Instant::now();
        let _ = server_policy
            .restricted_to_roots(request_roots.clone())
            .expect("canonical request roots");
        composition.push(started.elapsed());

        let started = Instant::now();
        let answers = (0..CONSECUTIVE_REQUESTS)
            .map(|_| {
                let request = server_policy
                    .restricted_to_roots(request_roots.clone())
                    .expect("canonical request roots");
                let snapshot =
                    Snapshot::load_with_policy(&fixture.root, &no_generated, Facts::ALL, &request)
                        .unwrap_or_else(|_| panic!("fresh request failed"));
                signature(snapshot.symbols())
            })
            .collect::<Vec<_>>();
        fresh_requests.push(started.elapsed());

        let started = Instant::now();
        let request = server_policy
            .restricted_to_roots(request_roots.clone())
            .expect("canonical request roots");
        let snapshot =
            Snapshot::load_with_policy(&fixture.root, &no_generated, Facts::ALL, &request)
                .unwrap_or_else(|_| panic!("one request snapshot failed"));
        let reused_answers = (0..CONSECUTIVE_REQUESTS)
            .map(|_| signature(snapshot.symbols()))
            .collect::<Vec<_>>();
        one_snapshot.push(started.elapsed());

        assert!(answers.windows(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(answers, reused_answers, "same request answers differ");
    }

    println!(
        "files={} consecutive_requests={} paired_samples={}",
        files, CONSECUTIVE_REQUESTS, CONSECUTIVE_SAMPLES
    );
    stats("request_scope_composition_ms", &composition);
    stats("fresh_policy_requests_ms", &fresh_requests);
    stats("one_policy_snapshot_questions_ms", &one_snapshot);
    println!(
        "consecutive_samples_ms={:?}",
        pairs(&fresh_requests, &one_snapshot)
    );
}

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    roots: Vec<PathBuf>,
}

fn fixture(files: usize) -> Fixture {
    let base = std::env::temp_dir().join(format!(
        "ashe-u5-query-policy-{}-{files}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let roots = [base.join("root"), base.join("dep1"), base.join("dep2")];
    let manifests = [
        "package \"Root\" { version \"0.1.0\" dependencies { package \"Dep1\" path \"../dep1\" } }\n",
        "package \"Dep1\" { version \"0.1.0\" dependencies { package \"Dep2\" path \"../dep2\" } }\n",
        "package \"Dep2\" { version \"0.1.0\" }\n",
    ];
    for (root, manifest) in roots.iter().zip(manifests) {
        fs::create_dir_all(root.join("Sources")).expect("sources directory");
        fs::write(root.join("Package.ashe"), manifest).expect("manifest");
    }
    for index in 0..files {
        let package = index % roots.len();
        let local_index = index / roots.len();
        fs::write(
            roots[package]
                .join("Sources")
                .join(format!("file{local_index:05}.ashe")),
            format!("fn symbol{package}_{local_index:05}() -> Int {{ return {index} }}\n"),
        )
        .expect("source file");
    }
    let roots = roots
        .into_iter()
        .map(|root| root.canonicalize().expect("canonical package root"))
        .collect::<Vec<_>>();
    Fixture {
        base,
        root: roots[0].clone(),
        roots,
    }
}

fn policy(roots: &[PathBuf]) -> AccessPolicy {
    let operations = [
        FileOperation::ReadContent,
        FileOperation::EnumerateDirectory,
        FileOperation::QueryMetadata,
        FileOperation::ResolveSymlink,
        FileOperation::CheckExistence,
        FileOperation::DiscoverEntry,
    ];
    let grants = [FileClass::Manifest, FileClass::Source]
        .into_iter()
        .flat_map(|class| operations.map(move |operation| AccessGrant::new(class, operation)));
    AccessPolicy::restrictive(roots.iter().cloned(), grants).expect("valid policy")
}

fn no_generated(
    _root: &Path,
    _package: &str,
    _policy: &AccessPolicy,
) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn no_generated_legacy(_root: &Path, _package: &str) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn signature(records: Vec<ashe_query::SymbolRecord>) -> Vec<(String, String)> {
    records
        .into_iter()
        .map(|record| (record.id.canonical(), record.file))
        .collect()
}

fn stats(label: &str, values: &[Duration]) {
    let mut millis = values
        .iter()
        .map(Duration::as_secs_f64)
        .map(|seconds| seconds * 1_000.0)
        .collect::<Vec<_>>();
    millis.sort_by(f64::total_cmp);
    let p50 = millis[((millis.len() - 1) as f64 * 0.50).ceil() as usize];
    let p95 = millis[((millis.len() - 1) as f64 * 0.95).ceil() as usize];
    println!("{label} p50={p50:.3} p95={p95:.3}");
}

fn pairs(left: &[Duration], right: &[Duration]) -> Vec<(f64, f64)> {
    left.iter()
        .zip(right)
        .map(|(left, right)| (left.as_secs_f64() * 1_000.0, right.as_secs_f64() * 1_000.0))
        .collect()
}
