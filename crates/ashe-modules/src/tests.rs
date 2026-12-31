use std::collections::BTreeMap;

use ashe_ast::{ExpressionKind, Statement, TypeNameKind, Visibility};
use ashe_parser::parse;

use crate::{ModuleErrorKind, ModuleId, ModuleSource, resolve};

fn module(package: &str, path: &[&str], display_path: &str, source: &str) -> ModuleSource {
    ModuleSource {
        id: ModuleId {
            package: package.to_owned(),
            logical_path: path.iter().map(|part| (*part).to_owned()).collect(),
        },
        display_path: display_path.to_owned(),
        source: source.to_owned(),
        program: parse(source).expect("module fixture should parse"),
        names: None,
    }
}

#[test]
fn resolves_public_imports_and_assigns_stable_symbols() {
    let modules = vec![
        module(
            "Demo",
            &["main"],
            "Sources/main.ashe",
            "import Geometry.Point\nfn main() { print(twice(21)) }",
        ),
        module(
            "Demo",
            &["Geometry", "Point"],
            "Sources/Geometry/Point.ashe",
            "public fn twice(value: Int) -> Int { return value * 2 }",
        ),
    ];
    let resolved = resolve(modules.clone(), &BTreeMap::new())
        .expect("a public function can be imported from another module");
    let reversed = resolve(modules.into_iter().rev().collect(), &BTreeMap::new())
        .expect("module input order does not affect resolution");
    assert_eq!(resolved, reversed);

    let twice = "__ashe.Demo.Geometry.Point.fn.twice";
    assert!(
        resolved
            .program
            .functions
            .iter()
            .any(|function| function.name == twice)
    );
    let main = resolved
        .program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("entry point keeps the native name");
    let Statement::Expression(print_call) = &main.body.statements[0] else {
        panic!("expected a call expression");
    };
    let ExpressionKind::Call { callee, arguments } = &print_call.kind else {
        panic!("expected a direct function call");
    };
    assert!(matches!(&callee.kind, ExpressionKind::Identifier(name) if name == "print"));
    let ExpressionKind::Call { callee, .. } = &arguments[0].kind else {
        panic!("expected nested imported call");
    };
    assert!(matches!(&callee.kind, ExpressionKind::Identifier(name) if name == twice));
    assert!(resolved.source.contains("public fn twice"));
    assert_eq!(
        resolved.files[0].display_path,
        "Sources/Geometry/Point.ashe"
    );
}

#[test]
fn reports_inaccessible_private_symbols_at_the_use_site() {
    let errors = resolve(
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import Geometry\nfn main() { hidden() }",
            ),
            module(
                "Demo",
                &["Geometry"],
                "Sources/Geometry.ashe",
                "private fn hidden() {}",
            ),
        ],
        &BTreeMap::new(),
    )
    .expect_err("private functions must not cross module boundaries");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        ModuleErrorKind::InaccessibleSymbol {
            name,
            namespace: "function",
            visibility: Visibility::Private
        } if name == "hidden"
    )));
}

#[test]
fn public_interfaces_cannot_expose_private_types_but_can_use_generic_parameters() {
    let errors = resolve(
        vec![module(
            "Demo",
            &["Api"],
            "Sources/Api.ashe",
            "private struct Secret { value: Int }\npublic fn reveal() -> Secret { return Secret(value: 1) }\npublic fn identity<T>(value: T) -> T { return value }",
        )],
        &BTreeMap::new(),
    )
    .expect_err("a public signature cannot expose a private type");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        ModuleErrorKind::PrivateTypeInPublicInterface { ref item, ref type_name }
            if item == "reveal" && type_name == "Secret"
    )));
}

#[test]
fn diagnoses_ambiguous_names_from_multiple_imports() {
    let errors = resolve(
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import A\nimport B\nfn main() { answer() }",
            ),
            module("Demo", &["A"], "Sources/A.ashe", "public fn answer() {}"),
            module("Demo", &["B"], "Sources/B.ashe", "public fn answer() {}"),
        ],
        &BTreeMap::new(),
    )
    .expect_err("two imported functions with one name are ambiguous");
    assert!(errors.iter().any(|error| matches!(
        &error.kind,
        ModuleErrorKind::AmbiguousImport { name, namespace: "function" }
            if name == "answer"
    )));
}

#[test]
fn diagnoses_local_declarations_that_shadow_imported_exports() {
    let errors = resolve(
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import A\nfn answer() {}\nfn main() {}",
            ),
            module("Demo", &["A"], "Sources/A.ashe", "public fn answer() {}"),
        ],
        &BTreeMap::new(),
    )
    .expect_err("local declarations do not shadow imported names");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, ModuleErrorKind::AmbiguousImport { .. }))
    );
}

#[test]
fn rejects_module_path_identities_that_only_differ_by_case() {
    let errors = resolve(
        vec![
            module(
                "Demo",
                &["Geometry"],
                "Sources/Geometry.ashe",
                "public fn f() {}",
            ),
            module(
                "Demo",
                &["geometry"],
                "Sources/geometry.ashe",
                "public fn g() {}",
            ),
        ],
        &BTreeMap::new(),
    )
    .expect_err("module identities must be portable across filesystem case rules");
    assert!(errors.iter().any(|error| matches!(
        error.kind,
        ModuleErrorKind::CaseInsensitiveModuleCollision { .. }
    )));
}

#[test]
fn rejects_reserved_words_as_module_path_components() {
    let errors = resolve(
        vec![module(
            "Demo",
            &["if"],
            "Sources/if.ashe",
            "public fn f() {}",
        )],
        &BTreeMap::new(),
    )
    .expect_err("module components must also be usable in import syntax");
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, ModuleErrorKind::InvalidModuleIdentity(_)))
    );
}

#[test]
fn rejects_module_cycles_and_duplicate_imports() {
    let cycle = resolve(
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import A\nfn main() {}",
            ),
            module(
                "Demo",
                &["A"],
                "Sources/A.ashe",
                "import main\npublic fn f() {}",
            ),
        ],
        &BTreeMap::new(),
    )
    .expect_err("cyclic module imports are rejected");
    assert!(
        cycle
            .iter()
            .any(|error| matches!(error.kind, ModuleErrorKind::ImportCycle(_)))
    );

    let duplicate = resolve(
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import A\nimport A\nfn main() {}",
            ),
            module("Demo", &["A"], "Sources/A.ashe", "public fn f() {}"),
        ],
        &BTreeMap::new(),
    )
    .expect_err("duplicate import declarations are diagnosed");
    assert!(
        duplicate
            .iter()
            .any(|error| matches!(error.kind, ModuleErrorKind::DuplicateImport(_)))
    );
}

#[test]
fn package_visibility_is_available_inside_the_package_but_not_dependencies() {
    let same_package = resolve(
        vec![
            module(
                "App",
                &["main"],
                "Sources/main.ashe",
                "import Support\nfn main() { helper() }",
            ),
            module(
                "App",
                &["Support"],
                "Sources/Support.ashe",
                "package fn helper() {}",
            ),
        ],
        &BTreeMap::new(),
    )
    .expect("package declarations are visible to imported sibling modules");
    assert!(
        same_package
            .program
            .functions
            .iter()
            .any(|function| function.name == "__ashe.App.Support.fn.helper")
    );

    let dependencies = BTreeMap::from([("App".to_owned(), vec!["Library".to_owned()])]);
    let external = resolve(
        vec![
            module(
                "App",
                &["main"],
                "Sources/main.ashe",
                "import Library.Support\nfn main() { helper() }",
            ),
            module(
                "Library",
                &["Support"],
                "Sources/Support.ashe",
                "package fn helper() {}",
            ),
        ],
        &dependencies,
    )
    .expect_err("package visibility does not cross package boundaries");
    assert!(external.iter().any(|error| matches!(
        &error.kind,
        ModuleErrorKind::InaccessibleSymbol { name, visibility: Visibility::Package, .. }
            if name == "helper"
    )));
}

#[test]
fn generic_parameters_are_not_confused_with_imported_types() {
    let resolved = resolve(
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import Types\nfn identity<T>(value: T) -> T { return value }\nfn main() {}",
            ),
            module(
                "Demo",
                &["Types"],
                "Sources/Types.ashe",
                "public struct T { value: Int }",
            ),
        ],
        &BTreeMap::new(),
    )
    .expect("generic parameter names shadow imported type names");
    let identity = resolved
        .program
        .functions
        .iter()
        .find(|function| function.name.ends_with("fn.identity"))
        .expect("identity function exists");
    let TypeNameKind::Named { name, .. } = &identity.parameters[0].type_name.kind else {
        panic!("expected a generic named type");
    };
    assert_eq!(name, "T");
}

#[test]
fn module_identity_and_source_ranges_do_not_use_absolute_paths() {
    let resolved = resolve(
        vec![module(
            "Demo",
            &["main"],
            "Sources/main.ashe",
            "fn main() {}",
        )],
        &BTreeMap::new(),
    )
    .expect("single module can be bundled");
    assert_eq!(resolved.files[0].id.qualified_display(), "Demo.main");
    assert_eq!(resolved.files[0].global_start, 0);
    assert_eq!(resolved.files[0].global_end, "fn main() {}".len());
    assert_eq!(resolved.files[0].local_offset(3), Some(3));
}

#[test]
fn recording_changes_nothing_and_keys_each_use_once() {
    let sources = || {
        vec![
            module(
                "Demo",
                &["main"],
                "Sources/main.ashe",
                "import Shapes\nstruct Tag: Named, Sized {\n name: String,\n size: Int }\nfn show<T: Named & Sized, U: Named>(_ a: borrow T, _ b: borrow U) {}\nfn main() { show(Tag(name: \"a\", size: 1), Tag(name: \"b\", size: 2)) }",
            ),
            module(
                "Demo",
                &["Shapes"],
                "Sources/Shapes.ashe",
                "public protocol Named { var name: String { get } }\npublic protocol Sized { var size: Int { get } }",
            ),
        ]
    };
    let dependencies = BTreeMap::new();
    let plain = crate::resolve_package(sources(), &dependencies, "Demo").expect("resolves");
    let (recorded, references) =
        crate::resolve_package_recording(sources(), &dependencies, "Demo").expect("resolves");
    assert_eq!(recorded, plain);

    // Conformances share their declaration's span, so the name is in the key.
    let keys = references
        .iter()
        .map(|use_| {
            (
                &use_.module,
                use_.span.start,
                use_.span.end,
                use_.name.as_str(),
            )
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(keys.len(), references.len());
    assert!(references.iter().any(|use_| use_.name == "Sized"));
}

#[test]
fn an_offset_outside_a_file_has_no_local_offset() {
    let file = crate::SourceFile {
        id: ModuleId {
            package: "P".into(),
            logical_path: vec!["main".into()],
        },
        display_path: "Sources/main.ashe".into(),
        source: "fn".into(),
        global_start: 10,
        global_end: 12,
    };
    assert_eq!(file.local_offset(9), None);
    assert_eq!(file.local_offset(10), Some(0));
    assert_eq!(file.local_offset(12), Some(2));
    assert_eq!(file.local_offset(13), None);
}
