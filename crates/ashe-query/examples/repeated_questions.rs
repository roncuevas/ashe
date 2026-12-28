//! Cost of asking one snapshot many times against separate queries.
//! Usage: `cargo run --release -p ashe-query --example repeated_questions -- <package>...`

use std::path::Path;
use std::time::Instant;

use ashe_loader::LoadError;
use ashe_modules::ModuleSource;
use ashe_query::{Facts, ReferenceQuery, Snapshot, TypeSelection, package_references};

fn none(_: &Path, _: &str) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn milliseconds(start: Instant, times: usize) -> f64 {
    start.elapsed().as_secs_f64() * 1e3 / times as f64
}

fn main() {
    for root in std::env::args().skip(1) {
        let root = Path::new(&root);
        let start = Instant::now();
        let Ok(snapshot) = Snapshot::load(root, &none, Facts::ALL) else {
            panic!("the package loads")
        };
        let load = milliseconds(start, 1);
        let symbols = snapshot.symbols();
        let asked = 50.min(symbols.len());
        // Spread over the package.
        let queries: Vec<_> = (0..asked)
            .map(|i| ReferenceQuery::Symbol(symbols[i * symbols.len() / asked].id.canonical()))
            .collect();

        let start = Instant::now();
        for query in &queries {
            assert!(snapshot.references(query).is_ok());
        }
        let references = milliseconds(start, asked);

        let every = TypeSelection::Within {
            within: None,
            limit: None,
        };
        let start = Instant::now();
        for symbol in symbols.iter().take(asked) {
            assert!(snapshot.types(&symbol.file, every).is_ok());
        }
        let types = milliseconds(start, asked);

        let separate = 10.min(asked);
        let start = Instant::now();
        for query in &queries[..separate] {
            assert!(package_references(root, &none, query).is_ok());
        }
        println!(
            "symbols={} load_ms={load:.2} references_ms={references:.2} types_ms={types:.3} separate_references_ms={:.2}",
            symbols.len(),
            milliseconds(start, separate),
        );
    }
}
