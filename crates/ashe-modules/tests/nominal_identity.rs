//! Same-spelled nominal types in different packages and modules keep distinct
//! canonical names, which is the nominal part of specialization identity.

use std::collections::BTreeMap;

use ashe_ast::Program;
use ashe_modules::{ModuleId, ModuleSource, resolve_package};

fn module(package: &str, logical_path: &[&str], source: &str) -> ModuleSource {
    ModuleSource {
        id: ModuleId {
            package: package.to_owned(),
            logical_path: logical_path.iter().map(|part| (*part).to_owned()).collect(),
        },
        display_path: format!("{package}/{}", logical_path.join("/")),
        source: source.to_owned(),
        program: parse(source),
        names: None,
    }
}

fn parse(source: &str) -> Program {
    ashe_parser::parse(source).expect("test module should parse")
}

fn struct_names(program: &Program) -> Vec<String> {
    let mut names: Vec<String> = program
        .structs
        .iter()
        .map(|decl| decl.name.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn same_spelled_structs_in_different_packages_get_distinct_canonical_names() {
    let packet = "public struct Packet { value: Int }\n";
    let sources = vec![
        module("Left", &["Packet"], packet),
        module("Right", &["Packet"], packet),
        module("app", &["main"], "import Left.Packet\nfn main() {}\n"),
    ];
    let dependencies = BTreeMap::from([
        (
            "app".to_owned(),
            vec!["Left".to_owned(), "Right".to_owned()],
        ),
        ("Left".to_owned(), Vec::new()),
        ("Right".to_owned(), Vec::new()),
    ]);
    let resolved = resolve_package(sources, &dependencies, "app")
        .expect("independent packages with the same type name should resolve");
    let names = struct_names(&resolved.program);
    assert_eq!(
        names.len(),
        2,
        "both packages keep their declaration: {names:?}"
    );
    assert_ne!(names[0], names[1]);
    assert!(names.iter().any(|name| name.contains("Left")), "{names:?}");
    assert!(names.iter().any(|name| name.contains("Right")), "{names:?}");
}

#[test]
fn same_spelled_structs_in_different_modules_of_one_package_are_distinct() {
    let packet = "public struct Packet { value: Int }\n";
    let sources = vec![
        module("app", &["Left"], packet),
        module("app", &["Right"], packet),
        module("app", &["main"], "fn main() {}\n"),
    ];
    let dependencies = BTreeMap::from([("app".to_owned(), Vec::new())]);
    let resolved = resolve_package(sources, &dependencies, "app")
        .expect("same type name in two modules should resolve");
    let names = struct_names(&resolved.program);
    assert_eq!(names.len(), 2, "{names:?}");
    assert_ne!(names[0], names[1]);
}

#[test]
fn same_spelled_generic_structs_in_different_packages_get_distinct_canonical_names() {
    let box_source = "public struct Box<T> { value: T }\n";
    let sources = vec![
        module("Left", &["Boxes"], box_source),
        module("Right", &["Boxes"], box_source),
        module("app", &["main"], "import Left.Boxes\nfn main() {}\n"),
    ];
    let dependencies = BTreeMap::from([
        (
            "app".to_owned(),
            vec!["Left".to_owned(), "Right".to_owned()],
        ),
        ("Left".to_owned(), Vec::new()),
        ("Right".to_owned(), Vec::new()),
    ]);
    let resolved = resolve_package(sources, &dependencies, "app")
        .expect("independent generic declarations with one name should resolve");
    let names = struct_names(&resolved.program);
    assert_eq!(
        names.len(),
        2,
        "both generic declarations are kept: {names:?}"
    );
    assert_ne!(names[0], names[1]);
    assert!(names.iter().any(|name| name.contains("Left")), "{names:?}");
    assert!(names.iter().any(|name| name.contains("Right")), "{names:?}");
}
