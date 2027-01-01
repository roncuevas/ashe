use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ashe_loader::{LoadError, LockPolicy, load_project_sources_with_policy};
use ashe_modules::ModuleSource;
use ashe_package::{
    AccessGrant, AccessPolicy, FileClass, FileOperation, resolve_graph_with_policy,
};
use ashe_query::{Facts, QueryError, ReferenceQuery, Snapshot, TypeSelection};
use ashe_semantics::analyze_recording;

const QUESTIONS: usize = 10;
const TYPE_INDEX_AFTER_QUERIES: usize = 16;

fn main() {
    let sizes = std::env::var("ASHE_QUERY_BENCH_FILES")
        .ok()
        .map(|value| vec![value.parse().expect("file count is an integer")])
        .unwrap_or_else(|| vec![100, 1_000, 10_000]);
    let warmups = env_count("ASHE_QUERY_BENCH_WARMUPS", 3);
    let samples = env_count("ASHE_QUERY_BENCH_SAMPLES", 30);
    let fresh_requests = env_count("ASHE_QUERY_BENCH_FRESH_REQUESTS", 3);
    let phase_samples = env_count("ASHE_QUERY_BENCH_PHASE_SAMPLES", 0);
    let source_padding = env_count("ASHE_QUERY_BENCH_SOURCE_PADDING_BYTES", 0);
    let requested_type_queries = env_count("ASHE_QUERY_BENCH_TYPE_QUERIES", 100);
    let mode = std::env::var("ASHE_QUERY_BENCH_MODE").unwrap_or_else(|_| "restrictive".into());
    let workload = std::env::var("ASHE_QUERY_BENCH_WORKLOAD").unwrap_or_else(|_| "symbols".into());
    let query_count = if matches!(workload.as_str(), "types" | "mixed") {
        requested_type_queries
    } else {
        QUESTIONS
    };
    assert!(query_count > 0, "query count must be positive");
    assert!(matches!(
        workload.as_str(),
        "symbols" | "references" | "missing" | "types" | "mixed"
    ));
    println!(
        "host_os={} arch={} mode={mode} workload={workload} warmups={warmups} samples={samples} questions={query_count} fresh_requests={fresh_requests} phase_samples={phase_samples} source_padding_bytes={source_padding}",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    for files in sizes {
        measure(
            files,
            &mode,
            &workload,
            warmups,
            samples,
            fresh_requests,
            phase_samples,
            source_padding,
            requested_type_queries,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn measure(
    files: usize,
    mode: &str,
    workload: &str,
    warmups: usize,
    samples: usize,
    fresh_request_count: usize,
    phase_samples: usize,
    source_padding: usize,
    requested_type_queries: usize,
) {
    let query_count = if matches!(workload, "types" | "mixed") {
        requested_type_queries.min(files.div_ceil(3))
    } else {
        QUESTIONS.min(files.div_ceil(3))
    };
    let fixture = fixture(files, workload, source_padding);
    let policy = match mode {
        "permissive" => AccessPolicy::permissive(),
        "restrictive" => policy(&fixture.roots),
        _ => panic!("ASHE_QUERY_BENCH_MODE must be permissive or restrictive"),
    };
    let queries = (0..query_count)
        .map(|local| match workload {
            "symbols" => {
                ReferenceQuery::Symbol(format!("Root.file{local:05}#function:symbol0_{local:05}"))
            }
            "references" => {
                ReferenceQuery::Symbol(format!("Root.Shared#function:shared{local:02}"))
            }
            "missing" => {
                ReferenceQuery::Symbol(format!("Root.file00000#function:missing{local:02}"))
            }
            "types" => ReferenceQuery::Symbol(String::new()),
            "mixed" => {
                ReferenceQuery::Symbol(format!("Root.file{local:05}#function:symbol0_{local:05}"))
            }
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();

    for _ in 0..warmups {
        let snapshot = load_workload(&fixture.root, &policy, files, workload);
        answer_one(&snapshot, &queries[0], 0, files, workload);
        let _ = answer_all(&snapshot, &queries, files, workload);
        fresh_requests(
            &fixture.root,
            &policy,
            &queries,
            files,
            fresh_request_count,
            workload,
        );
    }

    let mut load_ms = Vec::with_capacity(samples);
    let mut one_question_ms = Vec::with_capacity(samples);
    let mut one_snapshot_questions_ms = Vec::with_capacity(samples);
    let mut fresh_requests_ms = Vec::with_capacity(samples);
    let mut snapshot_drop_ms = Vec::with_capacity(samples);
    let (mut type_query_prefix_ms, mut type_query_index_init_ms, mut type_query_indexed_ms) =
        (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..samples {
        let started = Instant::now();
        let snapshot = load_workload(&fixture.root, &policy, files, workload);
        load_ms.push(elapsed_ms(started));

        let started = Instant::now();
        answer_one(&snapshot, &queries[0], 0, files, workload);
        one_question_ms.push(elapsed_ms(started));

        let started = Instant::now();
        let query_times = answer_all(&snapshot, &queries, files, workload);
        if workload == "types" {
            for (index, elapsed) in query_times.into_iter().enumerate() {
                match index + 2 {
                    count if count < TYPE_INDEX_AFTER_QUERIES => {
                        type_query_prefix_ms.push(elapsed);
                    }
                    TYPE_INDEX_AFTER_QUERIES => type_query_index_init_ms.push(elapsed),
                    _ => type_query_indexed_ms.push(elapsed),
                }
            }
        }
        one_snapshot_questions_ms.push(elapsed_ms(started));

        let started = Instant::now();
        fresh_requests(
            &fixture.root,
            &policy,
            &queries,
            files,
            fresh_request_count,
            workload,
        );
        fresh_requests_ms.push(elapsed_ms(started));

        let started = Instant::now();
        drop(snapshot);
        snapshot_drop_ms.push(elapsed_ms(started));
    }

    println!(
        "files={files} roots={} questions={} mode={mode} workload={workload}",
        fixture.roots.len(),
        queries.len()
    );
    stats("snapshot_load_ms", &load_ms);
    stats("one_snapshot_one_query_ms", &one_question_ms);
    stats(
        &format!("one_snapshot_{}_queries_ms", queries.len()),
        &one_snapshot_questions_ms,
    );
    if fresh_request_count > 0 {
        stats(
            &format!("fresh_policy_requests_{fresh_request_count}_ms"),
            &fresh_requests_ms,
        );
    }
    stats("snapshot_drop_ms", &snapshot_drop_ms);
    if workload == "types" {
        stats("type_query_prefix_ms", &type_query_prefix_ms);
        stats("type_query_index_init_ms", &type_query_index_init_ms);
        stats("type_query_indexed_ms", &type_query_indexed_ms);
        println!("type_query_prefix_samples_ms={type_query_prefix_ms:?}");
        println!("type_query_index_init_samples_ms={type_query_index_init_ms:?}");
        println!("type_query_indexed_samples_ms={type_query_indexed_ms:?}");
    }
    println!("snapshot_load_samples_ms={load_ms:?}");
    println!("one_question_samples_ms={one_question_ms:?}");
    println!("one_snapshot_questions_samples_ms={one_snapshot_questions_ms:?}");
    if fresh_request_count > 0 {
        println!("fresh_requests_samples_ms={fresh_requests_ms:?}");
    }
    println!("snapshot_drop_samples_ms={snapshot_drop_ms:?}");
    if phase_samples > 0 {
        measure_phases(&fixture.root, &policy, files, workload, phase_samples);
    }
    let _ = fs::remove_dir_all(fixture.base);
}

fn measure_phases(
    root: &Path,
    policy: &AccessPolicy,
    files: usize,
    workload: &str,
    samples: usize,
) {
    let (
        mut graph_ms,
        mut loader_ms,
        mut project_clone_ms,
        mut resolver_ms,
        mut semantic_ms,
        mut snapshot_ms,
    ) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let mut loaded_source_bytes = 0usize;
    for _ in 0..samples {
        let started = Instant::now();
        let graph = resolve_graph_with_policy(root, policy)
            .unwrap_or_else(|_| panic!("graph resolution failed for {files} files"));
        graph_ms.push(elapsed_ms(started));
        drop(graph);

        let started = Instant::now();
        let loaded =
            load_project_sources_with_policy(root, LockPolicy::Ignore, &no_generated, policy)
                .unwrap_or_else(|_| panic!("source loading failed for {files} files"));
        loader_ms.push(elapsed_ms(started));

        loaded_source_bytes = loaded
            .modules()
            .iter()
            .map(|module| module.source.len())
            .sum();
        let started = Instant::now();
        let cloned = loaded.clone();
        project_clone_ms.push(elapsed_ms(started));
        drop(cloned);

        let started = Instant::now();
        let (resolved, _) = loaded
            .resolve_recording()
            .unwrap_or_else(|_| panic!("module resolution failed for {files} files"));
        resolver_ms.push(elapsed_ms(started));

        let started = Instant::now();
        let library = !resolved
            .program
            .functions
            .iter()
            .any(|function| function.name == "main");
        let (analysis, _) = analyze_recording(&resolved.source, &resolved.program, library)
            .unwrap_or_else(|_| panic!("semantic analysis failed for {files} files"));
        semantic_ms.push(elapsed_ms(started));
        drop((analysis, resolved));

        let started = Instant::now();
        let snapshot = load_workload(root, policy, files, workload);
        snapshot_ms.push(elapsed_ms(started));
        drop(snapshot);
    }
    stats("package_graph_resolution_ms", &graph_ms);
    stats("loader_discovery_read_lex_parse_ms", &loader_ms);
    stats("loaded_project_clone_ms", &project_clone_ms);
    stats("module_resolver_ms", &resolver_ms);
    stats("semantic_analysis_recording_ms", &semantic_ms);
    stats("snapshot_end_to_end_ms", &snapshot_ms);
    println!(
        "loaded_project_source_bytes={loaded_source_bytes} cloned_source_payload_bytes={loaded_source_bytes}"
    );
    println!(
        "phase_samples={{graph:{graph_ms:?},loader:{loader_ms:?},project_clone:{project_clone_ms:?},resolver:{resolver_ms:?},semantic:{semantic_ms:?},snapshot:{snapshot_ms:?}}}"
    );
}

fn load_workload(root: &Path, policy: &AccessPolicy, files: usize, workload: &str) -> Snapshot {
    Snapshot::load_with_policy(
        root,
        &no_generated,
        Facts {
            types: matches!(workload, "types" | "mixed"),
            references: workload != "types",
            bindings: false,
        },
        policy,
    )
    .unwrap_or_else(|error| {
        let semantic = match &error {
            QueryError::Semantic { errors, .. } => errors.first().map(ToString::to_string),
            QueryError::Load(load) => Some(match load {
                LoadError::AccessDenied => "AccessDenied".into(),
                LoadError::Package { .. } => "Package".into(),
                LoadError::ModuleIo { .. } => "ModuleIo".into(),
                LoadError::InvalidSourceRoot { .. } => "InvalidSourceRoot".into(),
                LoadError::Source { .. } => "Source".into(),
                LoadError::Frontend { .. } => "Frontend".into(),
                LoadError::ModuleLayout { .. } => "ModuleLayout".into(),
                LoadError::External { .. } => "External".into(),
                LoadError::Resolve { errors, .. } => errors
                    .first()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "Resolve".into()),
            }),
            _ => None,
        };
        panic!("policy-aware load failed for {files} files: {semantic:?}")
    })
}

fn answer_all(
    snapshot: &Snapshot,
    queries: &[ReferenceQuery],
    files: usize,
    workload: &str,
) -> Vec<f64> {
    let mut timings = Vec::with_capacity(queries.len());
    for (local, query) in queries.iter().enumerate() {
        let started = Instant::now();
        answer_one(snapshot, query, local, files, workload);
        timings.push(elapsed_ms(started));
    }
    timings
}

fn answer_one(
    snapshot: &Snapshot,
    query: &ReferenceQuery,
    local: usize,
    files: usize,
    workload: &str,
) {
    if workload == "mixed" {
        match local % 3 {
            0 => {
                let file = format!("Sources/file{local:05}.ashe");
                let answer = snapshot
                    .types(
                        &file,
                        TypeSelection::Within {
                            within: None,
                            limit: None,
                        },
                    )
                    .unwrap_or_else(|_| {
                        panic!("mixed type query {local} failed for {files} files")
                    });
                assert_eq!(answer.file.0, file);
                assert_eq!(answer.types.len(), answer.total);
                assert!(answer.total >= 10);
            }
            1 => {
                let name = format!("shared{:02}", local % QUESTIONS);
                let answer = snapshot
                    .references(&ReferenceQuery::Symbol(format!(
                        "Root.Shared#function:{name}"
                    )))
                    .unwrap_or_else(|_| {
                        panic!("mixed reference query {local} failed for {files} files")
                    });
                let expected_uses = (0..files.div_ceil(3))
                    .filter(|root_local| root_local % QUESTIONS == local % QUESTIONS)
                    .count();
                assert_eq!(answer.target.name, name);
                assert_eq!(answer.definition.file, "Sources/Shared.ashe");
                assert_eq!(answer.references.len(), expected_uses);
            }
            _ => {
                let name = format!("symbol0_{local:05}");
                let file = format!("Sources/file{local:05}.ashe");
                assert!(
                    snapshot
                        .symbols()
                        .iter()
                        .any(|symbol| symbol.id.package == "Root"
                            && symbol.id.name == name
                            && symbol.file == file)
                );
            }
        }
        return;
    }
    if workload == "types" {
        let file = format!("Sources/file{local:05}.ashe");
        let answer = snapshot
            .types(
                &file,
                TypeSelection::Within {
                    within: None,
                    limit: None,
                },
            )
            .unwrap_or_else(|_| panic!("type query {local} failed for {files} files"));
        assert_eq!(answer.file.0, file);
        assert_eq!(answer.types.len(), answer.total);
        assert!(answer.total >= 10);
        return;
    }
    if workload == "missing" {
        let expected = match query {
            ReferenceQuery::Symbol(id) => id,
            ReferenceQuery::Position { .. } => unreachable!(),
        };
        assert!(matches!(
            snapshot.references(query),
            Err(QueryError::UnknownSymbol(id)) if id == *expected
        ));
        return;
    }
    let answer = snapshot
        .references(query)
        .unwrap_or_else(|_| panic!("reference query {local} failed for {files} files"));
    let (name, expected_file, expected_references) = if workload == "references" {
        let root_references = (0..files)
            .filter(|index| index % 3 == 0)
            .filter(|index| (index / 3) % QUESTIONS == local)
            .count();
        (
            format!("shared{local:02}"),
            "Sources/Shared.ashe",
            root_references,
        )
    } else {
        (format!("symbol0_{local:05}"), "Sources/file00000.ashe", 0)
    };
    assert_eq!(
        answer.target.id,
        if workload == "references" {
            format!("Root.Shared#function:{name}")
        } else {
            format!("Root.file{local:05}#function:{name}")
        }
    );
    assert_eq!(answer.target.name, name);
    assert_eq!(
        answer.definition.file,
        if workload == "references" {
            expected_file.to_owned()
        } else {
            format!("Sources/file{local:05}.ashe")
        }
    );
    assert_eq!(answer.references.len(), expected_references);
    assert_eq!(answer.related, None);
    if workload == "symbols" {
        assert_eq!(answer.definition.range.start, 3);
    }
    assert_eq!(
        answer.definition.range.end,
        answer.definition.range.start + name.len()
    );
    assert_eq!(
        snapshot.text(&answer.definition.file, answer.definition.range),
        Some(name.as_str())
    );
    if workload == "references" {
        assert_eq!(answer.files.len(), expected_references + 1);
        for (file, digest) in &answer.files {
            assert_eq!(snapshot.digest(file).as_ref(), Some(digest));
        }
        assert!(
            answer
                .references
                .iter()
                .all(|place| { snapshot.text(&place.file, place.range) == Some(name.as_str()) })
        );
    } else {
        assert_eq!(
            answer.files,
            vec![(
                answer.definition.file.clone(),
                snapshot.digest(&answer.definition.file).unwrap()
            )]
        );
    }
}

fn fresh_requests(
    root: &Path,
    policy: &AccessPolicy,
    queries: &[ReferenceQuery],
    files: usize,
    requests: usize,
    workload: &str,
) {
    for _ in 0..requests {
        let snapshot = load_workload(root, policy, files, workload);
        let _ = answer_all(&snapshot, queries, files, workload);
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

fn fixture(files: usize, workload: &str, source_padding: usize) -> Fixture {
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
        if matches!(workload, "references" | "mixed") {
            let declarations = (0..QUESTIONS)
                .map(|index| format!("public fn shared{index:02}() -> Int {{ return {index} }}\n"))
                .collect::<String>();
            fs::write(root.join("Sources/Shared.ashe"), declarations)
                .expect("write shared declaration module");
        }
    }
    for index in 0..files {
        let package = index % roots.len();
        let local = index / roots.len();
        let name = format!("symbol{package}_{local:05}");
        let mut source = if workload == "references" {
            format!(
                "import Shared\nfn {name}() -> Int {{ return shared{:02}() }}\n",
                local % QUESTIONS
            )
        } else if workload == "mixed" {
            let mut source = format!(
                "import Shared\nfn identity<T>(value: T) -> T {{ return value }}\nfn {name}() -> Int {{\n"
            );
            for value in 0..10 {
                source.push_str(&format!("const value{value} = identity({value})\n"));
            }
            source.push_str(&format!("return shared{:02}()\n}}\n", local % QUESTIONS));
            source
        } else if workload == "types" {
            let mut source = format!(
                "fn identity<T>(value: T) -> T {{ return value }}\nfn {name}() -> Int {{\n"
            );
            for value in 0..10 {
                source.push_str(&format!("const value{value} = identity({value})\n"));
            }
            source.push_str("return value9\n}\n");
            source
        } else {
            format!("fn {name}() -> Int {{ return {index} }}\n")
        };
        if source_padding > 0 {
            source.push_str("// ");
            source.extend(std::iter::repeat_n('x', source_padding));
            source.push('\n');
        }
        fs::write(
            roots[package]
                .join("Sources")
                .join(format!("file{local:05}.ashe")),
            source,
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
    if values.is_empty() {
        println!("{label} samples=0");
        return;
    }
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
