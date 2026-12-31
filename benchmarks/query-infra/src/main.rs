use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ashe_loader::LoadError;
use ashe_modules::ModuleSource;
use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};
use ashe_query::{Facts, ReferenceQuery, Snapshot};

const QUESTIONS: usize = 10;

fn main() {
    let sizes = std::env::var("ASHE_QUERY_BENCH_FILES")
        .ok()
        .map(|value| vec![value.parse().expect("file count is an integer")])
        .unwrap_or_else(|| vec![100, 1_000, 10_000]);
    let warmups = env_count("ASHE_QUERY_BENCH_WARMUPS", 3);
    let samples = env_count("ASHE_QUERY_BENCH_SAMPLES", 30);
    let fresh_requests = env_count("ASHE_QUERY_BENCH_FRESH_REQUESTS", 3);
    let mode = std::env::var("ASHE_QUERY_BENCH_MODE").unwrap_or_else(|_| "restrictive".into());
    println!(
        "host_os={} arch={} mode={mode} warmups={warmups} samples={samples} questions={QUESTIONS} fresh_requests={fresh_requests}",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    for files in sizes {
        measure(files, &mode, warmups, samples, fresh_requests);
    }
}

fn measure(files: usize, mode: &str, warmups: usize, samples: usize, fresh_request_count: usize) {
    let fixture = fixture(files);
    let policy = match mode {
        "permissive" => AccessPolicy::permissive(),
        "restrictive" => policy(&fixture.roots),
        _ => panic!("ASHE_QUERY_BENCH_MODE must be permissive or restrictive"),
    };
    let queries = (0..QUESTIONS.min(files.div_ceil(3)))
        .map(|local| {
            ReferenceQuery::Symbol(format!("Root.file{local:05}#function:symbol0_{local:05}"))
        })
        .collect::<Vec<_>>();

    for _ in 0..warmups {
        let snapshot = load(&fixture.root, &policy, files);
        answer_one(&snapshot, &queries[0], 0, files);
        answer_all(&snapshot, &queries, files);
        fresh_requests(&fixture.root, &policy, &queries, files, fresh_request_count);
    }

    let mut load_ms = Vec::with_capacity(samples);
    let mut one_question_ms = Vec::with_capacity(samples);
    let mut one_snapshot_questions_ms = Vec::with_capacity(samples);
    let mut fresh_requests_ms = Vec::with_capacity(samples);
    for _ in 0..samples {
        let started = Instant::now();
        let snapshot = load(&fixture.root, &policy, files);
        load_ms.push(elapsed_ms(started));

        let started = Instant::now();
        answer_one(&snapshot, &queries[0], 0, files);
        one_question_ms.push(elapsed_ms(started));

        let started = Instant::now();
        answer_all(&snapshot, &queries, files);
        one_snapshot_questions_ms.push(elapsed_ms(started));

        let started = Instant::now();
        fresh_requests(&fixture.root, &policy, &queries, files, fresh_request_count);
        fresh_requests_ms.push(elapsed_ms(started));
    }

    println!("files={files} roots={} mode={mode}", fixture.roots.len());
    stats("snapshot_load_ms", &load_ms);
    stats("one_snapshot_one_reference_question_ms", &one_question_ms);
    stats(
        "one_snapshot_10_reference_questions_ms",
        &one_snapshot_questions_ms,
    );
    if fresh_request_count > 0 {
        stats(
            &format!("fresh_policy_requests_{fresh_request_count}_ms"),
            &fresh_requests_ms,
        );
    }
    println!("snapshot_load_samples_ms={load_ms:?}");
    println!("one_question_samples_ms={one_question_ms:?}");
    println!("one_snapshot_questions_samples_ms={one_snapshot_questions_ms:?}");
    if fresh_request_count > 0 {
        println!("fresh_requests_samples_ms={fresh_requests_ms:?}");
    }
    let _ = fs::remove_dir_all(fixture.base);
}

fn load(root: &Path, policy: &AccessPolicy, files: usize) -> Snapshot {
    Snapshot::load_with_policy(
        root,
        &no_generated,
        Facts {
            types: false,
            references: true,
            bindings: false,
        },
        policy,
    )
    .unwrap_or_else(|_| panic!("policy-aware load failed for {files} files"))
}

fn answer_all(snapshot: &Snapshot, queries: &[ReferenceQuery], files: usize) {
    for (local, query) in queries.iter().enumerate() {
        answer_one(snapshot, query, local, files);
    }
}

fn answer_one(snapshot: &Snapshot, query: &ReferenceQuery, local: usize, files: usize) {
    let answer = snapshot
        .references(query)
        .unwrap_or_else(|_| panic!("reference query {local} failed for {files} files"));
    let name = format!("symbol0_{local:05}");
    assert_eq!(
        answer.target.id,
        format!("Root.file{local:05}#function:{name}")
    );
    assert_eq!(answer.target.name, name);
    assert_eq!(
        answer.definition.file,
        format!("Sources/file{local:05}.ashe")
    );
    assert_eq!(answer.references.len(), 0);
    assert_eq!(answer.related, None);
    assert_eq!(answer.definition.range.start, 3);
    assert_eq!(answer.definition.range.end, 3 + name.len());
    assert_eq!(
        snapshot.text(&answer.definition.file, answer.definition.range),
        Some(name.as_str())
    );
    assert_eq!(
        answer.files,
        vec![(
            answer.definition.file.clone(),
            snapshot.digest(&answer.definition.file).unwrap()
        )]
    );
}

fn fresh_requests(
    root: &Path,
    policy: &AccessPolicy,
    queries: &[ReferenceQuery],
    files: usize,
    requests: usize,
) {
    for _ in 0..requests {
        let snapshot = load(root, policy, files);
        answer_all(&snapshot, queries, files);
    }
}

fn env_count(name: &str, default: usize) -> usize {
    std::env::var(name)
        .map(|value| {
            value
                .parse()
                .unwrap_or_else(|_| panic!("{name} is an integer"))
        })
        .unwrap_or(default)
}

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    roots: Vec<PathBuf>,
}

fn fixture(files: usize) -> Fixture {
    let base =
        std::env::temp_dir().join(format!("ashe-query-infra-{}-{files}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let roots = [base.join("root"), base.join("dep1"), base.join("dep2")];
    let manifests = [
        "package \"Root\" { version \"0.1.0\" dependencies { package \"Dep1\" path \"../dep1\" } }\n",
        "package \"Dep1\" { version \"0.1.0\" dependencies { package \"Dep2\" path \"../dep2\" } }\n",
        "package \"Dep2\" { version \"0.1.0\" }\n",
    ];
    for (root, manifest) in roots.iter().zip(manifests) {
        fs::create_dir_all(root.join("Sources")).expect("create source directory");
        fs::write(root.join("Package.ashe"), manifest).expect("write package manifest");
    }
    for index in 0..files {
        let package = index % roots.len();
        let local = index / roots.len();
        let name = format!("symbol{package}_{local:05}");
        fs::write(
            roots[package]
                .join("Sources")
                .join(format!("file{local:05}.ashe")),
            format!("fn {name}() -> Int {{ return {index} }}\n"),
        )
        .expect("write source file");
    }
    let roots: Vec<PathBuf> = roots
        .into_iter()
        .map(|root| root.canonicalize().expect("canonicalize package root"))
        .collect();
    Fixture {
        root: roots[0].clone(),
        roots,
        base,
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
    AccessPolicy::restrictive(roots.iter().cloned(), grants).expect("valid policy roots")
}

fn no_generated(
    _root: &Path,
    _package: &str,
    _policy: &AccessPolicy,
) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1_000.0
}

fn stats(label: &str, values: &[f64]) {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    println!(
        "{label} p50={:.3} p95={:.3}",
        percentile(&sorted, 0.50),
        percentile(&sorted, 0.95)
    );
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * fraction).ceil() as usize]
}
