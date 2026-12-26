//! The loaded project keeps each module's original program until resolution.

use std::fs;
use std::path::Path;

use ashe_loader::{LockPolicy, load_project_sources};
use ashe_modules::ModuleSource;

/// Same bytes as the committed `modules_basic` corpus file used in the AI-2 contract.
const POINT: &str = "public struct Point {
    x: Int,
    y: Int
}

public fn manhattan(point: borrow Point) -> Int {
    return point.x + point.y
}

public fn origin() -> Point {
    return Point(x: 0, y: 0)
}
";

fn no_generated(_root: &Path, _package: &str) -> Result<Vec<ModuleSource>, ashe_loader::LoadError> {
    Ok(Vec::new())
}

#[test]
fn loaded_modules_keep_source_names_and_file_local_spans() {
    let root = std::env::temp_dir().join(format!("ashe-pristine-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Sources/Geometry")).expect("create sources");
    fs::write(
        root.join("Package.ashe"),
        "package \"ModulesBasic\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write manifest");
    fs::write(root.join("Sources/Geometry/Point.ashe"), POINT).expect("write source");

    let project = load_project_sources(&root, LockPolicy::Ignore, &no_generated)
        .unwrap_or_else(|_| panic!("load must succeed"));
    assert_eq!(project.root_name(), "ModulesBasic");
    let module = project
        .modules()
        .iter()
        .find(|module| module.display_path == "Sources/Geometry/Point.ashe")
        .expect("module is present");
    assert_eq!(module.source, POINT);

    let function = |name: &str| {
        module
            .program
            .functions
            .iter()
            .find(|function| function.name == name)
            .unwrap_or_else(|| panic!("function {name} present"))
    };
    let manhattan = function("manhattan").span;
    let origin = function("origin").span;
    let point = module
        .program
        .structs
        .iter()
        .find(|item| item.name == "Point")
        .expect("struct Point present")
        .span;
    // Spans start at the declaration keyword, after the visibility modifier.
    assert_eq!((point.start, point.end), (7, 46));
    assert_eq!((manhattan.start, manhattan.end), (55, 128));
    assert_eq!((origin.start, origin.end), (137, 190));

    // Resolution works on a copy and does not disturb the original programs.
    project
        .clone()
        .resolve()
        .unwrap_or_else(|_| panic!("resolve must succeed"));
    assert!(
        project.modules()[0]
            .program
            .functions
            .iter()
            .any(|function| function.name == "manhattan")
    );
    let _ = fs::remove_dir_all(&root);
}
