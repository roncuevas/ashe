//! AI-5.2b: `apply` and `view` over written cases and every `.ashe` file of the
//! repository (`docs/AI_NATIVE_AI5_2B_PROTOCOL.md`, sections 9 and 11).

mod common;

use ashe_ast::Span;
use ashe_lexer::{PieceKind, TokenKind};
use ashe_parser::{CommentOwner, NodeIndex, NodeKind, NodeText};
use ashe_representations::{Selection, ViewError, apply, print, view};
use common::corpus;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const FILE: &str = "case.ashe";

fn digest(text: &str) -> String {
    let bytes = Sha256::digest(text.as_bytes());
    bytes.iter().fold("sha256:".to_owned(), |mut out, byte| {
        out.push_str(&format!("{byte:02x}"));
        out
    })
}

/// A handle as the view spells it.
#[derive(Clone)]
struct Unit {
    id: usize,
    kind: String,
    line: usize,
    code: String,
}

fn units(text: &str) -> Vec<Unit> {
    let shown = view(FILE, text, Selection::Whole).unwrap();
    handles(&shown)
}

/// The handles in the margins of a view, whole or not.
fn handles(shown: &str) -> Vec<Unit> {
    let mut found = Vec::new();
    for (line, row) in shown.split('\n').skip(2).enumerate() {
        let Some((margin, code)) = row.split_once('\t') else {
            continue;
        };
        for handle in margin.split_whitespace() {
            let (id, kind) = handle.strip_prefix('#').unwrap().split_once(':').unwrap();
            found.push(Unit {
                id: id.parse().unwrap(),
                kind: kind.to_owned(),
                line: line + 1,
                code: code.trim().to_owned(),
            });
        }
    }
    found
}

/// The first unit of `kind` whose first line starts with `start`.
fn node(text: &str, kind: &str, start: &str) -> Value {
    let unit = units(text)
        .into_iter()
        .find(|unit| unit.kind == kind && unit.code.starts_with(start))
        .unwrap_or_else(|| panic!("no {kind} `{start}` in\n{text}"));
    json!({"id": unit.id, "kind": unit.kind})
}

fn replace(node: Value, code: &str) -> Value {
    json!({"op": "replace", "node": node, "code": code})
}

fn insert(anchor: Value, position: &str, code: &str) -> Value {
    json!({"op": "insert", "anchor": anchor, "position": position, "code": code})
}

fn delete(node: Value, comments: &[u32]) -> Value {
    json!({"op": "delete", "node": node, "removeComments": comments})
}

fn request(text: &str, operations: &[Value]) -> String {
    json!({"version": 1, "file": FILE, "digest": digest(text), "operations": operations})
        .to_string()
}

fn send(text: &str, request: &str) -> Value {
    serde_json::from_str(&apply(FILE, text, request.as_bytes()).to_json()).unwrap()
}

/// The new source, with its digests checked.
fn applied(text: &str, operations: &[Value]) -> Value {
    let response = send(text, &request(text, operations));
    assert_eq!(response["status"], "applied", "{response}");
    let source = response["source"].as_str().unwrap();
    assert_eq!(response["digestBefore"], digest(text));
    assert_eq!(response["digestAfter"], digest(source));
    response
}

fn source(text: &str, operations: &[Value]) -> String {
    applied(text, operations)["source"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The first error of a rejection, which carries no source.
fn rejected(text: &str, request: &str) -> Value {
    let response = send(text, request);
    assert_eq!(response["status"], "rejected", "{response}");
    assert!(response.get("source").is_none());
    response["errors"][0].clone()
}

fn code(text: &str, operations: &[Value]) -> String {
    let error = rejected(text, &request(text, operations));
    error["code"].as_str().unwrap().to_owned()
}

const REPORT: &str = "\
struct Point {
    x: Int,
    y: Int // last
}

fn report(value: Int) {
    // Show it first.
    print(value)
    if value < 1 {
        return
    }
    print(value - 1) // again
}

fn main() {
    report(3)
}
";

#[test]
fn each_operation_changes_only_what_it_names() {
    let first = node(REPORT, "expression_statement", "print(value)");
    let last = node(REPORT, "expression_statement", "print(value - 1)");
    let operations = [
        replace(last, "print(value-2)"),
        insert(first.clone(), "after", "print(value+1)"),
    ];
    let expected = REPORT
        .replace("print(value)\n", "print(value)\n    print(value + 1)\n")
        .replace("print(value - 1)", "print(value - 2)");
    assert_eq!(source(REPORT, &operations), expected);
    // The order of the operations does not matter.
    let reversed = [operations[1].clone(), operations[0].clone()];
    assert_eq!(source(REPORT, &reversed), expected);
    // Above the leading comment, never between it and its statement.
    let before = source(REPORT, &[insert(first, "before", "print(0)")]);
    assert_eq!(
        before,
        REPORT.replace("    // Show", "    print(0)\n    // Show")
    );
    let branch = node(REPORT, "if", "if value");
    let block = source(REPORT, &[replace(branch, "if value<2{print(1) print(2)}")]);
    assert_eq!(
        block,
        REPORT.replace(
            "if value < 1 {\n        return\n",
            "if value < 2 {\n        print(1)\n        print(2)\n"
        )
    );
}

#[test]
fn the_comma_after_the_last_field_is_declared() {
    let last = node(REPORT, "field", "y:");
    let response = applied(REPORT, &[insert(last, "after", "z: Int")]);
    assert_eq!(
        response["source"],
        REPORT.replace("y: Int // last\n", "y: Int, // last\n    z: Int\n")
    );
    let offset = REPORT.find(" // last").unwrap();
    assert_eq!(
        response["adjustments"],
        json!([{"operation": 0, "kind": "field_comma", "offset": offset, "line": 3, "added": ","}])
    );
    // Every other byte: taking out the comma and the new line gives the original.
    let after = response["source"].as_str().unwrap();
    assert_eq!(
        after
            .replacen("y: Int,", "y: Int", 1)
            .replace("    z: Int\n", ""),
        REPORT
    );

    let none = |text: &str, operations: &[Value]| {
        assert_eq!(applied(text, operations)["adjustments"], json!([]));
    };
    let with_comma = REPORT.replace("y: Int // last", "y: Int, // last");
    let last = node(&with_comma, "field", "y:");
    none(&with_comma, &[insert(last, "after", "z: Int")]);
    let first = node(REPORT, "field", "x:");
    none(REPORT, &[insert(first.clone(), "after", "z: Int,")]);
    let second = node(REPORT, "field", "y:");
    none(REPORT, &[insert(second.clone(), "before", "z: Int,")]);
    none(REPORT, &[replace(second.clone(), "y: Float64")]);
    none(REPORT, &[delete(second, &[0])]);
    let enumeration = "enum E {\n    case a\n}\nfn main() {\n}\n";
    let case = node(enumeration, "enum_case", "case a");
    none(enumeration, &[insert(case, "after", "case b")]);
    // The sender writes the commas of the fields it sends.
    assert_eq!(
        code(REPORT, &[insert(first, "after", "z: Int")]),
        "edit.unparsable"
    );

    let crlf = REPORT.replace('\n', "\r\n");
    let last = node(&crlf, "field", "y:");
    assert_eq!(
        source(&crlf, &[insert(last, "after", "z: Int")]),
        crlf.replace("y: Int // last\r\n", "y: Int, // last\r\n    z: Int\r\n")
    );
    // A struct on one line.
    let line = "struct P { a: Int }\nfn main() {\n}\n";
    let shown = units(line);
    let field = shown.iter().find(|unit| unit.kind == "field").unwrap();
    let field = json!({"id": field.id, "kind": "field"});
    assert_eq!(
        source(line, &[insert(field, "after", "b: Int")]),
        "struct P { a: Int,\nb: Int }\nfn main() {\n}\n"
    );
}

#[test]
fn every_category_can_be_edited() {
    let text = "\
typealias Id = Int
protocol Named {
    var id: Int { get }
}
enum Shape {
    case square(Int)
}
foreign \"C\" from \"m\" {
    fn labs(_ value: Int) -> Int
}
struct User: Named {
    id: Id,
}
fn main() {
    const shape = Shape.square(1)
    switch shape {
    case .square(side):
        print(side)
    }
}
";
    let edits = [
        replace(node(text, "type_alias", "typealias"), "typealias Id=Int"),
        insert(
            node(text, "requirement", "var id"),
            "after",
            "var size: Int { get }",
        ),
        insert(
            node(text, "enum_case", "case square"),
            "after",
            "case empty",
        ),
        insert(
            node(text, "foreign_function", "fn labs"),
            "after",
            "fn abs(_ value: Int) -> Int",
        ),
        insert(
            node(text, "struct", "struct User"),
            "before",
            "struct Other{a:Int}",
        ),
    ];
    // `User` now lacks a requirement and `switch` a case.
    assert_eq!(code(text, &edits), "edit.check_failed");
    let edits = [
        replace(node(text, "type_alias", "typealias"), "typealias Id=Int"),
        insert(
            node(text, "foreign_function", "fn labs"),
            "after",
            "fn abs(_ value: Int) -> Int",
        ),
        insert(
            node(text, "struct", "struct User"),
            "before",
            "struct Other{a:Int}",
        ),
        insert(
            node(text, "switch_case", "case .square"),
            "after",
            "default:\nprint(0)",
        ),
    ];
    let after = source(text, &edits);
    assert!(
        after.contains("    fn abs(_ value: Int) -> Int\n"),
        "{after}"
    );
    assert!(
        after.contains("struct Other {\n    a: Int,\n}\n\nstruct User"),
        "{after}"
    );
    assert!(
        after.contains("        print(side)\n    default:\n        print(0)\n    }"),
        "{after}"
    );
}

#[test]
fn line_endings_tabs_strings_and_libraries() {
    let crlf = REPORT.replace('\n', "\r\n");
    let first = node(&crlf, "expression_statement", "print(value)");
    let after = source(&crlf, &[insert(first, "after", "if true{print(1)}")]);
    assert!(
        after.contains("print(value)\r\n    if true {\r\n        print(1)\r\n    }\r\n"),
        "{after:?}"
    );
    assert_eq!(after.matches('\n').count(), after.matches("\r\n").count());

    let tabs = "fn main() {\n\tprint(1)\n}\n";
    let only = node(tabs, "expression_statement", "print(1)");
    assert_eq!(
        source(tabs, &[insert(only, "after", "print(2)")]),
        "fn main() {\n\tprint(1)\n\tprint(2)\n}\n"
    );

    // The lines inside a string are its value: they are not indented again.
    let text = "fn main() {\n    print(1)\n}\n";
    let only = node(text, "expression_statement", "print(1)");
    let string = "const s = \"\"\"\nfirst\n  second\n\"\"\"";
    let after = source(text, &[insert(only, "after", string)]);
    assert!(
        after.contains("    const s = \"\"\"\nfirst\n  second\n\"\"\"\n"),
        "{after}"
    );

    let library = "fn helper() -> Int {\n    return 1\n}\n";
    let only = node(library, "return", "return");
    assert_eq!(
        source(library, &[replace(only, "return 2")]),
        library.replace("return 1", "return 2")
    );
}

#[test]
fn comments_are_removed_only_by_name() {
    let text = "\
// Adds.
fn add(a: Int) -> Int {
    const b = a // one

    // alone

    return b
}

fn main() {
    print(add(1))
}
";
    let function = node(text, "function", "fn add");
    let main = node(text, "function", "fn main");
    let print_add = node(text, "expression_statement", "print(add(1))");
    // A documented function, with everything it holds.
    let error = rejected(
        text,
        &request(
            text,
            &[
                delete(function.clone(), &[]),
                replace(print_add.clone(), "print(1)"),
            ],
        ),
    );
    assert_eq!(error["code"], "edit.comment_loss");
    let classes: Vec<_> = error["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["id"].as_u64().unwrap(),
                c["class"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        classes,
        [
            (0, "documentation".into()),
            (1, "node".into()),
            (2, "free".into())
        ]
    );
    let operations = [
        delete(function.clone(), &[0, 1, 2]),
        replace(print_add, "print(1)"),
    ];
    let response = applied(text, &operations);
    assert_eq!(response["source"], "\nfn main() {\n    print(1)\n}\n");
    assert_eq!(response["removedComments"].as_array().unwrap().len(), 3);
    // Some of them is not all of them, and no other may be named.
    assert_eq!(
        code(text, &[delete(function.clone(), &[0, 1])]),
        "edit.comment_loss"
    );
    assert_eq!(code(text, &[delete(main, &[0])]), "edit.unknown_comment");

    let binding = node(text, "binding", "const b");
    assert_eq!(code(text, &[delete(binding, &[])]), "edit.comment_loss");
    // `replace` keeps the comment above and the one after; inner ones must be
    // repeated or named.
    let whole = "fn add(a: Int) -> Int {\n    return a\n}";
    assert_eq!(
        code(text, &[replace(function.clone(), whole)]),
        "edit.comment_loss"
    );
    let repeated =
        "fn add(a: Int) -> Int {\n    const b = a // one\n\n    // alone\n\n    return a\n}";
    let after = source(text, &[replace(function, repeated)]);
    assert!(after.starts_with("// Adds.\nfn add"), "{after}");
    assert!(
        after.contains("// one") && after.contains("// alone"),
        "{after}"
    );
    let binding = node(text, "binding", "const b");
    let after = source(text, &[replace(binding, "const b = a + 1")]);
    assert!(after.contains("const b = a + 1 // one"), "{after}");
}

#[test]
fn a_request_is_read_strictly() {
    let only = node(REPORT, "return", "return");
    let good = request(REPORT, &[replace(only.clone(), "return")]);
    assert_eq!(send(REPORT, &good)["status"], "applied");
    let cases = [
        ("{", "edit.invalid_request"),
        ("[]", "edit.invalid_request"),
        (
            &good.replace("\"version\":1", "\"version\":2"),
            "edit.unsupported_version",
        ),
        (
            &good.replace("\"version\":1", "\"version\":\"1\""),
            "edit.invalid_request",
        ),
        (
            &good.replacen('{', "{\"extra\":0,", 1),
            "edit.invalid_request",
        ),
        (
            &good.replacen('{', "{\"file\":\"case.ashe\",", 1),
            "edit.invalid_request",
        ),
        (
            &good.replace("\"op\":", "\"op\":\"delete\",\"op\":"),
            "edit.invalid_request",
        ),
        (
            &good.replace("\"code\":", "\"code\":\"return\",\"code\":"),
            "edit.invalid_request",
        ),
        (
            &good.replace("\"id\":", "\"id\":1,\"id\":"),
            "edit.invalid_request",
        ),
        (
            &good.replace("\"code\":\"return\"", "\"code\":null"),
            "edit.invalid_request",
        ),
        (
            &good.replace("\"code\":\"return\"", "\"code\":\"\""),
            "edit.invalid_request",
        ),
        (
            &good.replace(
                "\"code\":\"return\"",
                "\"position\":\"after\",\"code\":\"return\"",
            ),
            "edit.invalid_request",
        ),
        (&good.replace("sha256:", "sha1:"), "edit.invalid_request"),
        (&good.replace(FILE, "other.ashe"), "edit.wrong_file"),
        (&request(REPORT, &[]), "edit.invalid_request"),
        (
            &request(REPORT, &vec![replace(only.clone(), "return"); 65]),
            "edit.invalid_request",
        ),
        (
            &request(REPORT, &[delete(only.clone(), &[1, 1])]),
            "edit.invalid_request",
        ),
        (
            &request(REPORT, &[replace(only.clone(), &"x".repeat(65537))]),
            "edit.invalid_request",
        ),
        (&" ".repeat((1 << 20) + 1), "edit.invalid_request"),
    ];
    for (request, expected) in cases {
        let start: String = request.chars().take(200).collect();
        assert_eq!(rejected(REPORT, request)["code"], expected, "{start}");
    }
    // Arrays are not objects.
    let id = only["id"].clone();
    let array = good.replace(&only.to_string(), &json!([id, "return"]).to_string());
    assert_eq!(rejected(REPORT, &array)["code"], "edit.invalid_request");
}

#[test]
fn every_rejection_has_its_code() {
    let first = node(REPORT, "expression_statement", "print(value)");
    let last = node(REPORT, "expression_statement", "print(value - 1)");
    let branch = node(REPORT, "if", "if value");
    let inner = node(REPORT, "return", "return");
    let function = node(REPORT, "function", "fn report");
    // One byte elsewhere, and the same text under another name.
    let good = request(REPORT, &[replace(first.clone(), "print(0)")]);
    let changed = REPORT.replace("report(3)", "report(4)");
    assert_eq!(rejected(&changed, &good)["code"], "edit.stale_digest");

    let wrong = |id: &Value, kind: &str| json!({"id": id["id"], "kind": kind});
    let cases = [
        (
            vec![delete(json!({"id": 100_000, "kind": "return"}), &[])],
            "edit.unknown_node",
        ),
        (
            vec![delete(json!({"id": 0, "kind": "program"}), &[])],
            "edit.unknown_node",
        ),
        (
            vec![delete(wrong(&first, "return"), &[])],
            "edit.kind_mismatch",
        ),
        (
            vec![
                delete(function.clone(), &[]),
                replace(inner.clone(), "return"),
            ],
            "edit.overlap",
        ),
        (
            vec![
                insert(inner.clone(), "before", "print(1)"),
                delete(branch.clone(), &[]),
            ],
            "edit.overlap",
        ),
        (
            vec![
                replace(first.clone(), "print(1)"),
                delete(first.clone(), &[]),
            ],
            "edit.overlap",
        ),
        (
            vec![
                insert(first.clone(), "after", "print(1)"),
                insert(branch.clone(), "before", "print(2)"),
            ],
            "edit.ambiguous_position",
        ),
        (
            vec![insert(first.clone(), "after", "(value)")],
            "edit.absorbed",
        ),
        (
            vec![insert(first.clone(), "after", "[value]")],
            "edit.absorbed",
        ),
        (
            vec![insert(first.clone(), "after", "-value")],
            "edit.absorbed",
        ),
        (
            vec![insert(inner.clone(), "after", "print(1)")],
            "edit.absorbed",
        ),
        (
            vec![replace(
                last.clone(),
                "print(1)\n}\nfn other() {\n    print(2)",
            )],
            "edit.absorbed",
        ),
        (
            vec![insert(inner.clone(), "after", "} else {\nprint(1)")],
            "edit.absorbed",
        ),
        (
            vec![replace(last.clone(), "print(1)\nprint(2)")],
            "edit.absorbed",
        ),
        (
            vec![insert(first.clone(), "after", "fn nested() {}")],
            "edit.unparsable",
        ),
        (vec![replace(last.clone(), "print(1) }")], "edit.unparsable"),
        (vec![replace(last.clone(), "// nothing")], "edit.unparsable"),
        (
            vec![replace(last.clone(), "print(\"\\(value // )\n)\")")],
            "edit.unparsable",
        ),
        (
            vec![replace(last.clone(), "print(missing)")],
            "edit.check_failed",
        ),
        (
            vec![replace(inner.clone(), "return 1")],
            "edit.check_failed",
        ),
        (
            vec![delete(node(REPORT, "function", "fn main"), &[])],
            "edit.check_failed",
        ),
    ];
    for (operations, expected) in cases {
        assert_eq!(code(REPORT, &operations), expected, "{operations:?}");
    }
    let error = rejected(REPORT, &request(REPORT, &[replace(last, "print(missing)")]));
    assert_eq!(
        (&error["stage"], &error["line"], &error["column"]),
        (&json!("analyze"), &json!(12), &json!(11))
    );
    // Use after move, introduced by an insert.
    let moves = "fn take(value: own String) {}\nfn main() {\n    const a = \"x\"\n    take(a)\n}\n";
    let call = node(moves, "expression_statement", "take(a)");
    assert_eq!(
        code(moves, &[insert(call, "after", "take(a)")]),
        "edit.check_failed"
    );

    let imports = "import Text\nfn main() {\n}\n";
    let main = node(imports, "function", "fn main");
    assert_eq!(
        code(imports, &[delete(main, &[])]),
        "edit.imports_unsupported"
    );
    let nothing = json!({"id": 1, "kind": "function"});
    for unreadable in ["fn main( {", "fn main() { print(\"\\(1 // )\n)\") }"] {
        assert_eq!(
            code(unreadable, &[delete(nothing.clone(), &[])]),
            "edit.unsupported_source"
        );
    }
}

fn is_unit(kind: NodeKind, text: NodeText) -> bool {
    use NodeKind::*;
    text == NodeText::Own
        && !matches!(
            kind,
            Program
                | ExportAttribute
                | Parameter
                | TypeParameter
                | Type
                | Block
                | SyntheticBlock
                | Pattern
                | SyntheticReturn
                | CaseBody
                | Expression
                | Argument
                | FieldValue
                | Token
        )
}

fn sources() -> Vec<(String, String)> {
    let mut all = corpus();
    all.push(("cases.ashe".into(), include_str!("cases.ashe").into()));
    all
}

/// A1, A2, A4 and A5, with the byte frame checked from the outside.
#[test]
fn every_unit_of_every_source_applies_or_is_rejected_by_name() {
    let mut totals = [0usize; 2];
    for (path, text) in sources() {
        if view(FILE, &text, Selection::Whole).is_err() {
            continue;
        }
        let canonical = print(&text).is_ok_and(|printed| printed == text);
        let (_, index) = NodeIndex::parse(&text).unwrap();
        let comments = index.comments();
        for unit in units(&text) {
            let found = &index.nodes()[unit.id];
            assert!(is_unit(found.kind, found.text), "{path}: #{}", unit.id);
            let range = found.range;
            let own = &text[range.start..range.end];
            let handle = json!({"id": unit.id, "kind": unit.kind});
            let every: Vec<u32> = (0..comments.len() as u32).collect();
            let operations = [
                replace(handle.clone(), own),
                insert(handle.clone(), "before", own),
                insert(handle.clone(), "after", own),
                delete(handle.clone(), &[]),
            ];
            for (at, operation) in operations.iter().enumerate() {
                let request = request(&text, std::slice::from_ref(operation));
                let response = send(&text, &request);
                let place = format!("{path}: #{} {} operation {at}", unit.id, unit.kind);
                if at == 0 {
                    assert_eq!(
                        send(&text, &request),
                        response,
                        "{place}: not deterministic"
                    );
                }
                if response["status"] == "rejected" {
                    let code = response["errors"][0]["code"].as_str().unwrap();
                    assert!(code.starts_with("edit."), "{place}");
                    totals[0] += 1;
                    continue;
                }
                totals[1] += 1;
                let mut after = response["source"].as_str().unwrap().to_owned();
                // Undo the declared comma, and nothing else may be outside.
                let adjusted = response["adjustments"].as_array().unwrap();
                for adjustment in adjusted {
                    let offset = adjustment["offset"].as_u64().unwrap() as usize;
                    assert_eq!(after.remove(offset), ',', "{place}");
                }
                let (old, new) = (text.as_bytes(), after.as_bytes());
                let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
                let room = old.len().min(new.len()) - head;
                let tail = old.iter().rev().zip(new.iter().rev()).take(room);
                let tail = tail.take_while(|(a, b)| a == b).count();
                match at {
                    0 => {
                        let inside = head >= range.start && old.len() - tail <= range.end;
                        assert!(after == text || inside, "{place}\n{after}");
                        if canonical && comments.is_empty() && !own.contains("\n\n") {
                            assert_eq!(after, text, "{place}: not identical");
                        }
                    }
                    // An insertion: the original is all still there, in two parts.
                    1 | 2 => assert!(head + tail >= old.len(), "{place}\n{after}"),
                    _ => assert!(new.len() < old.len(), "{place}"),
                }
                // A4: nothing was named, so every comment is still there.
                let kept = NodeIndex::parse(&after).unwrap().1.comments().len();
                assert!(kept >= comments.len(), "{place}: lost a comment");
            }
            // With every comment named, only the ones that go are refused.
            let named = send(&text, &request(&text, &[delete(handle, &every)]));
            if !comments.is_empty() {
                assert!(
                    named["status"] == "rejected"
                        || named["removedComments"].as_array().unwrap().len() == comments.len(),
                    "{path}: {named}"
                );
            }
        }
    }
    assert!(totals[1] > 1000, "rejected and applied: {totals:?}");
    println!("rejected and applied: {totals:?}");
}

/// A2 over every unit, and the proof that laying out one declaration gives what
/// laying out the file gives: in a file `print` wrote, a unit replaced with its
/// own text leaves every byte.
#[test]
fn replacing_a_canonical_unit_with_itself_changes_nothing() {
    let mut replaced = 0;
    for (path, text) in sources() {
        let Ok(text) = print(&text) else {
            continue;
        };
        let (_, index) = NodeIndex::parse(&text).unwrap();
        for unit in units(&text) {
            let range = index.nodes()[unit.id].range;
            let own = &text[range.start..range.end];
            let handle = json!({"id": unit.id, "kind": unit.kind});
            let response = send(&text, &request(&text, &[replace(handle, own)]));
            if response["status"] == "applied" {
                assert_eq!(response["source"], text, "{path}: #{}", unit.id);
                replaced += 1;
            }
        }
    }
    assert!(replaced > 500, "{replaced}");
}

/// A11 and A12.
#[test]
fn a_localized_view_has_the_lines_and_ids_of_the_whole_view() {
    let mut shown_declarations = 0;
    for (path, text) in sources() {
        let Ok(whole) = view(FILE, &text, Selection::Whole) else {
            continue;
        };
        let rows: Vec<&str> = whole.split_inclusive('\n').skip(2).collect();
        let head: String = whole.split_inclusive('\n').take(2).collect();
        let digest = digest(&text);
        for unit in units(&text) {
            let selection = Selection::Node {
                id: unit.id,
                digest: &digest,
            };
            let local = view(FILE, &text, selection).unwrap();
            let body = local
                .strip_prefix(&head)
                .unwrap_or_else(|| panic!("{path}"));
            let lines: Vec<&str> = body.split_inclusive('\n').collect();
            let first = rows
                .windows(lines.len())
                .position(|window| window == lines)
                .unwrap_or_else(|| panic!("{path}: #{} not in the whole view", unit.id));
            assert!(first < unit.line, "{path}: #{}", unit.id);
            let ids = handles(&local);
            assert!(ids.iter().any(|found| found.id == unit.id));
            // A12: the handle from this view alone is accepted.
            let handle = json!({"id": unit.id, "kind": unit.kind});
            let response = send(&text, &request(&text, &[delete(handle, &[])]));
            let code = &response["errors"][0]["code"];
            assert!(
                code != "edit.unknown_node" && code != "edit.kind_mismatch",
                "{path}: {response}"
            );
            shown_declarations += 1;
        }
    }
    assert!(shown_declarations > 500);
}

#[test]
fn a_view_by_name_takes_one_declaration_or_member() {
    let by_name = |name| view(FILE, REPORT, Selection::Declaration(name));
    let local = by_name("report").unwrap();
    assert!(local.contains("\t    // Show it first.\n"), "{local}");
    assert!(!local.contains("fn main"), "{local}");
    let field = by_name("Point.y").unwrap();
    assert!(field.ends_with(":field\t    y: Int // last\n"), "{field}");
    let candidates = |text: &str, name| match view(FILE, text, Selection::Declaration(name)) {
        Err(ViewError::Name { candidates, .. }) => candidates,
        other => panic!("{other:?}"),
    };
    assert!(candidates(REPORT, "missing").is_empty());
    assert!(candidates(REPORT, "Point.z").is_empty());
    let twice = "fn a(value: Int) {}\nfn a(value: String) {}\n";
    let lines: Vec<_> = candidates(twice, "a")
        .iter()
        .map(|c| (c.kind.clone(), c.line))
        .collect();
    assert_eq!(
        lines,
        [("function".to_owned(), 1), ("function".to_owned(), 2)]
    );
    let stale = Selection::Node {
        id: 1,
        digest: "sha256:0",
    };
    assert!(matches!(
        view(FILE, REPORT, stale),
        Err(ViewError::StaleDigest)
    ));
    let current = digest(REPORT);
    let other = Selection::Node {
        id: 0,
        digest: &current,
    };
    assert!(matches!(
        view(FILE, REPORT, other),
        Err(ViewError::UnknownNode(0))
    ));
}

/// Mutated requests and code: no panic, and what is applied reads back.
#[test]
fn mutated_requests_never_panic() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    let pieces = [
        "(",
        ")",
        "{",
        "}",
        "[",
        "]",
        "-",
        "+",
        "=",
        ".",
        ",",
        ":",
        "return",
        "else",
        "fn f",
        "case",
        "const a = ",
        "1",
        "x",
        "\"",
        "\\(",
        "//",
        "\n",
        " ",
        "ñ",
        "@",
        "if ",
    ];
    let shown = units(REPORT);
    let mut applied_count = 0;
    for round in 0..4000 {
        let code: String = (0..1 + random(6))
            .map(|_| pieces[random(pieces.len())])
            .collect();
        let unit = &shown[random(shown.len())];
        let handle = json!({"id": unit.id, "kind": unit.kind});
        let operation = match random(3) {
            0 => replace(handle, &code),
            1 => insert(handle, "before", &code),
            _ => insert(handle, "after", &code),
        };
        let mut sent = request(REPORT, &[operation]);
        if round % 4 == 0 {
            let at = random(sent.len());
            if sent.is_char_boundary(at) {
                sent.insert_str(at, pieces[random(pieces.len())]);
            }
        }
        let response = send(REPORT, &sent);
        if response["status"] == "applied" {
            applied_count += 1;
            let after = response["source"].as_str().unwrap();
            assert!(NodeIndex::parse(after).is_ok(), "{sent}");
        }
    }
    assert!(applied_count > 0);
}

/// Layouts `ashe fmt` would rewrite: any reformatting of what was not named
/// would show.
fn mangled(text: &str) -> [String; 2] {
    let loose = text.replace(" = ", "   =  ").replace('\n', "  \n\n");
    let windows = text.replace("    ", "\t \t").replace('\n', "\r\n");
    [loose, windows]
}

/// What `delete` may take besides the node: space, its comments and, for a
/// field, its comma.
fn only_trivia(bytes: &str, kind: &str) -> bool {
    let mut commas = 0;
    let trivia = ashe_lexer::lex_lossless(bytes)
        .pieces()
        .iter()
        .all(|piece| match piece.kind {
            PieceKind::Whitespace | PieceKind::LineBreak | PieceKind::Comment => true,
            PieceKind::Token(TokenKind::Comma) => {
                commas += 1;
                kind == "field"
            }
            PieceKind::Token(kind) => kind == TokenKind::Eof,
            PieceKind::Error => false,
        });
    trivia && commas <= 1
}

/// The textual frame, computed here from the node's range alone and not from
/// what the tool says it edited. `applied` has the declared comma taken out.
fn assert_preserved(
    text: &str,
    applied: &str,
    operation: usize,
    unit: &Unit,
    range: Span,
    top: usize,
) {
    let (start, end) = (range.start, range.end);
    let place = format!(
        "#{} {} operation {operation}\n{applied:?}",
        unit.id, unit.kind
    );
    match operation {
        // `replace`: every byte before and after the node, as it was.
        0 => {
            assert!(applied.len() >= text.len() - (end - start), "{place}");
            assert_eq!(&applied[..start], &text[..start], "{place}");
            assert!(applied.ends_with(&text[end..]), "{place}");
        }
        // `insert`: the whole original, cut at one point.
        1 | 2 => {
            let (old, new) = (text.as_bytes(), applied.as_bytes());
            let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
            let tail = old.iter().rev().zip(new.iter().rev());
            let tail = tail.take_while(|(a, b)| a == b).count();
            assert!(new.len() > old.len() && head + tail >= old.len(), "{place}");
        }
        // `delete`: one stretch around the node is gone, and only trivia with it.
        _ => {
            let gone = text.len() - applied.len();
            // No further than the lines of the node and of the comments above.
            let first = text[..top].rfind('\n').map_or(0, |at| at + 1);
            let last = text[end..].find('\n').map_or(text.len(), |at| end + at + 1);
            let found = (first..=start).rev().any(|from| {
                let to = from + gone;
                to >= end
                    && to <= last
                    && text.is_char_boundary(from)
                    && text.is_char_boundary(to)
                    && applied.as_bytes()[..from] == text.as_bytes()[..from]
                    && applied.as_bytes()[from..] == text.as_bytes()[to..]
                    && only_trivia(&text[from..start], &unit.kind)
                    && only_trivia(&text[end..to], &unit.kind)
            });
            assert!(found, "{place}");
        }
    }
}

#[test]
fn bytes_outside_the_operation_are_preserved_in_any_layout() {
    let (mut checked, mut commas) = (0, 0);
    let mut all = sources();
    all.push(("report".into(), REPORT.into()));
    // The one large file is covered, as written, by the test above.
    all.retain(|(_, text)| text.lines().count() <= 200);
    for (path, original) in all {
        for text in mangled(&original).into_iter().chain([original]) {
            let Ok((_, index)) = NodeIndex::parse(&text) else {
                continue;
            };
            if view(FILE, &text, Selection::Whole).is_err() {
                continue;
            }
            let every: Vec<u32> = (0..index.comments().len() as u32).collect();
            for unit in units(&text) {
                let range = index.nodes()[unit.id].range;
                let own = &text[range.start..range.end];
                let handle = json!({"id": unit.id, "kind": unit.kind});
                // A second field of one name does not check.
                let fresh = match unit.kind.as_str() {
                    "field" => format!("added_{own}"),
                    _ => own.to_owned(),
                };
                let operations = [
                    replace(handle.clone(), own),
                    insert(handle.clone(), "before", own),
                    insert(handle.clone(), "after", &fresh),
                    delete(handle.clone(), &[]),
                ];
                for (at, operation) in operations.into_iter().enumerate() {
                    let mut response = send(&text, &request(&text, &[operation]));
                    // `delete` again, naming the comments it asked for.
                    if response["errors"][0]["code"] == "edit.comment_loss" && at == 3 {
                        let named: Vec<u32> = response["errors"][0]["comments"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|c| c["id"].as_u64().unwrap() as u32)
                            .collect();
                        assert!(named.iter().all(|id| every.contains(id)), "{path}");
                        let operation = delete(handle.clone(), &named);
                        response = send(&text, &request(&text, &[operation]));
                    }
                    if response["status"] != "applied" {
                        continue;
                    }
                    let mut applied = response["source"].as_str().unwrap().to_owned();
                    for adjustment in response["adjustments"].as_array().unwrap() {
                        let offset = adjustment["offset"].as_u64().unwrap() as usize;
                        assert_eq!((unit.kind.as_str(), at), ("field", 2), "{path}");
                        assert_eq!(offset, range.end, "{path}");
                        assert_eq!(applied.remove(offset), ',', "{path}");
                        commas += 1;
                    }
                    // Where the comments above the node start, if it has any.
                    let top = index.comments().iter().find_map(|comment| {
                        let CommentOwner::Leading(id) = comment.owner else {
                            return None;
                        };
                        let owner = index.node(id).unwrap().range.start;
                        (owner == range.start).then_some(comment.span.start)
                    });
                    let top = top.unwrap_or(range.start);
                    assert_preserved(&text, &applied, at, &unit, range, top);
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 2000 && commas > 0, "{checked} {commas}");
    println!("checked {checked}, field commas {commas}");
}
