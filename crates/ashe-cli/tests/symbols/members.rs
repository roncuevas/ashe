//! `ashe references` for fields, enum cases and protocol requirements, and the
//! conformance links between them (AI-2 slice 2b-2).
//!
//! The expectations are written into the fixtures by hand, as for locals:
//! `⟦=A:x⟧` declares the member tagged `A`, `⟦A:x⟧` is a use of it, and
//! `⟦A+B:x⟧` is one use that belongs to two requirements.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

use super::generated::scratch;
use super::locals::annotated;
use super::support::*;

const DEPENDENCY: &str = r#"public protocol Named { var ⟦=NN:name⟧: String { get } }
public struct Dep: Named { ⟦=DN:name⟧: String }
public enum Color {
    case ⟦=RED:red⟧
    case ⟦=GREEN:green⟧(Int)
}
public fn inside() -> String { return Dep(name: "dependency use").name }
"#;

const MODEL: &str = r#"public protocol Titled { var ⟦=TN:name⟧: String { get } }
public protocol Sized { var ⟦=SS:size⟧: Int { get } }
"#;

const MAIN: &str = r#"import Lib.Api
import Model

protocol Secret { var ⟦=SC:code⟧: Int { get } }

struct Item: Named, Titled, Sized {
    ⟦=IN:name⟧: String,
    ⟦=IS:size⟧: Int
}
struct Other: Sized { ⟦=OS:size⟧: Int }
struct Plain {
    ⟦=PN:name⟧: String,
    ⟦=PS:size⟧: Int
}
struct Vault: Secret { ⟦=VC:code⟧: Int }
struct Outer { ⟦=OI:inner⟧: Plain }
typealias Alias = Plain
enum Signal {
    case ⟦=ON:red⟧
    case ⟦=OFF:off⟧
}

fn both<T: Named & Titled>(_ value: borrow T) -> String { return value.⟦NN+TN:name⟧ }
fn named<T: Named>(_ value: borrow T) -> String { return value.⟦NN:name⟧ }
fn measure<T: Sized>(_ value: borrow T) -> Int { return value.⟦SS:size⟧ }
fn reveal<T: Secret>(_ value: borrow T) -> Int { return value.⟦SC:code⟧ }
fn read(_ plain: borrow Alias) -> Int { return plain.⟦PS:size⟧ }

fn main() {
    const item = Item(⟦IN:name⟧: "a", ⟦IS:size⟧: 1)
    const other = Other(⟦OS:size⟧: 2)
    var outer = Outer(⟦OI:inner⟧: Plain(⟦PN:name⟧: "p", ⟦PS:size⟧: 3))
    print(item.⟦IN:name⟧)
    print((item).⟦IS:size⟧ + other.⟦OS:size⟧)
    outer.⟦OI:inner⟧.⟦PS:size⟧ = outer.⟦OI:inner⟧.⟦PS:size⟧ + 1
    print("é \(outer.⟦OI:inner⟧.⟦PN:name⟧)")
    print(both(item))
    print(named(item))
    print(named(Dep(⟦DN:name⟧: "d")))
    print(measure(item) + measure(other))
    print(reveal(Vault(⟦VC:code⟧: 7)))
    print(inside())
    const color = Color.⟦GREEN:green⟧(1)
    switch color {
    case .⟦RED:red⟧:
        print(0)
    case .⟦GREEN:green⟧(amount):
        print(amount)
    }
    const signal = Signal.⟦ON:red⟧
    switch signal {
    case .⟦ON:red⟧:
        print(Color.⟦RED:red⟧ == Color.⟦RED:red⟧)
    case .⟦OFF:off⟧:
        print(Signal.⟦OFF:off⟧ == signal)
    }
}
"#;

const API: &str = "Dependencies/Lib/Sources/Api.ashe";

/// `(tag, id, kind, ids related by an accepted conformance)`.
const EXPECTED: &[(&str, &str, &str, &[&str])] = &[
    (
        "NN",
        "Lib.Api#protocol:Named.name",
        "requirement",
        &["App.main#struct:Item.name", "Lib.Api#struct:Dep.name"],
    ),
    (
        "DN",
        "Lib.Api#struct:Dep.name",
        "field",
        &["Lib.Api#protocol:Named.name"],
    ),
    ("RED", "Lib.Api#enum:Color.red", "enum_case", &[]),
    ("GREEN", "Lib.Api#enum:Color.green", "enum_case", &[]),
    (
        "TN",
        "App.Model#protocol:Titled.name",
        "requirement",
        &["App.main#struct:Item.name"],
    ),
    (
        "SS",
        "App.Model#protocol:Sized.size",
        "requirement",
        &["App.main#struct:Item.size", "App.main#struct:Other.size"],
    ),
    (
        "SC",
        "App.main#protocol:Secret.code",
        "requirement",
        &["App.main#struct:Vault.code"],
    ),
    (
        "IN",
        "App.main#struct:Item.name",
        "field",
        &[
            "App.Model#protocol:Titled.name",
            "Lib.Api#protocol:Named.name",
        ],
    ),
    (
        "IS",
        "App.main#struct:Item.size",
        "field",
        &["App.Model#protocol:Sized.size"],
    ),
    (
        "OS",
        "App.main#struct:Other.size",
        "field",
        &["App.Model#protocol:Sized.size"],
    ),
    // Matching names without a declared conformance relate to nothing.
    ("PN", "App.main#struct:Plain.name", "field", &[]),
    ("PS", "App.main#struct:Plain.size", "field", &[]),
    (
        "VC",
        "App.main#struct:Vault.code",
        "field",
        &["App.main#protocol:Secret.code"],
    ),
    ("OI", "App.main#struct:Outer.inner", "field", &[]),
    ("ON", "App.main#enum:Signal.red", "enum_case", &[]),
    ("OFF", "App.main#enum:Signal.off", "enum_case", &[]),
];

/// `(file, start, end)`.
type Place = (String, usize, usize);

struct Fixture {
    root: PathBuf,
    sources: BTreeMap<String, String>,
    declarations: BTreeMap<String, Place>,
    uses: BTreeMap<String, BTreeSet<Place>>,
    /// Uses that belong to more than one requirement.
    shared: Vec<(Place, Vec<String>)>,
}

fn fixture(label: &str) -> Fixture {
    let workspace = scratch(label);
    let mut fixture = Fixture {
        root: workspace.join("app"),
        sources: BTreeMap::new(),
        declarations: BTreeMap::new(),
        uses: BTreeMap::new(),
        shared: Vec::new(),
    };
    for (on_disk, file, marked) in [
        ("Lib/Sources/Api.ashe", API, DEPENDENCY),
        ("app/Sources/Model.ashe", "Sources/Model.ashe", MODEL),
        ("app/Sources/main.ashe", "Sources/main.ashe", MAIN),
    ] {
        let (source, marks) = annotated(marked);
        let path = workspace.join(on_disk);
        fs::create_dir_all(path.parent().expect("parent")).expect("create");
        fs::write(path, &source).expect("write source");
        for (tags, binding) in marks {
            let tags: Vec<String> = tags.split('+').map(str::to_owned).collect();
            for tag in &tags {
                if let Some(range) = binding.definition {
                    let place = (file.to_owned(), range.0, range.1);
                    assert!(fixture.declarations.insert(tag.clone(), place).is_none());
                }
                // A dependency's own uses are not reported.
                if file != API {
                    for range in &binding.uses {
                        fixture.uses.entry(tag.clone()).or_default().insert((
                            file.to_owned(),
                            range.0,
                            range.1,
                        ));
                    }
                }
            }
            if tags.len() > 1 {
                for range in &binding.uses {
                    fixture
                        .shared
                        .push(((file.to_owned(), range.0, range.1), tags.clone()));
                }
            }
        }
        fixture.sources.insert(file.to_owned(), source);
    }
    fs::write(
        workspace.join("app/Package.ashe"),
        "package \"App\" {\n    version \"0.1.0\"\n    dependencies { package \"Lib\" path \"../Lib\" }\n}\n",
    )
    .expect("write manifest");
    fs::write(
        workspace.join("Lib/Package.ashe"),
        "package \"Lib\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write manifest");
    fixture
}

fn references(root: &Path, selector: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["references", "--format", "json"])
        .arg(root)
        .args(selector)
        .output()
        .expect("run ashe references")
}

fn by_id(root: &Path, id: &str) -> Value {
    stdout_json(&references(root, &["--symbol", id]))
}

fn at(root: &Path, place: &Place) -> Output {
    let offset = place.1.to_string();
    references(root, &["--file", &place.0, "--offset", &offset])
}

fn place(value: &Value) -> Place {
    let end = |key| value["range"][key].as_u64().expect("offset") as usize;
    let file = value["file"].as_str().expect("file").to_owned();
    (file, end("start"), end("end"))
}

fn tag_of(id: &str) -> &'static str {
    EXPECTED
        .iter()
        .find(|row| row.1 == id)
        .expect("an expected id")
        .0
}

#[test]
fn members_have_exactly_their_hand_written_uses_and_relations() {
    let fixture = fixture("members");
    for &(tag, id, kind, related) in EXPECTED {
        let found = by_id(&fixture.root, id);
        assert_eq!(found["target"]["id"], id);
        assert_eq!(found["target"]["kind"], kind, "{id}");
        let declaration = &fixture.declarations[tag];
        assert_eq!(&place(&found["target"]), declaration, "{id}");
        let origin = if declaration.0 == API {
            "dependency"
        } else {
            "source"
        };
        assert_eq!(found["target"]["origin"], origin, "{id}");
        let uses: BTreeSet<Place> = found["references"]
            .as_array()
            .expect("references")
            .iter()
            .map(place)
            .collect();
        assert_eq!(
            uses,
            fixture.uses.get(tag).cloned().unwrap_or_default(),
            "{id}"
        );

        if kind == "enum_case" {
            assert!(found.get("relatedTo").is_none(), "{id}");
        } else {
            let entries = found["relatedTo"].as_array().expect("relatedTo");
            let ids: Vec<&str> = entries
                .iter()
                .map(|e| e["id"].as_str().expect("id"))
                .collect();
            assert_eq!(ids, related, "{id}");
            for entry in entries {
                let relation = if kind == "field" {
                    "satisfies"
                } else {
                    "satisfiedBy"
                };
                assert_eq!(entry["relation"], relation, "{id}");
                let other = tag_of(entry["id"].as_str().expect("id"));
                assert_eq!(place(entry), fixture.declarations[other], "{id}");
            }
        }
        // Lines and columns agree with the text, after multi-byte characters too.
        let all = std::iter::once(&found["target"])
            .chain(found["references"].as_array().expect("references"))
            .chain(found["relatedTo"].as_array().into_iter().flatten());
        for value in all {
            let (file, start, _) = place(value);
            let before = &fixture.sources[&file][..start];
            let line = before.matches('\n').count() + 1;
            let column = before.rsplit('\n').next().expect("line").chars().count() + 1;
            assert_eq!(value["location"]["line"], line, "{id} {file} {start}");
            assert_eq!(value["location"]["column"], column, "{id} {file} {start}");
        }
        // Every file mentioned is listed with its digest.
        let listed: BTreeSet<&str> = found["files"]
            .as_array()
            .expect("files")
            .iter()
            .map(|file| file["file"].as_str().expect("file"))
            .collect();
        let related_files = found["relatedTo"].as_array().into_iter().flatten();
        let mentioned: BTreeSet<&str> = std::iter::once(&found["target"])
            .chain(found["references"].as_array().expect("references"))
            .chain(related_files)
            .map(|value| value["file"].as_str().expect("file"))
            .collect();
        assert_eq!(listed, mentioned, "{id}");

        // The declaration and each use that has one target answer alike.
        assert_eq!(stdout_json(&at(&fixture.root, declaration)), found, "{id}");
        for used in uses
            .iter()
            .filter(|used| fixture.shared.iter().all(|s| &s.0 != *used))
        {
            assert_eq!(
                stdout_json(&at(&fixture.root, used)),
                found,
                "{id} at {used:?}"
            );
        }
    }
    let tags: BTreeSet<&str> = EXPECTED.iter().map(|row| row.0).collect();
    assert!(
        fixture
            .declarations
            .keys()
            .all(|tag| tags.contains(tag.as_str()))
    );
}

#[test]
fn a_use_with_two_requirements_is_reported_as_ambiguous() {
    let fixture = fixture("members-ambiguous");
    assert_eq!(fixture.shared.len(), 1);
    let used = &fixture.shared[0].0;
    let output = at(&fixture.root, used);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let diagnostics: Value = serde_json::from_slice(&output.stderr).expect("JSON");
    let diagnostic = &diagnostics["diagnostics"][0];
    assert_eq!(diagnostic["code"], "query.ambiguous_position");
    let candidates = [
        "App.Model#protocol:Titled.name",
        "Lib.Api#protocol:Named.name",
    ];
    assert_eq!(diagnostic["candidates"], serde_json::json!(candidates));
    for candidate in candidates {
        assert!(
            diagnostic["message"]
                .as_str()
                .expect("message")
                .contains(candidate)
        );
        let found = by_id(&fixture.root, candidate);
        assert!(
            found["references"]
                .as_array()
                .expect("references")
                .iter()
                .any(|value| &place(value) == used),
            "{candidate}"
        );
    }
    assert_eq!(output.stderr, at(&fixture.root, used).stderr);
}

/// Renaming a field no conformance links, with exactly its uses, keeps the
/// package valid. Renaming a linked field alone breaks the conformance.
#[test]
fn renaming_shows_which_fields_a_conformance_holds() {
    let fixture = fixture("members-rename");
    let main = fixture.root.join("Sources/main.ashe");
    let original = &fixture.sources["Sources/main.ashe"];
    let rename = |tag: &str| {
        let mut places: Vec<Place> = fixture.uses[tag].iter().cloned().collect();
        places.push(fixture.declarations[tag].clone());
        places.sort();
        let mut renamed = original.clone();
        for (_, start, end) in places.iter().rev() {
            renamed.replace_range(*start..*end, "renamed");
        }
        fs::write(&main, renamed).expect("write source");
    };
    rename("PS");
    let found = by_id(&fixture.root, "App.main#struct:Plain.renamed");
    assert_eq!(
        found["references"].as_array().expect("references").len(),
        fixture.uses["PS"].len()
    );
    rename("IS");
    let broken = references(&fixture.root, &["--symbol", "App.main#struct:Item.renamed"]);
    let codes = failure_codes(&broken);
    assert!(!codes.is_empty());
    assert!(
        codes
            .iter()
            .all(|code| code == "semantic.type_does_not_conform"),
        "{codes:?}"
    );
}

#[test]
fn member_answers_are_deterministic_and_keep_internal_names_out() {
    let (first, second) = (fixture("members-stable"), fixture("members-stable"));
    for &(_, id, _, _) in EXPECTED {
        let output = references(&first.root, &["--symbol", id]);
        assert_eq!(
            output.stdout,
            references(&second.root, &["--symbol", id]).stdout
        );
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        assert!(!text.contains("__ashe") && !text.contains("__Ashe"), "{id}");
    }
    let missing = references(&first.root, &["--symbol", "App.main#struct:Plain.absent"]);
    assert_eq!(failure_codes(&missing), ["query.unknown_symbol"]);
}

/// The accepted and rejected member accesses are exactly those of `check`: a
/// rejected program has no answer.
#[test]
fn rejected_member_accesses_give_no_answer() {
    for (label, source, code) in [
        (
            "unbounded",
            "struct S { name: String }\nfn f<T>(_ v: borrow T) -> String { return v.name }\nfn main() {}\n",
            "semantic.unknown_protocol_property",
        ),
        (
            "conflicting",
            "protocol A { var name: String { get } }\nprotocol D { var name: Int { get } }\nfn f<T: A & D>(_ v: borrow T) { print(v.name) }\nfn main() {}\n",
            "semantic.conflicting_protocol_property",
        ),
    ] {
        let root = write_package(label, &[("main.ashe", source)]);
        let found = references(&root, &["--symbol", "Fixture.main#struct:S"]);
        assert!(
            failure_codes(&found).iter().all(|found| found == code),
            "{label}"
        );
    }
}

/// Every single-file program of the repository corpora, as `(path, source)`.
fn programs() -> Vec<(String, String)> {
    fn collect(directory: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).expect("read corpus directory") {
            let path = entry.expect("corpus entry").path();
            if path.is_dir() {
                collect(&path, found);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "ashe")
            {
                found.push(path);
            }
        }
    }
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for directory in ["benchmarks", "examples"] {
        collect(&repository.join(directory), &mut files);
    }
    files.sort();
    files
        .iter()
        .map(|file| {
            let source = fs::read_to_string(file).expect("read source");
            (file.display().to_string(), source)
        })
        .collect()
}

/// Recording changes neither the analysis nor what it compiles to.
#[test]
fn recording_leaves_the_compiled_program_identical() {
    let mut compiled = 0;
    for (label, source) in programs() {
        let Ok(program) = ashe_parser::parse(&source) else {
            continue;
        };
        let (Ok(plain), Ok((recorded, _))) = (
            ashe_semantics::analyze(&source, &program),
            ashe_semantics::analyze_recording(&source, &program, false),
        ) else {
            continue;
        };
        assert_eq!(plain, recorded, "{label}");
        let llvm = |analysis| {
            let ir = ashe_ir::lower(&program, analysis).ok()?;
            ashe_codegen_llvm::emit(&ir).ok()
        };
        let expected = llvm(&plain);
        assert_eq!(expected, llvm(&recorded), "{label}");
        compiled += usize::from(expected.is_some());
    }
    assert!(compiled > 20, "{compiled}");
}

/// Completeness, checked from the text: every name after `.` in an accepted
/// program is a recorded member use or a built-in, which has no declaration.
#[test]
fn every_dotted_name_is_recorded_or_built_in() {
    const BUILT_IN: &[&str] = &[
        "count",
        "append",
        "checkedAt",
        "checkedAdd",
        "checkedSubtract",
        "checkedMultiply",
        "checkedDivide",
        "wrappingAdd",
        "wrappingSubtract",
        "wrappingMultiply",
        "saturatingAdd",
        "saturatingSubtract",
        "saturatingMultiply",
        // Cases of the synthetic enums.
        "success",
        "failure",
        "overflow",
        "divisionByZero",
        "outOfRange",
        "fractional",
        "nonFinite",
    ];
    let mut checked = 0;
    let mut sources = programs();
    let source = annotated(MAIN)
        .0
        .replace("import Lib.Api\nimport Model\n", "")
        + &annotated(MODEL).0
        + &annotated(DEPENDENCY).0;
    let program = ashe_parser::parse(&source).expect("the joined fixtures parse");
    ashe_semantics::analyze(&source, &program).expect("the joined fixtures check");
    sources.push(("the member fixtures".to_owned(), source));

    for (label, source) in sources {
        let Ok(program) = ashe_parser::parse(&source) else {
            continue;
        };
        let Ok((_, recorded)) = ashe_semantics::analyze_recording(&source, &program, true) else {
            continue;
        };
        let tokens = ashe_lexer::lex(&source).expect("a parsed file lexes");
        for pair in tokens.windows(2) {
            let text = |index: usize| &source[pair[index].span.start..pair[index].span.end];
            let name = text(1);
            let named = name.starts_with(|c: char| c.is_alphabetic() || c == '_');
            if text(0) != "." || !named || BUILT_IN.contains(&name) {
                continue;
            }
            checked += 1;
            assert!(
                recorded.members.uses.iter().any(|(span, member)| {
                    member.name == name
                        && span.start <= pair[1].span.start
                        && pair[1].span.end <= span.end
                }),
                "{label}: `.{name}` at byte {}",
                pair[1].span.start
            );
        }
    }
    assert!(checked > 50, "{checked}");
}

/// A receiver, qualifier or interpolation spelled like the member is never taken
/// for it: every form of use selects the name after the dot.
#[test]
fn a_receiver_spelled_like_its_member_is_not_the_use() {
    let main = r#"protocol Named { var name: String { get } }
struct Item: Named { name: String }
enum same { case same case boxed(Int) }
fn read<T: Named>(_ name: borrow T) -> String { return name.name }
fn shout<T: Named>(_ name: borrow T) { print("\(name.name)") }
fn main() {
    const name = Item(name: "a")
    print(name.name)
    const first = same.same
    switch first { case .same: print(read(name)) case .boxed(boxed): print(boxed) }
    const second = same.boxed(1)
    shout(name)
}
"#;
    let root = write_package("homonyms", &[("main.ashe", main)]);
    for (id, expected) in [
        ("protocol:Named.name", vec![".name }", ".name)\")"]),
        ("struct:Item.name", vec!["name: \"a", ".name)\n"]),
        ("enum:same.same", vec![".same\n", ".same: "]),
        ("enum:same.boxed", vec![".boxed(boxed", ".boxed(1)"]),
    ] {
        let found = by_id(&root, &format!("Fixture.main#{id}"));
        let member = id.rsplit('.').next().expect("member");
        let starts: Vec<usize> = expected
            .iter()
            .map(|context| {
                let at = main.find(context).unwrap_or_else(|| panic!("{context}"));
                at + usize::from(context.starts_with('.'))
            })
            .collect();
        let uses: Vec<usize> = found["references"]
            .as_array()
            .expect("references")
            .iter()
            .map(|place| {
                let start = place["range"]["start"].as_u64().expect("start") as usize;
                let end = place["range"]["end"].as_u64().expect("end") as usize;
                assert_eq!(&main[start..end], member, "{id}");
                start
            })
            .collect();
        assert_eq!(uses, starts, "{id}");
    }
}
