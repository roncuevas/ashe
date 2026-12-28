//! `ashe references` (AI-2 slice 2, phase 2a): uses of top-level declarations,
//! taken from the resolver's decisions.
//!
//! Expected places are written by hand. Each is a source line with the name
//! marked `«like this»`, so no expectation comes from the binary under test.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::generated::{V1_MAIN, scratch, v1, v2};
use super::support::*;

fn references(root: &Path, selector: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["references", "--format", "json"])
        .arg(root)
        .args(selector)
        .output()
        .expect("run ashe references")
}

fn of(root: &Path, id: &str) -> Value {
    stdout_json(&references(root, &["--symbol", id]))
}

/// The text a place's range selects, with its line and the name marked.
fn marked(root: &Path, place: &Value) -> String {
    let file = place["file"].as_str().expect("file");
    let source = match file.strip_prefix("Std/") {
        Some(name) => fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../ashe-loader/std")
                .join(name),
        ),
        None => match file.strip_prefix("Dependencies/") {
            // `Dependencies/{package}/…` is virtual; fixtures sit next to the root.
            Some(rest) => fs::read_to_string(root.parent().expect("workspace").join(rest)),
            None => fs::read_to_string(root.join(file)),
        },
    }
    .expect("read referenced file");
    let start = place["range"]["start"].as_u64().expect("start") as usize;
    let end = place["range"]["end"].as_u64().expect("end") as usize;
    let line_start = source[..start].rfind('\n').map_or(0, |index| index + 1);
    let line_end = source[end..]
        .find('\n')
        .map_or(source.len(), |index| end + index);
    format!(
        "{file}: {}«{}»{}",
        source[line_start..start].trim_start(),
        &source[start..end],
        &source[end..line_end]
    )
}

fn uses(root: &Path, value: &Value) -> Vec<String> {
    value["references"]
        .as_array()
        .expect("references")
        .iter()
        .map(|place| marked(root, place))
        .collect()
}

const TYPES: &str = r#"public struct Point { x: Int }
public enum Color { case red }
public typealias Id = Int
public protocol Named { var name: String { get } }
public fn origin() -> Point { return Point(x: 0) }
"#;

const MAIN: &str = r#"import Geo.Types

struct Tag: Named { name: String }
foreign "C" from "c" {
    fn llabs(value: Int) -> Int
}

fn show<T: Named>(_ value: borrow T) -> String { return value.name }
fn id_of(_ p: borrow Point) -> Id { return p.x }

fn main() {
    const p = Point(x: 1)
    const c = Color.red
    print(id_of(p))
    print("é \(id_of(origin()))")
    print(show(Tag(name: "é")))
    unsafe {
        print(llabs(-1))
    }
}
"#;

/// A second module declaring the same names, which nothing imports.
const OTHER: &str = "public struct Point { y: Int }\npublic fn origin() -> Int { return 0 }\n";

fn package(label: &str) -> PathBuf {
    write_package(
        label,
        &[
            ("Geo/Types.ashe", TYPES),
            ("Geo/Other.ashe", OTHER),
            ("main.ashe", MAIN),
        ],
    )
}

/// Every top-level declaration of the fixture with its hand-written uses.
const EXPECTED: &[(&str, &[&str])] = &[
    (
        "Fixture.Geo.Types#struct:Point",
        &[
            "Sources/Geo/Types.ashe: public fn origin() -> «Point» { return Point(x: 0) }",
            "Sources/Geo/Types.ashe: public fn origin() -> Point { return «Point»(x: 0) }",
            "Sources/main.ashe: fn id_of(_ p: borrow «Point») -> Id { return p.x }",
            "Sources/main.ashe: const p = «Point»(x: 1)",
        ],
    ),
    (
        "Fixture.Geo.Types#enum:Color",
        &["Sources/main.ashe: const c = «Color».red"],
    ),
    (
        "Fixture.Geo.Types#typealias:Id",
        &["Sources/main.ashe: fn id_of(_ p: borrow Point) -> «Id» { return p.x }"],
    ),
    (
        "Fixture.Geo.Types#protocol:Named",
        &[
            "Sources/main.ashe: struct Tag: «Named» { name: String }",
            "Sources/main.ashe: fn show<T: «Named»>(_ value: borrow T) -> String { return value.name }",
        ],
    ),
    (
        "Fixture.Geo.Types#function:origin",
        &[r#"Sources/main.ashe: print("é \(id_of(«origin»()))")"#],
    ),
    (
        "Fixture.main#function:id_of",
        &[
            "Sources/main.ashe: print(«id_of»(p))",
            r#"Sources/main.ashe: print("é \(«id_of»(origin()))")"#,
        ],
    ),
    (
        "Fixture.main#function:show",
        &[r#"Sources/main.ashe: print(«show»(Tag(name: "é")))"#],
    ),
    (
        "Fixture.main#struct:Tag",
        &[r#"Sources/main.ashe: print(show(«Tag»(name: "é")))"#],
    ),
    (
        "Fixture.main#foreign_function:llabs",
        &["Sources/main.ashe: print(«llabs»(-1))"],
    ),
    ("Fixture.main#function:main", &[]),
    ("Fixture.Geo.Other#struct:Point", &[]),
    ("Fixture.Geo.Other#function:origin", &[]),
];

#[test]
fn every_declaration_has_exactly_its_hand_written_uses() {
    let root = package("refs");
    let listed = ids(&stdout_json(&symbols(&root)));
    assert_eq!(listed.len(), EXPECTED.len(), "{listed:?}");
    for (id, expected) in EXPECTED {
        assert!(listed.contains(&(*id).to_owned()), "{id} is not listed");
        let found = of(&root, id);
        assert_eq!(found["target"]["id"], *id);
        assert_eq!(found["target"]["origin"], "source");
        let name = id.rsplit(':').next().expect("name");
        assert!(
            marked(&root, &found["target"]).contains(&format!("«{name}»")),
            "{id}"
        );
        assert_eq!(uses(&root, &found), *expected, "{id}");
        for file in found["files"].as_array().expect("files") {
            let bytes = fs::read(root.join(file["file"].as_str().expect("file"))).expect("read");
            let digest: String = Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            assert_eq!(file["sha256"], digest.as_str(), "{id}");
        }
    }
}

/// Renaming a declaration and exactly its reported uses keeps the program
/// valid, and the renamed symbol has the same number of uses. An omitted use is
/// not asserted to fail: another binding of the old name could accept it.
#[test]
fn renaming_a_declaration_with_its_uses_preserves_them() {
    for (id, expected) in EXPECTED {
        if id.ends_with(":main") {
            continue;
        }
        let root = package("rename");
        let found = of(&root, id);
        let mut places: Vec<&Value> = found["references"]
            .as_array()
            .expect("uses")
            .iter()
            .collect();
        places.push(&found["target"]);
        // Right to left, so earlier offsets stay valid.
        places.sort_by_key(|place| std::cmp::Reverse(place["range"]["start"].as_u64()));
        for place in places {
            let path = root.join(place["file"].as_str().expect("file"));
            let mut source = fs::read_to_string(&path).expect("read");
            let range = place["range"]["start"].as_u64().unwrap() as usize
                ..place["range"]["end"].as_u64().unwrap() as usize;
            source.replace_range(range, "Renamed_1");
            fs::write(path, source).expect("write");
        }
        // A foreign function's name is also its C symbol, so it cannot link
        // under a new name; `references` still analyzes it.
        let renamed = format!("{}:Renamed_1", id.rsplit_once(':').expect("kind").0);
        assert_eq!(
            uses(&root, &of(&root, &renamed)).len(),
            expected.len(),
            "{id}"
        );
    }
}

/// Parentheses widen a node's span, so the name is not at its start.
#[test]
fn parenthesized_names_are_reported_without_their_parentheses() {
    let source = r#"struct P { x: Int }
enum C { case red }
fn f() -> Int { return 1 }
fn g(_ p: borrow (P)) -> Int { return p.x }

fn main() {
    print((f)())
    print(( // f
        f)())
    print(g((P(x: 1))))
    const c = (C).red
    print("\(((f))())")
}
"#;
    let root = write_package("parenthesized", &[("main.ashe", source)]);
    let found = |id: &str| uses(&root, &of(&root, id));
    assert_eq!(
        found("Fixture.main#function:f"),
        [
            "Sources/main.ashe: print((«f»)())",
            "Sources/main.ashe: «f»)())",
            r#"Sources/main.ashe: print("\(((«f»))())")"#,
        ]
    );
    assert_eq!(
        found("Fixture.main#struct:P"),
        [
            "Sources/main.ashe: fn g(_ p: borrow («P»)) -> Int { return p.x }",
            "Sources/main.ashe: print(g((«P»(x: 1))))",
        ]
    );
    assert_eq!(
        found("Fixture.main#enum:C"),
        ["Sources/main.ashe: const c = («C»).red"]
    );
}

#[test]
fn a_position_on_the_declaration_or_a_use_selects_the_symbol() {
    let root = package("position");
    let at = |file: &str, offset: usize| {
        references(&root, &["--file", file, "--offset", &offset.to_string()])
    };
    let expected = of(&root, "Fixture.main#function:id_of");
    let declaration = MAIN.find("id_of").expect("declaration");
    let call = MAIN.find("id_of(p)").expect("call");
    for offset in [declaration, declaration + 4, call, call + 4] {
        assert_eq!(stdout_json(&at("Sources/main.ashe", offset)), expected);
    }
    for (file, offset) in [
        ("Sources/main.ashe", call + 5),
        ("Sources/main.ashe", 1_000_000),
        ("Sources/absent.ashe", 0),
    ] {
        assert_eq!(
            failure_codes(&at(file, offset)),
            ["query.no_symbol_at_position"]
        );
    }
    assert_eq!(
        failure_codes(&references(
            &root,
            &["--symbol", "Fixture.main#function:absent"]
        )),
        ["query.unknown_symbol"]
    );
}

#[test]
fn a_program_that_fails_analysis_answers_nothing() {
    let id = "Fixture.main#function:f";
    for (source, code) in [
        (
            "fn f() {}\nfn main() { g() }\n",
            "semantic.unknown_function",
        ),
        (
            "import Absent\nfn f() {}\nfn main() {}\n",
            "module.unknown_import",
        ),
    ] {
        let root = write_package("broken", &[("main.ashe", source)]);
        assert_eq!(failure_codes(&references(&root, &["--symbol", id])), [code]);
    }
}

/// Where a package and a single file differ (issue #111), or a package rejects
/// what a file accepts, the query follows what the package compiler does.
#[test]
fn shadowed_calls_and_binding_annotations_follow_check() {
    let shadowed = "fn f() -> Int { return 1 }\nfn main() {\n    const f = 2\n    print(f())\n}\n";
    let annotated =
        "struct P { x: Int }\nfn main() {\n    const p: P = P(x: 1)\n    print(p.x)\n}\n";
    for (label, source, id, expected) in [
        (
            "shadowed",
            shadowed,
            "Fixture.main#function:f",
            "print(«f»())",
        ),
        (
            "annotated",
            annotated,
            "Fixture.main#struct:P",
            "const p: «P» = P(x: 1)",
        ),
    ] {
        let root = write_package(label, &[("main.ashe", source)]);
        let check = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .arg("check")
            .arg(&root)
            .output()
            .expect("run ashe check");
        let output = references(&root, &["--symbol", id]);
        assert_eq!(output.status.success(), check.status.success(), "{label}");
        if check.status.success() {
            let found = uses(&root, &stdout_json(&output));
            assert!(
                found.contains(&format!("Sources/main.ashe: {expected}")),
                "{found:?}"
            );
        }
    }
}

#[test]
fn dependencies_std_and_visibility() {
    let workspace = scratch("reference-graph");
    let write = |path: &str, text: &str| {
        let path = workspace.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "app/Package.ashe",
        "package \"App\" {\n    version \"0.1.0\"\n    dependencies { package \"Lib\" path \"../Lib\" }\n}\n",
    );
    write(
        "Lib/Package.ashe",
        "package \"Lib\" {\n    version \"0.1.0\"\n}\n",
    );
    write(
        "Lib/Sources/Api.ashe",
        "public fn twice(_ n: copy Int) -> Int { return n * 2 }\npublic fn four() -> Int { return twice(2) }\n",
    );
    write(
        "app/Sources/main.ashe",
        "import Lib.Api\nimport Std.Math\nfn main() {\n    print(twice(minInt(1, 2)))\n}\n",
    );
    let root = workspace.join("app");
    let twice = of(&root, "Lib.Api#function:twice");
    assert_eq!(twice["target"]["origin"], "dependency");
    assert_eq!(twice["target"]["file"], "Dependencies/Lib/Sources/Api.ashe");
    // The dependency's own call is not a use in the root package.
    assert_eq!(
        uses(&root, &twice),
        ["Sources/main.ashe: print(«twice»(minInt(1, 2)))"]
    );
    // Bindings of the dependency are not targets.
    let source = fs::read_to_string(workspace.join("Lib/Sources/Api.ashe")).expect("read");
    let offset = (source.find("n * 2").expect("a use of the parameter")).to_string();
    let dependency = references(
        &root,
        &[
            "--file",
            "Dependencies/Lib/Sources/Api.ashe",
            "--offset",
            &offset,
        ],
    );
    assert_eq!(failure_codes(&dependency), ["query.no_symbol_at_position"]);
    let min = of(&root, "Std.Math#function:minInt");
    assert_eq!(min["target"]["origin"], "std");
    assert_eq!(
        uses(&root, &min),
        ["Sources/main.ashe: print(twice(«minInt»(1, 2)))"]
    );

    write(
        "Lib/Sources/Api.ashe",
        "fn twice(_ n: copy Int) -> Int { return n * 2 }\n",
    );
    assert_eq!(
        failure_codes(&references(&root, &["--symbol", "Lib.Api#function:twice"])),
        ["module.inaccessible_symbol"]
    );
}

/// Generated declarations are targets; uses inside their placeholder bodies are
/// not reported.
#[test]
fn generated_declarations_are_targets_only() {
    let root = v1();
    let main = V1_MAIN.replace(
        "fn main() {}",
        "fn main() {\n    do {\n        print(try normalize(\"{}\"))\n    } catch error {\n        print(0)\n    }\n}",
    );
    fs::write(root.join("Sources/main.ashe"), &main).expect("write source");
    let found = of(&root, "Demo.JSON#function:normalize");
    assert_eq!(found["target"]["origin"], "generated");
    assert_eq!(
        uses(&root, &found),
        ["Sources/main.ashe: print(try «normalize»(\"{}\"))"]
    );
    let error = of(&root, "Demo.JSON#enum:JsonError");
    assert_eq!(uses(&root, &error), Vec::<String>::new());
    // Members of generated declarations are targets too.
    let case = of(&root, "Demo.JSON#enum:JsonError.invalidJson");
    assert_eq!(case["target"]["origin"], "generated");
    assert_eq!(case["target"]["kind"], "enum_case");
    assert!(marked(&root, &case["target"]).contains("case «invalidJson»"));

    let root = v2();
    let found = of(&root, "Demo.GeneratedRust#function:add");
    assert_eq!(found["target"]["origin"], "generated");
    assert!(found["references"].as_array().expect("uses").is_empty());

    // Parameters of generated placeholders are not targets.
    let file = found["target"]["file"].as_str().expect("file").to_owned();
    let source = fs::read_to_string(root.join(&file)).expect("read generated module");
    let parameter = source.find("arg0").expect("a parameter");
    let offset = parameter.to_string();
    let output = references(&root, &["--file", &file, "--offset", &offset]);
    assert_eq!(failure_codes(&output), ["query.no_symbol_at_position"]);
}

#[test]
fn output_is_deterministic_and_the_tree_is_untouched() {
    let snapshot = |root: &Path| {
        [
            "Package.ashe",
            "Sources/main.ashe",
            "Sources/Geo/Types.ashe",
        ]
        .map(|file| fs::read(root.join(file)).expect("read"))
    };
    let (first, second) = (package("stable"), package("stable"));
    let before = snapshot(&first);
    let id = ["--symbol", "Fixture.Geo.Types#struct:Point"];
    let expected = references(&first, &id).stdout;
    assert_eq!(references(&first, &id).stdout, expected);
    assert_eq!(references(&second, &id).stdout, expected);
    assert_eq!(snapshot(&first), before);
    assert!(!first.join("Package.lock").exists());
}

/// Lines and columns in a CRLF file with multi-byte characters, a last line with
/// no newline and an empty module beside it.
#[test]
fn positions_count_lines_and_characters_in_crlf_files() {
    let main = "// é 🦀\r\nfn target() -> Int { return 1 }\r\n\r\nfn main() {\r\n    print(\"ñ\") print(target())\r\n    print(target()) }";
    let root = write_package("crlf", &[("main.ashe", main), ("Empty.ashe", "")]);
    let found = of(&root, "Fixture.main#function:target");
    let places: Vec<(u64, u64)> = std::iter::once(&found["target"])
        .chain(found["references"].as_array().expect("uses"))
        .map(|place| {
            (
                place["location"]["line"].as_u64().expect("line"),
                place["location"]["column"].as_u64().expect("column"),
            )
        })
        .collect();
    assert_eq!(places, [(2, 4), (5, 22), (6, 11)]);
}
