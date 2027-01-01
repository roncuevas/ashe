use std::fs;
use std::hint::black_box;
use std::time::Instant;

use ashe_package::{parse_manifest, resolve_graph};

fn feed(state: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *state = (*state ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
}

fn feed_text(state: &mut u64, value: &str) {
    feed(state, &(value.len() as u64).to_le_bytes());
    feed(state, value.as_bytes());
}

fn manifest_fingerprint(manifest: &ashe_package::Manifest) -> u64 {
    let mut state = 0xcbf29ce484222325;
    feed_text(&mut state, &manifest.name);
    feed_text(&mut state, &manifest.version);
    for dependency in &manifest.dependencies {
        feed_text(&mut state, &dependency.name);
        feed_text(&mut state, &dependency.path);
        feed(&mut state, &(dependency.span.start as u64).to_le_bytes());
        feed(&mut state, &(dependency.span.end as u64).to_le_bytes());
        feed(
            &mut state,
            &(dependency.path_span.start as u64).to_le_bytes(),
        );
        feed(&mut state, &(dependency.path_span.end as u64).to_le_bytes());
    }
    state
}

fn graph_fingerprint(graph: &ashe_package::PackageGraph) -> u64 {
    let mut state = 0xcbf29ce484222325;
    feed_text(&mut state, &graph.root_name);
    for package in &graph.packages {
        feed_text(&mut state, &package.manifest.name);
        feed_text(&mut state, &package.manifest.version);
        feed_text(
            &mut state,
            package.root.to_str().expect("fixture path is UTF-8"),
        );
        for dependency in &package.manifest.dependencies {
            feed_text(&mut state, &dependency.name);
            feed_text(&mut state, &dependency.path);
            feed(&mut state, &(dependency.span.start as u64).to_le_bytes());
            feed(&mut state, &(dependency.span.end as u64).to_le_bytes());
            feed(
                &mut state,
                &(dependency.path_span.start as u64).to_le_bytes(),
            );
            feed(&mut state, &(dependency.path_span.end as u64).to_le_bytes());
        }
    }
    for edge in &graph.edges {
        feed_text(&mut state, &edge.from);
        feed_text(&mut state, &edge.to);
        feed_text(&mut state, &edge.path);
    }
    for (name, dependencies) in &graph.direct_dependencies {
        feed_text(&mut state, name);
        for dependency in dependencies {
            feed_text(&mut state, dependency);
        }
    }
    feed_text(&mut state, &graph.lock_contents);
    state
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("mode");
    let input = args.next().expect("input path");
    let warmups = args.next().expect("warmups").parse::<usize>().unwrap();
    let samples = args.next().expect("samples").parse::<usize>().unwrap();

    match mode.as_str() {
        "manifest" => {
            let source = fs::read_to_string(input).expect("read manifest");
            for _ in 0..warmups {
                black_box(parse_manifest(black_box(&source)).expect("parse manifest"));
            }
            let mut elapsed = Vec::with_capacity(samples);
            for _ in 0..samples {
                let start = Instant::now();
                let manifest = parse_manifest(black_box(&source)).expect("parse manifest");
                elapsed.push(start.elapsed().as_nanos());
                black_box(manifest);
            }
            let manifest =
                parse_manifest(&source).expect("parse manifest for equivalence fingerprint");
            println!(
                "{:016x}|{}",
                manifest_fingerprint(&manifest),
                elapsed
                    .iter()
                    .map(u128::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        "graph" => {
            for _ in 0..warmups {
                black_box(resolve_graph(std::path::Path::new(&input)).expect("resolve graph"));
            }
            let mut resolve = Vec::with_capacity(samples);
            let mut teardown = Vec::with_capacity(samples);
            for _ in 0..samples {
                let start = Instant::now();
                let graph = resolve_graph(std::path::Path::new(&input)).expect("resolve graph");
                resolve.push(start.elapsed().as_nanos());
                let start = Instant::now();
                drop(graph);
                teardown.push(start.elapsed().as_nanos());
            }
            let graph = resolve_graph(std::path::Path::new(&input))
                .expect("resolve graph for equivalence fingerprint");
            println!(
                "{:016x}|{};{}",
                graph_fingerprint(&graph),
                resolve
                    .iter()
                    .map(u128::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                teardown
                    .iter()
                    .map(u128::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        "manifest-output" => {
            let source = fs::read_to_string(input).expect("read manifest");
            println!(
                "{:016x}",
                manifest_fingerprint(&parse_manifest(&source).expect("parse manifest"))
            );
        }
        "graph-output" => {
            println!(
                "{:016x}",
                graph_fingerprint(
                    &resolve_graph(std::path::Path::new(&input)).expect("resolve graph")
                )
            );
        }
        _ => panic!("unknown mode: {mode}"),
    }
}
