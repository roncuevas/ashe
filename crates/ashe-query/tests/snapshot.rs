//! One snapshot answers like the separate queries, from the text it loaded.

use std::fs;
use std::path::{Path, PathBuf};

use ashe_ast::Span;
use ashe_loader::LoadError;
use ashe_modules::ModuleSource;
use ashe_query::{
    Facts, HandleError, QueryError, ReferenceQuery, References, Snapshot, TypeSelection, Types,
    package_references, package_symbols, package_types,
};

const SHAPES: &str = "struct Point { x: Int }

// Stays outside the declaration.
fn shift(point: Point, by: Int) -> Int {
    // Stays inside it: ñ.
    const moved = point.x + by
    return moved
}
";

const FILE: &str = "Sources/Shapes.ashe";

fn package(label: &str, main: bool) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("query-snapshot-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Sources")).expect("sources");
    fs::write(
        root.join("Package.ashe"),
        "package \"Root\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("manifest");
    fs::write(root.join(FILE), SHAPES).expect("source");
    if main {
        fs::write(root.join("Sources/main.ashe"), "fn main() {}\n").expect("main");
    }
    root
}

fn nothing(_: &Path, _: &str) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn ok<T>(result: Result<T, QueryError>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("the query answers"),
    }
}

/// A top-level declaration, a parameter, a local, a field and a position.
fn queries() -> Vec<ReferenceQuery> {
    let at = |text: &str| SHAPES.find(text).expect("in the fixture");
    let mut queries: Vec<_> = [
        "Root.Shapes#struct:Point".to_owned(),
        format!("Root.Shapes#function:shift/parameter:by@{}", at("by: Int")),
        format!("Root.Shapes#function:shift/local:moved@{}", at("moved =")),
        "Root.Shapes#struct:Point.x".to_owned(),
    ]
    .into_iter()
    .map(ReferenceQuery::Symbol)
    .collect();
    queries.push(ReferenceQuery::Position {
        file: FILE.to_owned(),
        offset: at("point.x"),
    });
    queries
}

fn every_type() -> TypeSelection {
    TypeSelection::Within {
        within: None,
        limit: None,
    }
}

fn answers(snapshot: &Snapshot) -> (Vec<References>, Types) {
    let references = queries()
        .iter()
        .map(|query| ok(snapshot.references(query)))
        .collect();
    (references, ok(snapshot.types(FILE, every_type())))
}

#[test]
fn one_snapshot_answers_like_the_separate_queries() {
    for main in [true, false] {
        let root = package(if main { "program" } else { "library" }, main);
        let snapshot = ok(Snapshot::load(&root, &nothing, Facts::ALL));
        assert_eq!(snapshot.symbols(), ok(package_symbols(&root, &nothing)));
        let (references, types) = answers(&snapshot);
        for (query, answer) in queries().iter().zip(references) {
            assert!(!answer.references.is_empty(), "{query:?}");
            assert_eq!(answer, ok(package_references(&root, &nothing, query)));
        }
        assert!(!types.types.is_empty());
        assert_eq!(
            types,
            ok(package_types(&root, &nothing, FILE, every_type()))
        );
    }
}

#[test]
fn top_level_reference_query_keeps_every_use_in_source_order() {
    let root = package("multiple-uses", false);
    fs::write(
        root.join("Sources/Target.ashe"),
        "public fn shared() -> Int { return 1 }\n",
    )
    .expect("target source");
    fs::write(
        root.join("Sources/First.ashe"),
        "import Target\nfn first() -> Int { return shared() }\n",
    )
    .expect("first user");
    fs::write(
        root.join("Sources/Second.ashe"),
        "import Target\nfn second() -> Int { return shared() }\n",
    )
    .expect("second user");

    let snapshot = ok(Snapshot::load(
        &root,
        &nothing,
        Facts {
            references: true,
            ..Facts::default()
        },
    ));
    let answer = ok(snapshot.references(&ReferenceQuery::Symbol(
        "Root.Target#function:shared".to_owned(),
    )));

    assert_eq!(answer.references.len(), 2);
    assert_eq!(
        answer
            .references
            .iter()
            .map(|place| place.file.as_str())
            .collect::<Vec<_>>(),
        ["Sources/First.ashe", "Sources/Second.ashe"]
    );
    assert_eq!(
        snapshot.text("Sources/First.ashe", answer.references[0].range),
        Some("shared")
    );
    assert_eq!(
        snapshot.text("Sources/Second.ashe", answer.references[1].range),
        Some("shared")
    );
}

#[test]
fn missing_top_level_reference_still_reports_unknown_symbol() {
    let root = package("missing-top-level", true);
    let snapshot = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    let id = "Root.Shapes#function:absent";

    assert!(matches!(
        snapshot.references(&ReferenceQuery::Symbol(id.to_owned())),
        Err(QueryError::UnknownSymbol(found)) if found == id
    ));
}

#[test]
fn a_later_edit_does_not_reach_a_loaded_snapshot() {
    let root = package("edited", true);
    let snapshot = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    let before = answers(&snapshot);
    let symbols = snapshot.symbols();

    fs::remove_dir_all(&root).expect("the package goes away");

    assert_eq!(answers(&snapshot), before);
    assert_eq!(snapshot.symbols(), symbols);
    let shift = symbols
        .iter()
        .find(|record| record.id.name == "shift")
        .expect("listed");
    let text = snapshot.text(FILE, shift.range).expect("its own range");
    assert!(text.starts_with("fn shift") && text.ends_with('}'));
    assert!(text.contains("// Stays inside it: ñ."));
    assert!(!text.contains("outside"));
    // The digest every answer carries is the one of this text.
    let digest = snapshot.digest(FILE).expect("loaded");
    assert_eq!(before.1.file, (FILE.to_owned(), digest.clone()));
    assert!(before.0[0].files.contains(&(FILE.to_owned(), digest)));
    assert_eq!(snapshot.text("Sources/Missing.ashe", shift.range), None);
    assert_eq!(snapshot.digest("Sources/Missing.ashe"), None);
}

#[test]
fn a_new_request_reloads_edits_without_a_cross_request_snapshot_cache() {
    let root = package("fresh-request", true);
    let first = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    let first_symbols = first.symbols();
    assert!(first_symbols.iter().any(|symbol| symbol.id.name == "Point"));

    fs::write(root.join(FILE), "struct Fresh { value: Int }\n").expect("replace source");

    let second = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    let second_symbols = second.symbols();
    assert!(
        second_symbols
            .iter()
            .any(|symbol| symbol.id.name == "Fresh")
    );
    assert!(
        !second_symbols
            .iter()
            .any(|symbol| symbol.id.name == "Point")
    );
    assert!(
        first
            .symbols()
            .iter()
            .any(|symbol| symbol.id.name == "Point")
    );
}

#[test]
fn a_package_that_does_not_compile_has_no_snapshot() {
    let root = package("broken", true);
    fs::write(root.join("Sources/main.ashe"), "fn main() { missing() }\n").expect("main");
    assert!(matches!(
        Snapshot::load(&root, &nothing, Facts::default()),
        Err(QueryError::Semantic { .. })
    ));

    fs::write(root.join("Sources/main.ashe"), "fn main() {}\n").expect("repair main");
    let retried = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    assert!(
        retried
            .symbols()
            .iter()
            .any(|symbol| symbol.id.name == "main")
    );
}

/// Asking for what was not recorded is a mistake of the caller, reported as one.
#[test]
fn asking_for_unrecorded_facts_is_an_error_not_a_panic() {
    let root = package("unrecorded", true);
    let load = |facts| ok(Snapshot::load(&root, &nothing, facts));
    let needs = |result: Result<References, QueryError>| match result {
        Err(QueryError::NotRecorded(facts)) => facts,
        _ => panic!("the query is refused"),
    };
    let [top_level, parameter, ..] = &queries()[..] else {
        panic!("the fixture has queries")
    };
    let nothing_recorded = load(Facts::default());
    assert_eq!(
        needs(nothing_recorded.references(top_level)),
        top_level.facts()
    );
    assert!(matches!(
        nothing_recorded.types(FILE, every_type()),
        Err(QueryError::NotRecorded(Facts { types: true, .. }))
    ));
    // A local needs the analyzer's records, not only the resolver's.
    let references_only = load(Facts {
        references: true,
        ..Facts::default()
    });
    assert!(references_only.references(top_level).is_ok());
    assert_eq!(
        needs(references_only.references(parameter)),
        parameter.facts()
    );
}

/// No value a consumer can pass ends the process.
#[test]
fn arbitrary_positions_ids_and_ranges_are_answered() {
    let root = package("arbitrary", true);
    let snapshot = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    let offsets = (0..SHAPES.len() + 3).chain([usize::MAX / 2, usize::MAX]);
    for offset in offsets {
        // `main.ashe` is bundled after `Shapes`, so its offsets are not global ones.
        for file in [FILE, "Sources/main.ashe", "Sources/Missing.ashe", ""] {
            let query = ReferenceQuery::Position {
                file: file.to_owned(),
                offset,
            };
            let _ = snapshot.references(&query);
            let _ = snapshot.types(file, TypeSelection::At(offset));
            let _ = snapshot.types(
                file,
                TypeSelection::Within {
                    within: Some((offset, offset / 2)),
                    limit: Some(offset),
                },
            );
            let _ = snapshot.text(
                file,
                Span {
                    start: offset,
                    end: offset / 2,
                },
            );
            let _ = snapshot.text(
                file,
                Span {
                    start: 0,
                    end: offset,
                },
            );
        }
    }
    for id in [
        "",
        "#",
        "/",
        ".",
        "Root.Shapes#",
        "a#b.c/d:e@f",
        "é#é.é/é@é",
    ] {
        assert!(
            snapshot
                .references(&ReferenceQuery::Symbol(id.to_owned()))
                .is_err()
        );
    }
}

#[test]
fn the_nodes_of_a_file_are_of_the_text_the_snapshot_read() {
    let root = package("nodes", true);
    let snapshot = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    fs::write(root.join(FILE), "fn other() {}\n").expect("edit");

    let file = snapshot.nodes(FILE).expect("a loaded file");
    assert_eq!(file.index().source(), SHAPES);
    let (id, node) = file.index().iter().last().expect("nodes");
    let handle = file.handle(id).expect("a node of this index");
    assert_eq!(file.resolve(&handle), Ok(node));
    let main = snapshot.nodes("Sources/main.ashe").expect("a loaded file");
    assert_eq!(main.resolve(&handle), Err(HandleError::OtherFile));
    assert!(snapshot.nodes("Sources/Missing.ashe").is_none());
}
