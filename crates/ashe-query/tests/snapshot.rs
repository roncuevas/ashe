//! One snapshot answers like the separate queries, from the text it loaded.

use std::fs;
use std::path::{Path, PathBuf};

use ashe_loader::LoadError;
use ashe_modules::ModuleSource;
use ashe_query::{
    Facts, QueryError, ReferenceQuery, References, Snapshot, TypeSelection, Types,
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
fn a_later_edit_does_not_reach_a_loaded_snapshot() {
    let root = package("edited", true);
    let snapshot = ok(Snapshot::load(&root, &nothing, Facts::ALL));
    let before = answers(&snapshot);
    let symbols = snapshot.symbols().to_vec();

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
fn a_package_that_does_not_compile_has_no_snapshot() {
    let root = package("broken", true);
    fs::write(root.join("Sources/main.ashe"), "fn main() { missing() }\n").expect("main");
    assert!(matches!(
        Snapshot::load(&root, &nothing, Facts::default()),
        Err(QueryError::Semantic { .. })
    ));
}

#[test]
#[should_panic(expected = "did not record")]
fn asking_for_unrecorded_references_is_refused() {
    let root = package("unrecorded", true);
    let snapshot = ok(Snapshot::load(
        &root,
        &nothing,
        Facts {
            references: true,
            ..Facts::default()
        },
    ));
    // A local needs the analyzer's records.
    let _ = snapshot.references(&queries()[2]);
}
