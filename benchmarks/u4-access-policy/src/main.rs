use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ashe_loader::{
    GeneratedModules, LockPolicy, PolicyGeneratedModules, load_project_sources,
    load_project_sources_with_policy,
};
use ashe_modules::ModuleSource;
use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};
use ashe_query::{Facts, Snapshot, package_symbols};

const FILES: usize = 100;
const SAMPLES: usize = 30;
const WARMUPS: usize = 5;
const QUESTIONS: usize = 10;

fn main() {
    let root = fixture();
    let policy = policy(&root);
    let permissive_generated: GeneratedModules<'_> = &|_, _| Ok(Vec::new());
    let restrictive_generated: PolicyGeneratedModules<'_> = &|_, _, _| Ok(Vec::new());

    let mut permissive_loads = Vec::with_capacity(SAMPLES);
    let mut restrictive_loads = Vec::with_capacity(SAMPLES);
    for _ in 0..WARMUPS {
        load_project_sources(&root, LockPolicy::Ignore, permissive_generated)
            .unwrap_or_else(|_| panic!("permissive warmup failed"));
        load_project_sources_with_policy(&root, LockPolicy::Ignore, restrictive_generated, &policy)
            .unwrap_or_else(|_| panic!("restrictive warmup failed"));
    }
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let permissive = load_project_sources(&root, LockPolicy::Ignore, permissive_generated)
            .unwrap_or_else(|_| panic!("permissive load failed"));
        permissive_loads.push(started.elapsed());

        let started = Instant::now();
        let restrictive = load_project_sources_with_policy(
            &root,
            LockPolicy::Ignore,
            restrictive_generated,
            &policy,
        )
        .unwrap_or_else(|_| panic!("restrictive load failed"));
        restrictive_loads.push(started.elapsed());
        assert_eq!(
            modules_signature(permissive.modules()),
            modules_signature(restrictive.modules())
        );
    }

    let mut snapshot_reuse = Vec::with_capacity(SAMPLES);
    let mut fresh_loads = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let snapshot = Snapshot::load(&root, permissive_generated, Facts::default())
            .unwrap_or_else(|_| panic!("snapshot load failed"));
        let expected = package_symbols(&root, permissive_generated)
            .unwrap_or_else(|_| panic!("fresh symbol query failed"));
        assert_eq!(snapshot.symbols(), expected);

        let started = Instant::now();
        for _ in 0..QUESTIONS {
            std::hint::black_box(snapshot.symbols());
        }
        snapshot_reuse.push(started.elapsed());

        let started = Instant::now();
        for _ in 0..QUESTIONS {
            std::hint::black_box(
                package_symbols(&root, permissive_generated)
                    .unwrap_or_else(|_| panic!("fresh symbol query failed")),
            );
        }
        fresh_loads.push(started.elapsed());
    }

    println!(
        "host={} arch={} files={} warmups={} samples={} questions_per_batch={}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        FILES,
        WARMUPS,
        SAMPLES,
        QUESTIONS
    );
    print_stats("loader_permissive_ms", &permissive_loads);
    print_stats("loader_restrictive_allow_ms", &restrictive_loads);
    print_paired_samples(
        "loader_paired_samples_ms",
        &permissive_loads,
        &restrictive_loads,
    );
    print_stats("snapshot_reuse_10_symbols_ms", &snapshot_reuse);
    print_stats("fresh_package_symbols_10_calls_ms", &fresh_loads);
    print_paired_samples("query_paired_samples_ms", &snapshot_reuse, &fresh_loads);

    let _ = fs::remove_dir_all(root);
}

fn fixture() -> PathBuf {
    let root = std::env::temp_dir().join(format!("ashe-u4-perf-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Sources")).expect("create Sources");
    fs::write(
        root.join("Package.ashe"),
        "package \"Perf\" { version \"0.1.0\" }\n",
    )
    .expect("write manifest");
    for index in 0..FILES {
        fs::write(
            root.join("Sources").join(format!("file{index:03}.ashe")),
            format!("fn symbol{index:03}() -> Int {{ return {index} }}\n"),
        )
        .expect("write source");
    }
    root.canonicalize().expect("canonical fixture")
}

fn policy(root: &Path) -> AccessPolicy {
    let operations = [
        FileOperation::ReadContent,
        FileOperation::EnumerateDirectory,
        FileOperation::QueryMetadata,
        FileOperation::ResolveSymlink,
        FileOperation::CheckExistence,
        FileOperation::DiscoverEntry,
    ];
    let grants = [
        FileClass::Manifest,
        FileClass::Source,
        FileClass::Metadata,
        FileClass::GeneratedModule,
        FileClass::ExternalInput,
    ]
    .into_iter()
    .flat_map(|class| operations.map(move |operation| AccessGrant::new(class, operation)));
    AccessPolicy::restrictive([root.to_path_buf()], grants).expect("valid restrictive policy")
}

fn modules_signature(modules: &[ModuleSource]) -> Vec<(String, Vec<String>, String)> {
    modules
        .iter()
        .map(|module| {
            (
                module.display_path.clone(),
                module.id.logical_path.clone(),
                module.source.clone(),
            )
        })
        .collect()
}

fn print_stats(label: &str, samples: &[Duration]) {
    let mut millis = samples
        .iter()
        .map(Duration::as_secs_f64)
        .map(|seconds| seconds * 1_000.0)
        .collect::<Vec<_>>();
    millis.sort_by(f64::total_cmp);
    let p50 = millis[percentile_index(millis.len(), 0.50)];
    let p95 = millis[percentile_index(millis.len(), 0.95)];
    println!("{label} p50={p50:.3} p95={p95:.3}");
}

fn print_paired_samples(label: &str, left: &[Duration], right: &[Duration]) {
    assert_eq!(left.len(), right.len());
    let pairs = left
        .iter()
        .zip(right)
        .map(|(left, right)| (left.as_secs_f64() * 1_000.0, right.as_secs_f64() * 1_000.0))
        .collect::<Vec<_>>();
    println!("{label}={pairs:?}");
}

fn percentile_index(len: usize, percentile: f64) -> usize {
    ((len - 1) as f64 * percentile).ceil() as usize
}
