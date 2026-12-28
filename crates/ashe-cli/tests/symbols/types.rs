//! `ashe types`: the types of the expressions of one file (AI-2 slice 2c).
//!
//! The expectations are written into the fixtures by hand: `⟦T|e⟧` says that
//! the expression `e` has type `T`. Markers nest. The whole-file answer must be
//! exactly the marked expressions, so an expression without a marker is one the
//! analyzer gives no type.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ashe_ast::ExpressionKind;
use serde_json::Value;

use super::generated::scratch;
use super::support::*;

const DEPENDENCY: &str = "public struct Dep { name: String }\n";

const MODEL: &str = r#"public struct Item { size: Int }
public fn item() -> Item { return Item(size: 1) }
"#;

const MAIN: &str = r#"import Lib.Api
import Model

struct Point { x: Int, y: Int }
enum Choice {
    case one(Int)
    case none
}
enum Failure { case bad }

fn may() throws Failure { throw ⟦Failure|Failure.bad⟧ }
async fn later() -> Int { return ⟦Int|41⟧ }
fn maybe() -> Point? { return ⟦Point?|nil⟧ }
fn first<T>(_ value: own T) -> T { return ⟦T|value⟧ }

fn literals() {
    const a = ⟦Int|1⟧
    const b = ⟦Float64|1.5⟧
    const c = ⟦Char|'é'⟧
    const d = ⟦String|"ñ 🦀"⟧
    const e = ⟦Bool|true⟧
    const f: Int? = ⟦Int?|nil⟧
    const g: UInt8 = ⟦UInt8|7⟧
    const h = ⟦Int|⟦Int?|f⟧ ?? ⟦Int|2⟧⟧
    const i = ⟦Int|-⟦Int|a⟧⟧
    const j = ⟦Bool|!⟦Bool|e⟧⟧
    const k = ⟦Int|⟦Int|(⟦Int|a⟧ + ⟦Int|1⟧)⟧ * ⟦Int|2⟧⟧
    const s = ⟦String|"é \(⟦Int|a⟧) 🦀 \(⟦Int|⟦Int|a⟧ + ⟦Int|1⟧⟧)"⟧
}

fn aggregates() {
    const l = ⟦Array<Int>|[⟦Int|1⟧, ⟦Int|2⟧]⟧
    const m = ⟦Int|⟦Array<Int>|l⟧[⟦Int|0⟧]⟧
    const n = ⟦Int|⟦Array<Int>|l⟧.count⟧
    const at = ⟦Result<Int, BoundsError>|⟦Array<Int>|l⟧.checkedAt(⟦Int|0⟧)⟧
    const o = ⟦(Int, Bool)|(⟦Int|1⟧, ⟦Bool|false⟧)⟧
    const p = ⟦Int|⟦(Int, Bool)|o⟧.0⟧
    const sum = ⟦Result<Int, ArithmeticError>|⟦Int|5⟧.checkedAdd(⟦Int|1⟧)⟧
    // A literal argument takes the target kind when it fits, else `Int`.
    const narrow = ⟦Result<UInt8, ConversionError>|UInt8(exactly: ⟦UInt8|5⟧)⟧
    const wide = ⟦Result<UInt8, ConversionError>|UInt8(exactly: ⟦Int|300⟧)⟧
    const q = ⟦Point|Point(x: ⟦Int|1⟧, y: ⟦Int|2⟧)⟧
    const x = ⟦Int|⟦Point|q⟧.x⟧
    const points = ⟦Array<Point>|[⟦Point|q⟧]⟧
    const r = ⟦Choice|Choice.one(⟦Int|3⟧)⟧
    const none = ⟦Choice|Choice.none⟧
    const dep = ⟦Dep|Dep(name: ⟦String|"x"⟧)⟧
    const made = ⟦Item|item()⟧
    const absent = ⟦Point?|maybe()⟧
    const both = ⟦(Array<Point>, Dep)|(⟦Array<Point>|points⟧, ⟦Dep|first(⟦Dep|dep⟧)⟧)⟧
}

fn assigned() {
    var v = ⟦Int|0⟧
    ⟦Int|v⟧ = ⟦Int|2⟧
    var p = ⟦Point|Point(x: ⟦Int|1⟧, y: ⟦Int|2⟧)⟧
    ⟦Int|⟦Point|p⟧.x⟧ = ⟦Int|v⟧
    var l = ⟦Array<Int>|[⟦Int|v⟧]⟧
    ⟦Int|⟦Array<Int>|l⟧[⟦Int|0⟧]⟧ = ⟦Int|v⟧
}

fn main() {
    ⟦Unit|literals()⟧
    ⟦Unit|aggregates()⟧
    const hidden = ⟦Int|unsafe { ⟦Int|1⟧ }⟧
    do {
        ⟦Unit|try ⟦Unit|may()⟧⟧
    } catch error {
        ⟦Unit|print(⟦String|"caught"⟧)⟧
    }
    taskgroup {
        async const child = ⟦Future<Int>|later()⟧
        ⟦Unit|print(⟦Int|await ⟦Future<Int>|child⟧⟧)⟧
        const seed = ⟦Int|1⟧
        task {
            ⟦Unit|print(⟦Int|seed⟧)⟧
        }
    }
}
"#;

/// `(start, end) -> type` of every marked expression, and the plain source.
fn marked(fixture: &str) -> (String, BTreeMap<(u64, u64), String>) {
    let mut source = String::new();
    let mut open = Vec::new();
    let mut expected = BTreeMap::new();
    let mut rest = fixture;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        match character {
            '⟦' => {
                let (type_, after) = rest.split_once('|').expect("type|expression");
                open.push((source.len() as u64, type_.to_owned()));
                rest = after;
            }
            '⟧' => {
                let (start, type_) = open.pop().expect("an open marker");
                let range = (start, source.len() as u64);
                assert_eq!(expected.insert(range, type_), None, "one marker per range");
            }
            other => source.push(other),
        }
    }
    assert!(open.is_empty(), "a marker is not closed");
    (source, expected)
}

/// `app` importing `Lib`, with `main` as its entry file.
fn package(label: &str, main: &str) -> PathBuf {
    let workspace = scratch(label);
    let write = |path: &str, contents: &str| {
        let file = workspace.join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("create directory");
        fs::write(file, contents).expect("write file");
    };
    write(
        "app/Package.ashe",
        "package \"App\" {\n    version \"0.1.0\"\n    dependencies { package \"Lib\" path \"../Lib\" }\n}\n",
    );
    write(
        "Lib/Package.ashe",
        "package \"Lib\" {\n    version \"0.1.0\"\n}\n",
    );
    write("Lib/Sources/Api.ashe", DEPENDENCY);
    write("app/Sources/Model.ashe", MODEL);
    write("app/Sources/main.ashe", main);
    workspace.join("app")
}

fn types(root: &Path, selection: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["types", "--format", "json"])
        .arg(root)
        .args(["--file", "Sources/main.ashe"])
        .args(selection)
        .output()
        .expect("run ashe types")
}

fn entries(document: &Value) -> Vec<((u64, u64), String)> {
    document["types"]
        .as_array()
        .expect("types")
        .iter()
        .map(|entry| {
            let at = |key: &str| entry["range"][key].as_u64().expect("offset");
            let type_ = entry["type"].as_str().expect("type").to_owned();
            ((at("start"), at("end")), type_)
        })
        .collect()
}

/// The text of each range with its type: a readable difference.
fn readable(source: &str, entries: &[((u64, u64), String)]) -> Vec<String> {
    entries
        .iter()
        .map(|((start, end), type_)| {
            format!(
                "{}..{} `{}`: {type_}",
                start,
                end,
                &source[*start as usize..*end as usize]
            )
        })
        .collect()
}

fn check_fixture(label: &str, fixture: &str) {
    let (source, expected) = marked(fixture);
    let root = package(label, &source);
    let first = types(&root, &[]);
    let document = stdout_json(&first);
    let expected = expected.into_iter().collect::<Vec<_>>();
    assert_eq!(
        readable(&source, &entries(&document)),
        readable(&source, &expected)
    );
    assert_eq!(document["total"], expected.len());
    assert_eq!(document["truncated"], false);
    assert_eq!(document["command"], "types");
    assert_eq!(document["schemaVersion"], 1);
    assert_eq!(document["files"][0]["file"], "Sources/main.ashe");
    assert_eq!(document["files"].as_array().map(Vec::len), Some(1));
    for entry in document["types"].as_array().expect("types") {
        let start = entry["range"]["start"].as_u64().expect("start") as usize;
        let before = &source[..start];
        let line = before.matches('\n').count() + 1;
        let column = before[before.rfind('\n').map_or(0, |at| at + 1)..]
            .chars()
            .count()
            + 1;
        assert_eq!(entry["location"]["line"], line);
        assert_eq!(entry["location"]["column"], column);
    }
    let text = String::from_utf8(first.stdout.clone()).expect("UTF-8");
    assert!(
        !text.contains("__ashe") && !text.contains("__Ashe"),
        "{text}"
    );
    assert_eq!(types(&root, &[]).stdout, first.stdout, "deterministic");
}

#[test]
fn whole_file_answer_is_exactly_the_typed_expressions() {
    check_fixture("types-lf", MAIN);
}

#[test]
fn crlf_text_shifts_offsets_and_not_types() {
    check_fixture("types-crlf", &MAIN.replace('\n', "\r\n"));
}

#[test]
fn symbols_are_the_ids_of_the_declarations_in_the_type() {
    let (source, _) = marked(MAIN);
    let document = stdout_json(&types(&package("types-ids", &source), &[]));
    let mut found = BTreeMap::<&str, Vec<&str>>::new();
    for entry in document["types"].as_array().expect("types") {
        let ids = entry["symbols"].as_array().expect("symbols");
        let ids = ids.iter().map(|id| id.as_str().expect("id")).collect();
        let type_ = entry["type"].as_str().expect("type");
        let previous = found.insert(type_, ids);
        assert!(previous.is_none_or(|previous| previous == found[type_]));
    }
    for (type_, ids) in [
        ("Point", vec!["App.main#struct:Point"]),
        ("Point?", vec!["App.main#struct:Point"]),
        ("Array<Point>", vec!["App.main#struct:Point"]),
        ("Choice", vec!["App.main#enum:Choice"]),
        ("Failure", vec!["App.main#enum:Failure"]),
        ("Item", vec!["App.Model#struct:Item"]),
        ("Dep", vec!["Lib.Api#struct:Dep"]),
        (
            "(Array<Point>, Dep)",
            vec!["App.main#struct:Point", "Lib.Api#struct:Dep"],
        ),
        ("Result<Int, ArithmeticError>", vec![]),
        ("T", vec![]),
        ("Future<Int>", vec![]),
    ] {
        assert_eq!(found.get(type_), Some(&ids), "{type_}");
    }
}

#[test]
fn offset_range_and_limit_select_deterministically() {
    let (source, expected) = marked(MAIN);
    let root = package("types-select", &source);
    let whole = expected.into_iter().collect::<Vec<_>>();
    let select = |selection: &[&str]| stdout_json(&types(&root, selection));

    // Inside `(a + 1) * 2`: the innermost expression wins at each byte.
    let start = source.find("(a + 1) * 2").expect("expression");
    for (offset, text) in [
        (start, "(a + 1)"),
        (start + 1, "a"),
        (start + 2, "(a + 1)"),
        (start + 8, "(a + 1) * 2"),
    ] {
        let found = entries(&select(&["--offset", &offset.to_string()]));
        let ((from, to), _) = &found[0];
        assert_eq!(&source[*from as usize..*to as usize], text, "{offset}");
        assert_eq!(found.len(), 1);
    }

    let (from, to) = (start as u64, (start + "(a + 1) * 2".len()) as u64);
    let inside = whole
        .iter()
        .filter(|((s, e), _)| from <= *s && *e <= to)
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(inside.len(), 5);
    let range = ["--start", &from.to_string(), "--end", &to.to_string()];
    let ranged = select(&range);
    assert_eq!(entries(&ranged), inside);
    assert_eq!(
        (&ranged["total"], &ranged["truncated"]),
        (&5.into(), &false.into())
    );

    // One byte short, the outer expression only overlaps and is left out.
    let short = (to - 1).to_string();
    let overlapping = select(&["--start", &from.to_string(), "--end", &short]);
    assert_eq!(overlapping["total"], 3);

    let limited = select(&[range.as_slice(), &["--limit", "2"]].concat());
    assert_eq!(entries(&limited), inside[..2]);
    assert_eq!(
        (&limited["total"], &limited["truncated"]),
        (&5.into(), &true.into())
    );
    let first = select(&["--limit", "3"]);
    assert_eq!(entries(&first), whole[..3]);
    assert_eq!(first["total"], whole.len());

    let empty = select(&["--start", "0", "--end", "0"]);
    assert_eq!(entries(&empty), []);
    assert_eq!(
        (&empty["total"], &empty["truncated"]),
        (&0.into(), &false.into())
    );
}

#[test]
fn failures_are_diagnostics_and_no_types() {
    let (source, _) = marked(MAIN);
    let root = package("types-errors", &source);
    let code = |output: &Output| failure_codes(output);
    assert_eq!(
        code(&types(&root, &["--offset", "0"])),
        ["query.no_type_at_position"]
    );
    for file in [
        "Sources/Missing.ashe",
        "Dependencies/Lib/Sources/Api.ashe",
        "main.ashe",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["types", "--format", "json"])
            .arg(&root)
            .args(["--file", file])
            .output()
            .expect("run ashe types");
        assert_eq!(code(&output), ["query.unknown_file"], "{file}");
    }
    let broken = package("types-broken", "fn main() { const x: Int = true }\n");
    assert_eq!(code(&types(&broken, &[])), ["semantic.type_mismatch"]);

    let usage = types(&root, &["--start", "2", "--end", "1"]);
    let printed = String::from_utf8_lossy(&usage.stdout).into_owned() + &stderr(&usage);
    assert!(
        !usage.status.success() && !printed.contains("\"success\""),
        "{printed}"
    );
}

/// Every expression form, as `Debug` names it in a parsed program. A new form
/// does not compile until it is named here, and the list then requires it in
/// the fixture.
const FORMS: [&str; 24] = [
    "Identifier(",
    "IntegerLiteral(",
    "FloatLiteral(",
    "CharacterLiteral(",
    "StringLiteral(",
    "StringInterpolation(",
    "BooleanLiteral(",
    "NilLiteral",
    "NilCoalescing {",
    "Await(",
    "UnsafeBlock(",
    "StructLiteral {",
    "Unary {",
    "Binary {",
    "Call {",
    "LabeledCall {",
    "Try(",
    "ArrayLiteral(",
    "TupleLiteral(",
    "Subscript {",
    "MemberAccess {",
    "Negative",
    "Not",
    "Multiply",
];

#[allow(dead_code)]
fn every_form_is_listed(kind: &ExpressionKind) {
    match kind {
        ExpressionKind::Identifier(_)
        | ExpressionKind::IntegerLiteral(_)
        | ExpressionKind::FloatLiteral(_)
        | ExpressionKind::CharacterLiteral(_)
        | ExpressionKind::StringLiteral(_)
        | ExpressionKind::StringInterpolation(_)
        | ExpressionKind::BooleanLiteral(_)
        | ExpressionKind::NilLiteral
        | ExpressionKind::NilCoalescing { .. }
        | ExpressionKind::Await(_)
        | ExpressionKind::UnsafeBlock(_)
        | ExpressionKind::StructLiteral { .. }
        | ExpressionKind::Unary { .. }
        | ExpressionKind::Binary { .. }
        | ExpressionKind::Call { .. }
        | ExpressionKind::LabeledCall { .. }
        | ExpressionKind::Try(_)
        | ExpressionKind::ArrayLiteral(_)
        | ExpressionKind::TupleLiteral(_)
        | ExpressionKind::Subscript { .. }
        | ExpressionKind::MemberAccess { .. } => {}
    }
}

#[test]
fn the_fixture_has_every_expression_form() {
    let (source, _) = marked(MAIN);
    let program = ashe_parser::parse(&source.replace("import Lib.Api\nimport Model\n", ""))
        .expect("the fixture parses");
    let tree = format!("{program:?}");
    for form in FORMS {
        assert!(tree.contains(form), "no `{form}` in the fixture");
    }
}
